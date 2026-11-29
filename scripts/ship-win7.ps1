<#
.SYNOPSIS
Compila para Windows 7, audita y deja el paquete final en dist\.

.DESCRIPTION
Compila con --release (o --profile win7-size con -Size) para el target MSVC elegido y
ejecuta win7-audit --require-manifest. Si el veredicto es FAIL, aborta sin copiar nada:
el exit code 0 de la auditoria es obligatorio.

Siempre deja en <out>:
  <app>.exe            binario auditado
  audit-report.json    informe completo de win7-audit --json
  size-report.txt      tamano por seccion PE (del mismo informe)

Con -Zip agrega <app>-win7-<arch>.zip con esos tres archivos.
-Lean compila sin fuentes embebidas: el exe usa Segoe UI/Tahoma y pesa menos.

.EXAMPLE
.\scripts\ship-win7.ps1 -Package mi-app-win7
.\scripts\ship-win7.ps1 -Package mi-app-win7 -Arch x86 -Size
.\scripts\ship-win7.ps1 -Package mi-app-win7 -Zip
.\scripts\ship-win7.ps1 -Package mi-app-win7 -Lean -Zip
#>
[CmdletBinding()]
param(
    [string]$Package,

    [string]$ManifestPath,

    [ValidateSet('x64', 'x86')]
    [string]$Arch = 'x64',

    [switch]$Size,

    [switch]$Zip,

    [switch]$Lean,

    [string]$OutDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $Repo 'target'

function Resolve-App([string]$pkg, [string]$manifest) {
    if ($manifest) {
        $full = (Resolve-Path -LiteralPath $manifest -ErrorAction Stop).Path
    }
    elseif ($pkg) {
        $candidates = @(
            (Join-Path $Repo (Join-Path 'apps' (Join-Path $pkg 'Cargo.toml'))),
            (Join-Path $Repo $pkg)
        )
        $full = $null
        foreach ($candidate in $candidates) {
            if (Test-Path -LiteralPath $candidate) {
                $full = (Resolve-Path -LiteralPath $candidate).Path
                break
            }
        }
        if (-not $full) {
            throw "No se encontro la app '$pkg'. Probá: .\scripts\new-win7-app.ps1 -Name $pkg"
        }
    }
    else {
        throw "Pasá -Package <nombre> o -ManifestPath <ruta\Cargo.toml>."
    }
    if ((Split-Path -Leaf $full) -ne 'Cargo.toml') {
        $full = Join-Path $full 'Cargo.toml'
    }
    $name = (Select-String -LiteralPath $full -Pattern '^\s*name\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    return @{ Manifest = $full; Dir = (Split-Path -Parent $full); Name = $name }
}

# Windows PowerShell 5.1: ErrorActionPreference=Stop convierte stderr nativo en error
# terminante. Este helper devuelve el codigo de salida real.
function Invoke-Native([string]$exe, [string[]]$arguments) {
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

# Igual que Invoke-Native, pero captura stdout (win7-audit --json) y el codigo real.
function Invoke-NativeCapture([string]$exe, [string[]]$arguments) {
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = & $exe @arguments
        return @{ Code = $LASTEXITCODE; Output = ($output -join [Environment]::NewLine) }
    }
    finally {
        $ErrorActionPreference = $previous
    }
}

$app = Resolve-App $Package $ManifestPath
$triple = 'x86_64-pc-windows-msvc'
if ($Arch -eq 'x86') {
    $triple = 'i686-pc-windows-msvc'
}
$profile = 'release'
if ($Size) {
    $profile = 'win7-size'
}

$buildArgs = @('build', '--profile', $profile, '--target', $triple)
$fontMode = 'embebidas'
if ($Lean) {
    $buildArgs += '--no-default-features'
    $fontMode = 'sistema (lean)'
}
Write-Host "[ship-win7] App: $($app.Name)  Arquitectura: $Arch  Perfil: $profile  Fuentes: $fontMode"

Push-Location -LiteralPath $app.Dir
try {
    $buildCode = Invoke-Native 'cargo' $buildArgs
}
finally {
    Pop-Location
}
if ($buildCode -ne 0) {
    throw "cargo build fallo con codigo $buildCode."
}

$exePath = Join-Path $Repo "target\$triple\$profile\$($app.Name).exe"
if (-not (Test-Path -LiteralPath $exePath)) {
    throw "No se encontro el exe: $exePath"
}

# La auditoria corre siempre con --json: el mismo informe alimenta el resumen de
# secciones y audit-report.json. El exit code se verifica aparte.
Push-Location -LiteralPath $Repo
try {
    $auditResult = Invoke-NativeCapture 'cargo' @('run', '-q', '-p', 'win7-audit', '--', $exePath, '--require-manifest', '--json')
}
finally {
    Pop-Location
}
if ($auditResult.Code -ne 0) {
    Write-Host $auditResult.Output
    throw "win7-audit FAIL ($($auditResult.Code)). No se copia el exe a dist."
}

if (-not $OutDir) {
    $OutDir = Join-Path $Repo "dist\$($app.Name)-win7"
}
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$final = Join-Path $OutDir "$($app.Name).exe"
Copy-Item -LiteralPath $exePath -Destination $final -Force

$reportPath = Join-Path $OutDir 'audit-report.json'
[System.IO.File]::WriteAllText(
    $reportPath,
    $auditResult.Output + [Environment]::NewLine,
    [System.Text.UTF8Encoding]::new($false)
)

# Tamano por seccion PE, leido del mismo JSON (win7-audit reporta name/raw_size/percent).
$sizeReport = $null
$summary = @()
try {
    $report = $auditResult.Output | ConvertFrom-Json
    $mb = [math]::Round([double]$report.size_bytes / 1MB, 2)
    $summary += ("Archivo:    {0}" -f (Split-Path -Leaf $exePath))
    $summary += ("Arquitectura: {0}   Version OS: {1}   Subsistema: {2}" -f $report.architecture, $report.os_version, $report.subsystem)
    $summary += ("Tamano:     {0} bytes ({1} MB)" -f $report.size_bytes, $mb)
    $summary += ("Manifiesto: {0}   Icono: {1}   Version: {2}" -f $report.manifest.present, $report.icon.present, $report.version_info.present)
    $summary += ("Importa {0} DLLs; sin errores bloqueantes: {1}; advertencias: {2}" -f $report.imports.Count, ($report.errors.Count -eq 0), $report.warnings.Count)
    $summary += ("Veredicto:  {0}" -f $report.verdict)
    if ($report.sections -and $report.sections.Count -gt 0) {
        $summary += ''
        $summary += 'Secciones PE:'
        $sorted = $report.sections | Sort-Object -Property raw_size -Descending
        foreach ($section in $sorted) {
            $summary += ("  {0,-10} {1,10:N0} bytes  {2,5:N1} %" -f $section.name, $section.raw_size, $section.percent)
        }
        $sizeReport = ($summary -join [Environment]::NewLine) + [Environment]::NewLine
    }
    else {
        Write-Warning 'win7-audit no reporto secciones PE; size-report.txt no se escribe.'
    }
}
catch {
    Write-Warning "No se pudo leer el informe JSON de win7-audit: $($_.Exception.Message)"
}

if ($summary.Count -gt 0) {
    Write-Host ''
    $summary | ForEach-Object { Write-Host $_ }
    Write-Host ''
}

$sizePath = Join-Path $OutDir 'size-report.txt'
if ($sizeReport) {
    [System.IO.File]::WriteAllText($sizePath, $sizeReport, [System.Text.UTF8Encoding]::new($false))
}

$mbExe = [math]::Round((Get-Item -LiteralPath $final).Length / 1MB, 2)
Write-Host "[ship-win7] VEREDICTO: PASS | $mbExe MB | $final" -ForegroundColor Green
Write-Host "[ship-win7] Informe: $reportPath"

if ($Zip) {
    $files = @($final, $reportPath)
    if ($sizeReport) {
        $files += $sizePath
    }
    $zipPath = Join-Path $OutDir "$($app.Name)-win7-$Arch.zip"
    Compress-Archive -LiteralPath $files -DestinationPath $zipPath -Force
    $zipKb = [math]::Round((Get-Item -LiteralPath $zipPath).Length / 1KB, 1)
    $names = ($files | ForEach-Object { Split-Path -Leaf $_ }) -join ', '
    Write-Host "[ship-win7] ZIP: $zipPath ($zipKb KB) [$names]" -ForegroundColor Green
}
