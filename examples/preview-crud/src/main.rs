//! Vista previa de rune-kit Crud: una app de gestion en unas pocas lineas.
//!
//!     cargo run --profile win7-fast -p preview-crud -- --snap crud-preview.png --scale 1
//!     cargo run --profile win7-fast -p preview-crud -- --scene form --snap crud-form.png --scale 1

use rune::{AppSpec, Cx, El, PerfProfile, Tx, WindowOptions};
use rune_kit::{Crud, CrudEvent, CrudField, CrudRow, CrudSpec, CrudState, FieldKind, Kit};

const WINDOW: (f32, f32) = (900.0, 600.0);

fn spec() -> CrudSpec {
    CrudSpec {
        title: "Contactos",
        singular: "Contacto",
        fields: vec![
            CrudField { key: "name", label: "Nombre", kind: FieldKind::Text, required: true, width: 150.0, hint: None },
            CrudField { key: "company", label: "Empresa", kind: FieldKind::Text, required: false, width: 150.0, hint: None },
            CrudField { key: "email", label: "Email", kind: FieldKind::Text, required: false, width: 170.0, hint: None },
            CrudField { key: "phone", label: "Teléfono", kind: FieldKind::Text, required: false, width: 110.0, hint: None },
            CrudField { key: "active", label: "Estado", kind: FieldKind::Bool, required: false, width: 70.0, hint: None },
            CrudField {
                key: "since", label: "Alta", kind: FieldKind::Date, required: false, width: 100.0,
                hint: Some("AAAA-MM-DD".into()),
            },
        ],
        search: true,
        page_size: 50,
    }
}

fn init() -> CrudState {
    let mut state = CrudState::new();
    const DATA: [(&str, &str, &str, &str, bool, &str); 8] = [
        ("Ana Álvarez", "Café, S.A.", "ana@cafe.es", "600 100 101", true, "2024-01-15"),
        ("Beto Benítez", "Talleres Norte", "beto@norte.es", "600 100 102", true, "2024-02-03"),
        ("Carla Cruz", "Editorial Sur", "carla@sur.es", "600 100 103", false, "2024-03-21"),
        ("Diego Díaz", "Molinos, S.L.", "diego@molinos.es", "600 100 104", true, "2024-04-08"),
        ("Elsa Egea", "Librería Central", "elsa@libreria.es", "600 100 105", false, "2024-05-17"),
        ("Franco Frías", "Talleres Norte", "franco@norte.es", "600 100 106", true, "2024-06-30"),
        ("Gloria Gómez", "Café, S.A.", "gloria@cafe.es", "600 100 107", true, "2024-07-12"),
        ("Hugo Herrera", "Editorial Sur", "hugo@sur.es", "600 100 108", false, "2024-08-25"),
    ];
    for row in DATA.iter() {
        state.rows.push(CrudRow {
            cells: vec![row.0.into(), row.1.into(), row.2.into(), row.3.into(), row.4.to_string(), row.5.into()],
        });
    }
    state
}

fn handle(state: &mut CrudState, event: CrudEvent<'_>, _tx: &mut Tx) {
    match event {
        CrudEvent::Export => eprintln!("{}", state.to_csv(&spec())),
        CrudEvent::Import => {
            state.import_csv(&spec(), "name,company
Importado,De prueba
");
        }
        _ => {}
    }
}

fn view(state: &CrudState, _cx: &mut Cx<CrudState>) -> El {
    Crud::new(state, &spec()).on(handle).build(&Kit::win7(false)).size(WINDOW.0, WINDOW.1)
}

/// Segunda captura: el formulario abierto con un alta a medias.
fn form_scene(state: &mut CrudState) {
    let spec = spec();
    state.begin_new(&spec);
    state.set_field(0, "Ejemplo Álvarez".into());
    state.set_field(1, "Café, S.A.".into());
    state.set_field(2, "ejemplo@cafe.es".into());
    state.set_field(3, "600 000 000".into());
    state.set_field(4, "true".into());
    state.set_field(5, "2026-11-30".into());
}

static SCENES: &[(&str, fn(&mut CrudState))] = &[("form", form_scene)];

fn main() {
    let spec = AppSpec { scenes: SCENES, ..AppSpec::new("Rune Crud Preview", WINDOW, init, view) };
    rune::App::new(spec)
        .perf_profile(PerfProfile::Balanced)
        .window_options(WindowOptions { borderless: true, resizable: true, ..Default::default() })
        .run();
}
