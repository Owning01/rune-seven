Add-Type -Namespace MT -Name W -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);'
$h = [IntPtr]459160
if (-not [MT.W]::IsWindow($h)) { Write-Output "invalido"; exit 1 }
[MT.W]::ShowWindow($h, 6) | Out-Null
Start-Sleep -Seconds 2
[MT.W]::ShowWindow($h, 9) | Out-Null
[MT.W]::SetForegroundWindow($h) | Out-Null
Write-Output "min-restore ok"
