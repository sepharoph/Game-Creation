//! 96-Actor Rank-Tiered Siege Replicator, Pre-Baseline Guard Redaction,
//! Deterministic Staggered Movement Scheduling, and Per-Client Byte Budget Shedding.
//!
//! Built for **Fate of the Future (World of Veldris)** 500-player Castle Sieges:
//! - Hard caps every client's replicated actor set at `MAX_REPLICATED_ACTORS` (96):
//!   `32 Near @ 20 Hz (p=1) + 32 Mid @ 5 Hz (p=4) + 32 Far @ 2 Hz (p=10)`.
//! - Applies a mandatory **Pre-Baseline Viewer Permission Filter** that strips hidden
//!   anti-stealth estate guard tiers (`hidden_guard_tier -> None`, `display_label -> "Estate Guard"`)
//!   *before* baseline construction, delta emission, or full resync unless the viewer is an
//!   estate owner/co-owner or in active combat with that specific guard.
//! - Uses incumbent swap hysteresis (`INCUMBENT_DISTANCE_MARGIN_M = 3.0`) to eliminate
//!   actor flickering at crowded castle gates.
//! - Schedules movement updates deterministically (`tick % p == stable_hash(viewer_id, entity_id) % p`)
//!   using latest-wins baseline overwriting (never queuing stale movement).
//! - Enforces a per-client `24 KiB/s` (`4 KiB` burst) byte budget that sheds movement in strict
//!   order `Far (2 Hz) -> Mid (5 Hz) -> Near (20 Hz)` before ever dropping ordered combat events,
//!   and flags `should_disconnect = true` if the ordered combat queue ages past `250 ms`.

use crate::codec::{
    CompactEntityDelta, PackedEntityState, ProtoError, ENTITY_DELTA_RECORD_BYTES, FRAME_HEADER_LEN,
    MAX_FRAME_BYTES, WORLD_DELTA_HEADER_BYTES,
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};

/// Hard cap on simultaneously replicated remote actors per viewer.
pub const MAX_REPLICATED_ACTORS: usize = 96;
/// Tier 0 (Near) actor slot count (`20 Hz`, period `1` tick).
pub const NEAR_SLOTS: usize = 32;
/// Tier 1 (Mid) actor slot count (`5 Hz`, period `4` ticks).
pub const MID_SLOTS: usize = 32;
/// Tier 2 (Far) actor slot count (`2 Hz`, period `10` ticks).
pub const FAR_SLOTS: usize = 32;

/// Server simulation tick rate in Hz.
pub const SERVER_TICK_HZ: u32 = 20;
/// Near tier send period in ticks (`20 Hz / 1 = 20 Hz`).
pub const NEAR_PERIOD_TICKS: u64 = 1;
/// Mid tier send period in ticks (`20 Hz / 4 = 5 Hz`).
pub const MID_PERIOD_TICKS: u64 = 4;
/// Far tier send period in ticks (`20 Hz / 10 = 2 Hz`).
pub const FAR_PERIOD_TICKS: u64 = 10;

/// Sustained per-client egress byte budget (`24 KiB/s`).
pub const CLIENT_BYTE_BUDGET_PER_SEC: usize = 24 * 1024;
/// Maximum per-client egress token-bucket burst (`4 KiB`).
pub const CLIENT_BURST_BYTES: usize = 4 * 1024;
/// Hard safety ceiling on a single ordered reliable event payload (`64 KiB`).
/// Frames larger than this are rejected on enqueue so the ordered queue can never deadlock.
pub const MAX_ORDERED_EVENT_BYTES: usize = MAX_FRAME_BYTES;
/// Maximum permitted age of the oldest unsent ordered combat event before disconnect (`250 ms`).
pub const MAX_ORDERED_EVENT_AGE_MS: u64 = 250;

/// Distance advantage (in meters) granted to incumbent actors already in the viewer's 96-slot set.
pub const INCUMBENT_DISTANCE_MARGIN_M: f32 = 3.0;

/// Distance band 0 ceiling (`<= 25 m`).
pub const DISTANCE_BAND_NEAR_M: f32 = 25.0;
/// Distance band 1 ceiling (`<= 60 m`).
pub const DISTANCE_BAND_MID_M: f32 = 60.0;
/// Distance band 2 ceiling (`<= 100 m`).
pub const DISTANCE_BAND_FAR_M: f32 = 100.0;

/// Wire-safe fallback label applied to hidden-tier estate guards for unauthorized viewers.
pub const REDACTED_GUARD_LABEL: &str = "Estate Guard";

/// Replication frequency tier assigned by rank inside the 96-actor cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum ReplicationTier {
    /// Rank `0..32`: 20 Hz (`period = 1` tick).
    Near = 0,
    /// Rank `32..64`: 5 Hz (`period = 4` ticks).
    Mid = 1,
    /// Rank `64..96`: 2 Hz (`period = 10` ticks).
    Far = 2,
}

