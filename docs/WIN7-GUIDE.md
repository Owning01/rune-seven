# Guía Rune para Windows 7 SP1 (`runew7`)

Esta guía cubre crear, iterar, previsualizar, auditar y desplegar una app Rune para Windows 7 SP1 y equipos viejos. El flujo completo es:

```
new-win7-app.ps1 → dev-win7.ps1 (-Snap / -Vm / -Watch) → ship-win7.ps1
```

Los tres scripts comparten `CARGO_TARGET_DIR=<raiz>/target`, así que crear una app nueva no vuelve a compilar Rune. Todo lo que se describe aquí usa APIs reales del repositorio. Los comandos están probados contra `crates/rune`, `crates/rune-soft`, `crates/rune-kit`, `crates/rune-win7-build` y `crates/win7-audit`.

---

## 1. Inicio rápido

Desde la raíz del repositorio:

```powershell
.\scripts\new-win7-app.ps1 -Name mi-app-win7
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\mi-app-win7.png
.\scripts\ship-win7.ps1 -Package mi-app-win7 -Zip
```

`new-win7-app.ps1` copia la plantilla (sin `target` ni `presets`) a `apps\mi-app-win7`, renombra el paquete y el título, y reescribe los `path` de `Cargo.toml` y el `target-dir` de `.cargo/config.toml` con rutas absolutas al repo. Por eso la app compila igual en `apps\`, en `$env:TEMP` o en otra unidad.

`-Preset` elige el `main.rs` inicial. `starter` (default) usa el de `templates/win7-app`; `dashboard`, `crud` y `settings` copian su fuente desde `templates/win7-app/presets\` y pasan por el mismo renombrado. Los cuatro compilan y pasan `cargo test` tal como se generan:

| Preset | Contenido | Verificación |
| :--- | :--- | :--- |
| `starter` | Barra Win7, dos `StatCard`, contador, filtro, lista con `Checkbox`, `Switch` de tema, `StatusBar` y atajos de teclado. | 4 tests en `Runtime`. |
| `dashboard` | `WindowTitlebar`, 3 `StatCard`, `Table` de actividad ordenable, `SegmentedControl` de rango y `StatusBar`. | 2 tests en `Runtime`. |
| `crud` | `TextInput` de búsqueda, botón agregar, filas con eliminar/completar, contador y `StatusBar`. | 2 tests en `Runtime`. |
| `settings` | Panel de configuración: sidebar de categorías, `Switch`, `RadioGroup`, tema claro/oscuro en la barra y `StatusBar`. | 4 tests en `Runtime`. |

```powershell
.\scripts\new-win7-app.ps1 -Name panel -Preset dashboard
.\scripts\new-win7-app.ps1 -Name ajustes -Preset settings -Accent teal -Lean
.\scripts\new-win7-app.ps1 -Name gestion -Preset crud -Dest $env:TEMP\runew7-p-crud
```

`-Lean` deja las fuentes del sistema (Segoe UI/Tahoma) en vez de las embebidas: reescribe `Cargo.toml` a `default = []` y el exe pesa más de 1 MB menos. `-Accent` elige el acento del kit y del icono entre `cobalt` (default), `emerald`, `amber`, `crimson`, `slate`, `violet` y `teal`: reescribe el enum `Win7Accent` en `src/main.rs` y el RGB del icono en `build.rs`.

La plantilla trae `build.rs` (manifiesto, icono y `VS_VERSION_INFO`), `.cargo/config.toml`, los cuatro perfiles de Cargo y una app con barra borderless, KPIs, contador, filtro, lista, selector de tema y `StatusBar` al pie. El teclado ya viene cableado por `AppSpec::on_key`: `+`/`-` mueven el contador, `1`..`3` cambian el filtro y `Ctrl+D` el tema.

Los scripts fijan `$env:CARGO_TARGET_DIR = <raiz>/target`. Ese caché es compartido: la primera compilación de Rune tarda minutos; las apps nuevas y las iteraciones reutilizan los artefactos y tardan segundos. `dev-win7.ps1` compila con el perfil `win7-fast` por defecto. Si querés hacerlo a mano, entrá a la carpeta de la app y corré `cargo build --profile win7-fast`: el `.cargo/config.toml` de la app apunta `target-dir` a `<raiz>/target`, así que reutiliza el cache. `cargo test --manifest-path <app>/Cargo.toml` desde la raíz **no** lee ese config: compila en `<app>/target` desde cero.

La auditoría se ejecuta desde la **raíz del repositorio**, porque `win7-audit` es un crate del workspace padre. Si compilás con `--target`, reemplazá la ruta por `target/<target>/release/mi-app-win7.exe`.

---

## 2. Cómo funciona `runew7` en Windows 7

Rune stock no arranca en Windows 7 por tres bloqueos: DX12/Vulkan obligatorios, imports de APIs posteriores a Win7 y dependencia del CRT dinámico. `runew7` quita los tres.

### 2.1 Sin DX12 ni Vulkan: backend software CPU + GDI

La feature `win7-lean` activa `software-backend`, que trae `rune-soft`:

- Rasterizador CPU que escribe BGRA32 directo, con LUTs sRGB (sin `powf` por píxel), fast-paths para formas opacas/redondeadas/glifos, culling por bounding box y clip, y dirty-rect tracking.
- Presentador Win32 GDI: `CreateDIBSection` + `BitBlt`, sin copia intermedia (zero-copy).
- El default de backend en Windows con `software-backend` y sin `gpu-wgpu` es `GpuBackend::Software` (`crates/rune/src/gpu/backend.rs`).

Resultado: el `.exe` no importa `d3d12.dll`, `dxgi.dll`, `dcomp.dll` ni `vulkan-1.dll`. tampoco necesita drivers Vulkan en Intel GMA / HD 2000-4000.

### 2.2 YY-Thunks para APIs posteriores a Win7

Rust ≥ 1.78 enlaza símbolos que no existen en Win7 limpio: `WaitOnAddress`, `WakeByAddress*`, `ProcessPrng` y `GetSystemTimePreciseAsFileTime`. `rune-win7-build` enlaza el objeto oficial **YY-Thunks v1.2.3**, vendado comprimido en gzip:

```
crates/rune-win7-build/vendor/yy-thunks/x64/YY_Thunks_for_Win7.obj.gz
crates/rune-win7-build/vendor/yy-thunks/x86/YY_Thunks_for_Win7.obj.gz
```

El `build.rs` de la plantilla llama a `Win7Build::apply()`, que descomprime el `.gz` a `OUT_DIR/yy-thunks/<arch>/YY_Thunks_for_Win7.obj` y emite `cargo:rustc-link-arg=<objeto>` y `cargo:rerun-if-changed=<.gz>` solo para Windows + MSVC + x64/x86. En otros destinos no hace nada.

### 2.3 CRT estático

`.cargo/config.toml` de la plantilla agrega `-C target-feature=+crt-static` para `x86_64-pc-windows-msvc` e `i686-pc-windows-msvc`. El ejecutivo no pide `vcruntime140.dll`, `msvcp140.dll` ni `concrt140.dll`, así que no hay que instalar el VC++ Redistributable en la máquina vieja.

### 2.4 Manifiesto ComCtl32 v6

`SetWindowSubclass` (usado por el runtime) solo funciona en Windows 7 si el proceso carga **Microsoft.Windows.Common-Controls 6.0.0.0**. `Win7Build` genera el XML y lo empotra como recurso `RT_MANIFEST` en Rust puro, sin invocar `rc.exe` ni `cvtres.exe`. El manifiesto declara:

- GUID de compatibilidad con Windows 7: `{35138b9a-5d96-4fbd-8e2d-a2440225f93a}`.
- GUIDs de Win8, Win8.1 y Win10/11 (para que el sistema no aplique compatibilidad heredada en equipos nuevos).
- Dependencia de ComCtl32 v6 con `publicKeyToken="6595b64144ccf1df"`.
- `requestedExecutionLevel level="asInvoker"`.
- `dpiAware` `true/PM` y `dpiAwareness` `PerMonitorV2, PerMonitor` cuando `dpi_aware(true)` (valor por defecto).

Si el manifiesto falta o está incompleto, `win7-audit --require-manifest` falla. Podés desactivar DPI con `.dpi_aware(false)` en `build.rs` si la app se ve mal en RDP o pantallas múltiples.

### 2.5 Icono nativo automático

`Win7Build::apply()` genera un icono Rune en Rust puro y lo empotra en el PE como recursos `RT_ICON` (id 1 y 2) y `RT_GROUP_ICON` (id 1): 32x32 antialiaseado y 16x16 nítido. No se invoca `rc.exe` ni `cvtres.exe`, y no hace falta un `.ico` en el repositorio. El Explorador y la barra de tareas de Windows 7 muestran ese icono sin archivos externos.

Para usar un icono propio:

```rust
rune_win7_build::Win7Build::new()
    .app_name("mi-app-win7")
    .icon_ico("assets/app.ico")
    .apply();
