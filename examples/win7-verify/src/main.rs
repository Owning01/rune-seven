//! Verificación y galería de `rune` sobre Windows 7 SP1 (x64).
//!
//! Una ventana borderless de 640×540 con barra de título nativa, dos vistas en pestañas y una
//! barra de estado. Todo se dibuja con el rasterizador de software y Win32 GDI: sin DX12 ni
//! Vulkan.
//!
//! - **Verificación**: contador, interruptor de estado y selector de perfil de renderizado.
//!   Confirma que el motor responde a clics sobre Win7 y que el log crece.
//! - **Galería**: los componentes de `rune-kit` a 96 DPI con los tokens del kit Win7,
//!   en claro y en oscuro: botones primario/secundario/ghost/peligro, campos de texto,
//!   interruptores, casillas, segmentado, `StatCard` y `StatusBar`.
//!
//! Cada arranque y cada clic añade una línea a `%TEMP%\rune_win7_verify.log`.
//! Así una VM confirma interacción sin leer la pantalla.
//!
//! Verificación headless (1x, 96 DPI):
//! ```text
//! win7-verify.exe --snap verify-snap-light.png --scale 1
//! win7-verify.exe --snap verify-snap-dark.png --scene dark --scale 1
//! win7-verify.exe --snap verify-gallery-light.png --scene gallery --scale 1
//! win7-verify.exe --snap verify-gallery-dark.png --scene gallery-dark --scale 1
//! win7-verify.exe --snap verify-gallery-emerald.png --scene gallery-emerald --scale 1
//! ```

use rune::tok::TextStyle;
use rune::{
    AppSpec, Color, Cx, El, PerfProfile, TextEdit, WindowOptions, col, el, row, text, text_input,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Checkbox, ControlSize, Kit, SegmentedControl,
    StatCard, StatusBar, Switch, Tabs, Win7Accent, WindowTitlebar,
};

const WINDOW: (f32, f32) = (640.0, 540.0);
const LOG_FILE: &str = "rune_win7_verify.log";

const COUNTER: TextStyle = TextStyle::new(38.0, 750.0);

/// La vista que muestra la ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Verify,
    Gallery,
}

impl View {
    fn id(self) -> &'static str {
        match self {
            View::Verify => "verify",
            View::Gallery => "gallery",
        }
    }

    fn from_id(id: &str) -> View {
        if id == "gallery" { View::Gallery } else { View::Verify }
    }
}

struct State {
    counter: i32,
    active: bool,
    profile: PerfProfile,
    dark: bool,
    /// Esquema de acento del kit Win7 (7 esquemas de `Win7Accent::ALL`).
    accent: Win7Accent,
    view: View,
    /// La acción del último botón de la galería, como feedback en la barra de estado.
    last_action: &'static str,
    name: TextEdit,
    search: TextEdit,
    /// Sombra de las tarjetas de la galería.
    shadows: bool,
    /// Regla de 120 pt en el encabezado de cada tarjeta.
    guides: bool,
    /// Títulos de tarjeta en 11 pt en lugar de 13 pt.
    compact: bool,
    /// Borde de tarjeta de 2 px con el token `border_strong`.
    thick: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            counter: 0,
            active: false,
            profile: PerfProfile::Balanced,
            dark: false,
            accent: Win7Accent::Cobalt,
            view: View::Verify,
            last_action: "",
            name: TextEdit::new("Mostrador 01"),
            search: TextEdit::new(""),
            shadows: true,
            guides: false,
            compact: false,
            thick: false,
        }
    }
}

fn profile_name(profile: PerfProfile) -> &'static str {
    match profile {
        PerfProfile::Full => "Full",
        PerfProfile::Balanced => "Balanced",
        PerfProfile::Retro => "Retro",
    }
}

/// Los siete esquemas del kit, en el orden de `Win7Accent::ALL`, con su nombre visible.
const ACCENTS: [(Win7Accent, &str); 7] = [
    (Win7Accent::Cobalt, "Cobalto"),
    (Win7Accent::Emerald, "Esmeralda"),
    (Win7Accent::Amber, "Ámbar"),
    (Win7Accent::Crimson, "Carmesí"),
    (Win7Accent::Slate, "Grafito"),
    (Win7Accent::Violet, "Violeta"),
    (Win7Accent::Teal, "Verde azulado"),
];

fn accent_name(accent: Win7Accent) -> &'static str {
    ACCENTS
        .iter()
        .find(|(scheme, _)| *scheme == accent)
        .map_or("Cobalto", |(_, name)| *name)
}

/// El kit del estado: apariencia clara u oscura más el esquema de acento elegido.
fn kit_for(state: &State) -> Kit {
    Kit::win7_with_accent(state.dark, state.accent)
}

