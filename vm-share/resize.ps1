Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);'
$p = Get-Process controlgym2 -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if ($p -eq $null) { Write-Output "sin ventana"; exit 1 }
[W.U]::MoveWindow([IntPtr]$p.MainWindowHandle, 60, 60, 1100, 640, $true) | Out-Null
Start-Sleep -Milliseconds 500
Write-Output ("movida " + $p.MainWindowHandle)
