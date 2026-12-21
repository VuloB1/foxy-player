# Compila Foxy Player en modo release y genera el instalador en dist\
# Uso (desde la raíz del proyecto):
#   powershell -ExecutionPolicy Bypass -File scripts\crear-instalador.ps1
param([switch]$SinCompilar)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

if (-not (Test-Path "libmpv\libmpv-2.dll")) {
    throw "Falta libmpv\libmpv-2.dll (revisa el README)."
}

if (-not $SinCompilar) {
    Write-Host "Compilando Foxy Player (release)..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "La compilación falló." }
}

# Buscar el compilador de Inno Setup
$candidatos = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
)
$iscc = $candidatos | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { $iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source }
if (-not $iscc) {
    throw "No encontré Inno Setup 6. Instálalo con:  winget install JRSoftware.InnoSetup"
}

# Versión tomada de Cargo.toml
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

Write-Host "Creando instalador $version..." -ForegroundColor Cyan
& $iscc "/DAppVersion=$version" "foxy-player.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup falló." }

Write-Host "Listo: dist\FoxyPlayer-Setup-$version.exe" -ForegroundColor Green
