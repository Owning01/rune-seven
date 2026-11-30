<#
.SYNOPSIS
Compara los PNG de --snap contra una referencia y falla con el pixel exacto de la primera diferencia.

.DESCRIPTION
Genera cada escena con win7-verify.exe --snap en el TEMP, la compara pixel a pixel con
System.Drawing contra tests/golden/<escena>.png y falla si supera la tolerancia.
Tolerancia = porcentaje de pixels distintos permitido (0.1 por defecto).
Con -Update copia los generados a tests/golden/ con el nombre de la escena.

Los nombres win7 y win7-dark son alias: en el ejecutable las escenas se llaman
gallery y gallery-dark. El script verifica los nombres reales en
examples/win7-verify/src/main.rs antes de generar nada.

.EXAMPLE
.\scripts\golden.ps1 -Update
.\scripts\golden.ps1
.\scripts\golden.ps1 -Scenes modern,modern-dark -Tolerance 0.05
#>
[CmdletBinding()]
param(
    [string[]]$Scenes,
    [double]$Tolerance = 0.1,
    [string]$Dir = 'tests/golden',
    [switch]$Update,
    [string]$Exe
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$Repo = Split-Path -Parent $PSScriptRoot
if ([System.IO.Path]::IsPathRooted($Dir)) {
    $dirFull = $Dir
}
else {
    $dirFull = Join-Path $Repo $Dir
}

# win7-verify.exe es de subsistema Windows: & no siempre define LASTEXITCODE.
# Start-Process -Wait -PassThru da el codigo real y espera al proceso.
function Invoke-Native([string]$exe, [string[]]$arguments) {
    $quoted = @($arguments | ForEach-Object { '"' + $_ + '"' })
    $process = Start-Process -FilePath $exe -ArgumentList $quoted -Wait -PassThru -NoNewWindow
    return $process.ExitCode
}

function Resolve-Exe([string]$path) {
    if ($path) {
        return (Resolve-Path -LiteralPath $path -ErrorAction Stop).Path
    }
    $roots = @()
    if ($env:CARGO_TARGET_DIR) {
        $roots += $env:CARGO_TARGET_DIR
    }
    else {
        $roots += (Join-Path $Repo 'target')
    }
    foreach ($root in $roots) {
        foreach ($profile in @('debug', 'release')) {
            $candidate = Join-Path $root (Join-Path $profile 'win7-verify.exe')
            if (Test-Path -LiteralPath $candidate) {
                return $candidate
            }
        }
    }
    $found = Get-Command win7-verify.exe -ErrorAction SilentlyContinue
    if ($found) {
        return $found.Source
    }
    throw 'No se encontro win7-verify.exe. Compilalo con: cargo build -p win7-verify'
}

$sourcePath = Join-Path $Repo 'examples\win7-verify\src\main.rs'
if (-not (Test-Path -LiteralPath $sourcePath)) {
    throw "No se encontro $sourcePath"
}
$source = [System.IO.File]::ReadAllText($sourcePath)
$start = $source.IndexOf('static SCENES')
$end = $source.IndexOf('];', $start)
if ($start -lt 0 -or $end -lt 0) {
    throw 'No se pudo leer la lista SCENES de main.rs'
}
$block = $source.Substring($start, $end - $start)
$available = @([regex]::Matches($block, '"([A-Za-z0-9_-]+)"') | ForEach-Object { $_.Groups[1].Value })

# Alias pedidos -> nombres reales de SCENES.
$aliases = [ordered]@{
    'modern'            = 'modern'
    'modern-dark'       = 'modern-dark'
    'modern-controls'   = 'modern-controls'
    'modern-typography' = 'modern-typography'
    'modern-settings'   = 'modern-settings'
    'win7'              = 'gallery'
    'win7-dark'         = 'gallery-dark'
}
if ($Scenes) {
    $requested = @($Scenes)
}
else {
    $requested = @($aliases.Keys)
}
foreach ($scene in $requested) {
    if (-not $aliases.Contains($scene)) {
        throw "Escena desconocida '$scene'. Las conocidas son: $($aliases.Keys -join ', ')"
    }
    $actual = $aliases[$scene]
    if ($available -notcontains $actual) {
        throw "La escena '$actual' (alias '$scene') no existe en main.rs. Escenas: $($available -join ', ')"
    }
}

$compareType = 'GoldenPixelCompare' -as [type]
if (-not $compareType) {
    $sharp = @'
using System;
using System.Drawing;
using System.Drawing.Imaging;

public static class GoldenPixelCompare {
    // Devuelve [distintos, primeraX, primeraY, ancho, alto]. Si el tamano difiere,
    // devuelve [-1, anchoA, anchoB, altoA, altoB].
    public static int[] Compare(string aPath, string bPath) {
        using (Bitmap a = new Bitmap(aPath))
        using (Bitmap b = new Bitmap(bPath)) {
            if (a.Width != b.Width || a.Height != b.Height) {
                return new int[] { -1, a.Width, b.Width, a.Height, b.Height };
            }
            Rectangle rect = new Rectangle(0, 0, a.Width, a.Height);
            using (Bitmap a32 = a.Clone(rect, PixelFormat.Format32bppArgb))
            using (Bitmap b32 = b.Clone(rect, PixelFormat.Format32bppArgb)) {
                int count = 0;
                int firstX = -1;
                int firstY = -1;
                for (int y = 0; y < a.Height; y++) {
                    for (int x = 0; x < a.Width; x++) {
                        if (a32.GetPixel(x, y).ToArgb() != b32.GetPixel(x, y).ToArgb()) {
                            count++;
                            if (firstX < 0) {
                                firstX = x;
                                firstY = y;
                            }
                        }
                    }
                }
                return new int[] { count, firstX, firstY, a.Width, a.Height };
            }
        }
    }
}
'@
    Add-Type -TypeDefinition $sharp -ReferencedAssemblies 'System.Drawing'
}

$exePath = Resolve-Exe $Exe
New-Item -ItemType Directory -Path $dirFull -Force | Out-Null
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('rune-golden-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp -Force | Out-Null

$failed = 0
try {
    foreach ($scene in $requested) {
        $actual = $aliases[$scene]
        $generated = Join-Path $tmp ($scene + '.png')
        $code = Invoke-Native $exePath @('--snap', $generated, '--scene', $actual, '--scale', '1')
        if ($code -ne 0) {
            throw "win7-verify fallo con codigo $code en la escena $scene"
        }
        if (-not (Test-Path -LiteralPath $generated)) {
            throw "No se genero el PNG de $scene en $generated"
        }

        if ($Update) {
            $destination = Join-Path $dirFull ($scene + '.png')
            Copy-Item -LiteralPath $generated -Destination $destination -Force
            Write-Host ("UPDATE {0}: {1}" -f $scene, $destination)
            continue
        }

        $reference = Join-Path $dirFull ($scene + '.png')
        if (-not (Test-Path -LiteralPath $reference)) {
            Write-Host ("FAIL {0}: falta la referencia {1}" -f $scene, $reference)
            $failed++
            continue
        }
        $result = [GoldenPixelCompare]::Compare($generated, $reference)
        if ($result[0] -lt 0) {
            Write-Host ("FAIL {0}: tamano {1}x{3} contra {2}x{4} de la referencia" -f $scene, $result[1], $result[2], $result[3], $result[4])
            $failed++
            continue
        }
        $pixels = $result[3] * $result[4]
        $percent = 100.0 * $result[0] / $pixels
        if ($percent -le $Tolerance) {
            Write-Host ("OK   {0}: {1} pixels distintos ({2:N4} % <= {3} %)" -f $scene, $result[0], $percent, $Tolerance)
        }
        else {
            Write-Host ("FAIL {0}: {1} pixels distintos ({2:N4} % > {3} %); primera diferencia en x={4}, y={5}" -f $scene, $result[0], $percent, $Tolerance, $result[1], $result[2])
            $failed++
        }
    }
}
finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

if ($Update) {
    Write-Host "[golden] Referencias actualizadas en $dirFull"
    exit 0
}
if ($failed -gt 0) {
    Write-Host "[golden] FALLARON $failed escena(s)."
    exit 1
}
Write-Host "[golden] Las $($requested.Count) escenas estan dentro de la tolerancia."
exit 0
