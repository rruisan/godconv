$ErrorActionPreference = "Stop"

# 7-Zip abre los RAR (RAR4, RAR5, solidos y multivolumen) y hace de respaldo para 7z.
# Version fijada y comprobada por SHA-256: al subir de version, cambia las dos lineas.
$version = "26.02"
$msiSha256 = "db407a4f6d4999e5c7bc00ce8a882be94717b56e7fa68140fe3f12605d91643e"

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root "src-tauri\binaries"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

$hostLine = rustc -vV | Select-String -Pattern "^host:"
if (-not $hostLine) {
    throw "No se pudo detectar el target de rustc. Instala Rust y vuelve a intentarlo."
}
$triple = ($hostLine.ToString() -split "\s+")[1]

$tag = $version -replace "\.", ""
$url = "https://github.com/ip7z/7zip/releases/download/$version/7z$tag-x64.msi"
$msi = Join-Path $env:TEMP "godconv-7zip-$version.msi"
$extract = Join-Path $env:TEMP "godconv-7zip"

Write-Host "Descargando 7-Zip $version (x64)..."
Invoke-WebRequest -Uri $url -OutFile $msi -UseBasicParsing

$actual = (Get-FileHash -Algorithm SHA256 $msi).Hash.ToLowerInvariant()
if ($actual -ne $msiSha256) {
    Remove-Item $msi -Force
    throw "El instalador de 7-Zip no coincide con el SHA-256 esperado ($actual)."
}

if (Test-Path $extract) {
    Remove-Item $extract -Recurse -Force
}
Write-Host "Extrayendo (sin instalar)..."
# Instalacion administrativa: solo desempaqueta los archivos, no toca el sistema.
$proc = Start-Process msiexec.exe -ArgumentList @("/a", "`"$msi`"", "/qn", "TARGETDIR=`"$extract`"") -Wait -PassThru
if ($proc.ExitCode -ne 0) {
    throw "msiexec no pudo extraer 7-Zip (codigo $($proc.ExitCode))."
}

$sevenDir = Join-Path $extract "Files\7-Zip"
$exe = Join-Path $sevenDir "7z.exe"
$dll = Join-Path $sevenDir "7z.dll"
$license = Join-Path $sevenDir "License.txt"
foreach ($file in @($exe, $dll, $license)) {
    if (-not (Test-Path $file)) {
        throw "No se encontro $file en el instalador de 7-Zip."
    }
}

$exeDest = Join-Path $binDir "7z-$triple.exe"
$dllDest = Join-Path $binDir "7z.dll"
$licenseDest = Join-Path $binDir "7z-License.txt"
Copy-Item $exe $exeDest -Force
Copy-Item $dll $dllDest -Force
Copy-Item $license $licenseDest -Force

Remove-Item $extract -Recurse -Force
Remove-Item $msi -Force

Write-Host "Listo:"
Write-Host "  $exeDest"
Write-Host "  $dllDest"
