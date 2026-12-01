<#
.SYNOPSIS
    Emite una licencia firmada para un cliente.

.DESCRIPTION
    Escribe un archivo de licencia con el formato que lee Rune:

        <usuario>
        <maquina>
        <vencimiento en segundos Unix>
        <edicion>
        ---
        <firma HMAC-SHA256 en hexadecimal minuscula>

    La firma cubre las cuatro lineas del payload con el secreto del vendedor. Sin
    ese secreto el cliente no puede cambiar el vencimiento ni el equipo.

    machine_id: SHA-256 de "COMPUTERNAME:serial del volumen del sistema", primeros
    12 caracteres hexadecimales. El serial es el mismo que devuelve
    GetVolumeInformation para la unidad de Windows. Si el cliente reformatea
    Windows, el serial del volumen cambia y el machine_id tambien: hay que pedirle
    el nuevo identificador y emitir otra licencia.

.PARAMETER User
    Nombre del cliente, tal como queda firmado en la licencia.

.PARAMETER Machine
    machine_id del equipo del cliente. Si se omite, el script imprime el machine_id
    de ESTE equipo y no emite nada; asi el vendedor sabe que pedirle al cliente.

.PARAMETER Days
    Dias de vigencia desde ahora. Acepta negativos para probar el aviso de vencida.

.PARAMETER Edition
    Nombre de la edicion que muestra el aviso. Por defecto "Estudio Rune".

.PARAMETER Secret
    Secreto compartido con la app. Obligatorio; sin el no se puede firmar.

    Pasarlo por variable de entorno RUNE_LICENSE_SECRET o dejarlo vacio para que lo
    pida por teclado: -Secret queda en el historial de PowerShell (PSReadLine guarda
    cada linea) y en el listado de procesos mientras el script corre.

.PARAMETER Out
    Archivo de salida. Por defecto .\licencia.txt.

.PARAMETER Expires
    Segundos Unix exactos de vencimiento. Si se pasa, ignora -Days. Sirve para
    fixtures de prueba y para renovaciones con fecha fija.

.EXAMPLE
    .\scripts\make-license.ps1 -User "Ana" -Days 365 -Secret "s3creto"
    Imprime el machine_id de este equipo y no escribe nada.

.EXAMPLE
    $env:RUNE_LICENSE_SECRET = "s3creto"
    .\scripts\make-license.ps1 -User "Ana" -Machine "0a1b2c3d4e5f" -Days 365

.EXAMPLE
    .\scripts\make-license.ps1 -User "Demo" -Machine "demo-machine" -Expires 2000000000 -Secret "demo-secret" -Out "licencia-demo.txt"
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$User,

    [string]$Machine,

    [int]$Days = 365,

    [string]$Edition = "Estudio Rune",

    [string]$Secret,

    [string]$Out = "licencia.txt",

    [long]$Expires = 0
)

$ErrorActionPreference = "Stop"
$lf = [string][char]10

