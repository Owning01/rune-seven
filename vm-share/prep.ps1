Add-Type -Namespace PP -Name W -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string clase, string titulo);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
[DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
'@
$h = [PP.W]::FindWindow($null, "ControlGYM2 - Mostrador")
if ($h -eq [IntPtr]::Zero) { Write-Output "ventana no encontrada"; exit 1 }
[PP.W]::ShowWindow($h, 9) | Out-Null
[PP.W]::MoveWindow($h, 40, 40, 1100, 640, $true) | Out-Null
[PP.W]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 600
Write-Output ("lista " + $h)