impl ReplicationTier {
    /// Tick period `p` for this tier (`1`, `4`, or `10`).
    #[inline]
    pub const fn period_ticks(self) -> u64 {
        match self {
            Self::Near => NEAR_PERIOD_TICKS,
            Self::Mid => MID_PERIOD_TICKS,
            Self::Far => FAR_PERIOD_TICKS,
        }
    }

    /// Effective update rate in Hz at `SERVER_TICK_HZ = 20`.
    #[inline]
    pub const fn hz(self) -> u32 {
        match self {
            Self::Near => 20,
            Self::Mid => 5,
            Self::Far => 2,
        }
    }

    /// Assign tier from 0-based priority rank within `0..MAX_REPLICATED_ACTORS`.
    #[inline]
    pub const fn from_rank(rank: usize) -> Option<Self> {
        if rank < NEAR_SLOTS {
            Some(Self::Near)
        } else if rank < NEAR_SLOTS + MID_SLOTS {
            Some(Self::Mid)
        } else if rank < MAX_REPLICATED_ACTORS {
            Some(Self::Far)
        } else {
            None
        }
    }
}

/// Active slot occupancy broken down by replication tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TierCounts {
    pub near: usize,
    pub mid: usize,
    pub far: usize,
}

impl TierCounts {
    /// Total active replicated actors across all tiers (always `<= MAX_REPLICATED_ACTORS`).
    #[inline]
    pub const fn total(self) -> usize {
        self.near + self.mid + self.far
    }
}

/// Authoritative per-viewer permission and priority context.
///
/// Evaluated *before* baseline construction so unauthorized state is never
/// admitted into a viewer's replication baseline or wire serializer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ViewerPermissions {
    /// Entity ID of the viewing player.
    pub viewer_id: u64,
    /// Estates for which this viewer is the owner or an authorized co-owner.
    pub owned_or_co_owned_estates: HashSet<u64>,
    /// Entity IDs currently in active combat with this viewer.
    pub active_combat_entities: HashSet<u64>,
    /// Entity ID the viewer is directly targeting or interacting with.
    pub direct_interaction_entity: Option<u64>,
    /// Entity IDs currently posing a combat threat to this viewer (e.g., targeting/casting).
    pub combat_threat_entities: HashSet<u64>,
}

impl ViewerPermissions {
    /// Construct default permissions for `viewer_id` with no estate ownership or combat state.
    pub fn new(viewer_id: u64) -> Self {
        Self {
            viewer_id,
            ..Self::default()
        }
    }

    /// Returns `true` iff this viewer is authorized to inspect the anti-stealth hidden tier
    /// and unredacted title of an estate guard.
    ///
    /// Authorized ONLY when:
    /// 1. The viewer is the owner or co-owner of the guard's estate, OR
    /// 2. The viewer is in active combat with that specific guard entity.
    #[inline]
    pub fn can_see_hidden_guard_tier(&self, estate_id: Option<u64>, guard_entity_id: u64) -> bool {
        let owns_estate = estate_id.is_some_and(|id| self.owned_or_co_owned_estates.contains(&id));
        let in_combat_with_guard = self.active_combat_entities.contains(&guard_entity_id);
        owns_estate || in_combat_with_guard
    }

    /// Whether `entity_id` is the viewer's direct interaction/target entity.
    #[inline]
    pub fn is_direct_interaction(&self, entity_id: u64) -> bool {
        self.direct_interaction_entity == Some(entity_id)
    }

    /// Whether `entity_id` is an active combat threat to this viewer.
    #[inline]
    pub fn is_combat_threat(&self, entity_id: u64) -> bool {
        self.active_combat_entities.contains(&entity_id)
            || self.combat_threat_entities.contains(&entity_id)
    }
}

/// Unredacted server-authoritative entity snapshot fed into the pre-baseline filter.
///
/// Never serialized directly on the wire; MUST pass through [`filter_entity_for_viewer`]
/// to construct a viewer-safe [`VisibleEntityRecord`].
#[derive(Debug, Clone, PartialEq)]
pub struct AuthoritativeEntitySnapshot {
    pub entity_id: u64,
    pub position: [f32; 3],
    pub yaw: f32,
    pub state: PackedEntityState,
    pub zone_id: u16,
    pub display_label: String,
    pub is_estate_guard: bool,
    pub estate_id: Option<u64>,
    /// Secret anti-stealth guard detection tier (e.g., Tier 1..=5). Stripped before
    /// baseline construction for unauthorized viewers.
    pub hidden_guard_tier: Option<u8>,
}

/// Post-redaction entity record safe for baseline storage, delta replication,
/// full resync, and wire serialization (`JsonNdjson` or `CompactBinary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisibleEntityRecord {
    pub entity_id: u64,
    pub position: [f32; 3],
    pub yaw: f32,
    pub state: PackedEntityState,
    pub zone_id: u16,
    pub display_label: String,
    pub is_estate_guard: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estate_id: Option<u64>,
    /// Present ONLY when the viewer is the estate owner/co-owner or in active combat
    /// with this guard. Guaranteed `None` (and omitted in JSON / zero-flagged in binary)
    /// for all other viewers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_guard_tier: Option<u8>,
}

