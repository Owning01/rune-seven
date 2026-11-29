Add-Type -Namespace PR -Name W -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
'@
$h = [IntPtr]590232
if (-not [PR.W]::IsWindow($h)) { Write-Output "invalido"; exit 1 }
[PR.W]::ShowWindow($h, 9) | Out-Null
[PR.W]::MoveWindow($h, 40, 40, 1100, 640, $true) | Out-Null
[PR.W]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 500
Write-Output "preparada"
