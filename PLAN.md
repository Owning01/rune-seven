# Plan Maestro: Rune para Windows 7 (`runew7`)

Hacer que **Rune** (`G:\Proyectos\_herramientas\rune`) funcione de forma nativa, rápida, liviana y ultra-fácil de empaquetar en **Windows 7 SP1 (x64 y x86)** y **equipos viejos** (Core 2 Duo, Pentium, Celeron, Intel GMA / HD 2000-4000, 2–4 GB RAM, Aero ON/OFF, RDP y VMs), manteniendo 100% de compatibilidad con la API de Rune (`rune`, `rune-kit`, `rune-taffy`, `rune-motion`, `rune-mermaid`, `themes/opencode`).

---

## 1. Diagnóstico Técnico (Por qué Rune stock no corre en Windows 7)

1. **Bloqueo Gráfico (DX12 / Vulkan obligatorios)**:
   - `crates/rune` compila `wgpu` solo con `vulkan` y `dx12`. Windows 7 no tiene DirectX 12 (`d3d12.dll`), y las PCs viejas con Intel GMA / HD 2000-4000 / GPUs legacy no tienen drivers Vulkan.
   - Además, `wgpu` + `naga` + drivers agregan 150–250 MB de RAM y >250 ms de arranque.
   - **Solución**: aprovechar que `Runtime<S>` ya desacopla layout (`rune-taffy`), texto (`parley`+`swash` en `Atlas` CPU R8), imágenes (`ImageAtlas` CPU RGBA) y emite un stream plano de `Instance` (128 bytes POD, kinds `0..=13`). Creamos **`rune-soft`**: un rasterizador CPU optimizado (BGRA32 directo, LUTs sRGB sin `powf`, culling por bbox/clip, fast-paths opacos/rounded/glyph, dirty-rect tracking) + presentador Win32 GDI `CreateDIBSection` + `BitBlt` zero-copy.
2. **Bloqueo de Binario PE (Rust 1.78+ / Edition 2024)**:
   - Rust >= 1.78 enlaza `WaitOnAddress` (`api-ms-win-core-synch-l1-2-0.dll`), `ProcessPrng` (`bcryptprimitives.dll`) y `GetSystemTimePreciseAsFileTime` que no existen en Windows 7.
   - **Solución**: **`rune-win7-build`** enlaza automáticamente el objeto oficial `YY_Thunks_for_Win7.obj` (v1.2.3 x64 y x86 vendored), compila con `+crt-static`, fija `/SUBSYSTEM:WINDOWS,6.01` y embebe en Rust puro el manifiesto XML Win7 + `Microsoft.Windows.Common-Controls` v6 (requerido para `SetWindowSubclass` en `comctl32.dll`) + `dpiAware`.
3. **Bloqueos Win32 en Runtime y Rendimiento en PCs Viejas**:
   - `platform/win32/cloak.rs` usa `DWMWA_CLOAK` (Win8+); `platform/win32.rs` usa `DWMWA_CLOAKED` (Win8+) y `WDA_EXCLUDEFROMCAPTURE` (Win10 2004+).
   - `window/draw.rs` mantiene `STEADY` (1 segundo de redraws continuos a 60 FPS tras cada hover/clic para monitores G-SYNC de Win10/11), quemando CPU en equipos viejos.
   - `embedded-fonts` incrusta Inter siempre en nativo (~1.2 MB).
   - **Solución**: guardas limpias en Win32, pintura inicial síncrona en DIB antes de `ShowWindow`, desactivación de `STEADY` en backend software (0% CPU en reposo), perfiles `PerfProfile::{Full, Balanced, Retro}` y fuentes embebidas verdaderamente opcionales (fallback a `Segoe UI` / `Consolas` de Win7).
4. **Verificación Garantizada**:
   - **`win7-audit`**: parser PE32/PE32+ en Rust puro que audita la tabla de importaciones, delay-loads, versión de subsistema (`<= 6.01`) y recurso `RT_MANIFEST` de cada `.exe` generado para garantizar 0 imports de Win8/10/11 antes de desplegar.

---

## 2. Arquitectura del Workspace (`G:\Proyectos\_herramientas\runew7`)

| Crate / Directorio | Propósito | Responsable |
| :--- | :--- | :--- |
| `crates/rune-soft` | Rasterizador CPU de alto rendimiento (BGRA32, LUTs sRGB, fast-paths, dirty-rects, `PerfProfile`, `GdiSurface` `CreateDIBSection`+`BitBlt`) | Subagente A (`hy4-flash-free`) |
| `crates/rune-win7-build` | Helper de `build.rs`: enlace automático `YY_Thunks_for_Win7.obj` (x64/x86), subsistema 6.01 y generador puro-Rust de recurso `RT_MANIFEST` (ComCtl32 v6 + Win7 + DPI) | Subagente B (`hy4-flash-free`) |
| `crates/win7-audit` | Auditor CLI PE32/PE32+: verifica imports, delay-loads, subsistema y manifiesto contra baseline Windows 7 SP1 | Subagente C (`hy4-flash-free`) |
| `crates/rune` | Parche quirúrgico: features `software-backend`/`gpu-wgpu`/`win7-lean`, integración `rune-soft`+GDI en `window/` y `--snap`, guardas Win7 (`cloak`, `WDA`, `STEADY`), `PerfProfile`, fuentes opcionales | Subagente D (`hy4-flash-free`) |
| `examples/win7-pos`, `templates/win7-app`, `docs/WIN7-GUIDE.md` | Demo realista de negocio/POS con `rune-kit` + monitor de ms/frame + selector `Full/Balanced/Retro`, plantilla lista para copiar y guía de uso | Subagente E (`hy4-flash-free`) |

---

## 3. Fases de Ejecución y Criterios de Aceptación

- **Fase 0 (Completada)**: Bootstrap de `runew7`, copia de crates core desde `rune` y vendoring de `YY_Thunks_for_Win7.obj` v1.2.3 (x64 & x86).
- **Fase 1 (Paralelo — 4 subagentes `opencode-go/hy4-flash-free#high`)**: Implementación concurrente con propiedad exclusiva de archivos de `rune-soft`, `rune-win7-build`, `win7-audit` y parche de `crates/rune`.
- **Fase 2 (Integración y Compilación Real)**: `cargo test` en crates core, compilación `--release` con `+crt-static` + `YY-Thunks` de `hello` y validación headless `--snap`.
- **Fase 3 (Auditoría PE & Benchmarks)**: `win7-audit` PASS (0 imports Win8/10/11, subsistema `<= 6.01`, manifiesto embebido, tamaño compacto) + benchmark ms/frame en 1080p para `Full`, `Balanced` y `Retro`.
- **Fase 4 (Ergonomía Win7)**: Demo `examples/win7-pos`, plantilla `templates/win7-app` y documentación `README.md` + `docs/WIN7-GUIDE.md`.
