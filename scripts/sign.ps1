<#
.SYNOPSIS
Firma un exe con signtool.exe del PATH o del Windows SDK.

.DESCRIPTION
 Busca signtool.exe en el PATH y luego en Program Files (Windows Kits y
 Microsoft SDKs). Si no lo encuentra, avisa y sale con codigo 2: no inventa
 una herramienta alternativa. Firma con SHA-256 y, si se indica, usa un
 servidor de timestamp RFC 3161.

 La password se pasa en la linea de comandos: cualquier proceso del equipo
 puede verla mientras firma.

.EXAMPLE
.\scripts\sign.ps1 -Exe .\dist\mi.exe -Pfx .\cert.pfx -Password secreto
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Exe,

    [Parameter(Mandatory = $true)]
    [string]$Pfx,

    [string]$Password,

    [string]$Timestamp = 'http://timestamp.digicert.com'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Find-SignTool {
    $command = Get-Command -Name 'signtool.exe' -ErrorAction SilentlyContinue
    if ($command) {
        return $command.Path
    }

    $roots = @()
    $programFiles = [Environment]::GetEnvironmentVariable('ProgramFiles')
    $programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    if ($programFiles) {
        $roots += $programFiles
    }
    if ($programFilesX86 -and $programFilesX86 -ne $programFiles) {
        $roots += $programFilesX86
    }

    foreach ($root in $roots) {
        $patterns = @(
            (Join-Path $root 'Windows Kits\*\bin\*\signtool.exe'),
            (Join-Path $root 'Microsoft SDKs\Windows\*\Bin\signtool.exe')
        )
        foreach ($pattern in $patterns) {
            $found = @(Get-ChildItem -Path $pattern -ErrorAction SilentlyContinue | Where-Object { -not $_.PSIsContainer })
            if ($found.Count -gt 0) {
                return $found[0].FullName
            }
        }
    }
    return $null
}

$tool = Find-SignTool
if (-not $tool) {
    Write-Host '[sign] No se encontro signtool.exe en el PATH ni en el Windows SDK / Windows Kits.'
    Write-Host '[sign] Instalar el Windows SDK y volver a ejecutar este script.'
    exit 2
}

$exeFull = [System.IO.Path]::GetFullPath($Exe)
$pfxFull = [System.IO.Path]::GetFullPath($Pfx)
if (-not (Test-Path -LiteralPath $exeFull -PathType Leaf)) {
    throw ('No se encontro el exe: ' + $exeFull)
}
if (-not (Test-Path -LiteralPath $pfxFull -PathType Leaf)) {
    throw ('No se encontro el PFX: ' + $pfxFull)
}

$signArgs = @('sign', '/f', $pfxFull, '/fd', 'sha256')
if ($Password) {
    $signArgs += @('/p', $Password)
}
if ($Timestamp) {
    $signArgs += @('/tr', $Timestamp, '/td', 'sha256')
}
$signArgs += $exeFull

Write-Host ('[sign] Usando: ' + $tool)
# Con ErrorActionPreference=Stop, stderr nativo se convierte en error terminante.
$previous = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    & $tool @signArgs
    $code = $LASTEXITCODE
}
finally {
    $ErrorActionPreference = $previous
}
if ($code -ne 0) {
    Write-Host ('[sign] signtool.exe fallo con codigo ' + $code)
    exit $code
}
Write-Host ('[sign] Firmado: ' + $exeFull)
