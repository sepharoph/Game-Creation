<#
.SYNOPSIS
    Fate of the Future (Veldris) - Unreal Engine 5.9 / UE 5.x + Rust MMO Server & AI Agent Bus Launch Automator.

.DESCRIPTION
    Windows PowerShell 5.1 compatible launcher that:
      1. Auto-detects Unreal Engine 5.9 / UE 5.x (`$env:UE5_ROOT`, Windows Registry, and standard Epic Games paths).
      2. Verifies Visual Studio 2022 with the C++ ("Game development with C++") toolchain via `vswhere.exe`.
      3. Builds & launches the Rust authoritative `mmo_server` (127.0.0.1:8000) + embedded `agent_bus` (127.0.0.1:7777)
         in a dedicated PowerShell window (optionally also running `agent_swarm_demo`).
      4. Compiles `VeldrisClientEditor Win64 Development` via UnrealBuildTool.exe.
      5. Opens `ue5_client\VeldrisClient.uproject` in UnrealEditor.exe.

.EXAMPLE
    .\run_ue5_demo.ps1
    .\run_ue5_demo.ps1 -CheckOnly
    .\run_ue5_demo.ps1 -SkipBuild
    .\run_ue5_demo.ps1 -SkipServer
    .\run_ue5_demo.ps1 -LaunchAgentSwarmDemo
#>

param(
    [switch]$CheckOnly,
    [switch]$SkipServer,
    [switch]$SkipBuild,
    [switch]$LaunchAgentSwarmDemo
)

$ErrorActionPreference = "Stop"

$repoRoot     = $PSScriptRoot
$engineDir    = Join-Path $repoRoot "engine"
$ue5ClientDir = Join-Path $repoRoot "ue5_client"
$uprojectPath = Join-Path $ue5ClientDir "VeldrisClient.uproject"

function Write-Section {
    param([string]$Title)
    Write-Host ""
    Write-Host "================================================================" -ForegroundColor DarkCyan
    Write-Host "  $Title" -ForegroundColor Cyan
    Write-Host "================================================================" -ForegroundColor DarkCyan
}

function Test-TcpPort {
    param(
        [string]$HostName = "127.0.0.1",
        [int]$Port,
        [int]$TimeoutMs = 300
    )
    $client = New-Object System.Net.Sockets.TcpClient
    try {
        $iar = $client.BeginConnect($HostName, $Port, $null, $null)
        $connected = $iar.AsyncWaitHandle.WaitOne($TimeoutMs, $false)
        if ($connected -and $client.Connected) {
            $client.EndConnect($iar)
            return $true
        }
        return $false
    } catch {
        return $false
    } finally {
        $client.Close()
    }
}