/// Añade una línea al log. Ningún error de E/S detiene la app.
fn log_state(event: &str, state: &State) {
    use std::io::Write;

    let line = format!(
        "event={event} view={} counter={} active={} profile={} dark={} accent={}\n",
        state.view.id(),
        state.counter,
        state.active,
        profile_name(state.profile),
        state.dark,
        accent_name(state.accent)
    );
    let path = std::env::temp_dir().join(LOG_FILE);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _write_result = file.write_all(line.as_bytes());
    }
}

fn init() -> State {
    let state = State::default();
    log_state("start", &state);
    state
}

fn plus(state: &mut State) {
    state.counter = state.counter.saturating_add(1);
    log_state("plus", state);
}

fn minus(state: &mut State) {
    state.counter = state.counter.saturating_sub(1);
    log_state("minus", state);
}

fn reset(state: &mut State) {
    state.counter = 0;
    log_state("reset", state);
}

fn toggle_state(state: &mut State) {
    state.active = !state.active;
    log_state("state", state);
}

fn toggle_theme(state: &mut State) {
    state.dark = !state.dark;
    log_state("theme", state);
}

fn pick_view(state: &mut State, id: &str) {
    state.view = View::from_id(id);
    log_state("view", state);
}

/// Un botón de relleno plano: el primario de accents y el de peligro comparten forma.
fn filled_button(
    key: &'static str,
    label: &'static str,
    a11y: &'static str,
    fill: Color,
    ink: Color,
    press: fn(&mut State),
    k: &Kit,
) -> El {
    let button = el().key(key).role("button").label(a11y).focusable(true)
        .h(36.0).px(16.0).radius(k.radius.md).center()
        .fill(fill)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(press)
        .child(text(label).font(k.ty.ui_medium).color(ink));
    k.elevate(
        k.interactive_with(button, k.c.contrast_hover, k.c.contrast_pressed),
        &k.elevation.button_contrast,
    )
}

fn action_button(
    key: &'static str,
    label: &'static str,
    a11y: &'static str,
    fill: Color,
    ink: Color,
    press: fn(&mut State),
    k: &Kit,
) -> El {
    let button = el().key(key).role("button").label(a11y).focusable(true)
        .w(118.0).h(42.0).radius(k.radius.md).center()
        .fill(fill)
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(press)
        .child(text(label).font(k.ty.ui_medium).color(ink));
    k.elevate(k.interactive(button), &k.elevation.button_contrast)
}

fn state_button(state: &State, k: &Kit) -> El {
    let on = state.active;
    let label = if on { "Estado: ON" } else { "Estado: OFF" };
    let fill = if on { k.c.success.bg } else { k.c.layer_03 };
    let ink = if on { k.c.success.fg } else { k.c.text_base };
    let button = el().key("state").role("switch").label(label).focusable(true)
        .checked(on)
        .w(170.0).h(42.0).radius(k.radius.md).center()
        .fill(fill).border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(toggle_state)
        .child(text(label).font(k.ty.ui_medium).color(ink));
    k.elevate(k.interactive(button), &k.elevation.button_neutral)
}

fn profile_button(
    profile: PerfProfile,
    label: &'static str,
    key: &'static str,
    current: PerfProfile,
    k: &Kit,
) -> El {
    let active = current == profile;
    let fill = if active { k.c.bg_accent } else { k.c.bg_button_neutral };
    let ink = if active { k.c.text_inverse } else { k.c.text_base };
    let button = el().key(key).role("button").label(label).focusable(true)
        .checked(active)
        .w(100.0).h(36.0).radius(k.radius.sm).center()
        .fill(fill).border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(move |state: &mut State| {
            state.profile = profile;
            log_state("profile", state);
        })
        .child(text(label).font(k.ty.ui_medium).color(ink));
    k.elevate(k.interactive(button), &k.elevation.button_neutral)
}

/// Control de tema en el extremo derecho de la barra de título.
fn theme_toggle(state: &State, k: &Kit) -> El {
    let label = if state.dark { "Claro" } else { "Oscuro" };
    let button = el().key("theme").role("button").label(label).focusable(true)
        .h(24.0).px(9.0).radius(k.radius.sm).center()
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .focus_ring(2.0, 2.5, k.c.border_focus)
        .on_press(toggle_theme)
        .child(text(label).font(k.ty.small).color(k.c.text_muted));
    k.interactive(button)
}

