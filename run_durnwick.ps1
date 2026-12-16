# Launch Fate of the Future (Veldris) directly into Region #2: Ironhollow Keep & Durnwick!
Write-Host "=== Fate of the Future (Veldris) - Region #2: Ironhollow Keep & Durnwick ===" -ForegroundColor Cyan
$mingwBin = "C:\Users\Jonat\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$cargoBin = "C:\Users\Jonat\.cargo\bin"
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

Push-Location "$PSScriptRoot\engine"
try {
    & "$cargoBin\cargo.exe" run --offline -p client_app -- --region durnwick_ironhollow.json --name DurganHeir --class fighter
} finally {
    Pop-Location
}
