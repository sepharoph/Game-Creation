//! Cache-friendly, AI-Agent-inspectable Entity Component System (ECS).
//!
//! Designed for living open-world towns (thousands of NPC schedules),
//! high-player-count castle sieges, and clean spatial queries.

use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Unique generational entity identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityId {
    pub id: u64,
    pub generation: u32,
}

impl EntityId {
    pub fn new(id: u64, generation: u32) -> Self {
        Self { id, generation }
    }
}

/// Core spatial component used for fast radius/interest queries.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SpatialPosition {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for SpatialPosition {
    fn default() -> Self {
        Self {
            pos: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
        }
    }
}

trait ComponentColumn: Any + Send + Sync {
    fn remove_entity(&mut self, id: u64);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

struct TypedColumn<T: 'static + Send + Sync> {
    data: HashMap<u64, T>,
}

impl<T: 'static + Send + Sync> TypedColumn<T> {
    fn new() -> Self {
        Self {
            data: HashMap::new(),
        }
    }
}

impl<T: 'static + Send + Sync> ComponentColumn for TypedColumn<T> {
    fn remove_entity(&mut self, id: u64) {
        self.data.remove(&id);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Central ECS world container.
pub struct EcsWorld {
    next_id: u64,
    alive: HashMap<u64, u32>,
    names: HashMap<u64, String>,
    columns: HashMap<TypeId, Box<dyn ComponentColumn>>,
}

impl Default for EcsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl EcsWorld {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            alive: HashMap::new(),
            names: HashMap::new(),
            columns: HashMap::new(),
        }
    }

    /// Spawn a new entity with an optional human/agent-readable name.
    pub fn spawn(&mut self, name: impl Into<String>) -> EntityId {
        let id = self.next_id;
        self.next_id += 1;
        let generation = 1;
        self.alive.insert(id, generation);
        self.names.insert(id, name.into());
        EntityId::new(id, generation)
    }

    /// Despawn an entity and remove all its components.
    pub fn despawn(&mut self, entity: EntityId) -> bool {
        if self.alive.get(&entity.id) == Some(&entity.generation) {
            self.alive.remove(&entity.id);
            self.names.remove(&entity.id);
            for col in self.columns.values_mut() {
                col.remove_entity(entity.id);
            }
            true
        } else {
            false
        }
    }

    pub fn is_alive(&self, entity: EntityId) -> bool {
        self.alive.get(&entity.id) == Some(&entity.generation)
    }

    pub fn entity_count(&self) -> usize {
        self.alive.len()
    }

    pub fn all_entities(&self) -> Vec<EntityId> {
        let mut ids: Vec<EntityId> = self
            .alive
            .iter()
            .map(|(&id, &gen)| EntityId::new(id, gen))
            .collect();
        ids.sort_by_key(|e| e.id);
        ids
    }

    pub fn name_of(&self, entity: EntityId) -> Option<&str> {
        if self.is_alive(entity) {
            self.names.get(&entity.id).map(|s| s.as_str())
        } else {
            None
        }
    }

    pub fn insert<T: 'static + Send + Sync>(&mut self, entity: EntityId, component: T) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        let type_id = TypeId::of::<T>();
        let col = self
            .columns
            .entry(type_id)
            .or_insert_with(|| Box::new(TypedColumn::<T>::new()));
        let typed = col
            .as_any_mut()
            .downcast_mut::<TypedColumn<T>>()
            .expect("component column type mismatch");
        typed.data.insert(entity.id, component);
        true
    }

    pub fn get<T: 'static + Send + Sync>(&self, entity: EntityId) -> Option<&T> {
        if !self.is_alive(entity) {
            return None;
        }
        let col = self.columns.get(&TypeId::of::<T>())?;
        let typed = col.as_any().downcast_ref::<TypedColumn<T>>()?;
        typed.data.get(&entity.id)
    }

    pub fn get_mut<T: 'static + Send + Sync>(&mut self, entity: EntityId) -> Option<&mut T> {
        if !self.is_alive(entity) {
            return None;
        }
        let col = self.columns.get_mut(&TypeId::of::<T>())?;
        let typed = col.as_any_mut().downcast_mut::<TypedColumn<T>>()?;
        typed.data.get_mut(&entity.id)
    }

    pub fn iter_component<T: 'static + Send + Sync>(&self) -> Vec<(EntityId, &T)> {
        let Some(col) = self.columns.get(&TypeId::of::<T>()) else {
            return Vec::new();
        };
        let Some(typed) = col.as_any().downcast_ref::<TypedColumn<T>>() else {
            return Vec::new();
        };
        let mut results: Vec<(EntityId, &T)> = typed
            .data
            .iter()
            .filter_map(|(&id, comp)| {
                let gen = *self.alive.get(&id)?;
                Some((EntityId::new(id, gen), comp))
            })
            .collect();
        results.sort_by_key(|(e, _)| e.id);
        results
    }

    /// Spatial interest query: returns all entities within `radius` of `center`.
    /// Foundation for MMO network culling, stealth detection, and AI perception.
    pub fn query_radius(&self, center: Vec3, radius: f32) -> Vec<(EntityId, SpatialPosition)> {
        let r_sq = radius * radius;
        self.iter_component::<SpatialPosition>()
            .into_iter()
            .filter(|(_, sp)| sp.pos.distance_squared(center) <= r_sq)
            .map(|(e, sp)| (e, *sp))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_query_and_despawn() {
        let mut world = EcsWorld::new();
        let hero = world.spawn("Aldric");
        let guard = world.spawn("ValenfordGuard");
        let far_wolf = world.spawn("TimberWolf");

        world.insert(
            hero,
            SpatialPosition {
                pos: Vec3::new(0.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        world.insert(
            guard,
            SpatialPosition {
                pos: Vec3::new(5.0, 0.0, 0.0),
                ..Default::default()
            },
        );
        world.insert(
            far_wolf,
            SpatialPosition {
                pos: Vec3::new(100.0, 0.0, 0.0),
                ..Default::default()
            },
        );

        let nearby = world.query_radius(Vec3::ZERO, 10.0);
        assert_eq!(nearby.len(), 2);

        assert!(world.despawn(guard));
        assert!(!world.is_alive(guard));
        assert_eq!(world.entity_count(), 2);
    }
}