fn verify_view(state: &State, k: &Kit) -> El {
    col().key("verify").w_full().grow(1.0).padding(12.0).gap(10.0)
        .child(
            k.elevate(
                col().key("counter-card").w_full().h(140.0).padding(12.0).gap(6.0)
                    .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
                    .child(text("Contador").font(k.ty.small).color(k.c.text_muted))
                    .child(text(format!("Contador: {}", state.counter))
                        .font(COUNTER).color(k.c.text_base))
                    .child(
                        row().key("counter-buttons").gap(10.0)
                            .child(action_button("minus", "- 1", "Quitar uno",
                                k.c.bg_accent, k.c.text_inverse, minus, k))
                            .child(action_button("plus", "+ 1", "Agregar uno",
                                k.c.bg_accent, k.c.text_inverse, plus, k))
                            .child(action_button("reset", "Reset", "Reiniciar contador",
                                k.c.bg_button_neutral, k.c.text_base, reset, k)),
                    ),
                &k.elevation.raised,
            ),
        )
        .child(
            k.elevate(
                row().key("status-row").h(52.0).w_full().padding(10.0).gap(12.0).center_y()
                    .radius(k.radius.md).fill(k.c.bg_base).border(1.0, k.c.border_base)
                    .child(text("Estado").font(k.ty.ui).grow(1.0).color(k.c.text_muted))
                    .child(state_button(state, k)),
                &k.elevation.raised,
            ),
        )
        .child(
            row().key("profile-row").h(44.0).w_full().gap(8.0).center_y()
                .child(text("Perfil").font(k.ty.ui).w(72.0).color(k.c.text_muted))
                .child(profile_button(PerfProfile::Full, "Full", "profile-full", state.profile, k))
                .child(profile_button(PerfProfile::Balanced, "Balanced", "profile-balanced", state.profile, k))
                .child(profile_button(PerfProfile::Retro, "Retro", "profile-retro", state.profile, k)),
        )
        .child(el().grow(1.0))
}

/// Una tarjeta de la galería: encabezado con título y regla opcional, y un cuerpo de altura fija.
fn gallery_card(
    key: &'static str,
    title: &'static str,
    height: f32,
    state: &State,
    k: &Kit,
    body: El,
) -> El {
    let title_font = if state.compact { k.ty.small } else { k.ty.ui };
    let mut head = row().h(18.0).gap(8.0).center_y()
        .child(text(title).font(title_font).color(k.c.text_muted))
        .child(el().grow(1.0));
    if state.guides {
        head = head.child(el().key("card-rule").h(1.0).w(120.0).fill(k.c.border_muted));
    }
    let mut card = col().key(key).w_full().h(height).padding(12.0).gap(8.0)
        .radius(k.radius.lg).fill(k.c.bg_base)
        .border(
            if state.thick { 2.0 } else { 1.0 },
            if state.thick { k.c.border_strong } else { k.c.border_base },
        )
        .child(head)
        .child(body);
    if state.shadows {
        card = k.elevate(card, &k.elevation.raised);
    }
    card
}

fn field(
    key: &'static str,
    edit: &TextEdit,
    placeholder: &str,
    route: fn(&mut State) -> &mut TextEdit,
    k: &Kit,
) -> El {
    // La caja del campo la dibuja el elemento: borde, fondo y relleno como un
    // control Win7, no sólo el texto.
    text_input(edit, k.ty.ui)
        .key(key)
        .single_line()
        .h(30.0)
        .grow(1.0)
        .shrink()
        .px(8.0)
        .radius(k.radius.sm)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .placeholder(placeholder.to_owned(), k.c.text_muted)
        .color(k.c.text_base)
        .caret(k.c.bg_accent, k.c.layer_03)
        .on_edit(route)
}

fn toggle_shadows(state: &mut State) {
    state.shadows = !state.shadows;
    log_state("gallery", state);
}

fn toggle_guides(state: &mut State) {
    state.guides = !state.guides;
    log_state("gallery", state);
}

fn toggle_compact(state: &mut State) {
    state.compact = !state.compact;
    log_state("gallery", state);
}

fn toggle_thick(state: &mut State) {
    state.thick = !state.thick;
    log_state("gallery", state);
}

fn gallery_save(state: &mut State) {
    state.last_action = "Guardar";
    log_state("gallery-save", state);
}

fn gallery_export(state: &mut State) {
    state.last_action = "Exportar";
    log_state("gallery-export", state);
}

fn gallery_restore(state: &mut State) {
    state.last_action = "Restablecer";
    log_state("gallery-restore", state);
}

fn gallery_delete(state: &mut State) {
    state.last_action = "Eliminar";
    log_state("gallery-delete", state);
}

