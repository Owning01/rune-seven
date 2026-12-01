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
  crm        contactos con embudo por etapa, busqueda, detalle y notas.
  restaurant salon de un restaurante: 12 mesas en grilla, pedido por mesa, cocina y caja.
  inventory  stock de un depósito: KPIs, filtro por texto y por mínimo, reposición.
  appointments turnos de un consultorio: grilla horaria, siguiente paciente y KPIs.
  workshop   órdenes de reparación de un taller: ciclo de estados y KPIs.
  billing    facturación simple: comprobantes, emisión, cobro y totales en centavos.
  agenda     contactos y llamados: lista, detalle y Llamar hoy.
    blueprint  app declarativa: entidades, campos y pantallas en src/app.rs; el motor arma el resto.
-Lean deja las fuentes del sistema (Segoe UI/Tahoma) en vez de las embebidas: el exe
pesa mas de 1 MB menos.
-Accent elige el Win7Accent del kit (7 esquemas) y el color del icono incrustado.
-Style modern|win7 elige el look del kit: modern (default, estetica 2026) o win7 (fidelidad Windows 7).

Los doce presets compilan y pasan cargo test tal como se generan.

.EXAMPLE
.\scripts\new-win7-app.ps1 -Name mi-app-win7
.\scripts\new-win7-app.ps1 -Name panel -Preset dashboard -Dest $env:TEMP\runew7-p-dash
.\scripts\new-win7-app.ps1 -Name ajustes -Preset settings -Accent teal -Lean
.\scripts\new-win7-app.ps1 -Name gestion -Preset crud -Accent emerald
.\scripts\new-win7-app.ps1 -Name clientes -Preset crm -Accent emerald
.\scripts\new-win7-app.ps1 -Name salon -Preset restaurant -Accent amber
.\scripts\new-win7-app.ps1 -Name clasica -Preset starter -Style win7
.\scripts\new-win7-app.ps1 -Name facturas -Preset blueprint -Accent emerald
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9_-]*$')]
    [string]$Name,

    [ValidateSet('starter', 'dashboard', 'crud', 'settings', 'crm', 'restaurant', 'inventory', 'appointments', 'workshop', 'billing', 'agenda', 'blueprint')]
    [string]$Preset = 'starter',

    [switch]$Lean,

    [ValidateSet('cobalt', 'emerald', 'amber', 'crimson', 'slate', 'violet', 'teal')]
    [string]$Accent = 'cobalt',

    [ValidateSet('modern', 'win7', 'vercel')]
    [string]$Style = 'modern',

    # Una de las paletas de rune_kit::palettes: tiñe la app entera. Solo con -Preset blueprint.
    [string]$Palette = '',

    [string]$Dest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$Template = Join-Path $Repo 'templates\win7-app'

