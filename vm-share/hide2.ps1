Add-Type -Namespace H2 -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);'
$r = [IntPtr]197024
if ([H2.W]::IsWindow($r)) { [H2.W]::ShowWindow($r, 6) | Out-Null; Write-Output "rune minimizado por hwnd" } else { Write-Output "hwnd invalido" }
$p = Get-Process controlgym2 -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if ($p -ne $null) { [H2.W]::ShowWindow([IntPtr]$p.MainWindowHandle, 9) | Out-Null; [H2.W]::SetForegroundWindow([IntPtr]$p.MainWindowHandle) | Out-Null; Write-Output ("app foco " + $p.MainWindowHandle) }