impl VisibleEntityRecord {
    /// Convert this already-redacted record into a 20-byte `CompactEntityDelta` for movement batching.
    #[inline]
    pub fn to_compact_delta(&self) -> CompactEntityDelta {
        CompactEntityDelta {
            entity_id: self.entity_id,
            position: self.position,
            yaw: self.yaw,
            state: self.state,
            zone_id: self.zone_id,
        }
    }
}

/// Mandatory Pre-Baseline Viewer Permission Filter.
///
/// Strips hidden-tier anti-stealth estate guard details (`hidden_guard_tier -> None`,
/// `display_label -> "Estate Guard"`) BEFORE baseline construction and BEFORE serialization
/// (including full resync) unless `perms` grants ownership/co-ownership or active combat
/// with that guard.
pub fn filter_entity_for_viewer(
    snapshot: &AuthoritativeEntitySnapshot,
    perms: &ViewerPermissions,
) -> VisibleEntityRecord {
    let requires_guard_check = snapshot.is_estate_guard || snapshot.hidden_guard_tier.is_some();
    let authorized = if requires_guard_check {
        perms.can_see_hidden_guard_tier(snapshot.estate_id, snapshot.entity_id)
    } else {
        true
    };

    let (display_label, hidden_guard_tier) = if requires_guard_check && !authorized {
        (REDACTED_GUARD_LABEL.to_string(), None)
    } else {
        (snapshot.display_label.clone(), snapshot.hidden_guard_tier)
    };

    VisibleEntityRecord {
        entity_id: snapshot.entity_id,
        position: snapshot.position,
        yaw: snapshot.yaw,
        state: snapshot.state,
        zone_id: snapshot.zone_id,
        display_label,
        is_estate_guard: snapshot.is_estate_guard,
        estate_id: snapshot.estate_id,
        hidden_guard_tier,
    }
}

/// Deterministic, cross-platform 64-bit hash of `(viewer_id, entity_id)` using
/// SplitMix64 mixing so movement staggering never depends on `RandomState`.
#[inline]
pub const fn stable_hash(viewer_id: u64, entity_id: u64) -> u64 {
    let mut z = viewer_id
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(entity_id ^ 0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic staggered movement schedule check:
/// due when `tick % period == stable_hash(viewer_id, entity_id) % period`.
#[inline]
pub const fn is_movement_due_on_tick(
    viewer_id: u64,
    entity_id: u64,
    tier: ReplicationTier,
    tick: u64,
) -> bool {
    let period = tier.period_ticks();
    (tick % period) == (stable_hash(viewer_id, entity_id) % period)
}

/// Classify a distance in meters into priority bands:
/// - `0`: `<= 25 m`
/// - `1`: `<= 60 m`
/// - `2`: `<= 100 m`
/// - `3`: `> 100 m`
#[inline]
pub fn distance_band(distance_m: f32) -> u8 {
    if !distance_m.is_finite() {
        return 3;
    }
    if distance_m <= DISTANCE_BAND_NEAR_M {
        0
    } else if distance_m <= DISTANCE_BAND_MID_M {
        1
    } else if distance_m <= DISTANCE_BAND_FAR_M {
        2
    } else {
        3
    }
}

#[derive(Debug, Clone, Copy)]
struct RankKey {
    direct_interaction: bool,
    combat_threat: bool,
    distance_band: u8,
    effective_distance_sq: f32,
    entity_id: u64,
}

impl RankKey {
    fn cmp_priority(&self, other: &Self) -> Ordering {
        // Higher priority first: direct_interaction=true, combat_threat=true, lower band,
        // smaller effective distance_sq, smaller entity_id.
        other
            .direct_interaction
            .cmp(&self.direct_interaction)
            .then_with(|| other.combat_threat.cmp(&self.combat_threat))
            .then_with(|| self.distance_band.cmp(&other.distance_band))
            .then_with(|| {
                self.effective_distance_sq
                    .total_cmp(&other.effective_distance_sq)
            })
            .then_with(|| self.entity_id.cmp(&other.entity_id))
    }
}

#[inline]
fn distance_sq_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Ordered reliable event (e.g., combat hit, skill cast, death, auction receipt) queued
/// ahead of all unreliable/latest-wins movement updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedOrderedEvent {
    pub seq: u64,
    pub enqueued_at_ms: u64,
    pub payload_bytes: Vec<u8>,
}

/// A due movement update candidate for a single actor on the current tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduledMovementUpdate {
    pub entity_id: u64,
    pub tier: ReplicationTier,
    pub record: VisibleEntityRecord,
    pub wire_bytes: usize,
}

