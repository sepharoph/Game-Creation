# Launch Fate of the Future (Veldris) - Forge Engine Photorealistic PBR Build (--release for blazing load speed & max FPS!)
Write-Host "=== Fate of the Future (Veldris) - Forge Engine PBR Client ===" -ForegroundColor Cyan
$mingwBin = "C:\Users\Jonat\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$cargoBin = "C:\Users\Jonat\.cargo\bin"
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

$releaseExe = Join-Path $PSScriptRoot "engine\target\release\client_app.exe"
Push-Location "$PSScriptRoot\engine"
try {
    if (Test-Path $releaseExe) {
        & $releaseExe
    } else {
        & "$cargoBin\cargo.exe" run --offline --release -p client_app
    }
} finally {
    Pop-Location
}
