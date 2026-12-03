# runew7

Rune para **Windows 7 SP1** y equipos viejos. Sin DX12, sin Vulkan, sin Redistributable de VC++. Copiás la plantilla, previsualizás en segundos, auditás y empaquetás.

## Origen

`runew7` parte de [Rune](https://github.com/anomalyco/rune), el framework de interfaces nativas en Rust de **Anomaly**. La idea se mantiene: el agente describe la app y obtiene una UI nativa, sin webview ni HTML.

La diferencia es el alcance. Rune apunta a cualquier plataforma; `runew7` apunta **solo** a apps de escritorio para Windows 7 SP1 y equipos viejos. Ese piso decide el resto: rasterizado por CPU + GDI, sin DX12 ni Vulkan, sin Redistributable de VC++, un solo exe.

`crates/rune` es el motor de Anomaly (MIT, ver `LICENSE`). Lo propio de este repo vive en `crates/rune-kit` (componentes y kits), `crates/rune-soft` (backend de dibujo), `crates/rune-win7-build` (compatibilidad), la plantilla y los scripts.

## Manual

**[Abrir el manual](MANUAL.html)** — o doble clic en `MANUAL.html`, en la raíz del repo.

El manual HTML trae el inventario completo de componentes con sus firmas reales, los tokens de los dos kits, las capturas de cada escena, los seis presets, las recetas y las reglas del repo. Es la fuente de verdad de la API: si el código y el manual no coinciden, el bug es del manual, y se arregla regenerándolo (`docs/manual/README.md`).

## Inicio rápido

```powershell
.\scripts\new-win7-app.ps1 -Name mi-app-win7
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\mi-app-win7.png
.\scripts\ship-win7.ps1 -Package mi-app-win7 -Zip
```

`new-win7-app.ps1` copia `templates/win7-app` a `apps\mi-app-win7` y deja los comandos listos. `dev-win7.ps1 -Snap <ruta.png>` renderiza un PNG 1x sin ventana ni GPU. `ship-win7.ps1` compila, exige `win7-audit --require-manifest` con exit code 0 y deja en `dist\mi-app-win7-win7\` el exe, `audit-report.json` y `size-report.txt`; con `-Zip` los empaqueta en `mi-app-win7-win7-x64.zip`.

Los tres scripts fijan `CARGO_TARGET_DIR=G:\Proyectos\_herramientas\runew7\target`, así que el caché se comparte entre apps.

## Velocidad de compilación

Medido en esta máquina, con otros dos `cargo` compilando a la vez (o sea, un techo, no un piso):

| Caso | Perfil | Tiempo |
| :--- | :--- | :--- |
| Primera app de todas (compila Rune + enlaza) | `release` | 6 min 22 s |
| Segunda app (sólo enlaza) | `release` | 2 min 46 s |
| Primera app de todas | `win7-fast` | 2 min 00 s |
| **Editar `main.rs` y tener el exe** | `win7-fast` | **2 s** |
| Nada cambió | `win7-fast` | 1 s |

La regla es simple: **`win7-fast` para trabajar, `release` para entregar**. `dev-win7.ps1` ya usa `win7-fast` por defecto; el LTO de `release` sólo se paga una vez por versión.

## Presets

`-Preset` elige el `main.rs` inicial. Salen con el kit moderno (estética 2026), compilan y pasan `cargo test` tal como se generan. Con `-Style win7` cualquiera arranca con el look clásico.

| Preset | Contenido | Tests |
| :--- | :--- | :--- |
| `blueprint` | App declarativa: `src/app.rs` con entidades, campos y pantallas, y un `main.rs` de cuatro líneas. Trae tabla, alta/edición/baja, búsqueda, orden, paginación, relaciones entre entidades, campos calculados, importación y exportación CSV, KPIs, ajustes y persistencia atómica. Ver [App declarativa](docs/manual/index.html#blueprint). | 0 |
| `starter` (default) | Barra Win7, dos `StatCard`, contador, filtro, lista con `Checkbox`, tema y `StatusBar`, con atajos de teclado. | 4 |
| `dashboard` | `WindowTitlebar`, 3 `StatCard`, `Table` ordenable, filtro `SegmentedControl` y `StatusBar`. | 2 |
| `crud` | `TextInput` de búsqueda, alta, baja y completado sobre una lista, con `StatusBar`. | 2 |
| `settings` | Panel de configuración: sidebar de categorías, `Switch`, `RadioGroup`, tema claro/oscuro y `StatusBar`. | 4 |
| `crm` | Contactos con embudo de 5 etapas, 3 KPIs, búsqueda sin acentos, `Table` ordenable, detalle con notas, persistencia y atajos. Entra en 800×600. | 9 |
| `restaurant` | 12 mesas en grilla 4×3 con estado, pedido por mesa con cantidades y total, cocina con pedidos en preparación/listo, caja con historial del día, persistencia y atajos `1`..`9`/`Enter`/`Supr`/`F2`. Entra en 800×600. | 9 |
| `inventory` | Stock de un depósito: siete columnas, KPIs, filtro «solo bajo mínimo» y «Reponer» al doble del mínimo. Importes en centavos. | 4 |
| `appointments` | Turnos de un consultorio de 09:00 a 18:00; «Siguiente» marca atendido y mueve el foco. KPIs y filtro por estado. | 4 |
| `workshop` | Órdenes de reparación con ciclo ingresado → en reparación → esperando repuesto → listo → entregado, y un KPI por estado. | 4 |
| `billing` | Comprobantes en centavos con neto, IVA 21 % y total; «Emitir» y «Cobrar» avanzan el estado. Filtro por estado. | 4 |
| `agenda` | `SplitView`: contactos a la izquierda, detalle con teléfono, email y notas a la derecha, «Llamar hoy» y KPIs de llamados. | 4 |

```powershell
.\scripts\new-win7-app.ps1 -Name panel -Preset dashboard
.\scripts\new-win7-app.ps1 -Name ajustes -Preset settings -Accent teal
.\scripts\new-win7-app.ps1 -Name gestion -Preset crud -Lean -Dest $env:TEMP\gestion-win7
.\scripts\new-win7-app.ps1 -Name clientes -Preset crm -Accent emerald
.\scripts\new-win7-app.ps1 -Name salon -Preset restaurant -Accent amber
.\scripts\new-win7-app.ps1 -Name clasica -Preset dashboard -Style win7
.\scripts\new-win7-app.ps1 -Name facturas -Preset blueprint -Accent emerald
```

- `-Lean` deja `default = []` en `Cargo.toml`: usa Segoe UI/Tahoma del sistema y el exe pesa 1,09 MB menos.
- `-Accent cobalt|emerald|amber|crimson|slate|violet|teal` cambia el acento del kit (enum `Win7Accent`) y el RGB del icono incrustado.

## Estilos

`-Style` elige el kit con el que nace la app. El default es `modern`.

| Estilo | Kit | Cómo se ve |
| :--- | :--- | :--- |
| `modern` (default) | `Kit::modern` / `Kit::modern_with_accent` | Estética 2026: superficies sin borde, una elevación, botones planos, chips tintados, tabla de 34 pt con la fuente del cuerpo, barra de título a la izquierda y escala 13 pt. |
| `win7` | `Kit::win7` / `Kit::win7_with_accent` | Fidelidad Windows 7: hairlines, cromo Aero, chips llenos, tabla densa de 28 pt, título centrado con badge y escala 14 pt. |
| `vercel` | `Kit::vercel` | Negro y blanco, bordes de un punto, radios de 6, sin brillo ni sombras. El botón primario es negro sólido. |

El acento funciona igual en los dos estilos: `-Accent` reescribe el enum `Win7Accent` y el RGB del icono del exe.

## Paletas

`-Palette` (solo con `-Preset blueprint`) tiñe la app entera con uno de los 19 degradados de `rune_kit::palettes`. La paleta manda sobre el estilo, el acento y el modo claro/oscuro: trae su fondo, su tinta y su acento, y el contraste se resuelve solo (4:1 mínimo).

```powershell
.\scripts\new-win7-app.ps1 -Name kyoto -Preset blueprint -Palette kyoto-dusk
.\scripts\new-win7-app.ps1 -Name limpia -Preset blueprint -Style vercel
```

En la app: `.palette("snow-country")`. Para ver otra sin recompilar: `facturas.exe --snap snap.png --palette red-horizon`. El acento es la parada con más croma; en un degradado gris, el acento es la tinta.

```powershell
.\scripts\new-win7-app.ps1 -Name moderna -Preset dashboard                 # modern, default
.\scripts\new-win7-app.ps1 -Name clasica -Preset dashboard -Style win7
.\scripts\new-win7-app.ps1 -Name facturas -Preset blueprint -Accent emerald  # declarativa
```

## Tamaño y consumo

Medido en `CajaRapida-Win7` (Windows 7 SP1 x64, 96 DPI, backend CPU + GDI) con una app `hello` de 720×520:

| Variante | Cómo | Exe | Arranque | RSS | Cuándo |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Normal | `--release` | 12,55 MB | 44 ms | 12,6 MB | entrega; fuentes embebidas |
| `-Lean` | `--release` | 11,47 MB | 44 ms | 12,6 MB | el equipo ya tiene Segoe UI (Win7 la trae) |
| Mínimo | `--profile win7-size` | **8,07 MB** | 73 ms | 12,1 MB | pendrive o descarga lenta |

`win7-size` (`opt-level="z"` + LTO fat) recorta 36 % del tamaño y cuesta 29 ms de arranque. `-Lean` recorta 8,6 % sin costo. CPU en reposo: 0,00 % en las tres. Una app de dominio (`crm`, `restaurant`, 1500–1700 líneas) mide 4–5 MB más de RSS que la galería y sigue en cero.

## Qué resuelve

| Bloqueo de Rune stock | Solución en `runew7` |
| :--- | :--- |
| DX12 / Vulkan obligatorios | `rune-soft`: rasterizador CPU + presentador GDI `CreateDIBSection`/`BitBlt` |
| Símbolos posteriores a Win7 (`WaitOnAddress`, `ProcessPrng`, …) | YY-Thunks v1.2.3 (x64 y x86) enlazados por `rune-win7-build` |
| `vcruntime140.dll` | `+crt-static` en `.cargo/config.toml` |
| `SetWindowSubclass` sin ComCtl32 v6 | Manifiesto `RT_MANIFEST` generado en Rust puro |
| Icono de app ausente | Icono Rune 48/32/16 en `RT_ICON` + `RT_GROUP_ICON`, automático |
| Sin versión en Propiedades | `RT_VERSION` con `VS_VERSION_INFO` desde `[package] version` |
| Consumo en reposo | `STEADY` desactivado en backend software; perfiles `Full/Balanced/Retro` |

## Interfaz de la plantilla

Ventana **borderless** con barra propia, estado plano y una vista declarativa:

```rust
let k = kit(s.dark);                       // Kit::win7 + acento calibrado a WCAG AA
let bar = WindowTitlebar::new("Mi App Win7")
    .subtitle("Win7 SP1 · CPU + GDI")
    .badge("v0.1")
    .trailing(speed)                       // SegmentedControl Full | Balanceado | Retro
    .build_for::<State>(&k);

let cash = StatCard::new("Tareas hechas", "1 de 4")
    .subtitle("filtro: Todas")
    .build(&k)
    .key("stat-done");

App::new(AppSpec {
    on_key: Some(on_key),                  // + − 1..3 Ctrl+D
    ..AppSpec::new("Mi App Win7", (720.0, 520.0), State::default, view)
})
.window_options(WindowOptions { borderless: true, ..Default::default() })
.perf_profile(PerfProfile::Balanced)
.run();
```

`WindowTitlebar` da arrastre, doble clic para maximizar y botones de minimizar / maximizar / cerrar. Los controles de `.trailing(...)` conservan sus pulsaciones dentro de la región de arrastre. `Kit::win7(dark)` calibró el acento cobalto, los bordes y la escala 13 pt para 96 DPI sobre `rune-soft`; `kit()` en la plantilla resuelve la luminosidad del acento con la misma regla (5.2:1 claro, 4.6:1 oscuro), así que `-Accent` nunca rompe el contraste.

`Button::primary` es el acento del kit (`bg_accent` bajo `text_contrast`): la acción principal de la pantalla. `Button::contrast` da el relleno de contraste negro; `Button::danger` pinta peligro con el par que el tema define, rojo sólido cuando su tinta no trae matiz propio (Windows 7 usa blanco, que sobre el tema oscuro pintaría el botón como un neutro). Los siete acentos pasan AA sobre su tinta en las dos apariencias, mínimo 5.30:1.

Cada elemento accesible lleva `.key("...")`: los tests lo usan con `Runtime::presented` y `--crop`/`--tree` desde la línea de comandos.

## Iconos y metadata del exe

`build.rs` llama a `Win7Build::new().app_name(...).product_name(...).version_str(...).icon_accent(...).apply()`. El helper genera el icono Rune (48x48, 32x32 y 16x16) en Rust puro y lo empotra como `RT_ICON` + `RT_GROUP_ICON`; además escribe `RT_VERSION` con ProductName, FileDescription, CompanyName, FileVersion y LegalCopyright. No hacen falta `rc.exe`, `cvtres.exe` ni un `.ico` en el repo.

Icono propio: dejá `assets/app.ico` en la app (el `build.rs` lo detecta solo) o llamá a `.icon_ico("assets/app.ico")`. En runtime, `rune::set_app_icon(bytes)` cambia el icono de la ventana.

## Arquitectura

| Crate / directorio | Propósito |
| :--- | :--- |
| `crates/rune` | Rune con `win7-lean`, `software-backend`, `PerfProfile`, `--snap` headless y guardas Win7. |
| `crates/rune-soft` | Rasterizador CPU (BGRA32, LUTs sRGB, `stem_contrast`, fast-paths, rim de Retro) y superficie GDI. |
| `crates/rune-kit` | `Kit::win7`, `WindowTitlebar`, `StatCard`, `StatusBar` y componentes accesibles. |
| `crates/rune-win7-build` | `build.rs`: YY-Thunks, subsistema `6.01`, manifiesto ComCtl32 v6, icono y `VS_VERSION_INFO`. |
| `crates/win7-audit` | CLI que audita PE32/PE32+: imports, subsistema, manifiesto, icono y versión. |
| `scripts/` | `new-win7-app.ps1` (`-Preset`, `-Lean`, `-Accent`), `dev-win7.ps1` (`-Snap`, `-Tree`, `-Audit`, `-Watch`, `-Vm`), `ship-win7.ps1` (`-Zip`, `-Lean`), `win7_mcp.py`. |
| `templates/win7-app/presets/` | Fuentes `main.rs` de `dashboard`, `crud`, `crm`, `restaurant` y `settings`. |
| `templates/win7-app` | Plantilla lista para copiar (preset `starter`). |

## Compilación y auditoría manuales

```powershell
rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
cd apps\mi-app-win7
cargo build --release --target x86_64-pc-windows-msvc
cd ../..
cargo run -p win7-audit -- target/x86_64-pc-windows-msvc/release/mi-app-win7.exe --require-manifest
```

Perfiles: `win7-fast` (iteración, compila rápido), `release` (`opt-level = 3`, LTO thin), `win7-size` (`opt-level = z`, LTO fat). El linker debe ser **`link.exe` de MSVC**: YY-Thunks se entrega como objeto COFF y `rust-lld` no lo enlaza. No cambies el linker a `rust-lld`.

Features de la app: `default = ["embedded-fonts"]`, más `svg` opt-in. La dependencia ya pide `rune` con `default-features = false` y `win7-lean`, así que:

- `cargo build --no-default-features` (o `-Lean`) → fuentes del sistema, binario más chico.
- `cargo build --features svg` → suma `resvg` para cargar SVG.

## Flujo con agentes

```powershell
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\antes.png    # PNG 1x en la ruta pedida
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Tree                   # PNG + <snap>.tree.json
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Audit                  # build + win7-audit
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\rango.png -Scene Semana
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Vm                     # build + auditoría + VM + captura
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Vm -Watch -DebounceMs 600
.\scripts\dev-win7.ps1 -Package mi-app-win7 -Snap snap\lean.png -Lean
```

`-Snap` es una ruta (relativa al directorio actual o absoluta) y crea la carpeta si falta; sin `-Snap` ni `-Vm` el script hace el snapshot por defecto en `<app>\snap\<nombre>.png`. `-Tree` agrega `--tree` al mismo render y escribe el árbol con rects. `-Audit` compila y ejecuta `win7-audit --require-manifest` sin copiar nada a la VM. `-Watch` espera `-DebounceMs` (400 por defecto) de calma en `src\` antes de repetir, e imprime la duración de cada compilación y snapshot en ms.

`-Vm` audita, copia el exe a `vm-share\`, usa `scripts/win7_mcp.py` contra `win7-guest-mcp` en `CajaRapida-Win7` (127.0.0.1:18765), lanza la app y guarda `snap\<nombre>-vm.png`.

El mismo exe acepta `--snap out.png`, `--tree out.json`, `--script FILE.json`, `--trace out.jsonl` y `--crop KEY` sin abrir ventana ni usar GPU.

## Variables

```powershell
$env:RUNE_WIN7_PROFILE = "retro"   # retro | balanced | full
$env:RUNE_GPU_BACKEND = "software" # con win7-lean es el default
```

## Documentación

- [Guía completa de Windows 7](docs/WIN7-GUIDE.md) — features, perfiles, DPI, presets, scripts, auditoría, checklist de SP1 y solución de problemas.
- [Plan maestro](PLAN.md) — diagnóstico técnico, arquitectura y fases.

## Licencia

MIT. Ver [LICENSE](LICENSE).
