//! Lo que el motor declarativo promete: declaracion valida, pantalla armada, datos en disco.

use std::path::PathBuf;

use super::*;
use crate::{ChartSpec, Entity, EntityField, Metric, Screen};

fn texts<'a>(els: &'a [rune::ElementInfo]) -> Vec<&'a str> {
    els.iter().filter_map(|e| e.text.as_deref()).collect()
}

fn texts_count(els: &[rune::ElementInfo], needle: &str) -> bool {
    texts(els).iter().any(|t| *t == needle)
}

fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rune-bp-{tag}-{}-{n}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).expect("carpeta temporal");
    dir
}

fn demo() -> &'static Blueprint {
    Box::leak(Box::new(
        Blueprint::new("Demostración", (1100.0, 700.0))
            .app_key("demo-bp")
            .entity(
                Entity::new("clientes", "Clientes", "Cliente")
                    .field(EntityField::text("nombre", "Nombre").required())
                    .field(EntityField::money("saldo", "Saldo"))
                    .field(EntityField::date("alta", "Alta"))
                    .order_by("nombre")
                    .sample(&[
                        &["Ana", "12.500,50", "2026-01-15"],
                        &["Beto", "900,00", "2026-02-02"],
                    ]),
            )
            .entity(
                Entity::new("facturas", "Facturas", "Factura")
                    .field(EntityField::text("numero", "Número").required().unique())
                    .field(EntityField::text("cliente", "Cliente").required())
                    .field(EntityField::money("total", "Total"))
                    .field(EntityField::date("fecha", "Fecha"))
                    .page_size(2),
            )
            .screen(Screen::list("clientes"))
            .screen(Screen::list("facturas"))
            .screen(
                Screen::dashboard("resumen", "Resumen")
                    .metric("Saldo total", Metric::sum("clientes", "saldo"))
                    .metric("Clientes", Metric::count("clientes"))
                    .chart(ChartSpec::bars("facturas", "total", "fecha")),
            )
            .screen(Screen::settings("Ajustes")),
    ))
}

fn state_in(dir: &PathBuf) -> AppState {
    AppState::open(demo(), Some(dir.clone()))
}

#[test]
fn el_blueprint_de_ejemplo_no_tiene_problemas() {
    let problems = demo().check();
    assert!(problems.is_empty(), "una app bien declarada no tiene problemas: {problems:?}");
}

#[test]
fn check_nombra_la_pantalla_y_el_campo_que_no_existen() {
    let broken = Box::leak(Box::new(
        Blueprint::new("Rota", (900.0, 600.0))
            .entity(Entity::new("clientes", "Clientes", "Cliente").field(EntityField::text("nombre", "Nombre")))
            .screen(Screen::list("proveedores"))
            .screen(
                Screen::dashboard("resumen", "Resumen")
                    .metric("Total", Metric::sum("clientes", "saldo"))
                    .metric("Cuenta", Metric::count("fantasma")),
            ),
    ));
    let problems = broken.check();
    assert!(
        problems.iter().any(|p| p.contains("proveedores")),
        "el error dice que pantalla: {problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("saldo")),
        "el error dice que campo: {problems:?}"
    );
    assert!(problems.iter().any(|p| p.contains("fantasma")), "{problems:?}");
}

