<#
.SYNOPSIS
Crea una app Rune para Windows 7 desde templates/win7-app.

.DESCRIPTION
Copia la plantilla sin target ni presets, renombra el paquete y el titulo, y deja los
path de Cargo y el target-dir apuntando a este repositorio.

-Preset elige el main.rs inicial:
  starter    barra Win7, dos StatCard, contador, filtro, lista y StatusBar.
  dashboard  KPIs, tabla de actividad ordenable, filtro por rango y StatusBar.
  crud       busqueda, alta, baja y completado sobre una lista.
  settings   panel de configuracion: categorias en sidebar, switches, radios y tema.

-Lean deja las fuentes del sistema (Segoe UI/Tahoma) en vez de las embebidas: el exe
pesa mas de 1 MB menos.
-Accent cambia el acento del kit y del icono incrustado.

Los cuatro presets compilan y pasan cargo test tal como se generan.

.EXAMPLE
.\scripts\new-win7-app.ps1 -Name mi-app-win7
.\scripts\new-win7-app.ps1 -Name panel -Preset dashboard -Dest $env:TEMP\runew7-p-dash
.\scripts\new-win7-app.ps1 -Name ajustes -Preset settings -Accent teal -Lean
.\scripts\new-win7-app.ps1 -Name gestion -Preset crud -Accent emerald
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9_-]*$')]
    [string]$Name,

    [ValidateSet('starter', 'dashboard', 'crud', 'settings')]
    [string]$Preset = 'starter',

    [switch]$Lean,

    [ValidateSet('cobalt', 'emerald', 'amber', 'crimson', 'slate', 'violet', 'teal')]
    [string]$Accent = 'cobalt',

    [string]$Dest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$Template = Join-Path $Repo 'templates\win7-app'
$Invariant = [System.Globalization.CultureInfo]::InvariantCulture

# Hue y chroma OKLCH de Win7Accent (rune-kit) y el RGB del icono que genera
# rune-win7-build para ese acento.
$Accents = @{
    cobalt  = @{ Hue = 256.0; Chroma = 0.172; Rgb = '37, 99, 235' }
    emerald = @{ Hue = 152.0; Chroma = 0.158; Rgb = '5, 150, 105' }
    amber   = @{ Hue = 80.0;  Chroma = 0.14;  Rgb = '217, 119, 6' }
    crimson = @{ Hue = 12.0;  Chroma = 0.18;  Rgb = '220, 38, 38' }
    slate   = @{ Hue = 265.0; Chroma = 0.03;  Rgb = '71, 85, 105' }
    violet  = @{ Hue = 300.0; Chroma = 0.18;  Rgb = '124, 58, 237' }
    teal    = @{ Hue = 195.0; Chroma = 0.13;  Rgb = '13, 148, 136' }
}

if (-not (Test-Path -LiteralPath (Join-Path $Template 'Cargo.toml'))) {
    throw "No se encontro la plantilla en $Template"
}
if (-not $Dest) {
    $Dest = Join-Path $Repo (Join-Path 'apps' $Name)
}
if (Test-Path -LiteralPath $Dest) {
    throw "Ya existe $Dest. Elegi otro -Dest o borra esa carpeta."
}

# Un titulo legible para AppSpec, WindowTitlebar y el VS_VERSION_INFO.
$words = $Name -split '[-_]' | Where-Object { $_ }
$Title = ($words | ForEach-Object { $_[0].ToString().ToUpperInvariant() + $_.Substring(1) }) -join ' '

$fontMode = 'embebidas'
if ($Lean) {
    $fontMode = 'sistema (lean)'
}

Write-Host "[new-win7-app] Plantilla: $Template"
Write-Host "[new-win7-app] Preset:    $Preset"
Write-Host "[new-win7-app] Acento:    $Accent"
Write-Host "[new-win7-app] Fuentes:   $fontMode"
Write-Host "[new-win7-app] Destino:   $Dest"
Write-Host "[new-win7-app] Titulo:    $Title"

New-Item -ItemType Directory -Path $Dest -Force | Out-Null

# Copia todo menos target (artefactos) y presets (fuentes de los otros presets).
$skipped = 0
foreach ($entry in (Get-ChildItem -Force -LiteralPath $Template)) {
    if ($entry.Name -in @('target', 'presets')) {
        $skipped++
        continue
    }
    Copy-Item -LiteralPath $entry.FullName -Destination $Dest -Recurse -Force
}