/// Output of applying the per-client byte budget & shedding policy for one tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TickTransmitPlan {
    pub sent_ordered_events: Vec<QueuedOrderedEvent>,
    pub sent_movements: Vec<ScheduledMovementUpdate>,
    pub shed_far: usize,
    pub shed_mid: usize,
    pub shed_near: usize,
    pub bytes_spent: usize,
    pub oldest_pending_ordered_age_ms: u64,
    pub should_disconnect: bool,
}

/// Per-client egress byte budget and tiered movement shedding controller.
///
/// - Sustained rate: `CLIENT_BYTE_BUDGET_PER_SEC` (`24 KiB/s`)
/// - Burst ceiling: `CLIENT_BURST_BYTES` (`4 KiB`)
/// - Shedding order: `Far (2 Hz) -> Mid (5 Hz) -> Near (20 Hz)` movement BEFORE ever
///   dropping ordered combat events.
/// - Disconnect trigger: flags `should_disconnect = true` if the oldest queued ordered
///   event exceeds `MAX_ORDERED_EVENT_AGE_MS` (`250 ms`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientSendBudget {
    bytes_per_sec: usize,
    burst_bytes: usize,
    available_bytes: f64,
    last_refill_ms: Option<u64>,
    max_ordered_event_age_ms: u64,
    ordered_queue: VecDeque<QueuedOrderedEvent>,
    next_ordered_seq: u64,
    should_disconnect: bool,
    disconnect_reason: Option<String>,
    total_bytes_sent: u64,
    total_shed_far: u64,
    total_shed_mid: u64,
    total_shed_near: u64,
}

impl Default for ClientSendBudget {
    fn default() -> Self {
        Self::new(
            CLIENT_BYTE_BUDGET_PER_SEC,
            CLIENT_BURST_BYTES,
            MAX_ORDERED_EVENT_AGE_MS,
        )
    }
}

impl ClientSendBudget {
    /// Create a per-client budget controller starting with a full `burst_bytes` bucket.
    pub fn new(bytes_per_sec: usize, burst_bytes: usize, max_ordered_event_age_ms: u64) -> Self {
        Self {
            bytes_per_sec,
            burst_bytes,
            available_bytes: burst_bytes as f64,
            last_refill_ms: None,
            max_ordered_event_age_ms,
            ordered_queue: VecDeque::new(),
            next_ordered_seq: 1,
            should_disconnect: false,
            disconnect_reason: None,
            total_bytes_sent: 0,
            total_shed_far: 0,
            total_shed_mid: 0,
            total_shed_near: 0,
        }
    }

    #[inline]
    pub const fn bytes_per_sec(&self) -> usize {
        self.bytes_per_sec
    }

    #[inline]
    pub const fn burst_bytes(&self) -> usize {
        self.burst_bytes
    }

    #[inline]
    pub const fn max_ordered_event_age_ms(&self) -> u64 {
        self.max_ordered_event_age_ms
    }

    #[inline]
    pub fn available_bytes(&self) -> f64 {
        self.available_bytes
    }

    #[inline]
    pub fn pending_ordered_count(&self) -> usize {
        self.ordered_queue.len()
    }

    #[inline]
    pub const fn should_disconnect(&self) -> bool {
        self.should_disconnect
    }

    #[inline]
    pub fn disconnect_reason(&self) -> Option<&str> {
        self.disconnect_reason.as_deref()
    }

    #[inline]
    pub const fn total_bytes_sent(&self) -> u64 {
        self.total_bytes_sent
    }

    #[inline]
    pub const fn total_shed_counts(&self) -> (u64, u64, u64) {
        (
            self.total_shed_far,
            self.total_shed_mid,
            self.total_shed_near,
        )
    }

    /// Enqueue an ordered combat/critical event at `enqueued_at_ms`, rejecting frames larger
    /// than [`MAX_ORDERED_EVENT_BYTES`] (`64 KiB`) so an oversized payload can never permanently
    /// stall the ordered queue.
    pub fn try_enqueue_ordered_event(
        &mut self,
        enqueued_at_ms: u64,
        payload_bytes: Vec<u8>,
    ) -> Result<u64, ProtoError> {
        if payload_bytes.len() > MAX_ORDERED_EVENT_BYTES {
            return Err(ProtoError::PayloadTooLarge {
                size: payload_bytes.len(),
                max: MAX_ORDERED_EVENT_BYTES,
            });
        }
        let seq = self.next_ordered_seq;
        self.next_ordered_seq = self.next_ordered_seq.saturating_add(1);
        self.ordered_queue.push_back(QueuedOrderedEvent {
            seq,
            enqueued_at_ms,
            payload_bytes,
        });
        Ok(seq)
    }