# RGB del icono que incrusta rune-win7-build para cada acento. El color del kit no se
# duplica aca: main.rs usa el enum Win7Accent de rune-kit y el contraste lo resuelve el
# preset. Las claves son las del ValidateSet de -Accent y el enum usa PascalCase.
$Accents = @{
    cobalt  = '37, 99, 235'
    emerald = '5, 150, 105'
    amber   = '217, 119, 6'
    crimson = '220, 38, 38'
    slate   = '71, 85, 105'
    violet  = '124, 58, 237'
    teal    = '13, 148, 136'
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
Write-Host "[new-win7-app] Estilo:    $Style"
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
# `blueprint` trae ademas el app.rs: el preset son dos archivos.
if ($Preset -eq 'blueprint') {
    $folder = Join-Path $Template 'presets\blueprint'
    foreach ($part in @('main.rs', 'app.rs')) {
        $source = Join-Path $folder $part
        if (-not (Test-Path -LiteralPath $source)) {
            throw "No se encontro $part del preset 'blueprint' en $folder"
        }
        Copy-Item -LiteralPath $source -Destination (Join-Path $Dest "src\$part") -Force
    }
}
elseif ($Preset -ne 'starter') {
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
    # .lock entra: el nombre del paquete aparece en Cargo.lock y tiene que seguir al nuevo.
    if ($file.Extension -notin @('.toml', '.rs', '.md', '.txt', '.lock')) {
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
        # Solo el valor: el comentario del archivo tambien menciona la ruta relativa y
        # reemplazarlo entero dejaba una ruta rota adentro del comentario.
        $text = $text.Replace('target-dir = "../../target"', "target-dir = `"$TargetDir`"")
    }
    if ($text -ne $before) {
        [System.IO.File]::WriteAllText($file.FullName, $text, $utf8)
        $changed++
    }
}

# Acento: main.rs elige el enum Win7Accent; build.rs, el RGB del icono.
# En el preset declarativo el acento vive en app.rs y el estilo en la llamada a `style`.
$rgb = $Accents[$Accent]
$accentEnum = [System.Globalization.CultureInfo]::InvariantCulture.TextInfo.ToTitleCase($Accent)
if ($Preset -eq 'blueprint') {
    $mainPath = Join-Path $Dest 'src\app.rs'
}
else {
    $mainPath = Join-Path $Dest 'src\main.rs'
}
$mainText = [System.IO.File]::ReadAllText($mainPath, [System.Text.Encoding]::UTF8)
if ($mainText -notmatch 'const ACCENT: Win7Accent') {
    throw "El preset '$Preset' no expone const ACCENT: Win7Accent; revisa templates/win7-app/presets/$Preset.rs."
}
$mainText = [regex]::Replace($mainText, '(?m)^const ACCENT: Win7Accent = [^;]+;.*$', "const ACCENT: Win7Accent = Win7Accent::$accentEnum;")

# Estilo: los presets nacen modernos. -Style win7 reescribe solo la linea del kit.
# El ancla ^ (linea completa) evita tocar comentarios ni el enum.
if ($Preset -eq 'blueprint') {
    $fromStyle = if ($Style -eq 'modern') { 'BlueprintStyle::Win7' } else { 'BlueprintStyle::Modern' }
    $toStyle = if ($Style -eq 'modern') { 'BlueprintStyle::Modern' } elseif ($Style -eq 'vercel') { 'BlueprintStyle::Vercel' } else { 'BlueprintStyle::Win7' }
    $mainText = [regex]::Replace($mainText, '(?m)^(\s*\.style\()' + [regex]::Escape($fromStyle) + '\)', '${1}' + $toStyle + ')')
}
else {
    $fromKit = if ($Style -eq 'modern') { 'Kit::win7_with_accent' } else { 'Kit::modern_with_accent' }
    $toKit = if ($Style -eq 'modern') { 'Kit::modern_with_accent' } else { 'Kit::win7_with_accent' }
    $kitPattern = '(?m)^(\s*)' + [regex]::Escape($fromKit) + '\('
    $kitReplacement = '${1}' + $toKit + '('
    $mainText = [regex]::Replace($mainText, $kitPattern, $kitReplacement)
}
# Paleta: una de las de rune_kit::palettes tiñe la app entera. Vive despues de .style(...)
# porque pisa el estilo, el acento y el modo claro/oscuro.
if ($Palette) {
    if ($Preset -ne 'blueprint') {
        throw "-Palette solo aplica a -Preset blueprint: los demas presets no son declarativos."
    }
    $Palettes = @(
        'indigo-hour', 'cedar-smoke', 'moon-haze', 'kyoto-dusk', 'harbor-dawn',
        'moss-light', 'yuzu-grove', 'aurora-field', 'sage-horizon', 'kelp-forest',
        'low-tide', 'snow-country', 'lantern-dusk', 'tottori-dunes', 'autumn-ridge',
        'persimmon-haze', 'plum-ember', 'shrine-gate', 'red-horizon'
    )
    if ($Palettes -notcontains $Palette) {
        throw "Paleta desconocida '$Palette'. Las que hay: $($Palettes -join ', ')"
    }
    # Sin duplicar: una corrida anterior pudo dejar una.
    $mainText = [regex]::Replace($mainText, '(?m)[ \t]*\r?\n[ \t]*\.palette\("[^"]*"\)', '')
    $mainText = [regex]::Replace($mainText, '(?m)^(\s*\.style\(BlueprintStyle::\w+\))', ('${1}' + [Environment]::NewLine + '        .palette("' + $Palette + '")'))
}
[System.IO.File]::WriteAllText($mainPath, $mainText, $utf8)

$buildPath = Join-Path $Dest 'build.rs'
$buildText = [System.IO.File]::ReadAllText($buildPath, [System.Text.Encoding]::UTF8)
$buildText = [regex]::Replace($buildText, '(?m)^const ACCENT: \(u8, u8, u8\) = [^;]+;.*$', "const ACCENT: (u8, u8, u8) = ($rgb); // $Accent")
[System.IO.File]::WriteAllText($buildPath, $buildText, $utf8)

$quote = [char]34
Write-Host "[new-win7-app] Listo. Preset '$Preset', estilo '$Style', acento '$Accent'; $changed archivos ajustados; $skipped entradas descartadas."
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
Write-Host "  Push-Location $quote$Dest$quote; cargo test; Pop-Location   # reutiliza <repo>\target"
Write-Host "  cargo test --manifest-path $quote$Dest\Cargo.toml$quote      # compila en $Dest\target"
