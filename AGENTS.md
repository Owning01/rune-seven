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

## Trampas conocidas

**Firmar con PowerShell 5.1.** `[System.Security.Cryptography.HMACSHA256]::Create()` devuelve un **HMACSHA1** de 160 bits: `Create()` es el método estático heredado de `HMAC` y no el del tipo. La firma sale de 40 hex y `license::verify` la rechaza. Usá siempre `[System.Security.Cryptography.HMACSHA256]::new($clave)`, que da los 64 hex correctos. Lo usa `scripts/make-license.ps1`.

**Reformatear Windows invalida la licencia.** `machine_id()` es SHA-256 de `COMPUTERNAME` más el serial del volumen del sistema, en 12 hex. Un formateo cambia el serial y a veces el nombre: el equipo pasa a tener otro id y la licencia cae en `WrongMachine`. Hay que pedir el id nuevo y emitir otra.

**Un rojo con el árbol ocupado no cuenta.** Con varios `cargo` compilando a la vez se vio un test fallar una vez y pasar en las tres corridas siguientes. Corré `scripts/test-all.ps1` con la máquina quieta antes de creer un fallo.
