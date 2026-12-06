$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root "src-tauri\binaries"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

$hostLine = rustc -vV | Select-String -Pattern "^host:"
if (-not $hostLine) {
    throw "No se pudo detectar el target de rustc. Instala Rust y vuelve a intentarlo."
}
$triple = ($hostLine.ToString() -split "\s+")[1]

$url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
$zip = Join-Path $env:TEMP "godconv-ffmpeg.zip"
$extract = Join-Path $env:TEMP "godconv-ffmpeg"

Write-Host "Descargando FFmpeg GPL (win64)..."
Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing

if (Test-Path $extract) {
    Remove-Item $extract -Recurse -Force
}
Write-Host "Extrayendo..."
# Con .NET y no con Expand-Archive: lanzado desde PowerShell 7 (como en GitHub Actions),
# Windows PowerShell carga un modulo Archive que no es el suyo y Expand-Archive falla.
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::ExtractToDirectory($zip, $extract)

$ffmpeg = Get-ChildItem $extract -Recurse -Filter ffmpeg.exe | Select-Object -First 1
$ffprobe = Get-ChildItem $extract -Recurse -Filter ffprobe.exe | Select-Object -First 1

if (-not $ffmpeg -or -not $ffprobe) {
    throw "No se encontraron ffmpeg.exe / ffprobe.exe en el ZIP."
}

$ffmpegDest = Join-Path $binDir "ffmpeg-$triple.exe"
$ffprobeDest = Join-Path $binDir "ffprobe-$triple.exe"
Copy-Item $ffmpeg.FullName $ffmpegDest -Force
Copy-Item $ffprobe.FullName $ffprobeDest -Force

# El build es GPL: su licencia viaja con el instalador.
$license = Get-ChildItem $extract -Recurse -Filter LICENSE.txt | Select-Object -First 1
if (-not $license) {
    throw "No se encontro LICENSE.txt en el ZIP de FFmpeg."
}
Copy-Item $license.FullName (Join-Path $binDir "ffmpeg-LICENSE.txt") -Force

Write-Host "Listo:"
Write-Host "  $ffmpegDest"
Write-Host "  $ffprobeDest"