# Cada preset es un main.rs completo y verificado. Reemplaza el de la plantilla.
if ($Preset -ne 'starter') {
    $presetSource = Join-Path $Template (Join-Path 'presets' "$Preset.rs")
    if (-not (Test-Path -LiteralPath $presetSource)) {
        throw "No se encontro la fuente del preset '$Preset' en $presetSource"
    }
    Copy-Item -LiteralPath $presetSource -Destination (Join-Path $Dest 'src\main.rs') -Force
}

# Los path relativos solo funcionan bajo apps/<nombre>. Los convertimos a
# rutas absolutas para que la app compile tambien en $env:TEMP o en otra unidad.
$CratesDir = (Join-Path $Repo 'crates').Replace('\', '/')
$TargetDir = (Join-Path $Repo 'target').Replace('\', '/')
$utf8 = [System.Text.UTF8Encoding]::new($false)
$changed = 0
foreach ($file in (Get-ChildItem -Recurse -File -LiteralPath $Dest)) {
    if ($file.Extension -notin @('.toml', '.rs', '.md', '.txt')) {
        continue
    }
    $text = [System.IO.File]::ReadAllText($file.FullName, [System.Text.Encoding]::UTF8)
    $before = $text
    $text = $text.Replace('mi-app-win7', $Name).Replace('Mi App Win7', $Title)
    if ($file.Name -eq 'Cargo.toml') {
        $text = $text.Replace('../../crates/', "$CratesDir/")
        if ($Lean) {
            # Sin embedded-fonts: Rune usa las fuentes del sistema al dibujar.
            $text = $text.Replace('default = ["embedded-fonts"]', 'default = []')
        }
    }
    if ($file.Name -eq 'config.toml') {
        $text = $text.Replace('../../target', $TargetDir)
    }
    if ($text -ne $before) {
        [System.IO.File]::WriteAllText($file.FullName, $text, $utf8)
        $changed++
    }
}

# Acento: main.rs lleva hue y chroma; build.rs, el RGB del icono.
$accentSpec = $Accents[$Accent]
$hue = $accentSpec.Hue.ToString('0.0###', $Invariant)
$chroma = $accentSpec.Chroma.ToString('0.0###', $Invariant)
$mainPath = Join-Path $Dest 'src\main.rs'
$mainText = [System.IO.File]::ReadAllText($mainPath, [System.Text.Encoding]::UTF8)
if ($mainText -notmatch 'const ACCENT_HUE') {
    throw "El preset '$Preset' no expone ACCENT_HUE/ACCENT_CHROMA; revisa templates/win7-app/presets/$Preset.rs."
}
$mainText = [regex]::Replace($mainText, '(?m)^const ACCENT_HUE: f32 = [^;]+;.*$', "const ACCENT_HUE: f32 = $hue; // $Accent")
$mainText = [regex]::Replace($mainText, '(?m)^const ACCENT_CHROMA: f32 = [^;]+;.*$', "const ACCENT_CHROMA: f32 = $chroma;")
[System.IO.File]::WriteAllText($mainPath, $mainText, $utf8)

$buildPath = Join-Path $Dest 'build.rs'
$buildText = [System.IO.File]::ReadAllText($buildPath, [System.Text.Encoding]::UTF8)
$buildText = [regex]::Replace($buildText, '(?m)^const ACCENT: \(u8, u8, u8\) = [^;]+;.*$', "const ACCENT: (u8, u8, u8) = ($($accentSpec.Rgb)); // $Accent")
[System.IO.File]::WriteAllText($buildPath, $buildText, $utf8)

$quote = [char]34
Write-Host "[new-win7-app] Listo. Preset '$Preset', acento '$Accent'; $changed archivos ajustados; $skipped entradas descartadas."
Write-Host ''
Write-Host 'Comandos listos (ejecutalos desde la raiz del repo):' -ForegroundColor Green
$leanFlag = ''
if ($Lean) {
    $leanFlag = ' -Lean'
}
Write-Host "  .\scripts\dev-win7.ps1 -Package $Name -Snap snap\$Name.png$leanFlag"
Write-Host "  .\scripts\dev-win7.ps1 -Package $Name -Tree$leanFlag"
Write-Host "  .\scripts\dev-win7.ps1 -Package $Name -Audit$leanFlag"
Write-Host "  .\scripts\ship-win7.ps1 -Package $Name -Zip$leanFlag"
Write-Host "  cargo test --manifest-path $quote$Dest\Cargo.toml$quote"