```

Si el archivo no existe o no es un `.ico` válido, se usa el icono por defecto. En runtime, `rune::set_app_icon(bytes)` cambia el icono de las ventanas que Rune cree después (acepta PNG u otra imagen que la plataforma pueda decodificar); sin esa llamada, Windows usa el icono embebido del exe.

### 2.6 Subsistema 6.01

`apply()` emite:

```
/SUBSYSTEM:WINDOWS,6.01
/ENTRY:mainCRTStartup
/OSVERSION:6.01
/OPT:REF
/OPT:ICF
```

Esto fija la versión mínima de sistema declarada en la cabecera PE. `win7-audit` verifica que sea `<= 6.01`.

### 2.7 Guardas de rendimiento

El parche de `crates/rune` desactiva en el backend software tres comportamientos pensados para Win10/11:

- `DWMWA_CLOAK` / `DWMWA_CLOAKED` (Win8+): se omiten cuando no están disponibles.
- `WDA_EXCLUDEFROMCAPTURE` (Win10 2004+): se omite.
- `STEADY`: un segundo de redraws continuos a 60 FPS tras hover/clic, pensado para monitores G-SYNC. En software se desactiva → **0 % de CPU en reposo**.

### 2.8 Ventana borderless: `Kit::win7` + `WindowTitlebar`

La plantilla no usa la barra nativa. Abre una ventana `borderless` y dibuja la suya con `rune-kit`:

```rust
use rune::{App, AppSpec, PerfProfile, WindowOptions};
use rune_kit::{Kit, WindowTitlebar};