/// Una muestra de acento: el color real del esquema y un anillo cuando está elegido.
fn accent_swatch(index: usize, accent: Win7Accent, label: &'static str, state: &State, k: &Kit) -> El {
    let swatch = Kit::win7_with_accent(state.dark, accent).c.bg_accent;
    let selected = state.accent == accent;
    let chip = el().key(format!("gal-accent-{index}")).role("button").label(label).focusable(true)
        .checked(selected)
        .w(20.0).h(20.0).radius(3.0).center()
        .fill(swatch)
        // El elegido lleva un anillo oscuro del propio kit; los demás, la hairline normal.
        .border(
            if selected { 2.0 } else { 1.0 },
            if selected { k.c.text_base } else { k.c.border_base },
        )
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .on_press(move |s: &mut State| {
            s.accent = accent;
            log_state("accent", s);
        });
    k.interactive(chip)
}

fn gallery_view(state: &State, k: &Kit) -> El {
    // Interruptores y casillas envueltos en filas con clave propia: `Switch` y
    // `Checkbox` nombran sus partes internas, no su raíz.
    let muted = row().key("gal-sw-shadows").gap(6.0).center_y()
        .child(Switch::new(state.shadows).label("Sombra").on_toggle(toggle_shadows).build(k));
    let guides = row().key("gal-sw-guides").gap(6.0).center_y()
        .child(Switch::new(state.guides).label("Guías").on_toggle(toggle_guides).build(k));
    let compact = row().key("gal-ck-compact").gap(6.0).center_y()
        .child(Checkbox::new(state.compact).label("Texto compacto").on_toggle(toggle_compact).build(k));
    let thick = row().key("gal-ck-thick").gap(6.0).center_y()
        .child(Checkbox::new(state.thick).label("Borde doble").on_toggle(toggle_thick).build(k));

    let segmented = SegmentedControl::new(&["Claro", "Oscuro"], Some(usize::from(state.dark)))
        .label("Tema")
        .width(Some(232.0))
        .on_pick::<State>(|s: &mut State, i, _tx| {
            s.dark = i == 1;
            log_state("gallery-theme", s);
        })
        .build(k);

    let stat = |key: &'static str, label: &'static str, value: &'static str, accent: Color| {
        StatCard::new(label, value).accent(accent).build(k).key(key).h(92.0)
    };

    col().key("gallery").w_full().grow(1.0).shrink().min_h(0.0).padding(12.0).gap(10.0)
        .child(gallery_card(
            "gal-card-buttons",
            "Botones · primario, secundario, ghost y peligro",
            86.0,
            state,
            k,
            row().key("gal-buttons").gap(10.0).center_y()
                .child(filled_button("gal-btn-primary", "Guardar", "Guardar los cambios",
                    k.c.bg_accent, k.c.text_inverse, gallery_save, k))
                .child(
                    Button::new("Exportar")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::ExtraLarge)
                        .on_press(gallery_export)
                        .build(k)
                        .key("gal-btn-secondary"),
                )
                .child(
                    Button::new("Restablecer")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::ExtraLarge)
                        .on_press(gallery_restore)
                        .build(k)
                        .key("gal-btn-ghost"),
                )
                .child(filled_button("gal-btn-danger", "Eliminar", "Eliminar el registro",
                    k.c.danger.bg, k.c.danger.fg, gallery_delete, k)),
        ))
        .child(gallery_card(
            "gal-card-fields",
            "Campos · texto, interruptores y casillas",
            116.0,
            state,
            k,
            col().gap(8.0)
                .child(
                    row().key("gal-fields").gap(10.0)
                        .child(field("gal-field-name", &state.name, "Nombre del mostrador",
                            |s: &mut State| &mut s.name, k))
                        .child(field("gal-field-search", &state.search, "Buscar componente…",
                            |s: &mut State| &mut s.search, k)),
                )
                .child(
                    row().key("gal-controls").gap(24.0).center_y()
                        .child(muted)
                        .child(guides)
                        .child(compact)
                        .child(thick),
                ),
        ))
        .child(gallery_card(
            "gal-card-mixed",
            "Segmentado, tarjetas de métrica y estados",
            182.0,
            state,
            k,
            col().gap(10.0)
                .child(
                    row().key("gal-segmented-row").h(28.0).gap(10.0).center_y()
                        .child(segmented)
                        .child(Badge::new("AA").variant(BadgeVariant::Accent).build(k).key("gal-badge-aa"))
                        .child(el().grow(1.0))
                        .child(
                            row().key("gal-accents").gap(4.0).center_y()
                                .child(text("Acento").font(k.ty.small).color(k.c.text_muted))
                                .children(ACCENTS.iter().enumerate().map(|(i, (accent, name))| {
                                    accent_swatch(i, *accent, name, state, k)
                                })),
                        ),
                )
                .child(
                    row().key("gal-stats").gap(10.0)
                        .child(stat("gal-stat-frames", "Frames", "60", k.c.success.icon))
                        .child(stat("gal-stat-latency", "Latencia", "12 ms", k.c.info.icon))
                        .child(stat("gal-stat-memory", "Memoria", "4,2 MB", k.c.warning.icon)),
                ),
        ))
}

