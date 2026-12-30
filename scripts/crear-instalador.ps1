# Compila Foxy Player en modo release y genera el instalador en dist\
# Uso (desde la raíz del proyecto):
#   powershell -ExecutionPolicy Bypass -File scripts\crear-instalador.ps1
param([switch]$SinCompilar)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)

if (-not (Test-Path "libmpv\libmpv-2.dll")) {
    throw "Falta libmpv\libmpv-2.dll (revisa el README)."
}

function Get-GitHubAsset($api, $name) {
    $rel = Invoke-RestMethod -Headers @{ "User-Agent" = "FoxyPlayer"; Accept = "application/vnd.github+json" } $api
    $asset = $rel.assets | Where-Object { $_.name -eq $name } | Select-Object -First 1
    if (-not $asset) { throw "El release no trae $name." }
    if (-not $asset.digest) { throw "El release de $name no publica SHA-256." }
    return $asset
}

function Assert-Sha256($path, $digest) {
    $expected = ($digest -replace "^sha256:", "").ToUpperInvariant()
    $got = (Get-FileHash -Path $path -Algorithm SHA256).Hash
    if ($got -ne $expected) {
        Remove-Item $path -Force -ErrorAction SilentlyContinue
        throw "El archivo $path no coincide con el SHA-256 publicado."
    }
}

# yt-dlp (para reproducir enlaces de YouTube y otros sitios): se descarga la versión más reciente
Write-Host "Descargando yt-dlp..." -ForegroundColor Cyan
try {
    $asset = Get-GitHubAsset "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest" "yt-dlp.exe"
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile "libmpv\yt-dlp.exe" -UseBasicParsing
    Assert-Sha256 "libmpv\yt-dlp.exe" $asset.digest
} catch {
    Write-Warning "No se pudo descargar yt-dlp; el instalador se creará sin él (los enlaces no funcionarán). $_"
}

# Deno: YouTube exige un motor de JavaScript externo para que yt-dlp funcione
if (-not (Test-Path "libmpv\deno.exe")) {
    Write-Host "Descargando Deno (motor de JavaScript para YouTube)..." -ForegroundColor Cyan
    try {
        $asset = Get-GitHubAsset "https://api.github.com/repos/denoland/deno/releases/latest" "deno-x86_64-pc-windows-msvc.zip"
        $zip = Join-Path $env:TEMP "deno.zip"
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $zip -UseBasicParsing
        Assert-Sha256 $zip $asset.digest
        Expand-Archive -Path $zip -DestinationPath "libmpv" -Force
        Remove-Item $zip
    } catch {
        Write-Warning "No se pudo descargar Deno; los videos de YouTube podrían no abrir. $_"
    }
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
& $iscc "/DAppVersion=$version" "installer\foxy-player.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup falló." }

Write-Host "Listo: dist\FoxyPlayer-Setup-$version.exe" -ForegroundColor Green