let k = Kit::win7(s.dark);
let bar = WindowTitlebar::new("Mi App Win7")
    .subtitle("Win7 SP1 · CPU+GDI")
    .badge("v0.1")
    .trailing(profile)       // SegmentedControl Full | Balanced | Retro
    .build_for::<State>(&k);

App::new(AppSpec::new("Mi App Win7", (680.0, 460.0), State::default, view))
    .window_options(WindowOptions { borderless: true, ..Default::default() })
    .perf_profile(PerfProfile::Balanced)
    .run();
```

La barra es una región de arrastre: mueve la ventana, maximiza con doble clic y tiene botones de minimizar, maximizar y cerrar. Los controles puestos en `.trailing(...)` mantienen sus propias pulsaciones. `build_for::<State>` registra los handlers tipados al estado de la app.

`Kit::win7(dark)` parte de `Kit::neutral`, sube el contraste del acento cobalto (WCAG AA sobre blanco), endurece los bordes para pantallas TN, deja una sola sombra compacta y fija la escala de 13 pt con radios 4/6/8. Los componentes que usa la plantilla son `Button`, `Switch`, `Badge`, `Checkbox`, `SegmentedControl`, `StatCard` y `StatusBar`.

El acento no está escrito a mano: `Kit::win7_with_accent(dark, accent)` resuelve la luminosidad OKLCH con la misma regla del preset (5.2:1 con la tinta del modo claro y 4.6:1 con la del oscuro) y escribe los cinco tokens del acento (`bg_accent`, `text_accent`, `icon_accent`, `border_focus`, `border_active`). Por eso `-Accent` puede cambiar de esquema sin romper ningún contraste:

```rust
use rune_kit::{Kit, Win7Accent};

/// Acento del kit: `cobalt`, `emerald`, `amber`, `crimson`, `slate`, `violet` o `teal`.
/// new-win7-app.ps1 -Accent reescribe esta línea.
const ACCENT: Win7Accent = Win7Accent::Cobalt;

fn kit(dark: bool) -> Kit {
    Kit::win7_with_accent(dark, ACCENT)
}
```

`Win7Accent::ALL` lista los siete esquemas; cada uno aporta su hue y su chroma, y el preset resuelve la luminosidad por modo. `Kit::win7(dark)` es el atajo de `Win7Accent::Cobalt`.

### 2.9 `StatCard` y `StatusBar`

`StatCard` es un tile KPI: una regla de acento, etiqueta, valor grande, subtítulo y un badge de delta. El valor escala desde `k.ty.body`, así que no hay tamaños ni colores crudos fuera del kit. La raíz no lleva clave: si las tarjetas se reordenan, claveá el resultado.

```rust
use rune_kit::{Kit, StatCard};

let k = Kit::win7(false);
let card = StatCard::new("Active jobs", "128")
    .subtitle("of 240 queued")
    .delta("+12%")
    .delta_color(k.c.success.icon)
    .accent(k.c.bg_accent)
    .build(&k)
    .key("jobs");
```

`StatusBar` es la banda inferior de 26 pt: mensaje izquierdo, badges de estado, mensaje derecho y controles extra. El grupo izquierdo crece, así que el derecho queda pegado al borde. El borde superior es un hairline degradado.

```rust
use rune_kit::{Kit, StatusBar};

let k = Kit::win7(false);
let bar = StatusBar::new()
    .left("Ready")
    .badge("Online", k.c.success)
    .right("Win7 SP1 · Software")
    .build(&k)
    .key("status-bar");
```

El preset `dashboard` muestra tres `StatCard` en una fila y un `StatusBar` al pie; `starter` usa dos `StatCard` y `crud` y `settings` solo `StatusBar`.

### 2.10 Flujo declarativo: estado, vista y teclado

Cada pantalla es una función de `&State` a `El`: sin `RefCell`, sin `clone` del estado y sin listeners sueltos. Los builders de `rune-kit` terminan en `.build(&kit)`, los handlers se declaran en el builder (`.on_press`, `.on_toggle`, `.on_pick`) y el runtime los enruta al estado.

| Pieza | Dónde vive | Qué hace |
| :--- | :--- | :--- |
| `State` | `src/main.rs` | Todo lo que la pantalla muestra; `Default` arma el estado inicial. |
| `fn view(&State, &mut Cx<State>) -> El` | `src/main.rs` | Árbol declarativo completo de un frame. |
| `AppSpec::on_key` | `src/main.rs` | Atajos globales: `+`/`-`, `1`..`3`, `Ctrl+D`, `Escape`. |
| `App::new(spec).run()` | `fn main` | Ventana borderless, perfil de render y `--snap`/`--tree`. |

Cada elemento accesible lleva `.key("...")`: los tests lo usan con `Runtime::presented`, y `--tree`/`--crop` lo usan desde la línea de comandos.

---

## 3. Features y su impacto

`rune` tiene `default = ["software-backend", "embedded-fonts"]`. La plantilla depende de `rune` con `default-features = false` y `features = ["win7-lean"]`, y expone la feature de app `embedded-fonts` (activa por default) para que puedas apagarla sin tocar la dependencia:

```toml
[features]
default = ["embedded-fonts"]
embedded-fonts = ["rune/embedded-fonts"]
svg = ["rune/svg"]