    /// Enqueue an ordered combat/critical event at `enqueued_at_ms`.
    /// Ordered events are never shed in favor of movement updates.
    ///
    /// Frames exceeding [`MAX_ORDERED_EVENT_BYTES`] (`64 KiB`) are rejected cleanly (returning `0`
    /// without mutating the queue) so the queue can never deadlock; prefer
    /// [`Self::try_enqueue_ordered_event`] when explicit error handling is desired.
    pub fn enqueue_ordered_event(&mut self, enqueued_at_ms: u64, payload_bytes: Vec<u8>) -> u64 {
        self.try_enqueue_ordered_event(enqueued_at_ms, payload_bytes)
            .unwrap_or(0)
    }

    /// Compute the age in milliseconds of the oldest unsent ordered event at `now_ms`.
    #[inline]
    pub fn oldest_ordered_age_ms(&self, now_ms: u64) -> u64 {
        self.ordered_queue
            .front()
            .map_or(0, |ev| now_ms.saturating_sub(ev.enqueued_at_ms))
    }

    /// Refill the byte bucket up to `now_ms`, clamped to `burst_bytes`.
    pub fn refill(&mut self, now_ms: u64) {
        let Some(last) = self.last_refill_ms else {
            self.last_refill_ms = Some(now_ms);
            return;
        };
        if now_ms > last {
            let elapsed_secs = (now_ms - last) as f64 / 1000.0;
            self.available_bytes = (self.available_bytes
                + elapsed_secs * self.bytes_per_sec as f64)
                .min(self.burst_bytes as f64);
            self.last_refill_ms = Some(now_ms);
        }
    }

    /// Flush one tick of ordered events + due movement updates with unlimited socket writability
    /// (bounded solely by the `24 KiB/s` / `4 KiB` client byte budget).
    pub fn plan_tick(
        &mut self,
        now_ms: u64,
        due_movements: Vec<ScheduledMovementUpdate>,
        movement_batch_overhead_bytes: usize,
    ) -> TickTransmitPlan {
        self.plan_tick_with_socket_cap(now_ms, usize::MAX, due_movements, movement_batch_overhead_bytes)
    }

