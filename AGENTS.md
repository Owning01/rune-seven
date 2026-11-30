# runew7 — reglas para agentes

Apps nativas de Windows 7 SP1 con estética de 2026. Rust, render CPU + GDI, sin DX12 ni Vulkan, 96 DPI.

## Fuente de verdad

**[docs/manual/index.html](docs/manual/index.html)** (o doble clic en `MANUAL.html`).

Antes de escribir UI, buscá el componente en el manual. Tiene el inventario completo con firmas reales, los tokens de `Kit::modern` y `Kit::win7`, los seis presets y las recetas. Si el código y el manual no coinciden, el manual está mal: se corrige leyendo el archivo, nunca al revés.

## Territorios

| Zona | Regla |
| :--- | :--- |
| `crates/rune` | Motor. No se toca: este repo solo lo consume. |
| `crates/rune-kit` | Componentes y kits. Un cambio de token se mide en captura, no solo en test. |
| `templates/win7-app` | Plantilla de apps nuevas y sus presets. |
| `scripts` | Flujo: crear, desarrollar, medir, empaquetar. |
| `docs/manual` | Documentación. Se regenera con los comandos de su README. |

## Verificación

- Gate real por paquete: `cargo test -p rune-kit --lib` y `cargo clippy -p rune-kit --no-deps --lib -- -D warnings`.
- `cargo clippy --tests` falla por `unwrap()` preexistentes en `crates/rune-kit/tests`; no es un problema nuevo.
- No medir rendimiento con otro `cargo` compilando: los números salen falsos.
- Un test de contraste no ve una forma. Si quitás un borde, una sombra o un relleno, mirá la captura al 3×.

## Estilo de código

- Sin `unwrap()` ni `expect()` fuera de tests.
- Dinero en centavos (`i64`), nunca `f32`.
- Nada de dependencias nuevas para algo que entra en 100 líneas.
- `Kit` es una struct pública: agregarle un campo rompe los constructores literales de afuera. Buscá los literales antes de tocarla.

## Commit

Commiteá el cambio con su razón. Preguntá antes de hacer push.
