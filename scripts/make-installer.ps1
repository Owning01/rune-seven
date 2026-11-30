<#
.SYNOPSIS
Genera el instalador Inno Setup 6 de una carpeta que ya tiene el exe.

.DESCRIPTION
Rellena installer/app.iss con los datos dados y compila con ISCC.exe.
Busca ISCC.exe en "Program Files (x86)\Inno Setup 6" y "Program Files".
Si no lo encuentra, imprime el link de descarga y termina con codigo 2.
No instala nada: solo compila el exe del instalador en OutputDir.

Con -DryRun escribe el .iss y termina con codigo 0 sin buscar ni llamar a ISCC.
Con -Admin cambia el privilegio por defecto de lowest a admin; el .iss permite
elegirlo tambien desde el dialogo o la linea de comandos.

.EXAMPLE
.\scripts\make-installer.ps1 -AppDir dist\mi-app -Name "Mi App" -Version 1.2.3 -Publisher "Runew7"
.\scripts\make-installer.ps1 -AppDir dist\mi-app -Name "Mi App" -Version 1.2.3 -Publisher "Runew7" -DryRun
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$AppDir,

    [Parameter(Mandatory = $true)]
    [string]$Name,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [string]$Publisher,

    [string]$Icon,

    [string]$Output,

    [switch]$Admin,

    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$Template = Join-Path $Repo 'installer\app.iss'

function Write-Native([string]$exe, [string[]]$arguments) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & $exe @arguments
        if ($output) {
            $output | ForEach-Object { Write-Host $_ }
        }
        return $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previous
    }
}

if (-not (Test-Path -LiteralPath $Template)) {
    throw "No se encontro la plantilla: $Template"
}
if ($Name.Contains('"')) {
    throw 'El nombre de la app no puede contener comillas dobles.'
}

$appFull = (Resolve-Path -LiteralPath $AppDir -ErrorAction Stop).Path
if (-not (Test-Path -LiteralPath $appFull -PathType Container)) {
    throw "AppDir no es una carpeta: $appFull"
}

# El exe preferido es Name.exe. Si no esta, se acepta un unico exe en la carpeta.
$exeName = "$Name.exe"
$exePath = Join-Path $appFull $exeName
if (-not (Test-Path -LiteralPath $exePath)) {
    $exes = @(Get-ChildItem -LiteralPath $appFull -Filter '*.exe' -File)
    if ($exes.Count -eq 0) {
        throw "No hay exe en $appFull. Compila la app antes de generar el instalador."
    }
    if ($exes.Count -gt 1) {
        $names = ($exes | ForEach-Object { $_.Name }) -join ', '
        throw "Hay varios exe en $appFull ($names). Nombra la app como el exe o deja un solo exe."
    }
    $exeName = $exes[0].Name
    $exePath = $exes[0].FullName
}
Write-Host "[make-installer] Exe: $exePath"

if ($Output) {
    $outFull = [System.IO.Path]::GetFullPath($Output)
}
else {
    $outFull = Join-Path $Repo 'dist\installer'
}
New-Item -ItemType Directory -Path $outFull -Force | Out-Null

$issPath = Join-Path $outFull "$Name.iss"
$appId = ($Name.ToLowerInvariant() -replace '[^a-z0-9]+', '-').Trim('-')
if (-not $appId) {
    throw "El nombre '$Name' no deja un AppId valido. Usa letras o numeros."
}

$iconDef = ''
$iconParam = ''
$setupIconLine = ''
if ($Icon) {
    $iconFull = (Resolve-Path -LiteralPath $Icon -ErrorAction Stop).Path
    if (-not (Test-Path -LiteralPath $iconFull -PathType Leaf)) {
        throw "Icono no encontrado: $iconFull"
    }
    $iconDef = '#define MyAppIcon "' + $iconFull + '"'
    $iconParam = '; IconFilename: "{#MyAppIcon}"'
    $setupIconLine = 'SetupIconFile=' + $iconFull
}

$iss = [System.IO.File]::ReadAllText($Template)
$replacements = [ordered]@{
    '@@NAME@@'             = $Name
    '@@VERSION@@'          = $Version
    '@@PUBLISHER@@'        = $Publisher
    '@@EXE@@'              = $exeName
    '@@APPDIR@@'           = $appFull
    '@@APPID@@'            = $appId
    '@@OUTPUTDIR@@'        = $outFull
    '@@OUTPUTBASE@@'       = "$Name-$Version-setup"
    '@@PRIVILEGES@@'       = if ($Admin) { 'admin' } else { 'lowest' }
    '@@ICON_DEF@@'         = $iconDef
    '@@ICON_PARAM@@'       = $iconParam
    '@@SETUP_ICON_LINE@@'  = $setupIconLine
}
foreach ($key in $replacements.Keys) {
    $iss = $iss.Replace([string]$key, [string]$replacements[$key])
}

[System.IO.File]::WriteAllText($issPath, $iss, [System.Text.UTF8Encoding]::new($false))
Write-Host "[make-installer] ISS: $issPath"

if ($DryRun) {
    Write-Host '[make-installer] DryRun: no se busca ISCC ni se compila nada.'
    exit 0
}

$pf86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
$pf = [Environment]::GetEnvironmentVariable('ProgramFiles')
$iscc = $null
foreach ($candidate in @(
        (Join-Path $pf86 'Inno Setup 6\ISCC.exe'),
        (Join-Path $pf 'Inno Setup 6\ISCC.exe')
    )) {
    if ($candidate -and (Test-Path -LiteralPath $candidate)) {
        $iscc = $candidate
        break
    }
}
if (-not $iscc) {
    Write-Host '[make-installer] No se encontro Inno Setup 6 (ISCC.exe).'
    Write-Host 'Descargalo de: https://jrsoftware.org/isdl.php'
    Write-Host 'Instalalo y volve a correr este script. No se compilo nada.'
    exit 2
}

Write-Host "[make-installer] ISCC: $iscc"
$code = Write-Native $iscc @($issPath)
if ($code -ne 0) {
    Write-Host "[make-installer] ISCC fallo con codigo $code. No hay instalador nuevo."
    exit $code
}
$setup = Join-Path $outFull "$Name-$Version-setup.exe"
if (-not (Test-Path -LiteralPath $setup)) {
    throw "ISCC termino bien pero no aparecio $setup. No se inventa un resultado."
}
Write-Host "[make-installer] Compilado: $setup"
