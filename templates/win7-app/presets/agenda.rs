//! Preset agenda: libreta de contactos y agenda de llamados del día.
//!
//! Usa SplitView: a la izquierda la lista de contactos (nombre + empresa), a la
//! derecha el detalle con teléfono, email, notas y los botones "Llamar hoy" y
//! "Marcar realizado". "Llamar hoy" agrega el contacto a la lista del día.
//! KPIs: contactos, llamados pendientes y llamados de los últimos 7 días.
//! Escala de 13 pt, tema claro/oscuro y sin unwrap.

use rune::{
    App, AppSpec, Cx, El, PerfProfile, TextEdit, Tx, WindowOptions, col, row, text,
};
use rune_kit::{
    Badge, BadgeTone, Button, ButtonVariant, ControlSize, Kit, PaneState, Sidebar, SidebarRow,
    SidebarSection, SplitView, StatCard, StatusBar, TextInput, TextScale, Toolbar, Win7Accent,
};

const WINDOW: (f32, f32) = (1000.0, 700.0);
const ACCENT: Win7Accent = Win7Accent::Cobalt;

struct Contacto {
    nombre: &'static str,
    empresa: &'static str,
    telefono: &'static str,
    email: &'static str,
    notas: Vec<&'static str>,
}

struct Llamado {
    contacto: usize,
    hora: &'static str,
    hecho: bool,
}

struct State {
    dark: bool,
    sidebar: PaneState,
    query: TextEdit,
    actual: usize,
    contactos: Vec<Contacto>,
    llamados: Vec<Llamado>,
    aviso: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dark: false,
            sidebar: PaneState::new(264.0).range(208.0, 340.0),
            query: TextEdit::default(),
            actual: 0,
            contactos: vec![
                Contacto { nombre: "Laura Cáceres", empresa: "Distribuidora Norte", telefono: "11 4567-2210", email: "laura@disnorte.com.ar", notas: vec!["Pide presupuesto de la línea nueva", "Llamar después de las 15:00"] },
                Contacto { nombre: "Mariano Godoy", empresa: "Estudio Márquez", telefono: "11 6123-9904", email: "mariano@estudiomarquez.com", notas: vec!["Renovación de contrato en diciembre"] },
                Contacto { nombre: "Silvia Aranda", empresa: "Clínica del Sur", telefono: "11 2233-7781", email: "silvia@clinicadelsur.com.ar", notas: vec!["Interesada en el plan anual", "Enviar catálogo por correo"] },
                Contacto { nombre: "Hernán Bustos", empresa: "Transportes Río", telefono: "11 5555-1032", email: "hernan@transportesrio.com", notas: vec!["Pendiente la factura de octubre"] },
                Contacto { nombre: "Daniela Quiroga", empresa: "Farmacia Central", telefono: "11 4098-7764", email: "dani@farmaciacentral.com.ar", notas: vec!["Consultó por descuento por volumen"] },
                Contacto { nombre: "Osvaldo Pereyra", empresa: "Taller Don Mario", telefono: "11 6777-1234", email: "osvaldo@tallerdonmario.com", notas: vec!["Confirmó la visita del jueves"] },
                Contacto { nombre: "Marisa López", empresa: "Editorial del Sur", telefono: "11 3321-8876", email: "marisa@editorialdelsur.com", notas: vec!["Entregar muestra antes del viernes"] },
                Contacto { nombre: "Alejandro Ruiz", empresa: "Ingeniería Fénix", telefono: "11 7890-4451", email: "ale@fenix-ing.com.ar", notas: vec!["Reunión de seguimiento mensual"] },
            ],
            llamados: vec![
                Llamado { contacto: 1, hora: "09:15", hecho: true },
                Llamado { contacto: 3, hora: "10:40", hecho: true },
                Llamado { contacto: 4, hora: "11:20", hecho: false },
                Llamado { contacto: 7, hora: "15:00", hecho: false },
            ],
            aviso: "Agenda del día - 4 contactos en cartera".to_owned(),
        }
    }
}

impl State {
    /// Índices de contactos que matchean la búsqueda por nombre o empresa.
    fn visibles(&self) -> Vec<usize> {
        let q = self.query.text.to_lowercase();
        (0..self.contactos.len())
            .filter(|&i| {
                q.is_empty()
                    || self.contactos[i].nombre.to_lowercase().contains(&q)
                    || self.contactos[i].empresa.to_lowercase().contains(&q)
            })
            .collect()
    }

    /// (contactos, llamados pendientes hoy, llamados de los últimos 7 días).
    fn kpis(&self) -> (usize, usize, usize) {
        let pendientes = self.llamados.iter().filter(|l| !l.hecho).count();
        (self.contactos.len(), pendientes, 9 + self.llamados.iter().filter(|l| l.hecho).count())
    }