    /// Flush one tick of ordered events + due movement updates subject to both the client byte
    /// budget AND an optional `socket_write_cap_bytes` (e.g., `0` when the TCP socket is stalled).
    ///
    /// Guarantees:
    /// 1. Ordered combat events are always drained strictly FIFO before any movement updates.
    /// 2. If any ordered event ages past `max_ordered_event_age_ms` (`> 250 ms`), `should_disconnect`
    ///    is flagged `true`.
    /// 3. Movement updates are admitted in order `Near (20 Hz) -> Mid (5 Hz) -> Far (2 Hz)`, so
    ///    budget pressure sheds `Far -> Mid -> Near` without ever dropping ordered events.
    pub fn plan_tick_with_socket_cap(
        &mut self,
        now_ms: u64,
        socket_write_cap_bytes: usize,
        due_movements: Vec<ScheduledMovementUpdate>,
        movement_batch_overhead_bytes: usize,
    ) -> TickTransmitPlan {
        self.refill(now_ms);

        // If the head of the ordered queue has ALREADY stalled past the SLA before we can flush,
        // mark the client for disconnect immediately.
        let pre_drain_age = self.oldest_ordered_age_ms(now_ms);
        if pre_drain_age > self.max_ordered_event_age_ms {
            self.should_disconnect = true;
            self.disconnect_reason = Some(format!(
                "ordered combat queue aged {}ms > {}ms limit",
                pre_drain_age, self.max_ordered_event_age_ms
            ));
        }

        let mut bytes_spent = 0usize;
        let mut remaining_socket_cap = socket_write_cap_bytes;
        let mut sent_ordered_events = Vec::new();

        // Phase 1: Drain ordered combat/critical events first (strict FIFO).
        // If a single event exceeds `burst_bytes` (up to `MAX_ORDERED_EVENT_BYTES`), allow it to
        // drain once the tick accumulator is empty and prior byte debt is cleared (`available_bytes >= 0`),
        // carrying forward negative byte debt across subsequent ticks so the queue never deadlocks.
        while let Some(front) = self.ordered_queue.front() {
            let cost = front.payload_bytes.len();
            if cost > MAX_ORDERED_EVENT_BYTES {
                // Defensive drop in case a deserialized queue contained an unsendable frame.
                let _ = self.ordered_queue.pop_front();
                continue;
            }
            let can_drain_normal =
                cost <= remaining_socket_cap && self.available_bytes >= cost as f64;
            let can_drain_oversized = cost > self.burst_bytes
                && cost <= remaining_socket_cap
                && bytes_spent == 0
                && self.available_bytes >= 0.0;
            if can_drain_normal || can_drain_oversized {
                let ev = self.ordered_queue.pop_front().expect("checked front");
                self.available_bytes -= cost as f64;
                remaining_socket_cap -= cost;
                bytes_spent = bytes_spent.saturating_add(cost);
                self.total_bytes_sent = self.total_bytes_sent.saturating_add(cost as u64);
                sent_ordered_events.push(ev);
            } else {
                break;
            }
        }

        // Re-check oldest remaining ordered event age after drain attempt.
        let post_drain_age = self.oldest_ordered_age_ms(now_ms);
        if post_drain_age > self.max_ordered_event_age_ms {
            self.should_disconnect = true;
            self.disconnect_reason = Some(format!(
                "ordered combat queue aged {}ms > {}ms limit",
                post_drain_age, self.max_ordered_event_age_ms
            ));
        }

        // Partition due movements by tier so we admit Near -> Mid -> Far,
        // meaning budget exhaustion sheds Far -> Mid -> Near.
        let mut near_updates = Vec::new();
        let mut mid_updates = Vec::new();
        let mut far_updates = Vec::new();
        for upd in due_movements {
            match upd.tier {
                ReplicationTier::Near => near_updates.push(upd),
                ReplicationTier::Mid => mid_updates.push(upd),
                ReplicationTier::Far => far_updates.push(upd),
            }
        }

        let mut sent_movements = Vec::new();
        let mut shed_far = 0usize;
        let mut shed_mid = 0usize;
        let mut shed_near = 0usize;

        // Phase 2: Only transmit unreliable/latest-wins movement if ordered combat queue is clear.
        // Never allow movement bytes to starve or reorder queued combat events.
        if !self.ordered_queue.is_empty() {
            shed_near = near_updates.len();
            shed_mid = mid_updates.len();
            shed_far = far_updates.len();
        } else {
            let mut batch_header_paid = false;
            for (tier, bucket) in [
                (ReplicationTier::Near, near_updates),
                (ReplicationTier::Mid, mid_updates),
                (ReplicationTier::Far, far_updates),
            ] {
                for upd in bucket {
                    let overhead = if batch_header_paid {
                        0
                    } else {
                        movement_batch_overhead_bytes
                    };
                    let total_cost = overhead.saturating_add(upd.wire_bytes);
                    if total_cost <= remaining_socket_cap
                        && self.available_bytes >= total_cost as f64
                    {
                        self.available_bytes -= total_cost as f64;
                        remaining_socket_cap -= total_cost;
                        bytes_spent = bytes_spent.saturating_add(total_cost);
                        self.total_bytes_sent =
                            self.total_bytes_sent.saturating_add(total_cost as u64);
                        batch_header_paid = true;
                        sent_movements.push(upd);
                    } else {
                        match tier {
                            ReplicationTier::Near => shed_near += 1,
                            ReplicationTier::Mid => shed_mid += 1,
                            ReplicationTier::Far => shed_far += 1,
                        }
                    }
                }
            }
        }

        self.total_shed_far = self.total_shed_far.saturating_add(shed_far as u64);
        self.total_shed_mid = self.total_shed_mid.saturating_add(shed_mid as u64);
        self.total_shed_near = self.total_shed_near.saturating_add(shed_near as u64);

        TickTransmitPlan {
            sent_ordered_events,
            sent_movements,
            shed_far,
            shed_mid,
            shed_near,
            bytes_spent,
            oldest_pending_ordered_age_ms: post_drain_age.max(pre_drain_age),
            should_disconnect: self.should_disconnect,
        }
    }
}

#[derive(Debug, Clone)]
struct BaselineSlot {
    tier: ReplicationTier,
    record: VisibleEntityRecord,
}

/// Complete output of stepping [`ViewerReplicator`] for a single simulation tick.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplicationTickOutput {
    pub tick: u64,
    pub active_counts: TierCounts,
    pub entered_entities: Vec<u64>,
    pub left_entities: Vec<u64>,
    pub due_movement_count: usize,
    pub transmit_plan: TickTransmitPlan,
}

/// Per-viewer 96-Actor Rank-Tiered Siege Replicator.
///
/// Maintains the viewer's redacted active baseline (`<= 96` actors), applies swap hysteresis,
/// executes deterministic staggered movement scheduling (latest-wins), and enforces the
/// per-client `24 KiB/s` (`4 KiB` burst) byte budget and `250 ms` ordered-queue SLA.
#[derive(Debug, Clone)]
pub struct ViewerReplicator {
    viewer_id: u64,
    baseline: HashMap<u64, BaselineSlot>,
    budget: ClientSendBudget,
    movement_record_wire_bytes: usize,
    movement_batch_overhead_bytes: usize,
}

impl ViewerReplicator {
    /// Create a new replicator for `viewer_id` using compact binary wire cost estimates
    /// (`20 B` per entity record + `30 B` `WorldDeltaBatch` frame/header overhead).
    pub fn new(viewer_id: u64) -> Self {
        Self::with_budget(viewer_id, ClientSendBudget::default())
    }