if ([string]::IsNullOrWhiteSpace($Secret)) {
    $Secret = [Environment]::GetEnvironmentVariable("RUNE_LICENSE_SECRET")
}
if ([string]::IsNullOrWhiteSpace($Secret)) {
    $secure = Read-Host -AsSecureString "Secreto de firma"
    if ($null -ne $secure -and $secure.Length -gt 0) {
        $bstr = [System.Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
        try {
            $Secret = [System.Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
        }
        finally {
            [System.Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
        }
    }
}
if ([string]::IsNullOrWhiteSpace($Secret)) {
    [Console]::Error.WriteLine("ERROR: falta el secreto. Sin el no se puede firmar la licencia.")
    [Console]::Error.WriteLine('Uso: $env:RUNE_LICENSE_SECRET = "<secreto>"; .\scripts\make-license.ps1 -User "Ana" -Machine "<machine_id>" -Days 365')
    exit 2
}

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RuneVolumeInfo
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool GetVolumeInformation(
        string rootPathName,
        StringBuilder volumeNameBuffer,
        int volumeNameSize,
        out uint volumeSerialNumber,
        out uint maximumComponentLength,
        out uint fileSystemFlags,
        StringBuilder fileSystemNameBuffer,
        int fileSystemNameSize);
}
"@ -ErrorAction Stop

function Get-SystemVolumeSerial {
    $windows = [Environment]::GetEnvironmentVariable("SystemRoot")
    if ([string]::IsNullOrWhiteSpace($windows) -or $windows.Length -lt 2 -or $windows[1] -ne ':') {
        return $null
    }
    $root = $windows.Substring(0, 2) + "\"
    $volumeName = New-Object System.Text.StringBuilder 256
    $fileSystemName = New-Object System.Text.StringBuilder 256
    $serial = [uint32]0
    $maxComponent = [uint32]0
    $flags = [uint32]0
    $ok = [RuneVolumeInfo]::GetVolumeInformation(
        $root,
        $volumeName,
        $volumeName.Capacity,
        [ref]$serial,
        [ref]$maxComponent,
        [ref]$flags,
        $fileSystemName,
        $fileSystemName.Capacity
    )
    if (-not $ok) {
        return $null
    }
    return [uint32]$serial
}

function Get-MachineId {
    $name = $env:COMPUTERNAME
    if ($null -eq $name) {
        $name = ""
    }
    $serial = Get-SystemVolumeSerial
    $source = $name
    if ($null -ne $serial) {
        if ($source.Length -gt 0) {
            $source = $source + ":"
        }
        $source = $source + $serial.ToString([Globalization.CultureInfo]::InvariantCulture)
    }
    if ($source.Length -eq 0) {
        return ""
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($source))
    }
    finally {
        $sha.Dispose()
    }
    $hex = -join ($bytes | ForEach-Object { $_.ToString("x2", [Globalization.CultureInfo]::InvariantCulture) })
    return $hex.Substring(0, 12)
}

if ([string]::IsNullOrWhiteSpace($User)) {
    [Console]::Error.WriteLine("ERROR: -User no puede quedar vacio.")
    exit 1
}
$User = $User.Trim()

if ([string]::IsNullOrWhiteSpace($Machine)) {
    $actual = Get-MachineId
    if ([string]::IsNullOrEmpty($actual)) {
        [Console]::Error.WriteLine("ERROR: no se pudo calcular el machine_id de este equipo.")
        exit 1
    }
    Write-Host "machine_id de este equipo: $actual"
    Write-Host ""
    Write-Host "Pedile al cliente el machine_id de SU equipo y volve a correr:"
    Write-Host "  .\scripts\make-license.ps1 -User ""$User"" -Machine ""$actual"" -Days $Days -Secret ""<secreto>"""
    Write-Host ""
    Write-Host "Si el cliente reformatea Windows, el serial del volumen cambia y el machine_id tambien."
    exit 0
}
$Machine = $Machine.Trim()

if (-not [string]::IsNullOrWhiteSpace($Edition)) {
    $Edition = $Edition.Trim()
}
if ([string]::IsNullOrWhiteSpace($Edition)) {
    $Edition = "Rune"
}

foreach ($value in @($User, $Machine, $Edition)) {
    if ($value.IndexOfAny([char[]]@([char]13, [char]10)) -ge 0) {
        [Console]::Error.WriteLine("ERROR: usuario, equipo y edicion van en una linea cada uno; no admiten saltos de linea.")
        exit 1
    }
}

if ($PSBoundParameters.ContainsKey("Expires")) {
    $expires = $Expires
}
else {
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $expires = $now + ([long]$Days * 86400)
}

$payload = @($User, $Machine, $expires, $Edition) -join $lf
# ::new invoca el constructor real. [HMACSHA256]::Create() resuelve el Create heredado
# de HMAC, que en Windows PowerShell devuelve un HMACSHA1 y firma 20 bytes en vez de 32.
$hmac = [System.Security.Cryptography.HMACSHA256]::new([System.Text.Encoding]::UTF8.GetBytes($Secret))
try {
    $hash = $hmac.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($payload))
}
finally {
    $hmac.Dispose()
}
$signature = -join ($hash | ForEach-Object { $_.ToString("x2", [Globalization.CultureInfo]::InvariantCulture) })
$content = @($payload, "---", $signature) -join $lf

$fullPath = [System.IO.Path]::GetFullPath($Out)
$directory = [System.IO.Path]::GetDirectoryName($fullPath)
if (-not [string]::IsNullOrEmpty($directory)) {
    [System.IO.Directory]::CreateDirectory($directory) | Out-Null
}
$utf8 = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($fullPath, $content, $utf8)

$epoch = [DateTimeOffset]::Parse("1970-01-01T00:00:00Z", [Globalization.CultureInfo]::InvariantCulture)
$when = $epoch.AddSeconds([double]$expires).UtcDateTime.ToString("yyyy-MM-dd HH:mm", [Globalization.CultureInfo]::InvariantCulture)

Write-Host "Licencia emitida"
Write-Host "  Cliente:  $User"
Write-Host "  Equipo:   $Machine"
Write-Host "  Edicion:  $Edition"
Write-Host "  Vence:    $expires ($when UTC)"
Write-Host "  Archivo:  $fullPath"
Write-Host "  Firma:    $signature"
exit 0
