<#
.SYNOPSIS
Compila, previsualiza, audita y despliega una app Rune para Windows 7.

.DESCRIPTION
Reutiliza <repo>\target como CARGO_TARGET_DIR, asi crear una app nueva no recompila Rune.
Opciones:
  -Snap <ruta.png>  render headless en 1x; sin -Snap ni -Vm usa <app>\snap\<nombre>.png
  -Scene <nombre>   escena de AppSpec usada con -Snap
  -Tree             escribe tambien <snap>.tree.json con el arbol y los rects
  -Audit            compila y ejecuta win7-audit --require-manifest
  -Vm               build + auditoria + copia a vm-share + launch en CajaRapida-Win7
  -Watch            vigila src\ y repite la accion cuando el hash queda quieto
  -DebounceMs <n>   calma exigida por -Watch en ms (default 400)
  -Lean             compila sin fuentes embebidas (--no-default-features)

.EXAMPLE
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\mi-app-win7.png
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Tree -Audit
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Vm -Watch -DebounceMs 600
.\scripts\dev-win7.ps1 -ManifestPath $env:TEMP\runew7-smoke-app\Cargo.toml -Snap $env:TEMP\snap.png
#>
[CmdletBinding()]
param(
    [string]$Package,

    [string]$ManifestPath,

    [string]$Snap = '',

    [string]$Scene,

    [switch]$Vm,

    [switch]$Tree,

    [switch]$Audit,

    [switch]$Watch,

    [switch]$Lean,

    [ValidateRange(50, 10000)]
    [int]$DebounceMs = 400,

    [ValidateSet('win7-fast', 'dev', 'release')]
    [string]$Profile = 'win7-fast',

    [string]$GuestShare = '\\VBOXSVR\vm-share'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = Split-Path -Parent $PSScriptRoot
$Target = Join-Path $Repo 'target'

# Cache compartida: la primera app compila Rune, las demas reutilizan el target.
$env:CARGO_TARGET_DIR = $Target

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
    if (-not (Test-Path -LiteralPath $full)) {
        throw "No existe el manifiesto: $full"
    }
    $name = (Select-String -LiteralPath $full -Pattern '^\s*name\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    return @{ Manifest = $full; Dir = (Split-Path -Parent $full); Name = $name }
}

# Windows PowerShell 5.1: ErrorActionPreference=Stop convierte cualquier stderr de un
# ejecutable nativo en error terminante. El helper lo neutraliza y devuelve el codigo real.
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

function Invoke-Cargo([string]$dir, [string[]]$arguments) {
    Write-Host "[dev-win7] cargo $($arguments -join ' ')" -ForegroundColor DarkGray
    Push-Location -LiteralPath $dir
    try {
        $code = Invoke-Native 'cargo' $arguments
    }
    finally {
        Pop-Location
    }
    if ($code -ne 0) {
        throw "cargo termino con codigo $code en $dir"
    }
}

# Una ruta de salida absoluta, con su carpeta creada. Una ruta relativa se resuelve
# contra el directorio actual, no contra el de la app.
function Resolve-OutputPath([string]$path, [string]$defaultPath) {
    if (-not $path) {
        $path = $defaultPath
    }
    elseif (-not [System.IO.Path]::IsPathRooted($path)) {
        $path = Join-Path (Get-Location).Path $path
    }
    if ((Test-Path -LiteralPath $path -PathType Container) -or $path.EndsWith('\')) {
        $path = Join-Path $path (Split-Path -Leaf $defaultPath)
    }
    $folder = Split-Path -Parent $path
    if ($folder) {
        New-Item -ItemType Directory -Path $folder -Force | Out-Null
    }
    return [System.IO.Path]::GetFullPath($path)
}

function Get-SourceHash([string]$dir) {
    if (-not (Test-Path -LiteralPath $dir)) {
        return '<sin src>'
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $builder = [System.Text.StringBuilder]::new()
        foreach ($file in (Get-ChildItem -Recurse -File -LiteralPath $dir | Sort-Object FullName)) {
            [void]$builder.Append($file.FullName).Append(':')
            $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
            [void]$builder.Append([Convert]::ToBase64String($sha.ComputeHash($bytes))).Append(';')
        }
        return $builder.ToString()
    }
    finally {
        $sha.Dispose()
    }
}

$app = Resolve-App $Package $ManifestPath
$featureArgs = @()
$fontMode = 'embebidas'
if ($Lean) {
    $featureArgs = @('--no-default-features')
    $fontMode = 'sistema (lean)'
}
$profileDir = $Profile
if ($Profile -eq 'dev') {
    $profileDir = 'debug'
}

Write-Host "[dev-win7] App: $($app.Name)  Perfil: $Profile  Fuentes: $fontMode"
Write-Host "[dev-win7] CARGO_TARGET_DIR: $Target"

$wantSnap = ($Snap -ne '') -or $Tree
if (-not $wantSnap -and -not ($Vm -or $Audit)) {
    $wantSnap = $true
    Write-Host '[dev-win7] Sin -Snap ni -Vm: uso el snapshot por defecto.'
}

if ($wantSnap) {
    $snapName = "$($app.Name).png"
    if ($Scene) {
        $snapName = "$($app.Name)-$Scene.png"
    }
    $snapPath = Resolve-OutputPath $Snap (Join-Path (Join-Path $app.Dir 'snap') $snapName)
    $treePath = [System.IO.Path]::ChangeExtension($snapPath, '.tree.json')
    $cargoArgs = @('run', '--profile', $Profile) + $featureArgs + @('--', '--snap', $snapPath, '--scale', '1')
    if ($Tree) {
        $cargoArgs += @('--tree', $treePath)
    }
    if ($Scene) {
        $cargoArgs += @('--scene', $Scene)
    }
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    Invoke-Cargo $app.Dir $cargoArgs
    Write-Host "[dev-win7] compilacion + snapshot: $($clock.ElapsedMilliseconds) ms"
    if (-not (Test-Path -LiteralPath $snapPath)) {
        throw "No se genero el snap: $snapPath"
    }
    $kb = [math]::Round((Get-Item -LiteralPath $snapPath).Length / 1KB, 1)
    Write-Host "[dev-win7] Snap: $snapPath ($kb KB)" -ForegroundColor Green
    if ($Tree) {
        if (-not (Test-Path -LiteralPath $treePath)) {
            throw "No se genero el arbol: $treePath"
        }
        Write-Host "[dev-win7] Tree: $treePath" -ForegroundColor Green
    }
}

$exePath = $null
if ($Vm -or $Audit) {
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    Invoke-Cargo $app.Dir (@('build', '--profile', $Profile) + $featureArgs)
    Write-Host "[dev-win7] compilacion: $($clock.ElapsedMilliseconds) ms"
    $exePath = Join-Path $Target "$profileDir\$($app.Name).exe"
    if (-not (Test-Path -LiteralPath $exePath)) {
        throw "No se encontro el exe compilado para $($app.Name): $exePath"
    }

    Push-Location -LiteralPath $Repo
    try {
        $auditCode = Invoke-Native 'cargo' @('run', '-q', '-p', 'win7-audit', '--', $exePath, '--require-manifest')
    }
    finally {
        Pop-Location
    }
    if ($auditCode -ne 0) {
        throw "win7-audit FAIL ($auditCode). No se despliega ni se entrega."
    }
    Write-Host '[dev-win7] win7-audit PASS' -ForegroundColor Green
}

if ($Vm) {
    $shareDir = Join-Path $Repo 'vm-share'
    New-Item -ItemType Directory -Path $shareDir -Force | Out-Null
    $shared = Join-Path $shareDir "$($app.Name).exe"
    Copy-Item -LiteralPath $exePath -Destination $shared -Force
    Write-Host "[dev-win7] Desplegado en el compartido: $shared"

    $mcp = Join-Path $PSScriptRoot 'win7_mcp.py'
    if ((Invoke-Native 'python' @($mcp, 'health')) -ne 0) {
        throw "No responde win7-guest-mcp en CajaRapida-Win7 (127.0.0.1:18765)."
    }

    $guestCmd = 'copy /Y "' + $GuestShare + '\' + $app.Name + '.exe" "%TEMP%\' + $app.Name + '.exe" && start "" "%TEMP%\' + $app.Name + '.exe"'
    $jsonArgs = @{ command = $guestCmd } | ConvertTo-Json -Compress
    if ((Invoke-Native 'python' @($mcp, 'exec', $jsonArgs)) -ne 0) {
        throw "No se pudo lanzar $($app.Name) dentro de la VM."
    }

    Start-Sleep -Milliseconds 1200
    $capDir = Join-Path $app.Dir 'snap'
    New-Item -ItemType Directory -Path $capDir -Force | Out-Null
    $capture = Join-Path $capDir "$($app.Name)-vm.png"
    if ((Invoke-Native 'python' @($mcp, 'screenshot', '--out', $capture)) -ne 0) {
        throw "No se pudo capturar la pantalla de la VM."
    }
    [void](Invoke-Native 'python' @($mcp, 'windows'))
    Write-Host "[dev-win7] Captura VM: $capture" -ForegroundColor Green
}

if ($Watch) {
    $forward = @{}
    foreach ($key in $PSBoundParameters.Keys) {
        if ($key -ne 'Watch') {
            $forward[$key] = $PSBoundParameters[$key]
        }
    }
    $watchDir = Join-Path $app.Dir 'src'
    $pollMs = 200
    $before = Get-SourceHash $watchDir
    Write-Host "[dev-win7] Vigilando $watchDir (poll $pollMs ms, debounce $DebounceMs ms; Ctrl+C para salir)."
    while ($true) {
        Start-Sleep -Milliseconds $pollMs
        $now = Get-SourceHash $watchDir
        if ($now -ne $before) {
            # Esperamos a que el editor deje de escribir: solo reaccionamos al hash estable.
            $stable = $now
            do {
                Start-Sleep -Milliseconds $DebounceMs
                $stable = Get-SourceHash $watchDir
                if ($stable -eq $now) {
                    break
                }
                $now = $stable
            }
            while ($true)
            $before = $stable
            Write-Host '[dev-win7] Cambio detectado; repitiendo...' -ForegroundColor Yellow
            $clock = [System.Diagnostics.Stopwatch]::StartNew()
            & $PSCommandPath @forward
            Write-Host "[dev-win7] iteracion: $($clock.ElapsedMilliseconds) ms"
        }
    }
}
