//! Vista previa de rune-kit: paleta de comandos y wizard de tres pasos en una pantalla.
//!
//!     cargo run --profile win7-fast -p preview-palette -- --snap palette-preview.png --scale 1

use rune::{AppSpec, Cx, El, PerfProfile, WindowOptions, col, row, text};
use rune_kit::{Command, CommandPalette, CommandPaletteState, Kit, Wizard, WizardState};

const WINDOW: (f32, f32) = (1200.0, 620.0);

fn commands() -> Vec<Command> {
    vec![
    Command {
        id: "new-contact",
        label: "Nuevo contacto".into(),
        hint: Some("Crear una ficha".into()),
        shortcut: Some("Ctrl+N".into()),
        keywords: "crear alta persona".into(),
    },
    Command {
        id: "new-group",
        label: "Nuevo grupo".into(),
        hint: Some("Agrupar contactos".into()),
        shortcut: None,
        keywords: "alta equipo".into(),
    },
    Command {
        id: "contactos",
        label: "Contacto".into(),
        hint: Some("Abrir la agenda".into()),
        shortcut: Some("Ctrl+Shift+C".into()),
        keywords: "lista agenda".into(),
    },
    Command {
        id: "refresh",
        label: "Actualizar".into(),
        hint: Some("Recargar la lista".into()),
        shortcut: Some("F5".into()),
        keywords: "recargar sincronizar".into(),
    },
    Command {
        id: "save",
        label: "Guardar".into(),
        hint: Some("Guardar los cambios".into()),
        shortcut: Some("Ctrl+S".into()),
        keywords: "persistir".into(),
    },
        Command {
            id: "print",
            label: "Imprimir".into(),
            hint: Some("Enviar a la impresora".into()),
            shortcut: None,
            keywords: "papel".into(),
        },
    ]
}

struct State {
    palette: CommandPaletteState,
    wizard: WizardState,
    last: &'static str,
}

fn init() -> State {
    State {
        palette: CommandPaletteState::with_query("nuev"),
        wizard: WizardState { step: 1, steps: 3, can_back: true, can_next: true, next_label: "Siguiente".into() },
        last: "Listo",
    }
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::win7(false);
    let wizard = Wizard::new(&s.wizard)
        .title("Nuevo contacto")
        .subtitle("Paso 2 de 3 - Datos de la persona")
        .width(460.0)
        .content(
            col()
                .key("preview-form")
                .gap(10.0)
                .child(text("Nombre: Ana").font(k.ty.ui).color(k.c.text_base))
                .child(text("Correo: ana@example.com").font(k.ty.ui).color(k.c.text_base))
                .child(text("Telefono: 555 0100").font(k.ty.ui).color(k.c.text_base)),
        )
        .host(
            |s: &mut State| &mut s.wizard,
            |s: &mut State| s.last = "Atras",
            |s: &mut State, finish| s.last = if finish { "Finalizar" } else { "Siguiente" },
            |s: &mut State| s.last = "Cancelar",
        )
        .build(&k);
    let cmds = commands();
    let palette = CommandPalette::new(&s.palette, &cmds)
        .host(
            |s: &mut State| &mut s.palette,
            |s: &mut State, id, _| s.last = id,
        )
        .build(&k);
    let page = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .child(row().key("wizard-area").w(500.0).h_full().child(wizard))
        .child(row().key("caption").w_full().h_full().center().child(text("Presiona Esc para cerrar la paleta")));
    rune_kit::root(page, [palette])
}

fn main() {
    let spec = AppSpec::new("Rune Palette Preview", WINDOW, init, view);
    rune::App::new(spec)
        .perf_profile(PerfProfile::Balanced)
        .window_options(WindowOptions {
            borderless: true,
            resizable: true,
            ..Default::default()
        })
        .run();
}
