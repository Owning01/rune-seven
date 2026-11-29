Add-Type -Namespace RR -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint); [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);'
$h = [IntPtr]459160
if (-not [RR.W]::IsWindow($h)) { Write-Output "hwnd invalido"; exit 1 }
[RR.W]::ShowWindow($h, 9) | Out-Null
[RR.W]::SetWindowPos($h, [IntPtr]0, 40, 40, 1100, 640, 0x0040) | Out-Null
[RR.W]::MoveWindow($h, 40, 40, 1100, 640, $true) | Out-Null
[RR.W]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 600
Write-Output ("restaurada " + $h)
