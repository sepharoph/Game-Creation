# Launch Forge Engine Milestone 1 (3D Client + Live AI Agent Bus on tcp://127.0.0.1:7777)
$mingwBin = "C:\Users\Jonat\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin"
$cargoBin = "C:\Users\Jonat\.cargo\bin"
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

Push-Location "$PSScriptRoot\engine"
try {
    & "$cargoBin\cargo.exe" run --offline -p client_app
} finally {
    Pop-Location
}
