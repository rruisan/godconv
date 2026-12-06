param(
    # Desde el hook de git: sin salida si no toca publicar.
    [switch]$Hook,
    # No traer nada de GitHub; usa las referencias locales.
    [switch]$NoFetch
)

# Revisa lo que ha entrado en develop desde la última versión publicada y dice si
# toca sacar una nueva y con qué número, según el tipo de cada commit
# (Conventional Commits):
#
#   feat!: / BREAKING CHANGE  -> versión mayor (menor mientras sea 0.x)
#   feat:                     -> versión menor
#   fix: / perf:              -> parche
#   docs, ci, refactor...     -> no piden versión por sí solos
#
#   npm run release:check

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
Set-Location (Split-Path -Parent $PSScriptRoot)

if (-not $NoFetch) {
    $ErrorActionPreference = "Continue"
    git fetch --quiet --tags origin
    if ($LASTEXITCODE -ne 0 -and -not $Hook) {
        Write-Host "No se pudo actualizar desde GitHub; uso lo que hay en local." -ForegroundColor Yellow
    }
    $ErrorActionPreference = "Stop"
}

$target = "origin/develop"
git rev-parse --quiet --verify "$target^{commit}" | Out-Null
if ($LASTEXITCODE -ne 0) {
    if ($Hook) { exit 0 }
    throw "No encuentro $target. Haz git fetch origin."
}

$lastTag = @(git tag --list "v*" --sort=-v:refname) | Where-Object { $_ -match '^v\d+\.\d+\.\d+$' } | Select-Object -First 1
$released = if ($lastTag) { [version]$lastTag.TrimStart("v") } else { [version]"0.0.0" }
$range = if ($lastTag) { "$lastTag..$target" } else { $target }
$developVersion = [version]((git show "${target}:package.json" | Out-String | ConvertFrom-Json).version)

# Commits de develop que no están en la última versión publicada.
$sep = [char]0x1f
$end = [char]0x1e
$raw = (git log --no-merges --format="%s$sep%b$end" $range) -join "`n"
$commits = foreach ($entry in $raw.Split($end)) {
    $entry = $entry.Trim()
    if (-not $entry) { continue }
    $subject, $body = $entry.Split($sep, 2)
    $kind = "otro"
    if ($subject -match '^(?<type>[A-Za-z]+)(\((?<scope>[^)]*)\))?(?<bang>!)?:\s*(?<desc>.+)$') {
        if ($Matches.type -eq "chore" -and $Matches.scope -eq "release") { continue }
        $kind = $Matches.type.ToLower()
        if ($Matches.bang -or $body -match '(?m)^BREAKING[ -]CHANGE:') { $kind = "breaking" }
    }
    [pscustomobject]@{ Kind = $kind; Subject = $subject }
}
$commits = @($commits)

$breaking = @($commits | Where-Object Kind -eq "breaking")
$features = @($commits | Where-Object Kind -eq "feat")
$fixes = @($commits | Where-Object { $_.Kind -in "fix", "perf" })
$others = @($commits | Where-Object { $_.Kind -notin "breaking", "feat", "fix", "perf" })

$suggested = $null
if ($breaking.Count -gt 0) {
    $suggested = if ($released.Major -eq 0) { [version]"0.$($released.Minor + 1).0" } else { [version]"$($released.Major + 1).0.0" }
}
elseif ($features.Count -gt 0) {
    $suggested = [version]"$($released.Major).$($released.Minor + 1).0"
}
elseif ($fixes.Count -gt 0) {
    $suggested = [version]"$($released.Major).$($released.Minor).$($released.Build + 1)"
}

$since = "ninguna"
if ($lastTag) {
    $published = [DateTimeOffset]::FromUnixTimeSeconds([long](git log -1 --format=%ct $lastTag)).LocalDateTime.Date
    $days = ((Get-Date).Date - $published).Days
    $when = switch ($days) { 0 { "hoy" } 1 { "ayer" } default { "hace $days días" } }
    $since = "$lastTag, publicada $when"
}

function Write-Group {
    param([string]$Title, [object[]]$Items, [ConsoleColor]$Color)
    if ($Items.Count -eq 0) { return }
    Write-Host "  $Title ($($Items.Count))" -ForegroundColor $Color
    foreach ($c in $Items) { Write-Host "    - $($c.Subject)" }
}

# Versión ya preparada en develop y aún sin publicar: falta el PR a main.
if ($developVersion -gt $released) {
    Write-Host ""
    Write-Host "GodConv $developVersion está preparada en develop y sin publicar (última: $since)." -ForegroundColor Cyan
    if ($suggested -and $suggested -gt $developVersion) {
        Write-Host "Ojo: lo que ha entrado desde entonces pide la $suggested." -ForegroundColor Yellow
        Write-Group "Rompen compatibilidad" $breaking Red
        Write-Group "Novedades" $features Green
    }
    Write-Host "Para publicarla, abre el pull request a main:"
    Write-Host "  npm run release -- $developVersion"
    if ($suggested -and $suggested -gt $developVersion) {
        Write-Host "O prepárala como $suggested`:"
        Write-Host "  npm run release -- $suggested"
    }
    Write-Host ""
    exit 0
}

if (-not $suggested) {
    if ($Hook) { exit 0 }
    Write-Host ""
    if ($commits.Count -eq 0) {
        Write-Host "develop no tiene cambios desde la última versión ($since)."
    }
    else {
        $what = if ($commits.Count -eq 1) { "el único cambio desde la última versión ($since) no lo pide" } else { "los $($commits.Count) cambios desde la última versión ($since) no lo piden" }
        Write-Host "No toca publicar: $what." -ForegroundColor DarkGray
        Write-Group "Otros" $others DarkGray
    }
    Write-Host ""
    exit 0
}

$why = if ($breaking.Count -gt 0) { "hay cambios que rompen compatibilidad" }
elseif ($features.Count -gt 0) { "hay novedades" }
else { "hay arreglos sin publicar" }

Write-Host ""
Write-Host "Toca publicar GodConv $suggested ($why). Última: $since." -ForegroundColor Cyan
Write-Group "Rompen compatibilidad" $breaking Red
Write-Group "Novedades" $features Green
Write-Group "Arreglos y rendimiento" $fixes Yellow
if ($others.Count -gt 0) { Write-Host "  Otros cambios: $($others.Count)" -ForegroundColor DarkGray }
Write-Host "Para prepararla, desde develop:"
Write-Host "  npm run release -- $suggested"
Write-Host ""