    /// Create a new replicator with a custom [`ClientSendBudget`].
    pub fn with_budget(viewer_id: u64, budget: ClientSendBudget) -> Self {
        Self {
            viewer_id,
            baseline: HashMap::with_capacity(MAX_REPLICATED_ACTORS),
            budget,
            movement_record_wire_bytes: ENTITY_DELTA_RECORD_BYTES,
            movement_batch_overhead_bytes: FRAME_HEADER_LEN + WORLD_DELTA_HEADER_BYTES,
        }
    }

    /// Configure the per-entity and batch-overhead wire byte costs (e.g., for `JsonNdjson` vs `CompactBinary`).
    pub fn set_movement_wire_costs(&mut self, record_bytes: usize, batch_overhead_bytes: usize) {
        self.movement_record_wire_bytes = record_bytes;
        self.movement_batch_overhead_bytes = batch_overhead_bytes;
    }

    #[inline]
    pub const fn viewer_id(&self) -> u64 {
        self.viewer_id
    }

    #[inline]
    pub fn budget(&self) -> &ClientSendBudget {
        &self.budget
    }

    #[inline]
    pub fn budget_mut(&mut self) -> &mut ClientSendBudget {
        &mut self.budget
    }

    #[inline]
    pub const fn should_disconnect(&self) -> bool {
        self.budget.should_disconnect()
    }

    /// Queue an ordered combat or critical event ahead of all movement updates, returning
    /// `Err(ProtoError::PayloadTooLarge)` if `payload_bytes` exceeds [`MAX_ORDERED_EVENT_BYTES`].
    pub fn try_enqueue_ordered_event(
        &mut self,
        enqueued_at_ms: u64,
        payload_bytes: Vec<u8>,
    ) -> Result<u64, ProtoError> {
        self.budget
            .try_enqueue_ordered_event(enqueued_at_ms, payload_bytes)
    }

    /// Queue an ordered combat or critical event ahead of all movement updates.
    pub fn enqueue_ordered_event(&mut self, enqueued_at_ms: u64, payload_bytes: Vec<u8>) -> u64 {
        self.budget
            .enqueue_ordered_event(enqueued_at_ms, payload_bytes)
    }

    /// Inspect an entity's currently active [`ReplicationTier`] in this viewer's 96-slot set.
    #[inline]
    pub fn active_tier(&self, entity_id: u64) -> Option<ReplicationTier> {
        self.baseline.get(&entity_id).map(|slot| slot.tier)
    }

    /// Inspect an entity's redacted baseline [`VisibleEntityRecord`], if active.
    #[inline]
    pub fn baseline_record(&self, entity_id: u64) -> Option<&VisibleEntityRecord> {
        self.baseline.get(&entity_id).map(|slot| &slot.record)
    }

    /// Return current slot counts across Near, Mid, and Far tiers.
    pub fn tier_counts(&self) -> TierCounts {
        let mut counts = TierCounts::default();
        for slot in self.baseline.values() {
            match slot.tier {
                ReplicationTier::Near => counts.near += 1,
                ReplicationTier::Mid => counts.mid += 1,
                ReplicationTier::Far => counts.far += 1,
            }
        }
        counts
    }

    /// Return all currently active entity IDs in this viewer's 96-slot set.
    pub fn active_entity_ids(&self) -> HashSet<u64> {
        self.baseline.keys().copied().collect()
    }

    /// Filter, rank, and select up to `MAX_REPLICATED_ACTORS` (96) viewer-safe records with
    /// incumbent hysteresis, returning `(tier, VisibleEntityRecord)` in priority order.
    fn select_ranked_visible(
        &self,
        viewer_pos: [f32; 3],
        perms: &ViewerPermissions,
        candidates: &[AuthoritativeEntitySnapshot],
    ) -> Vec<(ReplicationTier, VisibleEntityRecord)> {
        let mut ranked: Vec<(RankKey, VisibleEntityRecord)> = Vec::with_capacity(candidates.len());

        for snap in candidates {
            if snap.entity_id == self.viewer_id || snap.entity_id == perms.viewer_id {
                continue;
            }
            if !snap.position.iter().all(|c| c.is_finite()) {
                continue;
            }

            // MANDATORY PRE-BASELINE REDACTION: strip unauthorized hidden guard info BEFORE
            // ranking, baseline storage, or serialization.
            let visible = filter_entity_for_viewer(snap, perms);

            let raw_dist_sq = distance_sq_3d(viewer_pos, visible.position);
            let raw_dist = raw_dist_sq.sqrt();
            let is_incumbent = self.baseline.contains_key(&visible.entity_id);
            let effective_dist = if is_incumbent {
                (raw_dist - INCUMBENT_DISTANCE_MARGIN_M).max(0.0)
            } else {
                raw_dist
            };
            let key = RankKey {
                direct_interaction: perms.is_direct_interaction(visible.entity_id),
                combat_threat: perms.is_combat_threat(visible.entity_id),
                distance_band: distance_band(effective_dist),
                effective_distance_sq: effective_dist * effective_dist,
                entity_id: visible.entity_id,
            };

            ranked.push((key, visible));
        }

        ranked.sort_by(|(a, _), (b, _)| a.cmp_priority(b));
        ranked.truncate(MAX_REPLICATED_ACTORS);

        ranked
            .into_iter()
            .enumerate()
            .filter_map(|(rank, (_, rec))| {
                ReplicationTier::from_rank(rank).map(|tier| (tier, rec))
            })
            .collect()
    }