    fn llamar_hoy(&mut self) {
        if self.llamados.iter().any(|l| l.contacto == self.actual && !l.hecho) {
            self.aviso = format!("{} ya está en la lista de hoy", self.contactos[self.actual].nombre);
            return;
        }
        let hora = ["09:30", "11:00", "13:30", "16:00", "17:30"][self.llamados.len() % 5];
        self.llamados.push(Llamado { contacto: self.actual, hora, hecho: false });
        self.aviso = format!("Llamar hoy a {}", self.contactos[self.actual].nombre);
    }

    fn marcar(&mut self) {
        if let Some(l) = self.llamados.iter_mut().find(|l| !l.hecho) {
            l.hecho = true;
            self.aviso = format!("Llamado completado: {}", self.contactos[l.contacto].nombre);
        }
    }
}

fn kit(dark: bool) -> Kit { Kit::modern_with_accent(dark, ACCENT) }
fn type13() -> TextScale { TextScale::new(13.0, 1.2) }

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = kit(s.dark);
    let c = &k.c;

    let mut filas = Vec::new();
    for i in s.visibles() {
        let contacto = &s.contactos[i];
        filas.push(
            SidebarRow::new(contacto.nombre)
                .subtitle(contacto.empresa)
                .selected(i == s.actual)
                .on_select(move |st: &mut State, _: &mut Tx| {
                    st.actual = i;
                    st.aviso = format!("Contacto: {}", st.contactos[i].nombre);
                })
                .build(&k)
                .key(format!("contact-{i}")),
        );
    }
    let sidebar = Sidebar::new()
        .label("Contactos")
        .section(SidebarSection::new("Contactos").count(s.contactos.len()).rows(filas))
        .build(&k);

    let tema = Button::new(if s.dark { "Claro" } else { "Oscuro" })
        .control_size(ControlSize::Mini).variant(ButtonVariant::Ghost)
        .on_press(|st: &mut State| st.dark = !st.dark).build(&k).key("theme");
    let buscar = TextInput::new(&s.query)
        .placeholder("Buscar contacto o empresa").label("Buscar contactos")
        .clear_button().width(Some(250.0))
        .on_edit(|st: &mut State| &mut st.query)
        .on_change(|_: &mut State, _: &mut Tx| {})
        .build(&k).key("search");
    let toolbar = Toolbar::new().title("Agenda de contactos")
        .leading(tema).trailing(buscar);

    let contacto = s.contactos.get(s.actual).unwrap_or(&s.contactos[0]);
    let (n_contactos, pendientes, ultimos) = s.kpis();
    let kpis = row().key("kpis").w_full().gap(10.0)
        .child(StatCard::new("Contactos", n_contactos.to_string()).subtitle("en la libreta").build(&k).key("stat-0").grow(1.0))
        .child(StatCard::new("Llamados pendientes", pendientes.to_string()).subtitle("para hoy").accent(c.warning.icon).build(&k).key("stat-1").grow(1.0))
        .child(StatCard::new("Últimos 7 días", ultimos.to_string()).subtitle("llamados registrados").accent(c.success.icon).build(&k).key("stat-2").grow(1.0));

    let llamar = Button::new("Llamar hoy").control_size(ControlSize::Small)
        .variant(ButtonVariant::Accent).on_press(|st: &mut State| st.llamar_hoy())
        .build(&k).key("call-today");
    let marcar = Button::new("Marcar realizado").control_size(ControlSize::Small)
        .variant(ButtonVariant::Neutral).on_press(|st: &mut State| st.marcar())
        .build(&k).key("done-call");

    let mut notas = col().key("notes").w_full().gap(4.0);
    for (i, nota) in contacto.notas.iter().enumerate() {
        notas = notas.child(
            row().key(format!("nota-{i}")).w_full().gap(6.0).center_y()
                .child(text("•").font(type13().body_strong).color(c.icon_accent))
                .child(text(*nota).font(type13().body).color(c.text_base).truncate().grow(1.0)),
        );
    }

    let mut hoy = col().key("calls-today").w_full().gap(4.0);
    for (i, llamado) in s.llamados.iter().enumerate() {
        let nombre = s.contactos.get(llamado.contacto).map_or("", |ct| ct.nombre);
        hoy = hoy.child(
            row().key(format!("call-{i}")).w_full().h(30.0).px(8.0).gap(8.0).center_y()
                .radius(k.radius.sm).fill(c.layer_01)
                .child(text(llamado.hora).font(type13().mono).color(c.text_muted))
                .child(text(nombre).font(type13().body).color(c.text_base).grow(1.0).truncate())
                .child(Badge::new(if llamado.hecho { "Hecho" } else { "Pendiente" })
                    .tone(if llamado.hecho { BadgeTone::Success } else { BadgeTone::Warning })
                    .build(&k).key(format!("call-badge-{i}"))),
        );
    }

    let main = col().key("detail").w_full().h_full().min_h(0.0).padding(14.0).gap(8.0).fill(c.page)
        .child(kpis)
        .child(text("Ficha del contacto").key("section-title").font(type13().body_strong).color(c.text_base))
        .child(row().key("contact-head").w_full().gap(8.0).center_y()
            .child(text(contacto.nombre).key("contact-name").font(type13().subheading).color(c.text_base).grow(1.0))
            .child(Badge::new(contacto.empresa).tone(BadgeTone::Accent).build(&k).key("contact-company")))
        .child(row().key("contact-data").w_full().gap(18.0)
            .child(text(contacto.telefono).key("contact-phone").font(type13().mono).color(c.text_base))
            .child(text(contacto.email).key("contact-email").font(type13().body).color(c.text_muted).truncate()))
        .child(text(format!("Notas ({})", contacto.notas.len())).key("notes-title").font(type13().body_strong).color(c.text_muted))
        .child(notas)
        .child(row().key("actions").w_full().gap(8.0).child(llamar).child(marcar))
        .child(text("Llamados de hoy").key("calls-title").font(type13().body_strong).color(c.text_muted))
        .child(hoy.grow(1.0).shrink().min_h(0.0));

    let status = StatusBar::new().left(s.aviso.clone())
        .badge(if s.dark { "Oscuro" } else { "Claro" }, c.success)
        .right(format!("{} de {} contactos", s.visibles().len(), s.contactos.len()))
        .build(&k).key("status-bar");

    col().key("root").w_full().h_full().fill(c.page)
        .child(SplitView::new(main)
            .sidebar(&s.sidebar, |st: &mut State| &mut st.sidebar, sidebar)
            .toolbar(toolbar)
            .titlebar_inset(cx.titlebar_inset())
            .build(&k)
            .grow(1.0))
        .child(status)
}