[dependencies]
rune = { path = "../../crates/rune", default-features = false, features = ["win7-lean"] }
```

Por eso `cargo build --no-default-features` (o `-Lean` en los scripts) compila sin fuentes embebidas, y `cargo build --features svg` suma `resvg`.

| Feature | Qué hace | Impacto en tamaño / RAM | Recomendación para Win7 |
| :--- | :--- | :--- | :--- |
| `win7-lean` | Alias de `software-backend`. Raster CPU + GDI, sin GPU. | Base. Quita cientos de MB de drivers. | **Sí, siempre.** |
| `software-backend` | Compila `rune-soft` y el presentador Win32. | Es lo que permite correr sin DX12/Vulkan. | Incluida en `win7-lean`. |
| `embedded-fonts` | Incrusta Inter (Regular, Medium, SemiBold) y, en wasm, IBM Plex Mono. | ~1,2 MB en el binario nativo. | Opcional. Apagala en Windows para usar fuentes del sistema y ahorrar >1 MB. |
| `svg` | Rasteriza SVG/SVGZ con `resvg`. Sin la feature, esas imágenes resuelven a `Image::error`. | + dependencia `resvg` y su código. | Solo si la app carga SVG. |
| `gpu-wgpu` | Activa los backends Vulkan y DX12 de wgpu. | +150–250 MB de RAM y >250 ms de arranque, según el diagnóstico de `PLAN.md`. | **No** en Win7. |
| `accessibility` | Adaptadores de AccessKit: UI Automation en Windows, NSAccessibility, AT-SPI. Solo se construyen cuando un cliente lo pide. | Pequeño en reposo; crece cuando hay lector de pantalla. | Activala si necesitás lectores de pantalla. `--tree` funciona igual sin ella. |

`svg` es **opt-in**: la plantilla no pide `resvg`, así que no entra en el grafo. Si la app carga SVG, compilá con `--features svg` (`cargo build --features svg`, o `-Features svg` cuando exista en tu app). Sin esa feature, las imágenes SVG resuelven a `Image::error`.

`-Lean` es la forma corta de lo mismo desde los scripts: `new-win7-app.ps1 -Lean` deja `default = []` en el `Cargo.toml` generado, y `dev-win7.ps1 -Lean` / `ship-win7.ps1 -Lean` agregan `--no-default-features` en esa compilación sin tocar el archivo.

**Linker:** el enlazado debe usar `link.exe` de MSVC. YY-Thunks se entrega como objeto COFF (`YY_Thunks_for_Win7.obj`) y `rust-lld` no lo procesa. No cambies el linker a `rust-lld` en la configuración de la app.

### Mejoras 96 DPI de `rune-soft`

Sobre pantallas 1x (96 DPI), el rasterizador CPU calibró tres puntos que antes se veían borrosos o lentos:

- `stem_contrast` / `STEM_CONTRAST_LUT` (`lut.rs`, `raster.rs`): realza los tonos medios de la cobertura de glifos. Lo usan `Full` y `Balanced`; `Retro` mantiene cobertura lineal para ahorrar coste.
- Fast-paths (`clip.rs`, `raster.rs`): clip inexistente o rectangular, rects opacos, rects con borde y glifos salen por caminos directos sin `smoothstep` ni `powf` por píxel. El culling por bounding box descarta primitivas fuera de pantalla.
- Rim de `Retro` (`raster.rs`): eleva las sombras con una caída lineal de 2 px pegada al borde, sin `erf` ni `exp`. `Retro` sigue siendo el perfil más barato.

### Fuentes nativas sin `embedded-fonts`

Cuando compilás para Windows **sin** `embedded-fonts`, `crates/rune/src/text/default_fonts.rs` no incluye los TTF y `text/families.rs` agrega automáticamente el fallback `Segoe UI, Tahoma`. Para mono usá `rune::Family::SystemMono` o `ui-monospace` en el slot mono de `AppSpec::families`: en Windows resuelve a `Cascadia Mono`, `Consolas`, `Courier New`.

```rust
rune = { path = "../../crates/rune", default-features = false, features = ["win7-lean"] }
```

```rust
rune::run(AppSpec::<State> {
    families: ("Segoe UI", "ui-monospace"),
    ..AppSpec::new("Mi App", (420.0, 340.0), init, view)
});
```

---

## 4. Perfiles de rendimiento y variables de entorno

`rune::PerfProfile` se reexporta desde `rune-soft`. Lo fija `App::perf_profile(perfil)` antes de `run()`, o la variable `RUNE_WIN7_PROFILE` si la app no elige.

| Perfil | Pasadas de sombra | Radio de sombra | Movimiento | Uso |
| :--- | :--- | :--- | :--- | :--- |
| `Full` | 4 | σ × 0,6 | Completo | Equipos con GPU o Win7 potente; mejor calidad. |
| `Balanced` (default) | 2 | σ × 0,3 | Completo | Equilibrio; recomendado para HD 4000 / 4 GB. |
| `Retro` | 0 | 0 | Reducido (`prefers_reduced_motion()` = `true`) | Core 2 Duo, 2 GB, Intel GMA, RDP. |

Valores exactos de `PerfProfile::from_env()` (`crates/rune-soft/src/lib.rs`):

| Valor de `RUNE_WIN7_PROFILE` | Perfil |
| :--- | :--- |
| `full`, `FULL` | `Full` |
| `retro`, `RETRO`, `low`, `LOW` | `Retro` |
| cualquier otro / sin variable | `Balanced` |

```powershell
$env:RUNE_WIN7_PROFILE = "retro"
.\mi-app-win7.exe
```

| Variable | Valores en Win7 | Efecto |
| :--- | :--- | :--- |
| `RUNE_WIN7_PROFILE` | `retro`, `balanced`, `full` | Perfil del rasterizador. `retro` además activa movimiento reducido. |
| `RUNE_GPU_BACKEND` | sin valor, `software`, `wgpu` | Con `win7-lean` el default ya es `software`. **No** uses `wgpu`: exige DX12/Vulkan. |

La plantilla fija el rasterizador con `App::perf_profile(PerfProfile::Balanced)` y lleva un selector `Full / Balanced / Retro` en la barra de título que controla la animación de la UI. El perfil del rasterizador se fija al arrancar; para cambiarlo, editá `main.rs` o reiniciá con la variable de entorno.

---

## 5. Compilación

### 5.1 Instalar targets

```powershell
rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
```

### 5.2 Windows 7 x64

```powershell
cargo build --release --target x86_64-pc-windows-msvc
```

Salida: `target/x86_64-pc-windows-msvc/release/mi-app-win7.exe`.

### 5.3 Windows 7 x86 (32 bits)

```powershell
cargo build --release --target i686-pc-windows-msvc
```

Salida: `target/i686-pc-windows-msvc/release/mi-app-win7.exe`.

El `build.rs` elige automáticamente el objeto YY-Thunks correcto según `CARGO_CFG_TARGET_ARCH`. Si compilás sin `--target` en un host Windows x64 MSVC, la salida es `target/release/mi-app-win7.exe`.

### 5.4 `release` vs `win7-size`

| Perfil | `opt-level` | LTO | Cuándo usarlo |
| :--- | :--- | :--- | :--- |
| `release` | 3 | thin | Uso general. Mejor equilibrio velocidad/tamaño. |
| `win7-size` | z | fat | Equipos con 2 GB RAM, discos lentos o despliegues por red. Binario más chico, compilación más lenta. |

```powershell
cargo build --profile win7-size --target x86_64-pc-windows-msvc
```

Ambos perfiles usan `codegen-units = 1`, `strip = "symbols"` y `panic = "abort"`. `panic = abort` reduce el binario y evita el código de unwinding.

La plantilla agrega un cuarto perfil, `win7-fast`, hereda `dev`, usa `opt-level = 1`, `incremental = true` y sin debuginfo. Es el default de `dev-win7.ps1` y el que hace iterables los cambios: la primera vez compila dependencias, las siguientes solo recompilan `src\`.

Todos los scripts fijan `CARGO_TARGET_DIR=<raiz>/target` y compilan desde la carpeta de la app, así que se aplican los `rustflags` de su `.cargo/config.toml` (`+crt-static`, `/OPT:REF`, `/OPT:ICF`). `ship-win7.ps1` pasa `--target` y deja el exe en `target/<triple>/<perfil>/<nombre>.exe`.

---

## 6. Auditoría con `win7-audit`

Ejecutalo desde la raíz del repositorio. `--require-manifest` convierte un manifiesto ausente o incompleto en error bloqueante.

```powershell
cargo run -p win7-audit -- target/x86_64-pc-windows-msvc/release/mi-app-win7.exe --require-manifest
```

Para CI o para procesar el informe con otro programa:

```powershell
cargo run -p win7-audit -- target/x86_64-pc-windows-msvc/release/mi-app-win7.exe --require-manifest --json
```

Opciones: `--json`, `--require-manifest`, `-h`/`--help`. Códigos de salida: **0 = PASS**, **1 = FAIL**, **2 = error de entrada** (ruta faltante, opción desconocida, archivo ilegible o PE inválido).

`ship-win7.ps1` ejecuta siempre la auditoría con `--json` y exige exit code 0 (con `--require-manifest`); si falla, imprime el informe y no copia nada a `dist\`. El mismo JSON produce tres archivos en `<OutDir>`:

| Archivo | Contenido |
| :--- | :--- |
| `<app>.exe` | El binario auditado y aprobado. |
| `audit-report.json` | Informe completo de `win7-audit --json`. |
| `size-report.txt` | Tamaño total y desglose por sección PE (nombre, bytes y porcentaje), leído del mismo informe. |

Con `-Zip` los tres van dentro de `<OutDir>\<app>-win7-<arch>.zip`. `-Lean` compila el paquete con `--no-default-features`.

### 6.1 Cómo interpretar el informe

```
Archivo: target/x86_64-pc-windows-msvc/release/mi-app-win7.exe
Tamaño: ... bytes (... MB)
Arquitectura: x64 (machine 0x8664)
Versión de OS: ...
Subsistema: GUI
Versión de subsistema: 6.01 [OK]
Manifiesto: presente | Win7 GUID: SÍ | ComCtl32 v6: SÍ
DLLs importadas (N) :
  - KERNEL32.dll (...)
      ...
