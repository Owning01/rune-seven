# Manual de runew7

`docs/manual/index.html` es un manual de un solo archivo. Se abre con doble clic: no necesita servidor ni conexión.

## Abrir

En Windows PowerShell:

```powershell
Start-Process 'G:\Proyectos\_herramientas\runew7\docs\manual\index.html'
```

También funciona arrastrando el archivo a Chrome, Edge o Firefox. La ruta es `file:///G:/Proyectos/_herramientas/runew7/docs/manual/index.html`.

El buscador de la barra lateral filtra los títulos de las secciones. `Esc` limpia el filtro y un clic en un resultado lo cierra. El botón *Modo oscuro* cambia el tema y lo guarda. Sin JavaScript el contenido se lee igual: solo se pierden el filtro y el tema persistente.

## Qué contiene

Once secciones: portada, inicio rápido, estilos y tokens, inventario de componentes, ejemplos, plataforma, datos y distribución, presets, recetas, reglas para agentes y changelog. El inventario sale de los 164 `pub use` de `crates/rune-kit/src/lib.rs` más los módulos exportados con glob.

## Actualizar

El HTML se mantiene a mano. Las firmas se copian de `crates/rune-kit/src/`, los comandos del `README.md` de la raíz y los `.SYNOPSIS` de `scripts/`. No hay generador ni plantilla intermedia: después de cambiar una firma, buscá su bloque en `index.html` y actualizalo. Cada línea publicada debe existir en el archivo fuente; la sección de verificación lo comprueba.

Las capturas de la página se toman con Chrome headless, sin servidor. A 1440 y 800 px, tema claro y oscuro:

```powershell
$chrome = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
& $chrome --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 `
  --window-size=1440,1200 --virtual-time-budget=2500 `
  --screenshot=E:\Temp\opencode\manual-1440.png `
  'file:///G:/Proyectos/_herramientas/runew7/docs/manual/index.html?theme=light'
```

Para actualizar las capturas de la app, desde la raíz del repo:

```powershell
cargo build --release -p win7-verify
.\target\release\win7-verify.exe --snap docs\manual\assets\gallery.png --scene modern --scale 1
.\target\release\win7-verify.exe --snap docs\manual\assets\gallery-dark.png --scene modern-dark --scale 1
.\target\release\win7-verify.exe --snap docs\manual\assets\controls.png --scene modern-controls --scale 1
.\target\release\win7-verify.exe --snap docs\manual\assets\typography.png --scene modern-typography --scale 1
.\target\release\win7-verify.exe --snap docs\manual\assets\settings.png --scene modern-settings --scale 1
```

Las cinco capturas grandes se convierten a JPEG de calidad 85 y se borran los PNG. El HTML apunta a los `.jpg`:

```powershell
Add-Type -AssemblyName System.Drawing
$dir = 'G:\Proyectos\_herramientas\runew7\docs\manual\assets'
$codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' }
$params = New-Object System.Drawing.Imaging.EncoderParameters(1)
$params.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality,85L)
foreach ($n in 'gallery','gallery-dark','controls','typography','settings') {
  $img = [System.Drawing.Image]::FromFile((Join-Path $dir "$n.png"))
  $bmp = New-Object System.Drawing.Bitmap($img.Width,$img.Height)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::White)
  $g.DrawImage($img,0,0,$img.Width,$img.Height)
  $g.Dispose()
  $bmp.Save((Join-Path $dir "$n.jpg"),$codec,$params)
  $bmp.Dispose(); $img.Dispose()
  Remove-Item (Join-Path $dir "$n.png")
}
```

Todas las capturas son de 720×680 y se generaron a escala 1. Los recortes se hacen con `System.Drawing` sobre esos archivos.

| Archivo | Origen | Rectángulo (x, y, w, h) |
| :--- | :--- | :--- |
| `buttons.png` | `gallery.jpg` | 14, 158, 420, 50 |
| `buttons-dark.png` | `gallery-dark.jpg` | 14, 158, 420, 50 |
| `fields.png` | `gallery.jpg` | 14, 245, 692, 85 |
| `accent-swatches.png` | `gallery.jpg` | 485, 387, 220, 32 |
| `status-bar.png` | `gallery.jpg` | 0, 657, 720, 23 |
| `progress-and-steps.png` | `controls.jpg` | 14, 168, 340, 110 |
| `tabs-crop.png` | `controls.jpg` | 365, 295, 342, 62 |
| `badges-states.png` | `controls.jpg` | 365, 375, 342, 70 |
| `pagination.png` | `controls.jpg` | 14, 92, 692, 45 |
| `type-scale-crop.png` | `typography.jpg` | 20, 155, 600, 120 |
| `settings-appearance.png` | `settings.jpg` | 55, 120, 610, 145 |

Script de recorte (agregar las demás filas de la tabla a `$jobs`):

```powershell
Add-Type -AssemblyName System.Drawing
$dir = 'G:\Proyectos\_herramientas\runew7\docs\manual\assets'
$jobs = @(
  @('gallery.jpg','buttons.png',14,158,420,50),
  @('gallery.jpg','fields.png',14,245,692,85)
)
foreach ($j in $jobs) {
  $src = [System.Drawing.Image]::FromFile((Join-Path $dir $j[0]))
  $rect = New-Object System.Drawing.Rectangle($j[2],$j[3],$j[4],$j[5])
  $bmp = New-Object System.Drawing.Bitmap($rect.Width,$rect.Height)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.DrawImage($src,(New-Object System.Drawing.Rectangle(0,0,$rect.Width,$rect.Height)),$rect,[System.Drawing.GraphicsUnit]::Pixel)
  $bmp.Save((Join-Path $dir $j[1]),[System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose(); $src.Dispose()
}
```

## Verificación

```powershell
$h = Get-Content docs\manual\index.html -Raw
($h | Select-String -Pattern '<section id=' -AllMatches).Matches.Count   # 11
($h | Select-String -Pattern 'http' -AllMatches).Matches.Count            # 1 (texto, no recurso)
Get-Item docs\manual\index.html | Select-Object Length
Get-ChildItem docs\manual\assets\* | ForEach-Object { "$($_.Name) $($_.Length)" }
```

El único `http` del HTML está dentro de un snippet de texto: `tx.open_url("https://ejemplo.invalid/docs")`. No hay etiquetas `<link>`, `<script src>` ni `@import`.

## Límites conocidos

`date`, `calendar`, `chart`, `command_palette`, `wizard`, `i18n`, `license`, `auth`, `crud` y `csv` ya tienen código real y el manual publica firmas leídas del archivo. La API documentada de `license` (`Expired { days_left }`) viene de `wt-i18n` (940c43f); `master` todavía usa `days_ago`. `pos` tiene API confirmada por su agente, pero `pos.rs` seguía vacío. `store` sigue vacío. `single_instance` y `high_contrast` están implementados en la rama `wt-hc`; el árbol principal todavía los tiene vacíos y el manual lo indica. Los componentes `Card`, `Dialog`, `Toast` y `Menu` se ejemplifican con `examples/kit-gallery` porque no aparecen en `win7-verify` ni en los presets.
