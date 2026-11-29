Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class GPW { [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f); [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h); }
'@
$h = [IntPtr]459160
if (-not [GPW]::IsWindow($h)) { Write-Output "hwnd invalido"; exit 1 }
$bmp = New-Object System.Drawing.Bitmap(1200, 760)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::Magenta)
$dc = $g.GetHdc()
[GPW]::PrintWindow($h, $dc, 2) | Out-Null
$g.ReleaseHdc($dc)
$g.Dispose()
$bmp.Save("\\VBOXSVR\runew7_share\guest-app.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "capturado"
