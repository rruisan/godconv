$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root "src-tauri\binaries"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

$hostLine = rustc -vV | Select-String -Pattern "^host:"
if (-not $hostLine) {
    throw "No se pudo detectar el target de rustc. Instala Rust y vuelve a intentarlo."
}
$triple = ($hostLine.ToString() -split "\s+")[1]

$url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
$dest = Join-Path $binDir "yt-dlp-$triple.exe"

Write-Host "Descargando yt-dlp..."
Invoke-WebRequest -Uri $url -OutFile $dest -UseBasicParsing

if (-not (Test-Path $dest) -or (Get-Item $dest).Length -lt 1MB) {
    throw "La descarga de yt-dlp parece incompleta: $dest"
}

Write-Host "Listo:"
Write-Host "  $dest"