    /// Advance the replicator by one authoritative tick.
    ///
    /// 1. Runs the pre-baseline permission filter over all candidates.
    /// 2. Ranks candidates with swap hysteresis (`INCUMBENT_DISTANCE_MARGIN_M = 3.0`) and
    ///    caps to `32 Near + 32 Mid + 32 Far = 96`.
    /// 3. Overwrites each active actor's baseline entry (latest-wins — never queues stale movement).
    /// 4. Collects due movement updates via deterministic staggered schedule
    ///    `tick % period == stable_hash(viewer_id, entity_id) % period`.
    /// 5. Enforces the per-client `24 KiB/s` byte budget (`4 KiB` burst) and `250 ms` ordered-queue SLA.
    pub fn step_tick(
        &mut self,
        tick: u64,
        now_ms: u64,
        viewer_pos: [f32; 3],
        perms: &ViewerPermissions,
        candidates: &[AuthoritativeEntitySnapshot],
    ) -> ReplicationTickOutput {
        self.step_tick_with_socket_cap(tick, now_ms, usize::MAX, viewer_pos, perms, candidates)
    }

    /// Identical to [`Self::step_tick`], with an explicit socket write cap (useful for simulating
    /// stalled clients / TCP send-buffer backpressure).
    pub fn step_tick_with_socket_cap(
        &mut self,
        tick: u64,
        now_ms: u64,
        socket_write_cap_bytes: usize,
        viewer_pos: [f32; 3],
        perms: &ViewerPermissions,
        candidates: &[AuthoritativeEntitySnapshot],
    ) -> ReplicationTickOutput {
        let selected = self.select_ranked_visible(viewer_pos, perms, candidates);

        let mut new_baseline = HashMap::with_capacity(selected.len());
        let mut entered_entities = Vec::new();
        let mut due_movements = Vec::new();
        let mut active_counts = TierCounts::default();

        for (tier, record) in selected {
            let entity_id = record.entity_id;
            let newly_entered = !self.baseline.contains_key(&entity_id);
            if newly_entered {
                entered_entities.push(entity_id);
            }
            match tier {
                ReplicationTier::Near => active_counts.near += 1,
                ReplicationTier::Mid => active_counts.mid += 1,
                ReplicationTier::Far => active_counts.far += 1,
            }

            // Replicate newly entered entities immediately (zero-latency first snapshot for
            // Near, Mid, and Far tiers) instead of waiting up to 10 ticks for staggered phase.
            if newly_entered || is_movement_due_on_tick(self.viewer_id, entity_id, tier, tick) {
                due_movements.push(ScheduledMovementUpdate {
                    entity_id,
                    tier,
                    record: record.clone(),
                    wire_bytes: self.movement_record_wire_bytes,
                });
            }

            // Latest-wins overwrite: stale movement from shed ticks is never queued.
            new_baseline.insert(entity_id, BaselineSlot { tier, record });
        }

        let mut left_entities: Vec<u64> = self
            .baseline
            .keys()
            .copied()
            .filter(|id| !new_baseline.contains_key(id))
            .collect();
        left_entities.sort_unstable();

        self.baseline = new_baseline;

        let due_movement_count = due_movements.len();
        let transmit_plan = self.budget.plan_tick_with_socket_cap(
            now_ms,
            socket_write_cap_bytes,
            due_movements,
            self.movement_batch_overhead_bytes,
        );

        ReplicationTickOutput {
            tick,
            active_counts,
            entered_entities,
            left_entities,
            due_movement_count,
            transmit_plan,
        }
    }

    /// Build a full-resync baseline snapshot for this viewer (e.g., on zone join or packet-loss
    /// recovery).
    ///
    /// Passes every candidate through the exact same pre-baseline [`filter_entity_for_viewer`]
    /// redaction gate and 96-actor ranking so full resyncs can NEVER leak hidden guard tiers.
    pub fn build_full_resync(
        &mut self,
        viewer_pos: [f32; 3],
        perms: &ViewerPermissions,
        candidates: &[AuthoritativeEntitySnapshot],
    ) -> Vec<VisibleEntityRecord> {
        let selected = self.select_ranked_visible(viewer_pos, perms, candidates);
        let mut new_baseline = HashMap::with_capacity(selected.len());
        let mut records = Vec::with_capacity(selected.len());

        for (tier, record) in selected {
            new_baseline.insert(
                record.entity_id,
                BaselineSlot {
                    tier,
                    record: record.clone(),
                },
            );
            records.push(record);
        }

        self.baseline = new_baseline;
        records
    }
}