fn status_bar(state: &State, k: &Kit) -> El {
    let theme = if state.dark { "Oscuro" } else { "Claro" };
    let theme_badge = if state.dark { k.c.info } else { k.c.success };
    match state.view {
        View::Verify => StatusBar::new()
            .left(format!(
                "Perfil: {} · Estado: {} · {} clics",
                profile_name(state.profile),
                if state.active { "ON" } else { "OFF" },
                state.counter
            ))
            .badge(theme, theme_badge)
            .right("CPU + GDI · 96 DPI")
            .build(k),
        View::Gallery => {
            let action = if state.last_action.is_empty() { "sin acciones" } else { state.last_action };
            StatusBar::new()
                .left(format!(
                    "Galería Win7 96 DPI · Acento: {} · Último botón: {action}",
                    accent_name(state.accent)
                ))
                .badge(theme, theme_badge)
                .badge("AA", k.c.info)
                .right("Botones · Campos · Estados")
                .build(k)
        }
    }
}

fn view(state: &State, _cx: &mut Cx<State>) -> El {
    let k = kit_for(state);
    let tabs = Tabs::new()
        .tab("verify", "Verificación")
        .tab("gallery", "Galería 96 DPI")
        .active(state.view.id())
        .label("Vistas")
        .on_select::<State>(pick_view)
        .build(&k);
    let content = match state.view {
        View::Verify => verify_view(state, &k),
        View::Gallery => gallery_view(state, &k),
    };
    col().key("root").w_full().h_full().fill(k.c.page)
        // La ventana es borderless: un borde exterior de 1 px la separa del escritorio clásico.
        .border(1.0, k.c.border_strong)
        .child(
            WindowTitlebar::new("Rune Win7 Verify")
                .subtitle("CPU + GDI · Sin DX12/Vulkan")
                .badge("Win7 SP1")
                .trailing(row().center_y().child(theme_toggle(state, &k)))
                .build_for::<State>(&k),
        )
        .child(tabs)
        .child(content)
        .child(status_bar(state, &k))
}

fn clicked(state: &mut State) {
    state.counter = 3;
    state.active = true;
}

fn retro(state: &mut State) {
    state.profile = PerfProfile::Retro;
    state.counter = 7;
    state.active = false;
}

fn dark(state: &mut State) {
    state.dark = true;
    state.counter = 9;
    state.active = true;
}

fn gallery(state: &mut State) {
    state.view = View::Gallery;
    state.last_action = "Guardar";
}

fn gallery_dark(state: &mut State) {
    state.view = View::Gallery;
    state.dark = true;
    state.thick = false;
    state.last_action = "Eliminar";
}

/// Galería con otro esquema de acento: prueba que `Win7Accent` recolorea el kit entero.
fn gallery_emerald(state: &mut State) {
    state.view = View::Gallery;
    state.accent = Win7Accent::Emerald;
    state.last_action = "Verde azulado";
}

