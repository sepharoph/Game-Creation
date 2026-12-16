# Launch a Fate of the Future (Veldris) $0 Local Multi-Zone MMO Test on Windows:
#   1. Authoritative Multi-Zone Server (tcp://127.0.0.1:8000) + AI Agent Bus (:7777)
#   2. Player 1 (Fighter — "Aldric") 3D Window
#   3. Player 2 (Mage — "Vex") 3D Window
# Walk both players past the red Zone Border pillars (East / +X) and press [1] for live L2 Flag/Karma PvP!

$mingwBin = "C:\Users\Jonat\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$cargoBin = "C:\Users\Jonat\.cargo\bin"
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

$serverExe = Join-Path $PSScriptRoot "engine\target\debug\mmo_server.exe"
$clientExe = Join-Path $PSScriptRoot "engine\target\debug\client_app.exe"

if (-not (Test-Path $serverExe) -or -not (Test-Path $clientExe)) {
    Write-Host "Building mmo_server and client_app..."
    Push-Location "$PSScriptRoot\engine"
    & "$cargoBin\cargo.exe" build --offline --workspace
    Pop-Location
}

Write-Host "Starting Fate of the Future (Veldris) Authoritative Multi-Zone Server on 127.0.0.1:8000 (AgentBus :7777)..."
Start-Process -FilePath $serverExe -WorkingDirectory "$PSScriptRoot\engine"
Start-Sleep -Seconds 1

Write-Host "Launching Fate of the Future Clients: Player 1 (Aldric - Basic Fighter) & Player 2 (Vex - Basic Mage)..."
Start-Process -FilePath $clientExe -WorkingDirectory "$PSScriptRoot\engine" -ArgumentList "--connect 127.0.0.1:8000 --name Aldric --class fighter"
Start-Process -FilePath $clientExe -WorkingDirectory "$PSScriptRoot\engine" -ArgumentList "--connect 127.0.0.1:8000 --name Vex --class mage"