Errores bloqueantes (0) :
Advertencias (0) :
VEREDICTO: PASS
```

| Línea | Qué esperar |
| :--- | :--- |
| `Arquitectura` | `x64` o `x86`, según el target. |
| `Versión de subsistema` | `6.01 [OK]`. Si dice `[FAIL]`, el PE declara una versión superior. |
| `Manifiesto` | `presente`, `Win7 GUID: SÍ`, `ComCtl32 v6: SÍ`. |
| `DLLs importadas` | `kernel32.dll`, `user32.dll`, `gdi32.dll`, `advapi32.dll`, `shell32.dll` son normales. |
| `DLLs delay-loaded` | Toda entrada es advertencia `DELAY_LOAD`: se resuelve en runtime. Revisala. |
| `Errores bloqueantes` | Debe ser 0. |

### 6.2 Códigos de error

| Código | Significado | Causa típica / arreglo |
| :--- | :--- | :--- |
| `SUBSYSTEM_VERSION` | Subsistema > 6.01. | Falta `build.rs` o no se compiló con target MSVC. |
| `FORBIDDEN_DLL` | DLL de Win8+. | `d3d12.dll`, `dcomp.dll`, `bcryptprimitives.dll`, `shcore.dll`, `combase.dll`, `vulkan-1.dll`, `d3dcompiler_47.dll`. Quitá `gpu-wgpu`. |
| `CRT_DLL` | CRT dinámico. | `vcruntime140.dll`, `msvcp140.dll`, `ucrtbase.dll`. Falta `+crt-static` en `.cargo/config.toml`. |
| `WIN8_SYMBOL` | Símbolo posterior a Win7. | `WaitOnAddress`, `ProcessPrng`, `GetSystemTimePreciseAsFileTime`. Falta enlazar YY-Thunks. |
| `MANIFEST_MISSING` / `MANIFEST_WIN7` / `MANIFEST_COMCTL6` | Manifiesto ausente o incompleto. | Revisá `build.rs` y que `.enable_manifest(true)` siga activo. |
| `DELAY_LOAD` / `DELAY_FORBIDDEN_DLL` / `DELAY_WIN8_SYMBOL` | Advertencias de delay-load. | Revisá si esa DLL se usa realmente en Win7. |

---

## 7. Buenas prácticas para equipos viejos

Equipos objetivo: Core 2 Duo / Pentium / Celeron, 2 GB RAM, Intel GMA / HD 2000-4000, Aero ON u OFF, RDP y VMs.

1. **Usá `win7-lean` y sacá `embedded-fonts`.** Ahorrás >1 MB y usás `Segoe UI` / `Tahoma` / `Consolas` nativas. En los scripts es `-Lean`; a mano, `--no-default-features`. Ver §3.
2. **Nunca actives `gpu-wgpu`** en un binario que deba correr en Win7.
3. **Perfil `retro` por defecto en 2 GB.** `RUNE_WIN7_PROFILE=retro` quita sombras y movimiento. Luego medí y subí a `balanced` si sobra CPU.
4. **Evitá sombras grandes animadas.** Cada sombra cuesta pasadas por píxel; en `Full` son 4 y en `Retro` son 0. Usá borders de 1 px en su lugar.
5. **Evitá blur de fondo** (`kind 13` del stream de instancias) en equipos sin GPU: es la operación más cara del rasterizador.
6. **Virtualizá listas largas.** Los componentes `List`, `Table` y `Tree` de `rune-kit` ya virtualizan filas. Si dibujás la lista a mano, limitá las filas visibles y usá `.scroll(ScrollSpec { .. })`.
7. **Probá con Aero desactivado y por RDP.** El presentador GDI no depende de DWM, pero el manifiesto DPI sí cambia el tamaño de fuentes en sesiones RDP. Si hay diferencias, probá `.dpi_aware(false)` en `build.rs`.
8. **Medí con `--snap` antes de abrir la ventana.** Renderiza offscreen sin GPU y sin ventana; es la forma más barata de comparar cambios visuales.
9. **Mantené el `.exe` pequeño.** `panic = "abort"`, `strip = "symbols"` y el perfil `win7-size` ayudan. Revisá el tamaño que imprime `win7-audit` en cada release.
10. **Usá el flujo de scripts.** `new-win7-app.ps1` → `dev-win7.ps1 -Snap snap\x.png` → `ship-win7.ps1 -Zip`. Todos comparten `target`, así que el coste de Rune se paga una sola vez. `dev-win7.ps1 -Vm -Watch` cierra el ciclo editar → ver en Windows 7 sin comandos manuales.

---

## 8. Flujo con agentes de código

El mismo `.exe` sirve para trabajo visual automatizado. Con `--snap` no se crea ventana ni se usa GPU: corre el rasterizador CPU, así que funciona en Win7, en CI y en un contenedor sin display.

La forma corta pasa por `scripts/dev-win7.ps1` (la app puede estar en `apps\`, en `$env:TEMP` o en otra unidad):

```powershell
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\antes.png         # PNG 1x en la ruta pedida
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Tree                       # PNG + <snap>.tree.json
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\x.png -Tree      # ambos, con ruta propia
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Audit                     # build + win7-audit, sin VM
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\rango.png -Scene semana
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Vm                        # build + auditoría + VM + captura
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Vm -Watch -DebounceMs 600 # vigila src\ y repite
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\lean.png -Lean  # sin fuentes embebidas
```

`-Snap` es una ruta, no un switch: acepta cualquier `.png` (relativa al directorio actual, o absoluta) y crea la carpeta si falta. Sin `-Snap`, `-Tree` usa `<app>\snap\<nombre>.png`; sin ningún flag, el script hace ese snapshot por defecto. `-Scene` agrega el sufijo de la escena al nombre por defecto (`<nombre>-<escena>.png`).

`-Tree` pasa `--tree` al mismo render `--snap`: el JSON resultante trae el árbol de elementos con rects, roles, nombres y estados. `-Audit` compila y ejecuta `win7-audit --require-manifest` sin copiar nada a la VM; `-Vm` ya audita por su cuenta. `-Watch` sondea `src\` cada 200 ms y espera `-DebounceMs` (400 por defecto) sin cambios antes de repetir, para no lanzar una compilación por cada guardado. Cada render y cada iteración imprimen su duración en milisegundos. `-Lean` agrega `--no-default-features` a `cargo run` y `cargo build`.

`-Vm` audita con `--require-manifest` y aborta si falla; copia el exe a `vm-share\`, llama a `scripts/win7_mcp.py` contra `win7-guest-mcp` en `CajaRapida-Win7` (127.0.0.1:18765) y guarda `snap\<nombre>-vm.png`. Si el agente de la VM no responde, el script lo dice y no reintenta a ciegas.

Si querés invocar el exe directamente, desde la carpeta de la app:

```powershell
cargo run -- --snap salida.png
cargo run -- --snap salida.png --at 0.5 --scale 2 --size 420x340
cargo run -- --tree arbol.json
cargo run -- --trace trazas.jsonl --frames 60
```

Flags útiles (salida de `<app> --help` en `crates/rune/src/tooling/args.rs`):

| Flag | Uso |
| :--- | :--- |
| `--snap out.png` | Render offscreen en el tiempo `--at`. |
| `--tree out.json` | Árbol de elementos con valores animados. |
| `--script FILE.json` | Entrada con timestamps (move/down/up/tap/drag, teclas, marks). |
| `--trace out.jsonl` | Rect/opacidad por frame para lint de movimiento. |
| `--frames N --fps 60 --start S --out DIR` | Volcado de N frames. |
| `--crop KEY` | Recorta el `--snap` al elemento con esa key. La plantilla usa `win-titlebar`, `win-trailing`, `kpis`, `stat-counter`, `stat-done`, `counter`, `inc`, `dec`, `count`, `count-badge`, `filters`, `list`, `toggle-0`, `dark`, `status-bar`. El preset `settings` agrega `sidebar`, `cat-0`..`cat-3`, `pane`, `sw-autostart`, `language`. |
| `--size WxH --scale N --theme dark\|light` | Viewport, escala y apariencia. |

Flujo recomendado para un agente:

1. `--snap antes.png` → imagen base.
2. Editar `src/main.rs`.
3. `--snap despues.png` → comparar.
4. `--tree arbol.json` → verificar roles, nombres y estados (accesibilidad).
5. `--script` con taps sobre `inc`, `filter-todas` y `segment2` (perfil Retro) → verificar interacciones.
6. Compilar para Win7 y pasar `win7-audit --require-manifest` antes de entregar.

`--scene NAME` solo funciona si `AppSpec::scenes` declara esa escena; la plantilla no define escenas, pero podés agregalas con `AppSpec::<State> { scenes: &[("on", |s| ...)], ..AppSpec::new(...) }`.

---

## 9. Solución de problemas

| Síntoma | Causa | Acción |
| :--- | :--- | :--- |
| `WIN8_SYMBOL` en la auditoría | No se enlazó YY-Thunks. | Verificá que `build.rs` llame a `apply()` y que exista el `.obj` para tu arquitectura. |
| `CRT_DLL` en la auditoría | CRT dinámico. | Copiá `.cargo/config.toml` de la plantilla con `+crt-static`. |
| `MANIFEST_COMCTL6` en la auditoría | Falta ComCtl32 v6. | No llames a `.enable_manifest(false)`; revisá que el destino sea Windows+MSVC. |
| La app arranca pero no dibuja | Se compiló con `gpu-wgpu`. | Volvé a `win7-lean` sin `gpu-wgpu`. |
| Texto raro o fuentes faltantes | Se quitó `embedded-fonts` en un equipo sin Segoe UI. | Agregá fuentes con `AppSpec::fonts` o volvé a activar `embedded-fonts`. |
| CPU alta en reposo | Movimiento `STEADY` activo. | Usá backend software y perfil `retro`. |
| Ventana enorme en RDP | DPI awareness. | `.dpi_aware(false)` en `build.rs`. |
| `cargo build` ignora los perfiles | El manifiesto no es raíz de workspace. | La plantilla ya trae `[workspace]`; no la quites. |

---

## 10. Archivos de referencia

| Archivo | Qué contiene |
| :--- | :--- |
| `scripts/new-win7-app.ps1` | Crea la app desde la plantilla y fija los path; `-Preset starter\|dashboard\|crud\|settings`, `-Lean` y `-Accent`. |
| `scripts/dev-win7.ps1` | `-Snap <ruta.png>`, `-Tree`, `-Audit`, `-Scene`, `-Vm`, `-Watch`/`-DebounceMs`, `-Lean` y perfil `win7-fast`. |
| `scripts/ship-win7.ps1` | Build `release`/`win7-size`, auditoría obligatoria, `dist\` con `audit-report.json` y `size-report.txt`, `-Zip` y `-Lean`. |
| `scripts/win7_mcp.py` | Cliente JSON-RPC mínimo para `win7-guest-mcp` en la VM. |
| `templates/win7-app/` | Plantilla lista para copiar (preset `starter`). |
| `templates/win7-app/presets/` | Fuentes `main.rs` de los presets `dashboard`, `crud` y `settings`. |
| `crates/rune-kit/src/win7.rs` | `Kit::win7(dark)`: acento, bordes, elevaciones y escala 96 DPI. |
| `crates/rune-kit/src/titlebar.rs` | `WindowTitlebar`: arrastre, botones y `.trailing(...)`. |
| `crates/rune-kit/src/stat_card.rs` | `StatCard`: tile KPI con etiqueta, valor, subtítulo y delta. |
| `crates/rune-kit/src/status_bar.rs` | `StatusBar`: banda inferior con mensajes y badges. |
| `crates/rune-win7-build/src/lib.rs` | API exacta de `Win7Build` (métodos del builder y directivas emitidas). |
| `crates/rune-win7-build/src/manifest.rs` | XML del manifiesto y GUIDs. |
| `crates/rune-soft/src/lib.rs` | `PerfProfile`, `from_env()` y `prefers_reduced_motion()`. |
| `crates/rune/src/app.rs` | `App::perf_profile()` y `App::run()`. |
| `crates/rune/src/tooling.rs` | `AppSpec` y `run()`. |
| `crates/win7-audit/src/lib.rs` | Códigos de auditoría y veredicto. |
| `crates/win7-audit/src/win7_db.rs` | Baseline de DLLs y símbolos de Win7. |
| `PLAN.md` | Diagnóstico técnico y fases del proyecto. |

---

## 11. Checklist de Windows 7 SP1

Antes de entregar un `.exe`, recorré esta lista. Lo que no se pueda marcar, se dice en la entrega.

**Antes de compilar**

- [ ] `rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc` (el que uses).
- [ ] `.cargo/config.toml` de la plantilla presente: `+crt-static`, `/OPT:REF`, `/OPT:ICF`.
- [ ] Sin `gpu-wgpu` en las features.
- [ ] Linker MSVC (`link.exe`), nunca `rust-lld`.
- [ ] `cargo test` verde en la app.

**Auditoría (obligatoria, exit code 0)**

- [ ] `win7-audit <exe> --require-manifest` devuelve `VEREDICTO: PASS`.
- [ ] `Versión de subsistema: 6.01 [OK]`.
- [ ] `Manifiesto: presente | Win7 GUID: SÍ | ComCtl32 v6: SÍ`.
- [ ] `Errores bloqueantes: 0`; `vcruntime140.dll`, `ucrtbase.dll`, `d3d12.dll` y `vulkan-1.dll` ausentes.
- [ ] `Icono: presente | Versión embebida: presente` (los pone `build.rs`).
- [ ] Advertencias de delay-load revisadas: cada DLL nueva es una dependencia real.

**En la máquina Windows 7 (o `CajaRapida-Win7`)**

- [ ] Arranca sin instalar nada: doble clic, sin Redistributable de VC++ ni .NET.
- [ ] Aero ON y OFF: la ventana se arrastra, minimiza, maximiza y cierra.
- [ ] DPI 100 % y 125 % legibles; en RDP los textos mantienen tamaño.
- [ ] Tema claro y oscuro: foco visible en teclado, contraste AA.
- [ ] Teclado: `Tab` recorre controles, atajos de la app responden, `Escape` no deja estados raros.
- [ ] Con `RUNE_WIN7_PROFILE=retro` no hay sombras ni animaciones y la CPU en reposo queda baja.
- [ ] Copiar/pegar texto en un `TextInput` funciona (Ctrl+V de Win7 emite CF_UNICODETEXT).

**Entrega**

- [ ] `ship-win7.ps1 -Zip`: `dist\<app>-win7\` con `.exe`, `audit-report.json` y `size-report.txt`.
- [ ] Tamaño por sección revisado en `size-report.txt` (si `.text` domina, medí `win7-size`).
- [ ] El zip abre en un Windows 7 limpio y la app corre desde ahí.
