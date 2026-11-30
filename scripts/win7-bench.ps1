<#
.SYNOPSIS
Mide arranque, RAM y CPU en reposo de una app dentro de CajaRapida-Win7.

.DESCRIPTION
Copia el exe al compartido, lo lanza dentro de la VM y mide: tiempo hasta que la ventana es
visible, RSS y memoria privada a los 4 s, handles e hilos, y el CPU consumido en 10 s de reposo.
Es la forma de comprobar que una app no gasta recursos en una PC de 2010 sin mirar el
Administrador de tareas a ojo.

Requiere el agente win7-guest-mcp corriendo en la VM (install.bat del compartido).

.EXAMPLE
.\scripts\win7-bench.ps1
.\scripts\win7-bench.ps1 -Package salon
.\scripts\win7-bench.ps1 -Exe .\dist\salon\salon.exe -Name salon
#>
[CmdletBinding()]
param(
    [string]$Package = 'win7-verify',
    [string]$Exe,
    [string]$Name
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$share = Join-Path $Repo 'vm-share'
# El nombre que manda es el del archivo, no -Package: reusar el nombre de otra app hizo que
# la copia cayera sobre un exe en ejecucion, fallara y se midiera la app vieja.
if (-not $Exe) { $Exe = Join-Path $Repo "target\release\$Package.exe" }
$leaf = [System.IO.Path]::GetFileNameWithoutExtension($Exe)
if (-not $Name) { $Name = $leaf }
if (-not (Test-Path -LiteralPath $Exe)) { throw "No existe el exe: $Exe" }

$mcp = Join-Path $PSScriptRoot 'win7_mcp.py'
$health = & python $mcp health 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw ("El agente de la VM no responde. Corré install.bat del compartido." + [Environment]::NewLine + $health) }

New-Item -ItemType Directory -Path $share -Force | Out-Null
Copy-Item -LiteralPath $Exe -Destination (Join-Path $share "$leaf.exe") -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'guest\bench-app.ps1') -Destination (Join-Path $share 'bench-app.ps1') -Force

$argsFile = Join-Path ([System.IO.Path]::GetTempPath()) 'runew7-bench.json'
$json = @{ command = "powershell -ExecutionPolicy Bypass -File \\VBOXSVR\runew7_share\bench-app.ps1 -Source \\VBOXSVR\runew7_share\$leaf.exe -Dest C:\runew7\$leaf.exe -Name $Name" } | ConvertTo-Json -Compress
[System.IO.File]::WriteAllText($argsFile, $json, [System.Text.UTF8Encoding]::new($false))

$raw = & python $mcp exec --args-file $argsFile --timeout 120 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw ("La medición falló: " + [Environment]::NewLine + $raw) }
$payload = $raw | ConvertFrom-Json
$text = [string]$payload.stdout
Write-Host "[win7-bench] $Name" -ForegroundColor Cyan
foreach ($line in ($text -split "\r?\n")) {
    if ($line -match '^([a-z_]+)=(.+)$') {
        Write-Host ("  {0,-16} {1}" -f $Matches[1], $Matches[2])
    }
}