pub fn app(title: &'static str) {
    let spec = AppSpec::new(title, WINDOW, State::default, view);
    App::new(spec)
        .window_options(WindowOptions { borderless: true, ..Default::default() })
        .perf_profile(PerfProfile::Balanced)
        .run();
}

fn main() {
    // Si este proceso es el relanzador de una actualizacion, espera al proceso viejo y
    // abre la app nueva. Devuelve enseguida en un arranque normal.
    rune_kit::handle_relaunch();
    app("Mi App Win7"); }

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};
    use super::*;

    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = Runtime::new(State::default(), view, size, Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("sin elemento {key}")).0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..8 { rt.frame(1.0 / 60.0); }
    }

    #[test]
    fn la_agenda_tiene_lista_detalle_y_kpis() {
        let rt = runtime(WINDOW);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in ["root", "sidebar", "contact-0", "detail", "kpis", "stat-0", "stat-1", "stat-2", "section-title", "contact-name", "contact-phone", "notes", "calls-today", "call-today", "done-call", "search", "theme", "status-bar"] {
            assert!(at(key).is_some(), "falta {key}");
        }
        assert_eq!((type13().body_strong.size, type13().body_strong.weight), (13.0, 600.0));
        assert_eq!(rt.state.kpis(), (8, 2, 11));
    }

    #[test]
    fn la_busqueda_filtra_la_lista_de_contactos() {
        let mut rt = runtime(WINDOW);
        assert_eq!(rt.state.visibles().len(), 8);
        rt.state.query.text = "clínica".to_owned();
        for _ in 0..12 { rt.frame(1.0 / 60.0); }
        assert_eq!(rt.state.visibles().len(), 1);
        assert!(rt.find("contact-2").is_some());
        assert!(rt.state.visibles() == vec![2]);
    }

    #[test]
    fn llamar_hoy_agrega_un_llamado_y_marcarlo_lo_cierra() {
        let mut rt = runtime(WINDOW);
        tap(&mut rt, "call-today");
        assert_eq!(rt.state.llamados.len(), 5);
        assert_eq!(rt.state.kpis().1, 3);
        assert!(rt.state.aviso.contains("Laura Cáceres"));
        tap(&mut rt, "done-call");
        assert_eq!(rt.state.kpis().1, 2);
        assert!(rt.state.llamados.iter().any(|l| l.hecho && l.contacto == 4));
    }

    #[test]
    fn el_modo_oscuro_y_el_layout_entran_en_800x600() {
        let mut rt = runtime((800.0, 600.0));
        tap(&mut rt, "theme");
        assert!(rt.state.dark);
        let els = rt.elements();
        for key in ["root", "sidebar", "detail", "kpis", "stat-0", "stat-2", "section-title", "contact-name", "notes", "calls-today", "call-today", "done-call", "search", "theme", "status-bar"] {
            let e = els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("sin {key}"));
            let [x, y, w, h] = e.rect;
            assert!(x >= -0.5 && y >= -0.5 && x + w <= 800.5 && y + h <= 600.5, "{key} se sale: {:?}", e.rect);
            let [vx, vy, vw, vh] = e.visible;
            assert!((vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5 && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5, "{key} recortado");
        }
    }
}