type Scene = (&'static str, fn(&mut State));
static SCENES: &[Scene] = &[
    ("clicked", clicked),
    ("retro", retro),
    ("dark", dark),
    ("gallery", gallery),
    ("gallery-dark", gallery_dark),
    ("gallery-emerald", gallery_emerald),
];

fn main() {
    let spec = AppSpec {
        scenes: SCENES,
        ..AppSpec::new("Rune Win7 Verify", WINDOW, init, view)
    };
    // El perfil del rasterizador se fija al arrancar. El selector de la UI cambia el estado de
    // la app; los perfiles del motor se eligen aquí y con `RUNE_WIN7_PROFILE=full|retro`.
    rune::App::new(spec)
        .perf_profile(PerfProfile::Balanced)
        .window_options(WindowOptions {
            borderless: true,
            resizable: true,
            ..Default::default()
        })
        .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// Las claves de la vista de verificación que deben caber enteras.
    const VERIFY_KEYS: &[&str] = &[
        "win-titlebar", "win-title", "win-subtitle", "win-badge",
        "win-min", "win-max", "win-close", "theme",
        "tabs", "tab-0", "tab-1",
        "counter-card", "minus", "plus", "reset",
        "status-row", "state",
        "profile-row", "profile-full", "profile-balanced", "profile-retro",
        "status-bar", "left", "right",
    ];

    /// Las claves de la galería que deben caber enteras, con sus dos temas.
    const GALLERY_KEYS: &[&str] = &[
        "win-titlebar", "tabs", "tab-0", "tab-1",
        "gal-card-buttons", "gal-btn-primary", "gal-btn-secondary", "gal-btn-ghost", "gal-btn-danger",
        "gal-card-fields", "gal-field-name", "gal-field-search",
        "gal-sw-shadows", "gal-sw-guides", "gal-ck-compact", "gal-ck-thick",
        "gal-card-mixed", "segment0", "segment1", "gal-badge-aa",
        "gal-accents", "gal-accent-0", "gal-accent-1", "gal-accent-2", "gal-accent-3",
        "gal-accent-4", "gal-accent-5", "gal-accent-6",
        "gal-stat-frames", "gal-stat-latency", "gal-stat-memory",
        "status-bar", "left", "right",
    ];

    fn runtime_for(state: State) -> Runtime<State> {
        let env = Env { system_dark: state.dark, scale: 1.0 };
        let mut runtime = Runtime::new(state, view, WINDOW, env);
        runtime.frame(0.0);
        runtime
    }

    fn new_runtime() -> Runtime<State> {
        runtime_for(State::default())
    }

    fn press(runtime: &mut Runtime<State>, key: &str) {
        let Some((x, y)) = runtime.find(key) else {
            panic!("No aparece el elemento key={key}");
        };
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        for _ in 0..8 {
            runtime.frame(1.0 / 60.0);
        }
    }

    fn rect_of(runtime: &Runtime<State>, key: &str) -> [f32; 4] {
        runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("No aparece el elemento key={key}"))
            .rect
    }

    /// Cada clave dibuja entera: mide algo, su parte visible es todo su rect y el rect cae
    /// dentro de la ventana. Detecta recortes de un antecesor y desbordes del layout.
    fn assert_nothing_clipped(runtime: &Runtime<State>, keys: &[&str]) {
        let elements = runtime.elements();
        for key in keys {
            let e = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(*key))
                .unwrap_or_else(|| panic!("No aparece el elemento key={key}"));
            let [x, y, w, h] = e.rect;
            assert!(w > 0.0 && h > 0.0, "{key} mide {w}×{h}");
            let [vx, vy, vw, vh] = e.visible;
            assert!(
                (vx - x).abs() <= 0.5 && (vy - y).abs() <= 0.5
                    && (vw - w).abs() <= 0.5 && (vh - h).abs() <= 0.5,
                "{key} está recortado: rect={:?} visible={:?}",
                e.rect, e.visible
            );
            assert!(
                x >= -0.5 && y >= -0.5 && x + w <= WINDOW.0 + 0.5 && y + h <= WINDOW.1 + 0.5,
                "{key} se sale de la ventana de {}×{}: {:?}",
                WINDOW.0, WINDOW.1, e.rect
            );
        }
    }

    /// Ningún par de hermanos se solapa.
    fn assert_disjoint(runtime: &Runtime<State>, keys: &[&str]) {
        let rects: Vec<(&str, [f32; 4])> = keys.iter().map(|key| (*key, rect_of(runtime, key))).collect();
        for (i, (a, ra)) in rects.iter().enumerate() {
            for (b, rb) in rects.iter().skip(i + 1) {
                let overlap = ra[0] < rb[0] + rb[2]
                    && rb[0] < ra[0] + ra[2]
                    && ra[1] < rb[1] + rb[3]
                    && rb[1] < ra[1] + ra[3];
                assert!(!overlap, "{a} y {b} se solapan: {ra:?} / {rb:?}");
            }
        }
    }

    /// Contraste WCAG sobre colores opacos.
    fn contrast(a: Color, b: Color) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn counter_buttons_add_subtract_and_reset() {
        let mut runtime = new_runtime();
        assert_eq!(runtime.state.counter, 0);

        press(&mut runtime, "plus");
        assert_eq!(runtime.state.counter, 1);
        press(&mut runtime, "plus");
        assert_eq!(runtime.state.counter, 2);
        press(&mut runtime, "minus");
        assert_eq!(runtime.state.counter, 1);
        press(&mut runtime, "reset");
        assert_eq!(runtime.state.counter, 0);
    }

    #[test]
    fn state_and_profile_buttons_toggle() {
        let mut runtime = new_runtime();
        assert!(!runtime.state.active);

        press(&mut runtime, "state");
        assert!(runtime.state.active);
        press(&mut runtime, "state");
        assert!(!runtime.state.active);

        assert_eq!(runtime.state.profile, PerfProfile::Balanced);
        press(&mut runtime, "profile-retro");
        assert_eq!(runtime.state.profile, PerfProfile::Retro);
        press(&mut runtime, "profile-full");
        assert_eq!(runtime.state.profile, PerfProfile::Full);
    }

    #[test]
    fn titlebar_mounts_cleanly_and_theme_toggles() {
        let mut runtime = new_runtime();
        for key in [
            "win-titlebar", "win-title", "win-subtitle", "win-badge",
            "win-min", "win-max", "win-close", "theme",
        ] {
            assert!(runtime.find(key).is_some(), "sin el elemento key={key}");
        }

        // Los botones de ventana solo piden acciones al shell: no tocan el estado de la app.
        for key in ["win-min", "win-max", "win-close"] {
            press(&mut runtime, key);
        }
        assert_eq!(runtime.state.counter, 0);
        assert_eq!(runtime.state.profile, PerfProfile::Balanced);

        press(&mut runtime, "theme");
        assert!(runtime.state.dark);
        press(&mut runtime, "theme");
        assert!(!runtime.state.dark);
    }

    #[test]
    fn tabs_switch_between_verification_and_gallery() {
        let mut runtime = new_runtime();
        assert_eq!(runtime.state.view, View::Verify);
        assert!(runtime.find("counter-card").is_some());
        assert!(runtime.find("gal-card-buttons").is_none());

        press(&mut runtime, "tab-1");
        assert_eq!(runtime.state.view, View::Gallery);
        assert!(runtime.find("gal-card-buttons").is_some());
        assert!(runtime.find("counter-card").is_none());

        press(&mut runtime, "tab-0");
        assert_eq!(runtime.state.view, View::Verify);
        assert!(runtime.find("counter-card").is_some());
    }

    #[test]
    fn verification_view_fits_in_light_and_dark() {
        for dark in [false, true] {
            let state = State { dark, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, VERIFY_KEYS);
            assert_disjoint(&runtime, &["minus", "plus", "reset"]);
            assert_disjoint(&runtime, &["profile-full", "profile-balanced", "profile-retro"]);
            // La barra de estado cierra la ventana por abajo.
            let bar = rect_of(&runtime, "status-bar");
            assert!(
                (bar[1] + bar[3] - (WINDOW.1 - 1.0)).abs() <= 1.0,
                "dark={dark}: la barra de estado no toca el borde inferior: {bar:?}"
            );
        }
    }

    #[test]
    fn gallery_fits_in_light_and_dark() {
        for dark in [false, true] {
            let state = State { view: View::Gallery, dark, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, GALLERY_KEYS);
            assert_disjoint(
                &runtime,
                &["gal-btn-primary", "gal-btn-secondary", "gal-btn-ghost", "gal-btn-danger"],
            );
            assert_disjoint(&runtime, &["gal-stat-frames", "gal-stat-latency", "gal-stat-memory"]);
            assert_disjoint(&runtime, &["gal-sw-shadows", "gal-sw-guides", "gal-ck-compact", "gal-ck-thick"]);
            assert_disjoint(
                &runtime,
                &[
                    "gal-accent-0", "gal-accent-1", "gal-accent-2", "gal-accent-3",
                    "gal-accent-4", "gal-accent-5", "gal-accent-6",
                ],
            );
            // Los cuatro botones comparten la línea base: misma altura y mismo y.
            let primary = rect_of(&runtime, "gal-btn-primary");
            for key in ["gal-btn-secondary", "gal-btn-ghost", "gal-btn-danger"] {
                let other = rect_of(&runtime, key);
                assert!(
                    (other[1] - primary[1]).abs() <= 0.5 && (other[3] - primary[3]).abs() <= 0.5,
                    "dark={dark}: {key} no está alineado con el primario: {other:?} / {primary:?}"
                );
            }
        }
    }

    #[test]
    fn gallery_controls_react_and_report_in_the_status_bar() {
        let state = State { view: View::Gallery, ..State::default() };
        let mut runtime = runtime_for(state);

        assert!(runtime.state.shadows);
        press(&mut runtime, "gal-sw-shadows");
        assert!(!runtime.state.shadows);
        assert!(runtime.find("card-rule").is_none());

        press(&mut runtime, "gal-sw-guides");
        assert!(runtime.state.guides);
        for card in ["gal-card-buttons", "gal-card-fields", "gal-card-mixed"] {
            assert!(runtime.find(card).is_some(), "sin la tarjeta {card}");
        }
        assert!(runtime.find("card-rule").is_some(), "las guías no se dibujan");

        press(&mut runtime, "gal-ck-compact");
        assert!(runtime.state.compact);
        press(&mut runtime, "gal-ck-thick");
        assert!(runtime.state.thick);

        press(&mut runtime, "gal-btn-primary");
        assert_eq!(runtime.state.last_action, "Guardar");
        press(&mut runtime, "gal-btn-danger");
        assert_eq!(runtime.state.last_action, "Eliminar");
        let left = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("left"))
            .and_then(|e| e.text)
            .unwrap_or_default();
        assert!(left.contains("Eliminar"), "la barra de estado no reporta la acción: {left}");

        // El segmentado cambia el tema igual que el control de la barra de título.
        assert!(!runtime.state.dark);
        press(&mut runtime, "segment1");
        assert!(runtime.state.dark);
        press(&mut runtime, "segment0");
        assert!(!runtime.state.dark);
    }

    /// Deja que los springs de color lleguen a destino.
    fn settle(runtime: &mut Runtime<State>) {
        for _ in 0..60 {
            runtime.frame(1.0 / 60.0);
        }
    }

    /// Dos colores iguales dentro de una tolerancia por canal (los rellenos animan).
    fn near(a: Color, b: Color, tolerance: f32) -> bool {
        (a.r - b.r).abs() <= tolerance
            && (a.g - b.g).abs() <= tolerance
            && (a.b - b.b).abs() <= tolerance
            && (a.a - b.a).abs() <= tolerance
    }

        fn text_of(runtime: &Runtime<State>, key: &str) -> String {
        runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
            .unwrap_or_default()
    }

    #[test]
    fn accent_swatches_recolor_the_gallery() {
        let state = State { view: View::Gallery, ..State::default() };
        let mut runtime = runtime_for(state);
        assert_eq!(runtime.state.accent, Win7Accent::Cobalt);

        let cobalt = Kit::win7_with_accent(false, Win7Accent::Cobalt);
        let emerald = Kit::win7_with_accent(false, Win7Accent::Emerald);
        assert_ne!(cobalt.c.bg_accent, emerald.c.bg_accent, "los esquemas comparten acento");

        press(&mut runtime, "gal-accent-1");
        assert_eq!(runtime.state.accent, Win7Accent::Emerald);
        settle(&mut runtime);
        let primary = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("gal-btn-primary"))
            .unwrap_or_else(|| panic!("sin el botón primario"));
        assert!(
            near(primary.fill, emerald.c.bg_accent, 0.01),
            "el primario no tomó el acento esmeralda: {:?} != {:?}",
            primary.fill,
            emerald.c.bg_accent
        );
        assert!(text_of(&runtime, "left").contains("Esmeralda"), "{}", text_of(&runtime, "left"));

        // El segmentado del tema también recolorea: oscuro usa el acento de la apariencia oscura.
        press(&mut runtime, "segment1");
        assert!(runtime.state.dark);
        settle(&mut runtime);
        let dark_emerald = Kit::win7_with_accent(true, Win7Accent::Emerald);
        let primary = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("gal-btn-primary"))
            .unwrap_or_else(|| panic!("sin el botón primario"));
        assert!(
            near(primary.fill, dark_emerald.c.bg_accent, 0.01),
            "el primario no tomó el acento oscuro: {:?} != {:?}",
            primary.fill,
            dark_emerald.c.bg_accent
        );
    }

    #[test]
    fn gallery_tokens_clear_wcag_aa_in_both_themes() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let body = contrast(k.c.text_base, k.c.bg_base);
            let muted = contrast(k.c.text_muted, k.c.bg_base);
            assert!(body >= 7.0, "dark={dark}: text_base sobre bg_base es {body:.2}:1");
            assert!(muted >= 4.5, "dark={dark}: text_muted sobre bg_base es {muted:.2}:1");

            let on_danger = contrast(k.c.danger.fg, k.c.danger.bg);
            assert!(on_danger >= 4.5, "dark={dark}: texto sobre peligro es {on_danger:.2}:1");

            // Cada esquema resuelve su luminosidad: el texto del acento pasa AA siempre.
            for accent in Win7Accent::ALL {
                let k = Kit::win7_with_accent(dark, accent);
                let ink = contrast(k.c.text_contrast, k.c.bg_accent);
                assert!(ink >= 4.5, "dark={dark} {accent:?}: texto sobre el acento es {ink:.2}:1");
                let on_page = contrast(k.c.bg_accent, k.c.page);
                assert!(on_page >= 3.0, "dark={dark} {accent:?}: acento sobre la página es {on_page:.2}:1");
            }
        }
    }

    #[test]
    fn dark_scene_renders_with_the_win7_dark_kit() {
        let mut state = State::default();
        dark(&mut state);
        assert!(state.dark);
        let mut runtime = runtime_for(state);
        runtime.frame(1.0 / 60.0);
        assert!(runtime.find("counter-card").is_some());
        assert!(runtime.find("win-titlebar").is_some());
    }
}
