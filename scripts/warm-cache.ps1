<#
.SYNOPSIS
Compila una vez las dependencias de Rune en los dos perfiles que usa el flujo.

.DESCRIPTION
La primera app de cada perfil paga la compilación de `rune`, `rune-soft`, `rune-kit` y
`rune-win7-build` (6 min en release, 2 min en win7-fast). Este script la paga una vez, sin
app, para que la primera app real sólo enlace.

Corrélo después de `git pull` o de tocar `crates/`. Es idempotente: si el caché sirve, termina
en segundos.

.EXAMPLE
.\scripts\warm-cache.ps1
.\scripts\warm-cache.ps1 -Profile win7-fast
#>
[CmdletBinding()]
param(
    [ValidateSet('win7-fast', 'release', 'both')]
    [string]$Profile = 'both'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $Repo 'target'
Push-Location $Repo
try {
    $profiles = if ($Profile -eq 'both') { @('win7-fast', 'release') } else { @($Profile) }
    foreach ($name in $profiles) {
        $clock = [System.Diagnostics.Stopwatch]::StartNew()
        Write-Host "[warm-cache] $name ..." -ForegroundColor Cyan
        & cargo build --profile $name -p rune -p rune-kit --quiet
        if ($LASTEXITCODE -ne 0) { throw "cargo build --profile $name falló ($LASTEXITCODE)." }
        $clock.Stop()
        Write-Host ("[warm-cache] {0} listo en {1:N0} s" -f $name, $clock.Elapsed.TotalSeconds) -ForegroundColor Green
    }
}
finally {
    Pop-Location
}
