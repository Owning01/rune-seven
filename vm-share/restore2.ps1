Add-Type -Namespace R2 -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd); [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);'
$h = [IntPtr]459160
if (-not [R2.W]::IsWindow($h)) { Write-Output "invalido"; exit 1 }
[R2.W]::ShowWindow($h, 9) | Out-Null
[R2.W]::MoveWindow($h, 40, 40, 1103, 643, $true) | Out-Null
Start-Sleep -Milliseconds 500
[R2.W]::MoveWindow($h, 40, 40, 1100, 640, $true) | Out-Null
[R2.W]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 500
Write-Output "resize ok"
