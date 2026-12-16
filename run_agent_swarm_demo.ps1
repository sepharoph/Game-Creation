# Run the Fate of the Future (Veldris) Live 3-Agent Swarm Demo over TCP (`127.0.0.1:7777`).
# Tip: Run `.\run_milestone1.ps1` FIRST to watch the 3 AI Agents spawn Durgan's Statue,
# expand a 1.5M-gold Safe, and flip the sky to Nighttime LIVE inside your 3D window!
Write-Host "=== Fate of the Future (Veldris) - Live 3-Agent Swarm Demo (AgentBus :7777) ===" -ForegroundColor Cyan

$mingwBin = "C:\Users\Jonat\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$cargoBin = "C:\Users\Jonat\.cargo\bin"
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

Push-Location "$PSScriptRoot\engine"
try {
    & "$cargoBin\cargo.exe" run --offline -p agent_bus --bin agent_swarm_demo
} finally {
    Pop-Location
}
