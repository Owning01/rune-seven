`docs/manual/index.html` es la fuente de verdad; si no coincide con el código, se corrige el manual.
`crates/rune` no se toca: este repo solo lo consume.
Gate: `cargo test -p rune-kit --lib` y `cargo clippy -p rune-kit --no-deps --lib`; sin `unwrap()` fuera de tests.
Actualizar el manual al hacer cambios sobre el framework.