function Find-UnrealEngine55 {
    $candidates = New-Object System.Collections.Generic.List[string]

    # 1. Explicit environment variable override
    if (-not [string]::IsNullOrWhiteSpace($env:UE5_ROOT)) {
        $candidates.Add($env:UE5_ROOT.Trim().TrimEnd('\', '/'))
    }

    # 2. Windows Registry (official Epic Games Launcher keys for UE 5.9 down to 5.5)
    foreach ($ver in @("5.9", "5.8", "5.7", "5.6", "5.5")) {
        foreach ($regPath in @(
            "HKLM:\SOFTWARE\EpicGames\Unreal Engine\$ver",
            "HKLM:\SOFTWARE\WOW6432Node\EpicGames\Unreal Engine\$ver"
        )) {
            if (Test-Path $regPath) {
                try {
                    $props = Get-ItemProperty -Path $regPath -ErrorAction SilentlyContinue
                    if ($props -and $props.InstalledDirectory) {
                        $candidates.Add($props.InstalledDirectory.ToString().Trim().TrimEnd('\', '/'))
                    }
                } catch {
                    # Ignore inaccessible registry keys
                }
            }
        }
    }

    # 3. Standard Epic Games Launcher install directories (including user profile installs)
    $parentBases = New-Object System.Collections.Generic.List[string]
    if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) {
        $parentBases.Add([System.IO.Path]::Combine($env:USERPROFILE, "Epic Games"))
    }
    foreach ($b in @("C:\Program Files\Epic Games", "D:\Epic Games", "E:\Epic Games", "D:\Program Files\Epic Games", "E:\Program Files\Epic Games")) {
        $parentBases.Add($b)
    }
    foreach ($base in $parentBases) {
        foreach ($ver in @("UE_5.9", "UE_5.8", "UE_5.7", "UE_5.6", "UE_5.5")) {
            $candidates.Add([System.IO.Path]::Combine($base, $ver))
        }
    }

    # 4. Source-built / custom engine registrations in HKCU
    $customBuildsKey = "HKCU:\SOFTWARE\Epic Games\Unreal Engine\Builds"
    if (Test-Path $customBuildsKey) {
        try {
            $item = Get-Item -Path $customBuildsKey -ErrorAction SilentlyContinue
            if ($item) {
                foreach ($valName in $item.GetValueNames()) {
                    $val = $item.GetValue($valName)
                    if ($val -and ($val.ToString() -match "5\.[5-9]")) {
                        $candidates.Add($val.ToString().Trim().TrimEnd('\', '/'))
                    }
                }
            }
        } catch {
            # Ignore inaccessible registry keys
        }
    }

    $seen = @{}
    foreach ($root in $candidates) {
        if ([string]::IsNullOrWhiteSpace($root)) { continue }
        $norm = $root.ToLowerInvariant()
        if ($seen.ContainsKey($norm)) { continue }
        $seen[$norm] = $true

        $editorExe = [System.IO.Path]::Combine($root, "Engine\Binaries\Win64\UnrealEditor.exe")
        $buildBat  = [System.IO.Path]::Combine($root, "Engine\Build\BatchFiles\Build.bat")
        $ubtExe    = [System.IO.Path]::Combine($root, "Engine\Binaries\DotNET\UnrealBuildTool\UnrealBuildTool.exe")
        $builder   = if ([System.IO.File]::Exists($buildBat)) { $buildBat } else { $ubtExe }
        if ([System.IO.File]::Exists($editorExe) -and [System.IO.File]::Exists($builder)) {
            return @{
                Root      = $root
                EditorExe = $editorExe
                UbtExe    = $builder
            }
        }
    }

    return $null
}

function Find-VisualStudio2022Cpp {
    $vswhereCandidates = New-Object System.Collections.Generic.List[string]
    if (-not [string]::IsNullOrWhiteSpace(${env:ProgramFiles(x86)})) {
        $vswhereCandidates.Add([System.IO.Path]::Combine(${env:ProgramFiles(x86)}, "Microsoft Visual Studio\Installer\vswhere.exe"))
    }
    if (-not [string]::IsNullOrWhiteSpace($env:ProgramFiles)) {
        $vswhereCandidates.Add([System.IO.Path]::Combine($env:ProgramFiles, "Microsoft Visual Studio\Installer\vswhere.exe"))
    }

    $vswhereExe = $null
    foreach ($cand in $vswhereCandidates) {
        if ([System.IO.File]::Exists($cand)) {
            $vswhereExe = $cand
            break
        }
    }

    if (-not $vswhereExe) {
        return @{
            Found         = $false
            HasVs2022     = $false
            InstallPath   = $null
            Detail        = "vswhere.exe not found (Visual Studio 2022 Installer is not installed)."
        }
    }

    # Check for VS 2022 (17.x) with MSVC C++ x64/x86 build tools
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $cppPath = & $vswhereExe -version "[17.0,18.0)" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null | Select-Object -First 1
        $cppExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($cppExit -eq 0 -and -not [string]::IsNullOrWhiteSpace($cppPath)) {
        return @{
            Found         = $true
            HasVs2022     = $true
            InstallPath   = $cppPath.Trim()
            Detail        = "Visual Studio 2022 C++ toolchain found."
        }
    }

    # Check if VS 2022 exists without the C++ workload so we can give a targeted hint
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $anyVs2022 = & $vswhereExe -version "[17.0,18.0)" -products * -property installationPath 2>$null | Select-Object -First 1
        $anyExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($anyExit -eq 0 -and -not [string]::IsNullOrWhiteSpace($anyVs2022)) {
        return @{
            Found         = $false
            HasVs2022     = $true
            InstallPath   = $anyVs2022.Trim()
            Detail        = "Visual Studio 2022 is installed at '$($anyVs2022.Trim())', but the C++ toolchain (Microsoft.VisualStudio.Component.VC.Tools.x86.x64) is missing."
        }
    }

    # Direct filesystem fallback if vswhere.exe returns empty (e.g. restricted COM/ProgramData)
    foreach ($edition in @("Community", "Professional", "Enterprise", "BuildTools")) {
        $vsDir   = [System.IO.Path]::Combine("C:\Program Files\Microsoft Visual Studio\2022", $edition)
        $msvcDir = [System.IO.Path]::Combine($vsDir, "VC\Tools\MSVC")
        if ([System.IO.Directory]::Exists($msvcDir)) {
            return @{
                Found       = $true
                HasVs2022   = $true
                InstallPath = $vsDir
                Detail      = "Visual Studio 2022 ($edition) MSVC C++ toolchain found."
            }
        }
    }

    return @{
        Found         = $false
        HasVs2022     = $false
        InstallPath   = $null
        Detail        = "Visual Studio 2022 (17.x) with C++ tools was not found."
    }
}

function Add-RustToolchainToPath {
    $prepended = New-Object System.Collections.Generic.List[string]

    # 1. WinLibs MinGW-w64 (if installed via WinGet, matching existing repo scripts)
    $exactMingw = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
    if (Test-Path $exactMingw) {
        $prepended.Add($exactMingw)
    } else {
        $wingetPkgs = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
        if (Test-Path $wingetPkgs) {
            $globMingw = Get-ChildItem -Path $wingetPkgs -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($globMingw) {
                $binDir = Join-Path $globMingw.FullName "mingw64\bin"
                if (Test-Path $binDir) {
                    $prepended.Add($binDir)
                }
            }
        }
    }

    # 2. Cargo bin
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (Test-Path $cargoBin) {
        $prepended.Add($cargoBin)
    }

    if ($prepended.Count -gt 0) {
        $prefix = ($prepended -join ";")
        $env:PATH = "$prefix;$env:PATH"
    }
}

# ==============================================================================
# Step 1: Prerequisite Detection (UE 5.9 / UE 5.x + Visual Studio 2022 C++)
# ==============================================================================
Write-Section "Fate of the Future (Veldris) - UE 5.9 / UE 5.x Launch Automator"

if (-not (Test-Path $uprojectPath)) {
    Write-Host "[ERROR] Could not find VeldrisClient.uproject at:" -ForegroundColor Red
    Write-Host "        $uprojectPath" -ForegroundColor Red
    exit 1
}

$ue5 = Find-UnrealEngine55
$vs  = Find-VisualStudio2022Cpp

if ($ue5) {
    Write-Host "  [OK]      Unreal Engine 5.x : $($ue5.Root)" -ForegroundColor Green
} else {
    Write-Host "  [MISSING] Unreal Engine 5.x : Not found" -ForegroundColor Yellow
}

if ($vs.Found) {
    Write-Host "  [OK]      Visual Studio 2022: $($vs.InstallPath)" -ForegroundColor Green
} else {
    Write-Host "  [MISSING] Visual Studio 2022: $($vs.Detail)" -ForegroundColor Yellow
}

if (-not $ue5 -or -not $vs.Found) {
    Write-Host ""
    Write-Host "One or more required tools are missing. Follow the steps below, then re-run .\run_ue5_demo.ps1:" -ForegroundColor Yellow
    Write-Host ""

    if (-not $ue5) {
        Write-Host "  1) Install Unreal Engine 5.9 / UE 5.x (Free):" -ForegroundColor Cyan
        Write-Host "     - Open Epic Games Launcher -> Unreal Engine -> Library -> click '+' -> select 5.9 (or 5.5+)."
        Write-Host "     - Tip: Click 'Options' before installing and uncheck Android/iOS/Linux targets to save ~25 GB."
        Write-Host "     - If UE 5.9 / UE 5.x is installed in a custom directory, set UE5_ROOT before running this script:"
        Write-Host '       $env:UE5_ROOT = "D:\CustomPath\UE_5.9"' -ForegroundColor Gray
        Write-Host ""
    }

    if (-not $vs.Found) {
        Write-Host "  2) Install Visual Studio 2022 Community C++ Toolchain (Free):" -ForegroundColor Cyan
        if ($vs.HasVs2022) {
            Write-Host "     - Open Visual Studio Installer -> click 'Modify' on Visual Studio 2022."
        } else {
            Write-Host "     - Download Visual Studio 2022 Community from https://visualstudio.microsoft.com/downloads/"
        }
        Write-Host "     - Check the 'Game development with C++' workload."
        Write-Host "     - Ensure 'MSVC v143 - VS 2022 C++ x64/x86 build tools' and a Windows 10/11 SDK are selected."
        Write-Host ""
    }

    Write-Host "  Full setup & free photorealistic Fab/Megascans guide:" -ForegroundColor White
    Write-Host "     ue5_client\UE5_QUICKSTART.md" -ForegroundColor Gray
    Write-Host ""
    exit 1
}

if ($CheckOnly) {
    Write-Host ""
    Write-Host "[OK] All UE 5.9 / UE 5.x & Visual Studio 2022 C++ prerequisites verified (-CheckOnly)." -ForegroundColor Green
    exit 0
}

# ==============================================================================
# Step 2: Build & Launch Rust Authoritative MMO Server (:8000) + Agent Bus (:7777)
# ==============================================================================
if (-not $SkipServer) {
    Write-Section "Step 1/3 — Rust Authoritative MMO Server (:8000) & AI Agent Bus (:7777)"
    Add-RustToolchainToPath

    $mmoAlreadyUp = Test-TcpPort -HostName "127.0.0.1" -Port 8000
    $busAlreadyUp = Test-TcpPort -HostName "127.0.0.1" -Port 7777

    if ($mmoAlreadyUp) {
        Write-Host "  [OK] Rust MMO Server is already listening on tcp://127.0.0.1:8000." -ForegroundColor Green
        if ($busAlreadyUp) {
            Write-Host "  [OK] AI Agent Bus is already listening on tcp://127.0.0.1:7777." -ForegroundColor Green
        }
    } else {
        $cargoCmd = Get-Command cargo.exe -ErrorAction SilentlyContinue
        $serverExe = Join-Path $engineDir "target\release\mmo_server.exe"

        if ($cargoCmd) {
            Write-Host "  Building Rust mmo_server (--release)..." -ForegroundColor White
            Push-Location $engineDir
            $prevEap = $ErrorActionPreference
            $ErrorActionPreference = "Continue"
            try {
                # Prefer offline build when crates are cached; fall back to online if needed
                & $cargoCmd.Source build --release --offline -p net_mmo --bin mmo_server
                $buildExit = $LASTEXITCODE
                if ($buildExit -ne 0) {
                    Write-Host "  Offline crate cache incomplete; retrying online cargo build..." -ForegroundColor Yellow
                    & $cargoCmd.Source build --release -p net_mmo --bin mmo_server
                    $buildExit = $LASTEXITCODE
                }
                if ($buildExit -ne 0) {
                    Write-Host "[ERROR] Failed to build Rust mmo_server (exit code $buildExit)." -ForegroundColor Red
                    exit $buildExit
                }
            } finally {
                $ErrorActionPreference = $prevEap
                Pop-Location
            }
        } elseif (-not (Test-Path $serverExe)) {
            Write-Host "[WARN] cargo.exe was not found on PATH and prebuilt mmo_server.exe is missing." -ForegroundColor Yellow
            Write-Host "       Install Rust from https://rustup.rs/ or pass -SkipServer to launch UE5 standalone." -ForegroundColor Yellow
            exit 1
        }

        if (-not (Test-Path $serverExe)) {
            Write-Host "[ERROR] Expected server binary not found at: $serverExe" -ForegroundColor Red
            exit 1
        }

        Write-Host "  Launching mmo_server in a dedicated PowerShell window..." -ForegroundColor White
        $escEngineDir = $engineDir.Replace("'", "''")
        $escServerExe = $serverExe.Replace("'", "''")
        $escPath      = $env:PATH.Replace("'", "''")
        $serverScript = "`$env:PATH = '$escPath'; Set-Location '$escEngineDir'; `$Host.UI.RawUI.WindowTitle = 'Fate of the Future - Rust MMO Server (:8000) + Agent Bus (:7777)'; Write-Host '=== Fate of the Future (Veldris) - Rust MMO Server (tcp://127.0.0.1:8000) + AI Agent Bus (tcp://127.0.0.1:7777) ===' -ForegroundColor Cyan; & '$escServerExe'"

        Start-Process -FilePath "powershell.exe" -WorkingDirectory $engineDir -ArgumentList @("-NoExit", "-ExecutionPolicy", "Bypass", "-Command", $serverScript)

        # Wait up to 8 seconds for ports 8000 and 7777 to come online
        $ready = $false
        for ($i = 0; $i -lt 16; $i++) {
            Start-Sleep -Milliseconds 500
            if ((Test-TcpPort -HostName "127.0.0.1" -Port 8000) -and (Test-TcpPort -HostName "127.0.0.1" -Port 7777)) {
                $ready = $true
                break
            }
        }

        if ($ready) {
            Write-Host "  [OK] Rust MMO Server listening on tcp://127.0.0.1:8000" -ForegroundColor Green
            Write-Host "  [OK] AI Agent Bus listening on    tcp://127.0.0.1:7777" -ForegroundColor Green
        } else {
            Write-Host "  [WARN] Server window launched, but ports 8000/7777 are still starting up. Check the server console window." -ForegroundColor Yellow
        }
    }

    if ($LaunchAgentSwarmDemo) {
        $swarmScript = Join-Path $repoRoot "run_agent_swarm_demo.ps1"
        if (Test-Path $swarmScript) {
            Write-Host "  Launching optional 3-Agent Swarm Demo in a dedicated PowerShell window..." -ForegroundColor White
            $escSwarm = $swarmScript.Replace("'", "''")
            Start-Process -FilePath "powershell.exe" -WorkingDirectory $repoRoot -ArgumentList @("-NoExit", "-ExecutionPolicy", "Bypass", "-File", $escSwarm)
        }
    }
} else {
    Write-Host ""
    Write-Host "  [SKIP] Skipping Rust MMO server startup (-SkipServer)." -ForegroundColor Gray
}

# ==============================================================================
# Step 3: Compile VeldrisClientEditor Win64 Development via UnrealBuildTool
# ==============================================================================
if (-not $SkipBuild) {
    Write-Section "Step 2/3 — Compiling VeldrisClientEditor (Win64 Development)"
    Write-Host "  UBT     : $($ue5.UbtExe)" -ForegroundColor Gray
    Write-Host "  Project : $uprojectPath" -ForegroundColor Gray
    Write-Host ""

    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & $ue5.UbtExe VeldrisClientEditor Win64 Development "-Project=$uprojectPath" -WaitMutex
        $ubtExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($ubtExit -ne 0) {
        Write-Host ""
        Write-Host "[ERROR] UnrealBuildTool failed with exit code $ubtExit." -ForegroundColor Red
        Write-Host "        Verify the 'Game development with C++' workload and Windows 10/11 SDK in Visual Studio 2022." -ForegroundColor Yellow
        exit $ubtExit
    }
    Write-Host ""
    Write-Host "  [OK] VeldrisClientEditor + ForgeBridge C++ plugin compiled cleanly." -ForegroundColor Green
} else {
    Write-Host ""
    Write-Host "  [SKIP] Skipping UnrealBuildTool compilation (-SkipBuild)." -ForegroundColor Gray
}

# ==============================================================================
# Step 4: Launch Unreal Editor with VeldrisClient.uproject
# ==============================================================================
Write-Section "Step 3/3 - Launching Fate of the Future (UE 5.9 / UE 5.x Editor)"
Write-Host "  Editor  : $($ue5.EditorExe)" -ForegroundColor Gray
Write-Host "  Project : $uprojectPath" -ForegroundColor Gray
Write-Host ""

Start-Process -FilePath $ue5.EditorExe -WorkingDirectory $ue5ClientDir -ArgumentList "`"$uprojectPath`""

Write-Host "  [OK] Fate of the Future - Unreal Engine 5.9 / UE 5.x Editor is launching!" -ForegroundColor Green
Write-Host ""
Write-Host "  Next inside UE 5.9 / UE 5.x Editor:" -ForegroundColor Cyan
Write-Host "    - Populate Valenford Outskirts from JSON over agent_bus:"
Write-Host "      Tools -> Execute Python Script -> ue5_client\Scripts\forge_agent_bridge.py" -ForegroundColor White
Write-Host "    - Or press Play (PIE) with a Blueprint derived from AForgePlayerCharacter"
Write-Host "      and call UForgeMmoSubsystem::ConnectToServer('127.0.0.1', 8000)." -ForegroundColor White
Write-Host ""
exit 0
