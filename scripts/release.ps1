param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Version
)

# Publica una version nueva: sube la version en package.json, package-lock.json,
# Cargo.toml y Cargo.lock, hace el commit, crea el tag vX.Y.Z y lo sube.
# GitHub Actions compila el instalador y crea la Release al recibir el tag.
#
#   npm run release -- 0.2.0

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Invoke-Checked {
    param([string]$What, [scriptblock]$Command)
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$What fallo (codigo $LASTEXITCODE)."
    }
}

$Version = $Version.Trim().TrimStart("v")
if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    throw "La version tiene que ser X.Y.Z (por ejemplo 0.2.0), no '$Version'."
}
$tag = "v$Version"

$branch = (git rev-parse --abbrev-ref HEAD).Trim()
if ($branch -ne "main") {
    throw "Las versiones salen de main y estas en '$branch'."
}
if (git status --porcelain) {
    throw "Hay cambios sin commitear. Commitea o descartalos antes de publicar."
}
Invoke-Checked "git fetch" { git fetch --quiet --tags origin }
$behind = (git rev-list --count "HEAD..origin/main").Trim()
if ($behind -ne "0") {
    throw "main va $behind commit(s) por detras de origin/main. Haz git pull antes."
}
if (git tag --list $tag) {
    throw "El tag $tag ya existe."
}

$current = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ([version]$Version -lt [version]$current) {
    throw "La version nueva ($Version) no puede ser menor que la actual ($current)."
}
# Misma version que la actual y sin tag todavia: se publica tal cual (p. ej. la primera).
$bump = [version]$Version -gt [version]$current

if ($bump) {
    Write-Host "Version $current -> $Version"

    Invoke-Checked "npm version" { npm version $Version --no-git-tag-version --allow-same-version | Out-Null }

    $cargoToml = Join-Path $root "src-tauri\Cargo.toml"
    $text = [IO.File]::ReadAllText($cargoToml)
    $regex = [regex]'(?m)^version = "[^"]+"'
    if (-not $regex.IsMatch($text)) {
        throw "No se encontro la version en src-tauri/Cargo.toml."
    }
    $text = $regex.Replace($text, "version = `"$Version`"", 1)
    [IO.File]::WriteAllText($cargoToml, $text, (New-Object Text.UTF8Encoding($false)))

    Push-Location (Join-Path $root "src-tauri")
    try {
        Invoke-Checked "cargo update" { cargo update --workspace --offline --quiet }
    }
    finally {
        Pop-Location
    }

    Invoke-Checked "git add" { git add package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock }
    Invoke-Checked "git commit" { git commit --quiet -m "chore(release): $tag" }
}
else {
    Write-Host "Publicando la version actual, $Version"
}
Invoke-Checked "git tag" { git tag -a $tag -m "GodConv $Version" }
Invoke-Checked "git push" { git push --atomic origin main $tag }

Write-Host ""
Write-Host "Publicado $tag. GitHub Actions esta compilando el instalador:"
Write-Host "  https://github.com/rruisan/godconv/actions"
