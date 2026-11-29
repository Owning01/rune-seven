Add-Type -Namespace H -Name W -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t); [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);'
$r = [H.W]::FindWindow($null, "Rune Win7 Verify")
if ($r -ne [IntPtr]::Zero) { [H.W]::ShowWindow($r, 6) | Out-Null; Write-Output "rune minimizado" } else { Write-Output "rune no encontrado" }
$p = Get-Process controlgym2 -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if ($p -ne $null) { [H.W]::ShowWindow([IntPtr]$p.MainWindowHandle, 9) | Out-Null; [H.W]::SetForegroundWindow([IntPtr]$p.MainWindowHandle) | Out-Null; Write-Output ("app foco " + $p.MainWindowHandle) }
