param([string]$Source, [string]$Dest, [string]$Name)
# Mide arranque, RAM y CPU en reposo de un exe dentro de CajaRapida-Win7.
# PowerShell 2.0: sin -shl, sin clases modernas, sin ConvertFrom-Json.
$p = Get-Process $Name -ErrorAction SilentlyContinue
if ($p -ne $null) { Stop-Process -Id $p.Id -Force; Start-Sleep -Milliseconds 800 }
# Borrar antes de copiar: si la copia falla, no queda un exe viejo para medir por error.
if (Test-Path $Dest) { Remove-Item $Dest -Force -ErrorAction SilentlyContinue }
Copy-Item $Source $Dest -Force -ErrorAction SilentlyContinue
if (-not (Test-Path $Dest)) { Write-Output "copy_fallo=1"; exit 1 }
$clock = [System.Diagnostics.Stopwatch]::StartNew()
$proc = Start-Process -FilePath $Dest -PassThru
$visible = $false
while ($clock.Elapsed.TotalMilliseconds -lt 30000) {
    $q = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($q -ne $null -and $q.MainWindowHandle -ne [IntPtr]::Zero) { $visible = $true; break }
    Start-Sleep -Milliseconds 10
}
$clock.Stop()
Write-Output ("arranque_ms=" + [int]$clock.Elapsed.TotalMilliseconds)
if (-not $visible) { Write-Output "sin_ventana=1" }
Start-Sleep -Seconds 4
$q = Get-Process -Id $proc.Id
$q.Refresh()
Write-Output ("rss_mb=" + [math]::Round($q.WorkingSet64/1MB, 1))
Write-Output ("privado_mb=" + [math]::Round($q.PrivateMemorySize64/1MB, 1))
Write-Output ("handles=" + $q.HandleCount + " hilos=" + $q.Threads.Count)
$c1 = $q.TotalProcessorTime.TotalMilliseconds
Start-Sleep -Seconds 10
$q.Refresh()
$c2 = $q.TotalProcessorTime.TotalMilliseconds
Write-Output ("cpu_reposo_pct=" + [math]::Round(($c2 - $c1) / 100.0, 2))