#[test]
fn la_primera_pantalla_arma_barra_tabla_y_estado() {
    use rune::{Env, Runtime};

    let dir = temp_dir("render");
    let state = state_in(&dir);
    let mut rt = Runtime::new(state, super::view, (1100.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
    for key in ["kit-root", "bp-root", "bp-bar", "bp-table", "bp-search", "bp-new", "bp-export", "bp-status"] {
        assert!(at(key).is_some(), "falta {key}");
    }
    assert_eq!(at("bp-status").map(|e| e.role), Some("status"));
    let labels: Vec<&str> = els.iter().filter_map(|e| e.label.as_deref()).collect();
    assert!(labels.iter().any(|l| l.contains("Clientes")), "la pantalla aparece en la barra lateral: {labels:?}");
    assert!(texts_count(&els, "2 clientes"), "el conteo dice cuántas filas hay: {:?}", texts(&els));
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn alta_guarda_en_disco_y_sobrevive_al_reinicio() {
    let dir = temp_dir("commit");
    {
        let mut state = state_in(&dir);
        state.start_new(0);
        {
            let form = state.form.as_mut().expect("formulario abierto");
            form.cells[0] = "Carla".to_owned();
            form.cells[1] = "3.400,10".to_owned();
            form.cells[2] = "2026-03-04".to_owned();
        }
        assert!(state.commit_form(), "la fila es válida");
        assert_eq!(state.tables[0].rows.len(), 3);
    }
    let state = state_in(&dir);
    let row = state.tables[0].rows.last().expect("la fila quedó guardada");
    assert_eq!(row[0], "Carla");
    assert_eq!(row[1], "3.400,10", "el importe se guarda con dos decimales");
    assert_eq!(row[2], "2026-03-04");
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn un_campo_obligatorio_vacio_no_guarda_ni_pierde_lo_escrito() {
    let dir = temp_dir("required");
    let mut state = state_in(&dir);
    state.start_new(0);
    {
        let form = state.form.as_mut().expect("formulario abierto");
        form.cells[1] = "100".to_owned();
    }
    assert!(!state.commit_form());
    let form = state.form.as_ref().expect("el formulario sigue abierto");
    assert!(form.errors[0].as_deref().unwrap_or("").contains("obligatorio"), "{:?}", form.errors);
    assert_eq!(form.cells[1], "100", "lo escrito no se pierde");
    assert_eq!(state.tables[0].rows.len(), 2);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn editar_reemplaza_la_fila_y_borrar_la_saca_del_archivo() {
    let dir = temp_dir("edit");
    {
        let mut state = state_in(&dir);
        state.start_edit(0, 0);
        {
            let form = state.form.as_mut().expect("formulario abierto");
            form.cells[0] = "Ana María".to_owned();
        }
        assert!(state.commit_form());
        assert_eq!(state.tables[0].rows[0][0], "Ana María");
        state.delete_row(0, 1);
        assert_eq!(state.tables[0].rows.len(), 1);
    }
    let state = state_in(&dir);
    assert_eq!(state.tables[0].rows.len(), 1, "el borrado llegó al disco");
    assert_eq!(state.tables[0].rows[0][0], "Ana María");
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn un_valor_repetido_no_entra_en_un_campo_unico() {
    let dir = temp_dir("unique");
    let mut state = state_in(&dir);
    for numero in ["A-1", "A-1"] {
        state.start_new(1);
        {
            let form = state.form.as_mut().expect("formulario abierto");
            form.cells[0] = numero.to_owned();
            form.cells[1] = "Ana".to_owned();
        }
        drop(state.commit_form());
    }
    assert_eq!(state.tables[1].rows.len(), 1, "el segundo A-1 se rechaza");
    let message = state.form.as_ref().and_then(|f| f.errors[0].clone()).unwrap_or_default();
    assert!(message.contains("ya existe"), "{message}");
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn el_buscador_ignora_acentos_y_mayusculas() {
    let dir = temp_dir("search");
    let mut state = state_in(&dir);
    state.tables[0].rows.push(vec!["Ñandú".to_owned(), "100".to_owned(), "2026-05-01".to_owned()]);
    state.tables[0].search = rune::TextEdit::new("nandu");
    state.refresh(0);
    assert_eq!(state.tables[0].visible.len(), 1, "sin acentos encuentra igual");
    assert_eq!(state.tables[0].rows[state.tables[0].visible[0]][0], "Ñandú");
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn ordenar_por_saldo_compara_importes_y_no_texto() {
    let dir = temp_dir("sort");
    let mut state = state_in(&dir);
    state.tables[0].rows = vec![
        vec!["Ana".to_owned(), "90000".to_owned(), "2026-01-01".to_owned()],
        vec!["Beto".to_owned(), "1250050".to_owned(), "2026-01-02".to_owned()],
    ];
    state.tables[0].sort = Some((1, crate::SortDir::Ascending));
    state.refresh(0);
    let first = state.tables[0].rows[state.tables[0].visible[0]][0].clone();
    assert_eq!(first, "Ana", "900 es menos que 12.500,50 aunque el texto empiece con 9");
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn la_pagina_cuenta_filas_y_no_pasa_del_final() {
    let dir = temp_dir("pages");
    let mut state = state_in(&dir);
    state.tables[1].rows = (0..5)
        .map(|i| vec![format!("F-{i}"), "Ana".to_owned(), "100".to_owned(), "2026-02-01".to_owned()])
        .collect();
    state.refresh(1);
    state.page = 1;
    assert_eq!(state.page_summary(1), "1–2 de 5 · página 1 de 3");
    assert_eq!(state.page_start(), 0);
    assert_eq!(state.visible_page_len(), 2);
    state.tables[1].page = 2;
    assert!(!state.has_next_page(1));
    assert_eq!(state.visible_page_len(), 1);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn escribir_en_el_formulario_y_guardar_agrega_la_fila() {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let dir = temp_dir("typing");
    let mut state = state_in(&dir);
    state.start_new(0);
    let mut rt = Runtime::new(state, super::view, (1100.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);

    tap(&mut rt, "bp-input-nombre");
    for c in "Carla".chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        rt.frame(0.0);
    }
    // Lo escrito llega al estado antes de guardar: el formulario y la fila no se desincronizan.
    assert_eq!(rt.state.edits[0].text, "Carla");
    assert_eq!(rt.state.form.as_ref().map(|f| f.cells[0].clone()).unwrap_or_default(), "Carla");

    tap(&mut rt, "bp-form-save");
    assert!(rt.state.form.is_none(), "el diálogo se cierra al guardar");
    assert_eq!(rt.state.tables[0].rows.last().map(|r| r[0].clone()).unwrap_or_default(), "Carla");
    drop(rt);
    drop(std::fs::remove_dir_all(&dir));
}

fn tap(rt: &mut rune::Runtime<AppState>, key: &str) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("sin elemento {key}"))
        .0;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn una_segunda_instancia_abre_en_solo_lectura() {
    let dir = temp_dir("second");
    let first = state_in(&dir);
    let second = state_in(&dir);
    assert!(second.read_only, "el directorio ya lo tiene la primera: no se edita");
    assert_eq!(second.tables[0].rows.len(), 2, "las filas se pueden leer");
    let mut second = second;
    second.start_new(0);
    assert!(second.form.is_none(), "no se abre el alta en solo lectura");
    // Importar escribe: en solo lectura se rechaza antes de leer el archivo.
    let before = second.tables[0].rows.len();
    second.import(0);
    assert_eq!(second.tables[0].rows.len(), before, "no entran filas");
    assert!(
        second.banner.as_ref().is_some_and(|(tone, text)| *tone == Tone::Danger && text.contains("solo lectura")),
        "el aviso dice por qué: {:?}",
        second.banner
    );
    drop(first);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn el_dashboard_suma_los_importes_de_la_tabla() {
    use rune::{Env, Runtime};

    let dir = temp_dir("dash");
    let mut state = state_in(&dir);
    state.page = 2;
    let mut rt = Runtime::new(state, super::view, (1100.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let texts: Vec<&str> = els.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(texts.contains(&"13.400,50"), "12.500,50 + 900,00: {texts:?}");
    assert!(texts.iter().any(|t| t == &"Clientes"), "la métrica de conteo aparece");
    rt.state.page = 0;
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn una_fila_se_nombra_en_singular_y_page_size_cero_no_pagina() {
    let dir = temp_dir("todas");
    let blueprint = Box::leak(Box::new(
        Blueprint::new("Lista corta", (900.0, 600.0))
            .app_key("todas-bp")
            .entity(
                Entity::new("turnos", "Turnos", "Turno")
                    .field(EntityField::text("quien", "Quién").required())
                    .page_size(0)
                    .sample(&[&["Ana"], &["Beto"], &["Carla"], &["Dani"], &["Eva"]]),
            )
            .screen(Screen::list("turnos")),
    ));
    let mut state = AppState::open(blueprint, Some(dir.clone()));

    assert_eq!(state.page_count(0), 1, "page_size 0 es una sola pagina");
    assert_eq!(state.visible_page_len(), 5, "la pagina muestra todas las filas");
    assert_eq!(state.page_start(), 0);
    assert!(!state.has_next_page(0), "sin paginas no hay siguiente");
    assert_eq!(state.page_summary(0), "5 filas");
    assert_eq!(state.count_label(0), "5 turnos");

    state.tables[0].rows.truncate(1);
    state.refresh(0);
    assert_eq!(state.count_label(0), "1 turno", "una sola fila va en singular");

    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn cambiar_de_pantalla_cierra_el_formulario_y_la_seleccion() {
    let dir = temp_dir("goto");
    let mut state = state_in(&dir);

    state.start_new(0);
    assert!(state.form.is_some(), "el alta esta abierta");
    state.tables[0].selected = Some(0);

    state.go_to(1);
    assert_eq!(state.page, 1);
    assert!(state.form.is_none(), "el formulario de la pantalla anterior no sigue abierto");
    assert!(state.tables[0].selected.is_none(), "la seleccion no viaja entre pantallas");

    state.go_to(1);
    assert_eq!(state.page, 1, "ir a la pantalla en la que ya estas no cambia nada");
    state.go_to(9);
    assert_eq!(state.page, 1, "una pantalla que no existe se ignora");

    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn una_cuenta_rota_no_cierra_el_formulario_ni_pierde_lo_escrito() {
    let dir = temp_dir("computed-error");
    let roto = Box::leak(Box::new(
        Blueprint::new("Rota", (1100.0, 700.0))
            .entity(
                Entity::new("cosas", "Cosas", "Cosa")
                    .field(EntityField::text("nombre", "Nombre"))
                    .field(EntityField::computed(
                        "total",
                        "Total",
                        Computed::Sum { a: "nombre", b: "fantasma" },
                    )),
            )
            .screen(Screen::list("cosas")),
    ));
    let mut state = AppState::open(roto, Some(dir.clone()));
    state.start_new(0);
    state.form.as_mut().expect("alta").cells[0] = "Ana".to_owned();
    assert!(!state.commit_form(), "la cuenta rota no guarda");
    assert!(state.form.is_some(), "el diálogo sigue abierto");
    assert_eq!(
        state.form.as_ref().map(|f| f.cells[0].clone()).unwrap_or_default(),
        "Ana",
        "lo escrito no se pierde"
    );
    drop(state);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn una_fila_vieja_rellena_el_calculado_al_abrir_y_sin_operandos_queda_en_blanco() {
    let dir = temp_dir("computed-load");
    {
        let mut state = AppState::open(facturador(), Some(dir.clone()));
        // Dos filas escritas antes de existir el calculado: una con cantidad y precio, otra sin.
        state.tables[1].rows.push(vec![
            "F-9".to_owned(),
            "Ana".to_owned(),
            "4".to_owned(),
            "250,00".to_owned(),
            String::new(),
        ]);
        state.tables[1].rows.push(vec![
            "F-0".to_owned(),
            "Ana".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ]);
        state.persist(1);
    }
    let state = AppState::open(facturador(), Some(dir.clone()));
    let fila = |n: &str| {
        state.tables[1]
            .rows
            .iter()
            .find(|r| r.first().map(String::as_str) == Some(n))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(fila("F-9").get(4).map(String::as_str), Some("1.000,00"), "4 × 250,00");
    assert_eq!(
        fila("F-0").get(4).map(String::as_str),
        Some(""),
        "sin cantidad ni precio no se inventa un cero"
    );
    drop(state);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn check_avisa_si_el_producto_multiplica_dos_importes() {
    let roto = Box::leak(Box::new(
        Blueprint::new("Rota", (1100.0, 700.0))
            .entity(
                Entity::new("lineas", "Líneas", "Línea")
                    .field(EntityField::money("precio", "Precio"))
                    .field(EntityField::money("alicuota", "Alícuota"))
                    .field(EntityField::computed(
                        "total",
                        "Total",
                        Computed::Product { a: "precio", b: "alicuota" },
                    )),
            )
            .screen(Screen::list("lineas")),
    ));
    let problems = roto.check().join(" | ");
    assert!(problems.contains("cien veces"), "avisa del factor: {problems}");
}

#[test]
fn escape_cierra_la_lista_abierta_y_no_el_formulario() {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let dir = temp_dir("escape-select");
    let mut state = AppState::open(facturador(), Some(dir.clone()));
    state.page = 1;
    state.start_new(1);
    let mut rt = Runtime::new(state, super::view, (1100.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.state.form.as_mut().expect("alta").open_select = Some(1);
    rt.frame(0.0);
    let esc = KeyEvent { key: Key::Escape, mods: Mods::default() };
    rt.key(esc.clone());
    rt.frame(0.0);
    assert!(rt.state.form.is_some(), "el formulario sigue abierto");
    assert!(
        rt.state.form.as_ref().is_some_and(|f| f.open_select.is_none()),
        "la lista se cerro"
    );
    // El segundo Esc cierra el formulario.
    rt.key(esc);
    rt.frame(0.0);
    assert!(rt.state.form.is_none(), "sin lista abierta, Esc cierra el alta");
    drop(rt);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn una_paleta_tine_la_app_y_el_error_lista_las_que_hay() {
    let dir = temp_dir("paleta");
    let blueprint = Box::leak(Box::new(
        Blueprint::new("Con paleta", (900.0, 600.0))
            .app_key("paleta-bp")
            .palette("kyoto-dusk")
            .entity(Entity::new("cosas", "Cosas", "Cosa").field(EntityField::text("nombre", "Nombre")))
            .screen(Screen::list("cosas")),
    ));
    let state = AppState::open(blueprint, Some(dir.clone()));
    assert_eq!(state.palette.map(|p| p.key), Some("kyoto-dusk"), "la paleta queda resuelta");
    assert!(state.problems.is_empty(), "{:?}", state.problems);
    drop(std::fs::remove_dir_all(&dir));

    let rota = Box::leak(Box::new(
        Blueprint::new("Mala", (900.0, 600.0))
            .palette("no-existe")
            .entity(Entity::new("cosas", "Cosas", "Cosa").field(EntityField::text("nombre", "Nombre")))
            .screen(Screen::list("cosas")),
    ));
    let problems = rota.check();
    assert!(problems.iter().any(|p| p.contains("no-existe")), "nombra la que falta: {problems:?}");
    assert!(problems.iter().any(|p| p.contains("kyoto-dusk")), "y lista las que hay: {problems:?}");
}

/// Una app con dos entidades: facturas apuntan a clientes y calculan lo que salen.
fn facturador() -> &'static Blueprint {
    Box::leak(Box::new(
        Blueprint::new("Facturación", (1100.0, 700.0))
            .app_key("demo-facturas")
            .entity(
                Entity::new("clientes", "Clientes", "Cliente")
                    .field(EntityField::text("nombre", "Nombre").required().unique())
                    .sample(&[&["Ana"], &["Beto"]]),
            )
            .entity(
                Entity::new("facturas", "Facturas", "Factura")
                    .field(EntityField::text("numero", "Número").required())
                    .field(EntityField::link("cliente", "Cliente", "clientes", "nombre").required())
                    .field(EntityField::number("cantidad", "Cantidad"))
                    .field(EntityField::money("precio", "Precio"))
                    .field(EntityField::computed(
                        "total",
                        "Total",
                        Computed::Product { a: "cantidad", b: "precio" },
                    ))
                    .sample(&[&["F-1", "Ana", "2", "1.500,00", ""]]),
            )
            .screen(Screen::list("clientes"))
            .screen(Screen::list("facturas")),
    ))
}

#[test]
fn la_app_con_link_y_calculado_es_valida() {
    let problems = facturador().check();
    assert!(problems.is_empty(), "link y cuenta bien declarados: {problems:?}");
}

#[test]
fn check_avisa_si_el_link_o_la_cuenta_apuntan_a_la_nada() {
    let roto = Box::leak(Box::new(
        Blueprint::new("Rota", (1100.0, 700.0))
            .entity(
                Entity::new("clientes", "Clientes", "Cliente")
                    .field(EntityField::text("nombre", "Nombre")),
            )
            .entity(
                Entity::new("facturas", "Facturas", "Factura")
                    .field(EntityField::link("cliente", "Cliente", "proveedores", "nombre"))
                    .field(EntityField::link("vendedor", "Vendedor", "clientes", "apodo"))
                    .field(EntityField::text("texto", "Texto"))
                    .field(EntityField::money("precio", "Precio"))
                    .field(EntityField::computed(
                        "total",
                        "Total",
                        Computed::Sum { a: "texto", b: "precio" },
                    )),
            )
            .screen(Screen::list("facturas")),
    ));
    let problems = roto.check().join(" | ");
    assert!(problems.contains("proveedores"), "la entidad que no existe: {problems}");
    assert!(problems.contains("apodo"), "el campo que no existe del otro lado: {problems}");
    assert!(problems.contains("no es un número"), "un operando de texto: {problems}");
}

#[test]
fn el_ejemplo_resuelve_el_calculado_al_sembrar() {
    let dir = temp_dir("computed-seed");
    let state = AppState::open(facturador(), Some(dir.clone()));
    let total = state.tables[1].rows.first().and_then(|r| r.get(4)).cloned().unwrap_or_default();
    assert_eq!(total, "3.000,00", "2 × 1.500,00");
    drop(state);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn el_link_guarda_el_texto_y_sobrevive_al_renombre() {
    let dir = temp_dir("link");
    let mut state = AppState::open(facturador(), Some(dir.clone()));
    state.page = 1;
    state.start_new(1);
    {
        let form = state.form.as_mut().expect("el alta se abre");
        form.cells[0] = "F-2".to_owned();
        form.cells[1] = "Ana".to_owned();
        form.cells[2] = "3".to_owned();
        form.cells[3] = "1.000,00".to_owned();
    }
    assert!(state.commit_form(), "guarda con link y total calculado");
    let saved = state.tables[1].rows.last().cloned().unwrap_or_default();
    assert_eq!(saved.get(1).map(String::as_str), Some("Ana"), "el link guarda el nombre");
    assert_eq!(saved.get(4).map(String::as_str), Some("3.000,00"), "3 × 1.000,00");

    // El cliente cambia de nombre: la factura conserva lo que decía.
    state.page = 0;
    state.start_edit(0, 0);
    state.form.as_mut().expect("edición").cells[0] = "Ana María".to_owned();
    assert!(state.commit_form(), "el renombre se guarda");
    let old = state.tables[1].rows.last().cloned().unwrap_or_default();
    assert_eq!(old.get(1).map(String::as_str), Some("Ana"), "la factura no cambió de cliente");
    drop(state);
    drop(std::fs::remove_dir_all(&dir));
}

#[test]
fn importar_acepta_columnas_en_otro_orden_y_calcula_el_total() {
    use super::actions::import_rows;

    let spec = facturador().entity_named("facturas").expect("facturas existe");
    let rows = vec![
        ["Total", "Cliente", "Número", "Cantidad", "Precio"]
            .map(str::to_owned)
            .to_vec(),
        // La columna del total viene vacía: la cuenta la llena.
        ["", "Beto", "F-7", "2", "500,00"].map(str::to_owned).to_vec(),
        // Sin número: la fila no entra.
        ["", "Beto", "", "1", "500,00"].map(str::to_owned).to_vec(),
    ];
    let (accepted, rejected) = import_rows(spec, &[], &rows);
    assert_eq!(rejected, 1, "la fila sin número se rechaza");
    assert_eq!(accepted.len(), 1);
    assert_eq!(accepted[0], vec!["F-7", "Beto", "2", "500,00", "1.000,00"]);
}

#[test]
fn importar_respeta_un_total_que_viene_sin_cantidad_ni_precio() {
    use super::actions::import_rows;

    let spec = facturador().entity_named("facturas").expect("facturas existe");
    let rows = vec![
        ["Número", "Cliente", "Total"].map(str::to_owned).to_vec(),
        ["F-8", "Ana", "9.999,00"].map(str::to_owned).to_vec(),
    ];
    let (accepted, rejected) = import_rows(spec, &[], &rows);
    assert_eq!(rejected, 0, "la fila entra");
    assert_eq!(
        accepted[0][4], "9.999,00",
        "sin operandos no se recalcula: el total del archivo se conserva"
    );
}

#[test]
fn importar_no_duplica_un_campo_unico() {
    use super::actions::import_rows;

    let spec = facturador().entity_named("clientes").expect("clientes existe");
    let existing = vec![vec!["Ana".to_owned()]];
    let rows = vec![
        vec!["Nombre".to_owned()],
        vec!["Ana".to_owned()],
        vec!["Carla".to_owned()],
    ];
    let (accepted, rejected) = import_rows(spec, &existing, &rows);
    assert_eq!(rejected, 1, "Ana ya existe");
    assert_eq!(accepted, vec![vec!["Carla".to_owned()]]);
}

#[test]
fn el_formulario_ofrece_las_filas_del_otro_lado() {
    use rune::{Env, Runtime};

    let dir = temp_dir("link-options");
    let mut state = AppState::open(facturador(), Some(dir.clone()));
    state.page = 1;
    state.start_new(1);
    let mut rt = Runtime::new(state, super::view, (1100.0, 700.0), Env::new(false, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let texts: Vec<&str> = els.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(texts.iter().any(|t| *t == "Cliente"), "el campo se rotula: {texts:?}");
    // La caja del link está, y el total calculado se ve como resultado y no como entrada.
    assert!(rt.presented("bp-link-box-cliente").is_some(), "la caja del link existe");
    assert!(rt.presented("bp-computed-total").is_some(), "el calculado se muestra");
    // La lista se abre al tocar el campo y elegir una fila la escribe en el formulario. Sin el
    // estado de abierto en la app, el toque no mostraba nada.
    tap(&mut rt, "bp-link-cliente-trigger");
    assert!(rt.presented("bp-link-cliente-content").is_some(), "la lista de clientes se abre");
    assert!(texts.iter().any(|t| *t == "Ana"), "las filas del otro lado son las opciones");
    tap(&mut rt, "option0");
    let cell = rt.state.form.as_ref().map(|f| f.cells[1].clone()).unwrap_or_default();
    assert_eq!(cell, "Ana", "elegir una opción la deja en el campo");
    assert!(
        rt.state.form.as_ref().is_some_and(|f| f.open_select.is_none()),
        "elegir cierra la lista"
    );
    drop(rt);
    drop(std::fs::remove_dir_all(&dir));
}

