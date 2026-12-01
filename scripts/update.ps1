<#
.SYNOPSIS
Descarga un zip, verifica su SHA-256 y reemplaza la app sin dejar una instalacion rota.

.DESCRIPTION
Descarga a %TEMP%, comprueba el hash antes de tocar la app y extrae a un
directorio temporal. Copia el exe nuevo como .new, renombra el viejo a .old,
mueve el nuevo a su lugar y programa la borradura de .old para el proximo
arranque con MoveFileEx. Si el sistema no permite programarla, el siguiente
update borra el .old pendiente. Si falla el movimiento del exe nuevo,
restaura el viejo.

-Url acepta una URL http/https o la ruta a un zip local. El hash se compara
antes de extraer: si no coincide, la app queda intacta y el codigo es 1.

.EXAMPLE
.\scripts\update.ps1 -Url https://ejemplo/app.zip -Sha256 abc... -AppDir C:\Apps\MiApp -Exe mi.exe -Restart
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Url,

    [Parameter(Mandatory = $true)]
    [string]$Sha256,

    [string]$AppDir,

    [string]$Exe,

    [switch]$Restart,

    # Proceso que tiene que terminar antes de reemplazar el exe. Lo pasa apply_and_exit
    # con su propio PID: Windows no deja mover un exe en ejecucion y lanzar el nuevo sin
    # cerrar el viejo deja dos copias abiertas.
    [int]$WaitPid = 0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-Sha256File([string]$path) {
    $stream = [System.IO.File]::OpenRead($path)
    try {
        $sha = [System.Security.Cryptography.SHA256]::Create()
        try {
            return ([System.BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
        }
        finally {
            $sha.Dispose()
        }
    }
    finally {
        $stream.Dispose()
    }
}

function Get-ZipEntryExe([string]$root, [string]$wanted) {
    if ($wanted) {
        $direct = Join-Path $root $wanted
        if (Test-Path -LiteralPath $direct -PathType Leaf) {
            return $direct
        }
        # No usar $matches: es una variable automatica de PowerShell y un -match cercano la pisaria.
        $found = @(Get-ChildItem -LiteralPath $root -Recurse -Filter $wanted | Where-Object { -not $_.PSIsContainer })
        if ($found.Count -eq 0) {
            throw ("No se encontro " + $wanted + " dentro del zip.")
        }
        if ($found.Count -gt 1) {
            throw ("Hay " + $found.Count + " archivos llamados " + $wanted + " en el zip.")
        }
        return $found[0].FullName
    }
    $exes = @(Get-ChildItem -LiteralPath $root -Recurse -Filter '*.exe' | Where-Object { -not $_.PSIsContainer })
    if ($exes.Count -eq 0) {
        throw 'El zip no contiene ningun exe. Pasar -Exe para indicarlo.'
    }
    if ($exes.Count -gt 1) {
        throw ('El zip contiene ' + $exes.Count + ' exes. Pasar -Exe para elegir uno.')
    }
    return $exes[0].FullName
}

function Schedule-DeleteOnReboot([string]$path) {
    $source = @'
using System;
using System.Runtime.InteropServices;
public static class RuneUpdateNative
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern bool MoveFileEx(string existing, string target, uint flags);
}
'@
    try {
        if (-not ('RuneUpdateNative' -as [type])) {
            Add-Type -TypeDefinition $source -ErrorAction Stop
        }
        # MOVEFILE_DELAY_UNTIL_REBOOT = 0x4; con target nulo borra el archivo.
        $ok = [RuneUpdateNative]::MoveFileEx($path, $null, 0x00000004)
        if (-not $ok) {
            $errorCode = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
            Write-Warning ('No se pudo programar la borradura de ' + $path + ' (codigo ' + $errorCode + '). Borrarlo manualmente.')
        }
    }
    catch {
        Write-Warning ('No se pudo programar la borradura de ' + $path + ': ' + $_.Exception.Message)
    }
}

$expected = ($Sha256 -replace '\s', '').ToLowerInvariant()
if ($expected -notmatch '^[0-9a-f]{64}$') {
    throw 'El SHA-256 debe tener 64 caracteres hexadecimales.'
}

$scriptDir = Split-Path -Parent $script:MyInvocation.MyCommand.Path
if (-not $AppDir) {
    $AppDir = $scriptDir
}
$appFull = [System.IO.Path]::GetFullPath($AppDir)
if (-not (Test-Path -LiteralPath $appFull -PathType Container)) {
    throw ('No existe el directorio de la app: ' + $appFull)
}

# Si una corrida anterior dejo un .old, se borra ahora que no esta en uso.
$stale = @(Get-ChildItem -LiteralPath $appFull -Filter '*.exe.old' | Where-Object { -not $_.PSIsContainer })
foreach ($item in $stale) {
    try {
        Remove-Item -LiteralPath $item.FullName -Force
    }
    catch {
        Write-Warning ('No se pudo borrar el residuo ' + $item.FullName)
    }
}

$tmp = [System.IO.Path]::GetTempPath()
if ($WaitPid -gt 0) {
    try {
        $running = [System.Diagnostics.Process]::GetProcessById($WaitPid)
        if (-not $running.WaitForExit(60000)) {
            Write-Host ('[update] El proceso ' + $WaitPid + ' no cerro en 60 s; se intenta igual.')
        }
    }
    catch {
        # Ya no existe: es lo normal cuando la app se cerro al recibir el Ok.
    }
    Start-Sleep -Milliseconds 400
}

$stamp = [guid]::NewGuid().ToString('N')
$zipPath = Join-Path $tmp ('rune-update-download-' + $stamp + '.zip')
$extractDir = Join-Path $tmp ('rune-update-' + $stamp)
$newPath = $null
$restored = $false
$code = 0

try {
    if (Test-Path -LiteralPath $Url -PathType Leaf) {
        Copy-Item -LiteralPath $Url -Destination $zipPath -Force
        # Rune deja el zip verificado en %TEMP% para pasarlo por -Url. Ya esta copiado:
        # borrarlo evita que cada actualizacion deje hasta 64 MB en la carpeta temporal.
        if ((Split-Path -Leaf $Url) -like 'rune-update-apply-*.zip') {
            Remove-Item -LiteralPath $Url -Force -ErrorAction SilentlyContinue
        }
    }
    else {
        # WebClient funciona tambien en PowerShell 2.0 (Invoke-WebRequest no).
        $client = New-Object System.Net.WebClient
        try {
            $client.DownloadFile($Url, $zipPath)
        }
        finally {
            $client.Dispose()
        }
    }

    $actual = Get-Sha256File $zipPath
    if ($actual -ne $expected) {
        throw ('HASH-NO-COINCIDE: esperado ' + $expected + ', obtenido ' + $actual + '. La instalacion no se modifico.')
    }

    New-Item -ItemType Directory -Path $extractDir -Force | Out-Null
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::ExtractToDirectory($zipPath, $extractDir)

    $newExe = Get-ZipEntryExe $extractDir $Exe
    $target = Join-Path $appFull (Split-Path -Leaf $newExe)
    $newPath = $target + '.new'
    $oldPath = $target + '.old'

    Copy-Item -LiteralPath $newExe -Destination $newPath -Force
    try {
        if (Test-Path -LiteralPath $oldPath) {
            Remove-Item -LiteralPath $oldPath -Force
        }
        if (Test-Path -LiteralPath $target) {
            Move-Item -LiteralPath $target -Destination $oldPath -Force
        }
        Move-Item -LiteralPath $newPath -Destination $target -Force
    }
    catch {
        if ((Test-Path -LiteralPath $oldPath) -and (-not (Test-Path -LiteralPath $target))) {
            Move-Item -LiteralPath $oldPath -Destination $target -Force
            $restored = $true
        }
        throw
    }

    if (Test-Path -LiteralPath $oldPath) {
        Schedule-DeleteOnReboot $oldPath
    }
    Write-Host ('[update] Actualizado: ' + $target)
    if ($Restart) {
        Start-Process -FilePath $target -WorkingDirectory $appFull
        Write-Host '[update] App relanzada.'
    }
}
catch {
    $message = $_.Exception.Message
    if ($message.StartsWith('HASH-NO-COINCIDE:')) {
        Write-Host ('[update] ' + $message)
    }
    else {
        Write-Host ('[update] Error: ' + $message)
    }
    if ($restored) {
        Write-Host '[update] Se restauro el exe anterior.'
    }
    $code = 1
}
finally {
    foreach ($path in @($zipPath, $extractDir, $newPath)) {
        if ($path -and (Test-Path -LiteralPath $path)) {
            try {
                Remove-Item -LiteralPath $path -Recurse -Force
            }
            catch {
                Write-Warning ('No se pudo limpiar ' + $path)
            }
        }
    }
}

exit $code
