Add-Type -Namespace TF -Name W -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
'@
$h = [IntPtr]524698
if (-not [TF.W]::IsWindow($h)) { Write-Output "invalido"; exit 1 }
[TF.W]::MoveWindow($h, 40, 40, 1100, 640, $true) | Out-Null
Start-Sleep -Seconds 1
[TF.W]::ShowWindow($h, 6) | Out-Null
Start-Sleep -Seconds 2
[TF.W]::ShowWindow($h, 9) | Out-Null
[TF.W]::SetForegroundWindow($h) | Out-Null
Write-Output "min-restore sin resize"
