param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Version
)

# Publica una version en dos pasos, siempre desde develop y con pull requests:
#
#   npm run release -- 0.2.0
#
# 1. Si develop aun tiene una version anterior: crea la rama release/v0.2.0, sube
#    la version en package.json, package-lock.json, Cargo.toml y Cargo.lock, la
#    sube y abre el pull request a develop.
# 2. Con ese pull request ya fusionado, el mismo comando abre el pull request
#    develop -> main. Al fusionarlo, GitHub Actions compila el instalador, crea el
#    tag v0.2.0 y publica la Release.

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
$repoUrl = "https://github.com/rruisan/godconv"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Invoke-Checked {
    param([string]$What, [scriptblock]$Command)
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$What fallo (codigo $LASTEXITCODE)."
    }
}

# Abre (o encuentra) el pull request $head -> $base y devuelve su direccion.
function Open-PullRequest {
    param([string]$Base, [string]$Head, [string]$Title, [string]$Body)
    if (Get-Command gh -ErrorAction SilentlyContinue) {
        $url = (gh pr list --base $Base --head $Head --state open --json url --jq ".[0].url")
        if ($url) {
            Write-Host "Ya habia un pull request abierto de $Head a $Base."
            return $url
        }
        $bodyFile = [IO.Path]::GetTempFileName()
        try {
            [IO.File]::WriteAllText($bodyFile, $Body, (New-Object Text.UTF8Encoding($false)))
            $url = (gh pr create --base $Base --head $Head --title $Title --body-file $bodyFile)
            if ($LASTEXITCODE -eq 0 -and $url) { return $url }
        }
        finally {
            Remove-Item $bodyFile -ErrorAction SilentlyContinue
        }
    }
    Write-Host "No se pudo abrir el pull request con gh; abrelo desde el navegador."
    return "$repoUrl/compare/$Base...$Head" + "?expand=1"
}

function Get-Changes {
    param([string]$Range)
    $lines = @(git log --no-merges --format="- %s" $Range | Where-Object { $_ -notlike "- chore(release):*" })
    if ($lines.Count -eq 0) { $lines = @("- Sin cambios de codigo.") }
    return ($lines -join "`n")
}

$Version = $Version.Trim().TrimStart("v")
if ($Version -notmatch '^\d+\.\d+\.\d+$') {
    throw "La version tiene que ser X.Y.Z (por ejemplo 0.2.0), no '$Version'."
}
$tag = "v$Version"

$branch = (git rev-parse --abbrev-ref HEAD).Trim()
if ($branch -ne "develop") {
    throw "Las versiones se preparan desde develop y estas en '$branch'."
}
if (git status --porcelain) {
    throw "Hay cambios sin commitear. Commitea o descartalos antes de publicar."
}
Invoke-Checked "git fetch" { git fetch --quiet --tags origin }
$behind = (git rev-list --count "HEAD..origin/develop").Trim()
if ($behind -ne "0") {
    throw "develop va $behind commit(s) por detras de origin/develop. Haz git pull antes."
}
$ahead = (git rev-list --count "origin/develop..HEAD").Trim()
if ($ahead -ne "0") {
    throw "develop tiene $ahead commit(s) sin subir. Los cambios entran en develop por pull request."
}
if (git tag --list $tag) {
    throw "La version $Version ya esta publicada (existe el tag $tag)."
}

$current = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ([version]$Version -lt [version]$current) {
    throw "La version nueva ($Version) no puede ser menor que la de develop ($current)."
}

if ([version]$Version -gt [version]$current) {
    # Paso 1: rama release/vX.Y.Z con la version subida y pull request a develop.
    $releaseBranch = "release/$tag"
    if (git ls-remote --heads origin $releaseBranch) {
        throw "La rama $releaseBranch ya existe en GitHub. Fusiona o cierra su pull request antes."
    }
    Write-Host "Version $current -> $Version"
    Invoke-Checked "git switch" { git switch --quiet -c $releaseBranch }
    try {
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
        Invoke-Checked "git push" { git push --quiet -u origin $releaseBranch }
    }
    finally {
        git checkout --quiet -- .
        git switch --quiet develop
    }

    $body = "Sube la version a $Version.`n`nCambios desde la ultima version publicada:`n`n" + (Get-Changes "origin/main..origin/develop") + "`n"
    $url = Open-PullRequest -Base "develop" -Head $releaseBranch -Title "chore(release): $tag" -Body $body

    Write-Host ""
    Write-Host "Pull request de la version $Version a develop:"
    Write-Host "  $url"
    Write-Host "Cuando lo fusiones, haz git pull en develop y vuelve a ejecutar"
    Write-Host "  npm run release -- $Version"
    Write-Host "para abrir el pull request a main, que es el que publica."
    exit 0
}

# Paso 2: develop ya tiene la version; pull request develop -> main.
$body = "Publica GodConv $Version al fusionar.`n`n" + (Get-Changes "origin/main..origin/develop") + "`n"
$url = Open-PullRequest -Base "main" -Head "develop" -Title "GodConv $Version" -Body $body

Write-Host ""
Write-Host "Al fusionar este pull request a main se publica la version ${Version}:"
Write-Host "  $url"
