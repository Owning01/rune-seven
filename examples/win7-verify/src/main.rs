//! Verificación y galería de `rune` sobre Windows 7 SP1 (x64).
//!
//! Una ventana borderless de 720×680 con barra de título nativa, seis vistas en pestañas y una
//! barra de estado. Todo se dibuja con el rasterizador de software y Win32 GDI: sin DX12 ni
//! Vulkan.
//!
//! - **Verificación**: contador, interruptor de estado y selector de perfil de renderizado.
//!   Confirma que el motor responde a clics sobre Win7 y que el log crece.
//! - **Galería**: los componentes de `rune-kit` a 96 DPI con los tokens del kit Win7,
//!   en claro y en oscuro: barra de comandos, botones, campos de texto, interruptores,
//!   casillas, segmentado, `StatCard` y siete acentos.
//! - **Tipografía**: los doce tokens de `TextScale` en una hoja de especimen, con tamaño,
//!   línea, peso y una muestra de cada rol.
//! - **Controles**: progreso, pasos, deslizador, campo numérico, acordeón, migas, paginación,
//!   etiquetas, puntos de estado, atajos, pestañas, aviso y estado vacío.
//! - **Ajustes**: `SettingsPanel` en vivo: tema, acento, densidad y escala de texto, con
//!   persistencia en `%APPDATA%\rune-win7-verify\prefs.cfg`.
//! - **Movimiento**: los siete presets de `rune-motion` con su curva, duración y una muestra
//!   que viaja con el preset elegido.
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
//! win7-verify.exe --snap verify-gallery-modern.png --scene modern --scale 1
//! win7-verify.exe --snap verify-gallery-modern-dark.png --scene modern-dark --scale 1
//! win7-verify.exe --snap verify-type.png --scene type --scale 1
//! win7-verify.exe --snap verify-controls.png --scene controls --scale 1
//! win7-verify.exe --snap verify-settings.png --scene settings --scale 1
//! win7-verify.exe --snap verify-motion.png --scene motion --scale 1
//! ```

use rune::tok::TextStyle;
use rune::{
    AppSpec, Color, Cx, El, PerfProfile, TextEdit, WindowOptions, col, el, row, text, text_input,
};
use rune_kit::{
    Accordion, AccordionItem, AlertTone, AppStorage, Badge, BadgeTone, BadgeVariant, Banner,
    Breadcrumbs, Button, ButtonVariant, Checkbox, CommandBar, ControlSize, DotStatus,
    Density, EmptyState, FontScale, Kbd, Kit, NumberInput, PaginationBar, ProgressBar, ProgressTone,
    ScrollBar, ScrollBarStyle, SegmentedControl, SettingsChange, SettingsPanel, Slider, StatCard,
    StatusBar, StatusDot,
    Stepper, StepIndicator, Switch, Tabs, Tag, Theme, Win7Accent, WindowPrefs, WindowTitlebar,
};
use rune_kit::State as VisualState;
use rune_motion::presets::{self, Preset};

const WINDOW: (f32, f32) = (720.0, 680.0);
const LOG_FILE: &str = "rune_win7_verify.log";

const COUNTER: TextStyle = TextStyle::new(38.0, 750.0);

/// La vista que muestra la ventana. El orden es el de las pestañas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Verify,
    Gallery,
    Type,
    Controls,
    Settings,
    Motion,
}

impl View {
    fn id(self) -> &'static str {
        match self {
            View::Verify => "verify",
            View::Gallery => "gallery",
            View::Type => "type",
            View::Controls => "controls",
            View::Settings => "settings",
            View::Motion => "motion",
        }
    }

    fn from_id(id: &str) -> View {
        match id {
            "gallery" => View::Gallery,
            "type" => View::Type,
            "controls" => View::Controls,
            "settings" => View::Settings,
            "motion" => View::Motion,
            _ => View::Verify,
        }
    }
}

/// El look con el que se dibuja la misma galería: el de Win7 o el moderno.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum KitKind {
    #[default]
    Win7,
    Modern,
}

struct State {
    counter: i32,
    active: bool,
    profile: PerfProfile,
    dark: bool,
    /// Look de la galería. Las escenas `modern*` lo ponen en `Modern`.
    kit_kind: KitKind,
    /// Esquema de acento del kit (7 esquemas de `Win7Accent::ALL`).
    accent: Win7Accent,
    view: View,
    /// La acción del último control, como feedback en la barra de estado.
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
    /// Preferencias de la ventana: tema, acento, densidad y escala de texto.
    prefs: WindowPrefs,
    /// El archivo de preferencias; `None` en las pruebas de layout, que no tocan el disco.
    storage: Option<AppStorage>,
    /// Deslizador de la sección Controles, de 0 a 100.
    volume: f32,
    /// Campo numérico de la sección Controles, de 1 a 99 copias.
    copies: f32,
    /// Acordeón de la sección Controles: su primer ítem está abierto.
    advanced: bool,
    /// Pestaña elegida en el demo de `Tabs` de la sección Controles.
    demo_tab: usize,
    /// Página del demo de `PaginationBar`, 1-based.
    page: usize,
    /// El aviso de la sección Controles sigue montado.
    banner: bool,
    /// Índice en `rune_motion::presets::ALL` del preset elegido.
    motion: usize,
    /// El chip del demo de movimiento apunta al extremo derecho.
    motion_far: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            counter: 0,
            active: false,
            profile: PerfProfile::Balanced,
            dark: false,
            kit_kind: KitKind::Win7,
            accent: Win7Accent::Cobalt,
            view: View::Verify,
            last_action: "",
            name: TextEdit::new("Mostrador 01"),
            search: TextEdit::new(""),
            shadows: true,
            guides: false,
            compact: false,
            thick: false,
            prefs: factory_prefs(),
            storage: None,
            volume: 42.0,
            copies: 3.0,
            advanced: true,
            demo_tab: 0,
            page: 2,
            banner: true,
            motion: 2,
            motion_far: false,
        }
    }
}

/// El look de fábrica de la app: Cobalt, claro, densidad normal y texto normal.
fn factory_prefs() -> WindowPrefs {
    let mut prefs = WindowPrefs::default();
    prefs.set_accent_scheme(Win7Accent::Cobalt);
    prefs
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

/// El kit base de un look, con el tema y el acento dados. La vista y las muestras
/// de acento pasan por esta función: ninguna escena duplica la construcción del kit.
fn kit_for_kind(kind: KitKind, dark: bool, accent: Win7Accent) -> Kit {
    match kind {
        KitKind::Win7 => Kit::win7_with_accent(dark, accent),
        KitKind::Modern => Kit::modern_with_accent(dark, accent),
    }
}

/// El kit del estado: apariencia, acento, densidad y escala de texto de las preferencias.
fn kit_for(state: &State) -> Kit {
    kit_for_kind(state.kit_kind, state.dark, state.accent)
        .with_font_scale(state.prefs.font_scale_kind())
        .with_density(state.prefs.density_kind())
}

/// Escribe el tema en la preferencia y en el estado que dibuja la ventana.
fn set_dark(state: &mut State, dark: bool) {
    state.dark = dark;
    state.prefs.set_theme(Theme::from_dark(dark), false);
}

/// Escribe el acento en la preferencia y en el estado que dibuja la ventana.
fn set_accent(state: &mut State, accent: Win7Accent) {
    state.accent = accent;
    state.prefs.set_accent_scheme(accent);
}

/// Guarda las preferencias si la app tiene archivo. Un error de E/S no cierra la ventana.
fn save_prefs(state: &State) {
    if let Some(storage) = &state.storage {
        let _saved = state.prefs.save(storage);
        log_state("prefs", state);
    }
}

/// Aplica un cambio de `SettingsPanel` en vivo y lo persiste.
fn apply_setting(state: &mut State, change: SettingsChange, system_dark: bool) {
    if change.apply_to(&mut state.prefs, system_dark) {
        state.dark = state.prefs.dark;
        state.accent = state.prefs.accent_scheme();
        save_prefs(state);
    }
    log_state("settings", state);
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
    let storage = AppStorage::for_app("rune-win7-verify");
    let prefs = WindowPrefs::load(&storage);
    let (dark, accent) = (prefs.dark, prefs.accent_scheme());
    let mut state = State {
        prefs,
        dark,
        accent,
        storage: Some(storage),
        ..State::default()
    };
    // Un archivo de otra versión sin acento conocido vuelve al look de fábrica.
    if !state.prefs.has_known_accent() {
        set_accent(&mut state, Win7Accent::Cobalt);
    }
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
    let dark = !state.dark;
    set_dark(state, dark);
    log_state("theme", state);
}

fn pick_view(state: &mut State, id: &str) {
    state.view = View::from_id(id);
    log_state("view", state);
}

/// Un botón de relleno plano: el primario de accents y el de peligro comparten forma.
/// Un botón de 24 pt con el acento del kit, para la barra de comandos.
fn bar_button(
    key: &'static str,
    label: &'static str,
    a11y: &'static str,
    press: fn(&mut State),
    k: &Kit,
) -> El {
    let button = el().key(key).role("button").label(a11y).focusable(true)
        .h(24.0).px(10.0).radius(k.radius.sm).center()
        .fill(k.c.bg_accent)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .on_press(press)
        .child(text(label).font(k.ty.ui_medium).color(k.c.text_contrast));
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

fn density_label(density: Density) -> &'static str {
    match density {
        Density::Compact => "Compacta",
        Density::Standard => "Normal",
        Density::Comfortable => "Cómoda",
    }
}

/// La tarjeta de apariencia de la vista de verificación: en qué estado está el kit ahora.
fn verify_kit_card(state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    let detail = |label: &'static str, value: String| {
        col().gap(1.0)
            .child(text(label).font(scale.caption).color(k.c.text_muted))
            .child(text(value).font(scale.label_strong).color(k.c.text_base))
    };
    let theme = if state.dark { "Oscuro" } else { "Claro" };
    k.elevate(
        col().key("verify-kit").w_full().padding(12.0).gap(8.0)
            .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
            .child(
                row().key("verify-kit-head").h(24.0).gap(8.0).center_y()
                    .child(text("Kit actual").font(scale.label_strong).color(k.c.text_muted))
                    .child(
                        Badge::new(theme)
                            .tone(BadgeTone::Accent)
                            .build(k)
                            .key("verify-theme-badge"),
                    )
                    .child(el().grow(1.0))
                    .child(
                        row().key("verify-accents").gap(4.0).center_y()
                            .child(text("Acento").font(scale.caption).color(k.c.text_muted))
                            .children(ACCENTS.iter().enumerate().map(|(i, (accent, name))| {
                                accent_swatch(i, *accent, name, state, k)
                            })),
                    ),
            )
            .child(
                row().key("verify-kit-details").w_full().gap(24.0)
                    .child(detail("Acento", accent_name(state.accent).to_owned()))
                    .child(detail("Densidad", density_label(state.prefs.density_kind()).to_owned()))
                    .child(detail("Texto", state.prefs.font_scale.clone()))
                    .child(detail("Tokens", "12".to_owned())),
            ),
        &k.elevation.raised,
    )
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
        .child(verify_kit_card(state, k))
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
    // The modern kit separates a card from the page by surface and one soft shadow; an
    // explicit hairline would paint over that and turn the demo into the Win7 look again.
    let modern = matches!(state.kit_kind, KitKind::Modern);
    let mut card = col().key(key).w_full().h(height).padding(12.0).gap(8.0)
        .radius(k.radius.lg).fill(k.c.bg_base);
    if !modern {
        card = card.border(
            if state.thick { 2.0 } else { 1.0 },
            if state.thick { k.c.border_strong } else { k.c.border_base },
        );
    }
    card = card.child(head).child(body);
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
    let swatch = kit_for_kind(state.kit_kind, state.dark, accent).c.bg_accent;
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
            set_accent(s, accent);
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
            set_dark(s, i == 1);
            log_state("gallery-theme", s);
        })
        .build(k);

    let stat = |key: &'static str, label: &'static str, value: &'static str, accent: Color| {
        StatCard::new(label, value).accent(accent).build(k).key(key).h(92.0)
    };

    col().key("gallery").w_full().grow(1.0).shrink().min_h(0.0).padding(12.0).gap(10.0)
        .child(
            CommandBar::new()
                .primary(bar_button(
                    "gal-cmd-new",
                    "Nuevo",
                    "Crear un registro",
                    gallery_save,
                    k,
                ))
                .action(
                    Button::new("Actualizar")
                        .on_press(gallery_export)
                        .build(k)
                        .key("gal-cmd-refresh"),
                )
                .separator()
                .action(
                    Button::new("Eliminar")
                        .variant(ButtonVariant::Danger)
                        .on_press(gallery_delete)
                        .build(k)
                        .key("gal-cmd-delete"),
                )
                .right(Kbd::new("Ctrl+S").build(k).key("gal-cmd-kbd"))
                .build(k)
                .key("gal-command-bar"),
        )
        .child(gallery_card(
            "gal-card-buttons",
            "Botones · primario, secundario, ghost y peligro",
            86.0,
            state,
            k,
            row().key("gal-buttons").gap(10.0).center_y()
                .child(
                    Button::accent("Guardar")
                        .control_size(ControlSize::ExtraLarge)
                        .on_press(gallery_save)
                        .build(k)
                        // Las métricas que la galería dibujaba a mano (36 de alto, 16 de
                        // padding, radio md): el componente ExtraLarge trae 18 y radio xl, y
                        // esta fila no debe moverse.
                        .px(16.0)
                        .radius(k.radius.md)
                        .key("gal-btn-primary"),
                )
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
                .child(
                    Button::danger("Eliminar")
                        .control_size(ControlSize::ExtraLarge)
                        .on_press(gallery_delete)
                        .build(k)
                        .px(16.0)
                        .radius(k.radius.md)
                        .key("gal-btn-danger"),
                ),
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


/// Una tarjeta de la sección Controles: un título en \`label_strong\` y el cuerpo debajo.
fn control_card(key: &'static str, title: &'static str, k: &Kit, body: El) -> El {
    let scale = k.ty.scale();
    k.elevate(
        col().key(key).w_full().padding(9.0).gap(7.0)
            .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
            .child(
                row().key("card-title").h(17.0).gap(6.0).center_y()
                    .child(text(title).font(scale.label_strong).color(k.c.text_muted))
                    .child(el().grow(1.0)),
            )
            .child(body),
        &k.elevation.raised,
    )
}

fn set_volume(state: &mut State, value: f32) {
    state.volume = value;
    log_state("volume", state);
}

fn set_copies(state: &mut State, value: f32) {
    state.copies = value;
    log_state("copies", state);
}

fn toggle_advanced(state: &mut State) {
    state.advanced = !state.advanced;
    log_state("advanced", state);
}

fn pick_demo_tab(state: &mut State, id: &str) {
    state.demo_tab = match id {
        "avanzado" => 1,
        "registro" => 2,
        _ => 0,
    };
    log_state("demo-tab", state);
}

fn pick_page(state: &mut State, page: usize) {
    state.page = page.clamp(1, 4);
    log_state("page", state);
}

fn pick_crumb(state: &mut State, index: usize, _name: &str) {
    state.last_action = match index {
        0 => "Inicio",
        1 => "Componentes",
        _ => "Controles",
    };
    log_state("crumb", state);
}

fn dismiss_banner(state: &mut State) {
    state.banner = false;
    log_state("banner-dismiss", state);
}

fn show_banner(state: &mut State) {
    state.banner = true;
    log_state("banner-show", state);
}

fn clear_filters(state: &mut State) {
    state.last_action = "Filtros limpios";
    log_state("filters", state);
}

fn remove_tag(state: &mut State) {
    state.last_action = "Etiqueta quitada";
    log_state("tag", state);
}

fn progress_card(state: &State, k: &Kit) -> El {
    control_card(
        "ctl-card-progress",
        "Progreso y pasos",
        k,
        col().key("ctl-progress-body").gap(7.0)
            .child(
                ProgressBar::new(state.volume / 100.0)
                    .label("Volumen")
                    .show_percent(true)
                    .build(k)
                    .key("ctl-progress-accent"),
            )
            .child(
                ProgressBar::new(1.0)
                    .label("Sincronización")
                    .show_percent(true)
                    .height(6.0)
                    .tone(ProgressTone::Success)
                    .build(k)
                    .key("ctl-progress-sync"),
            )
            .child(
                Stepper::new()
                    .step(StepIndicator::new("Datos").completed())
                    .step(StepIndicator::new("Estilo").active())
                    .step(StepIndicator::new("Listo"))
                    .build(k)
                    .key("ctl-stepper"),
            ),
    )
}

fn value_card(state: &State, k: &Kit) -> El {
    control_card(
        "ctl-card-value",
        "Deslizador y campo numérico",
        k,
        col().key("ctl-value-body").gap(7.0)
            .child(
                row().key("ctl-sliders").w_full().gap(8.0).center_y()
                    .child(
                        Slider::new(state.volume)
                            .range(0.0, 100.0)
                            .step(1.0)
                            .width(150.0)
                            .label("Volumen")
                            .show_value(true)
                            .on_change::<State>(set_volume)
                            .build(k)
                            .key("ctl-slider"),
                    )
                    .child(
                        Slider::new(30.0)
                            .range(0.0, 100.0)
                            .width(128.0)
                            .label("Fijo")
                            .state(VisualState::Disabled)
                            .build(k)
                            .key("ctl-slider-disabled"),
                    ),
            )
            .child(
                row().key("ctl-numbers").w_full().gap(8.0).center_y()
                    .child(
                        NumberInput::new(state.copies)
                            .min(1.0)
                            .max(99.0)
                            .suffix("copias")
                            .width(122.0)
                            .on_change::<State>(set_copies)
                            .build(k)
                            .key("ctl-number"),
                    )
                    .child(
                        NumberInput::new(8.0)
                            .min(1.0)
                            .max(99.0)
                            .suffix("fijo")
                            .width(104.0)
                            .state(VisualState::Disabled)
                            .build(k)
                            .key("ctl-number-disabled"),
                    ),
            ),
    )
}

fn accordion_card(state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    let first = AccordionItem::new("Formato de salida")
        .expanded(state.advanced)
        .on_toggle(toggle_advanced)
        .child(
            text("El ítem abierto construye su cuerpo.")
                .font(scale.caption)
                .color(k.c.text_muted)
                .wrap(),
        );
    let second = AccordionItem::new("Historial · deshabilitado").disabled(true);
    control_card(
        "ctl-card-disclosure",
        "Acordeón y estados forzados",
        k,
        col().key("ctl-disclosure-body").gap(7.0)
            .child(
                row().key("ctl-button-states").w_full().gap(6.0).center_y()
                    .child(
                        Button::new("Normal")
                            .control_size(ControlSize::Small)
                            .on_press(|s: &mut State| s.last_action = "Normal")
                            .build(k)
                            .key("ctl-btn-rest"),
                    )
                    .child(
                        Button::new("Hover")
                            .control_size(ControlSize::Small)
                            .state(VisualState::Hover)
                            .build(k)
                            .key("ctl-btn-hover"),
                    )
                    .child(
                        Button::new("Deshabilitado")
                            .control_size(ControlSize::Small)
                            .disabled(true)
                            .build(k)
                            .key("ctl-btn-disabled"),
                    ),
            )
            .child(
                Accordion::new()
                    .item(first)
                    .item(second)
                    .build(k)
                    .key("ctl-accordion"),
            ),
    )
}

fn banner_card(state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    let body = if state.banner {
        Banner::new("Kit actualizado")
            .tone(AlertTone::Info)
            .message("42 componentes y 7 acentos a 96 DPI.")
            .action("Ver detalles", |s: &mut State| s.last_action = "Detalles")
            .on_dismiss(dismiss_banner)
            .build(k)
            .key("ctl-banner")
    } else {
        row().key("ctl-banner-hidden").w_full().gap(8.0).center_y()
            .child(text("Aviso oculto.").font(scale.body).color(k.c.text_muted).grow(1.0))
            .child(
                Button::new("Mostrar aviso")
                    .control_size(ControlSize::Small)
                    .on_press(show_banner)
                    .build(k)
                    .key("ctl-banner-show"),
            )
    };
    control_card("ctl-card-banner", "Aviso", k, body)
}

fn tabs_card(state: &State, k: &Kit) -> El {
    control_card(
        "ctl-card-tabs",
        "Pestañas",
        k,
        Tabs::new()
            .tab("general", "General")
            .tab("avanzado", "Avanzado")
            .tab("registro", "Registro")
            .active(match state.demo_tab {
                1 => "avanzado",
                2 => "registro",
                _ => "general",
            })
            .label("Secciones del demo")
            .on_select::<State>(pick_demo_tab)
            .build(k)
            .key("ctl-tabs"),
    )
}

fn chips_card(_state: &State, k: &Kit) -> El {
    control_card(
        "ctl-card-chips",
        "Etiquetas, estados y atajos",
        k,
        col().key("ctl-chips-body").gap(6.0)
            .child(
                row().key("ctl-tags").gap(6.0).center_y()
                    .child(Tag::new("Abierto").build(k).key("ctl-tag-open"))
                    .child(Tag::new("Guardado").tone(BadgeTone::Success).build(k).key("ctl-tag-saved"))
                    .child(
                        Tag::new("Error")
                            .tone(BadgeTone::Danger)
                            .on_remove(remove_tag)
                            .build(k)
                            .key("ctl-tag-remove"),
                    ),
            )
            .child(
                row().key("ctl-dots").gap(12.0).center_y()
                    .child(StatusDot::new(DotStatus::Online).label("En línea").build(k).key("ctl-dot-online"))
                    .child(StatusDot::new(DotStatus::Busy).label("Ocupado").build(k).key("ctl-dot-busy"))
                    .child(StatusDot::new(DotStatus::Offline).label("Sin conexión").build(k).key("ctl-dot-offline")),
            )
            .child(
                row().key("ctl-keys").gap(8.0).center_y()
                    .child(Kbd::new("Ctrl+S").build(k).key("ctl-kbd-save"))
                    .child(Kbd::new("Alt+F4").build(k).key("ctl-kbd-close")),
            ),
    )
}

fn empty_panel(state: &State, k: &Kit) -> El {
    let _ = state;
    k.elevate(
        col().key("ctl-empty-wrap").w_full().grow(1.0).min_h(0.0)
            .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
            .child(
                EmptyState::new("Sin resultados")
                    .action(
                        Button::new("Limpiar filtros")
                            .control_size(ControlSize::Small)
                            .on_press(clear_filters)
                            .build(k)
                            .key("ctl-empty-action"),
                    )
                    .grow(1.0)
                    .build(k)
                    .key("ctl-empty"),
            ),
        &k.elevation.raised,
    )
}

fn route_card(state: &State, k: &Kit) -> El {
    control_card(
        "ctl-card-route",
        "Ruta y paginación",
        k,
        row().key("ctl-route").w_full().gap(12.0).center_y()
            .child(
                Breadcrumbs::new()
                    .segment("Inicio")
                    .segment("Componentes")
                    .segment("Controles")
                    .label("Ruta de la galería")
                    .on_press::<State>(pick_crumb)
                    .build(k)
                    .key("ctl-crumbs"),
            )
            .child(el().grow(1.0))
            .child(
                PaginationBar::new(state.page, 4, 80, 20)
                    .label("Páginas de componentes")
                    .on_page(pick_page)
                    .build(k)
                    .w(430.0)
                    .key("ctl-pagination"),
            ),
    )
}

/// La sección Controles: los componentes nuevos, cada uno con su estado normal y, donde el
/// constructor lo permite, un estado forzado con \`.state(..)\`.
fn controls_view(state: &State, k: &Kit) -> El {
    col().key("controls").w_full().grow(1.0).shrink().min_h(0.0).padding(12.0).gap(10.0)
        .child(route_card(state, k))
        .child(
            row().key("ctl-columns").w_full().grow(1.0).min_h(0.0).gap(12.0)
                .child(
                    col().key("ctl-left").grow(1.0).shrink().min_w(0.0).gap(10.0)
                        .child(progress_card(state, k))
                        .child(value_card(state, k))
                        .child(accordion_card(state, k)),
                )
                .child(
                    col().key("ctl-right").grow(1.0).shrink().min_w(0.0).gap(10.0)
                        .child(banner_card(state, k))
                        .child(tabs_card(state, k))
                        .child(chips_card(state, k))
                        .child(empty_panel(state, k)),
                ),
        )
}

/// La hoja de especimen: una fila por token, de \`display\` a \`mono_small\`.
fn typography_sheet(state: &State, k: &Kit) -> El {
    let _ = state;
    let scale = k.ty.scale();
    let mut rows = col().key("type-rows").w_full().gap(0.0);
    for (index, (name, style)) in scale.by_size().iter().enumerate() {
        let sample = type_sample(name);
        rows = rows.child(
            row().key(format!("type-row-{index}")).w_full()
                .h((style.line_px() + 14.0).max(22.0))
                .gap(10.0).center_y()
                .child(
                    text(*name)
                        .key(format!("type-name-{index}"))
                        .w(84.0)
                        .font(scale.mono_small)
                        .color(k.c.text_muted),
                )
                .child(
                    text(sample)
                        .key(format!("type-sample-{index}"))
                        .font(*style)
                        .color(k.c.text_base)
                        .grow(1.0).shrink().min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(format!("{:.0} / {:.0} · {:.0}", style.size, style.line_px(), style.weight))
                        .key(format!("type-metrics-{index}"))
                        .w(92.0)
                        .font(scale.mono_small)
                        .color(k.c.text_faint),
                ),
        );
        if index + 1 < scale.by_size().len() {
            rows = rows.child(el().h(1.0).w_full().fill(k.c.border_muted));
        }
    }
    let body = scale.body.size;
    k.elevate(
        col().key("type-sheet").w_full().padding(12.0).gap(8.0)
            .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
            .child(
                row().h(22.0).gap(8.0).center_y()
                    .child(text("Escala modular").font(scale.subheading).color(k.c.text_base))
                    .child(el().grow(1.0))
                    .child(Badge::new("12 tokens").variant(BadgeVariant::Accent).build(k).key("type-badge")),
            )
            .child(
                text(format!(
                    "Doce pasos sobre un ancla de cuerpo de {body:.0} pt, razón 1,2, líneas enteras y tracking óptico."
                ))
                .font(scale.caption)
                .color(k.c.text_muted),
            )
            .child(rows),
        &k.elevation.raised,
    )
}

/// La muestra de cada rol: una frase que dice para qué sirve el token.
fn type_sample(name: &str) -> &'static str {
    match name {
        "display" => "Rune",
        "title" => "Galería de componentes",
        "heading" => "Tipografía del kit",
        "subheading" => "Una escala para toda la pantalla",
        "body" => "El cuerpo corre en párrafos, filas y campos.",
        "body_strong" => "El énfasis no inventa un peso que Segoe UI no tenga.",
        "label" => "Nombre del campo",
        "label_strong" => "Etiqueta que debe ganar",
        "mono" => "HKCU\\Software\\Rune",
        "caption" => "Ayuda bajo un campo o el peso de un archivo.",
        "overline" => "SECCIÓN · KICKER",
        "mono_small" => "prefs.cfg",
        _ => "Muestra",
    }
}

/// La sección Tipografía: la hoja y una nota de cómo la leen los componentes.
fn typography_view(state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    col().key("typography").w_full().grow(1.0).shrink().min_h(0.0).padding(12.0).gap(10.0)
        .child(typography_sheet(state, k))
        .child(
            row().key("type-note").w_full().gap(8.0).center_y()
                .child(
                    text("Los componentes leen esta escala con kit.ty.scale(); los tokens viejos se derivan de ella.")
                        .font(scale.caption)
                        .color(k.c.text_faint)
                        .grow(1.0)
                        .truncate(),
                )
                .child(Badge::new("96 DPI").tone(BadgeTone::Neutral).build(k).key("type-dpi")),
        )
        .child(el().grow(1.0))
}

/// El decimal con coma, como se escribe en español.
fn decimal(value: f32, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', ",")
}

fn preset_millis(preset: Preset) -> String {
    format!("{:.0} ms", preset.duration() * 1000.0)
}

/// La curva de un preset en palabras: primavera con duración y rebote, o corte instantáneo.
fn preset_curve(preset: Preset) -> String {
    match preset.spring() {
        Some(spring) => format!(
            "spring · {} s · rebote {}",
            decimal(spring.duration, 2),
            decimal(spring.bounce, 2)
        ),
        None => "instant · sin transición, llega en el mismo cuadro".to_owned(),
    }
}

fn preset_kind(preset: Preset) -> &'static str {
    if preset.spring().is_some() { "spring" } else { "instant" }
}

/// Para qué sirve cada preset, en el orden de \`rune_motion::presets::ALL\`.
const PRESET_USE: [&str; 7] = [
    "Respuesta que no debe esperar a la mano",
    "Controles pequeños que contestan un clic",
    "El cambio de estado por omisión",
    "Revelados que el ojo debe seguir",
    "Texto y contenido cerca del puntero",
    "Confirmación con un pequeño rebote",
    "Momentos únicos y lúdicos",
];

fn pick_motion(state: &mut State, index: usize) {
    state.motion = index;
    state.motion_far = !state.motion_far;
    log_state("motion", state);
}

fn motion_button(index: usize, preset: Preset, state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    let active = state.motion == index;
    let fill = if active { k.c.bg_accent } else { k.c.bg_button_neutral };
    let ink = if active { k.c.text_contrast } else { k.c.text_base };
    let quiet = if active { k.c.text_contrast } else { k.c.text_muted };
    el().key(format!("motion-{}", preset.name))
        .role("button")
        .label(format!("Probar {}", preset.name))
        .checked(active)
        .focusable(true)
        .h(40.0)
        .grow(1.0)
        .radius(k.radius.sm)
        .center()
        .fill(fill)
        .border(1.0, if active { k.c.bg_accent } else { k.c.border_base })
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .on_press(move |s: &mut State| pick_motion(s, index))
        .child(
            col().key("motion-label").gap(0.0).center()
                .child(text(preset.name).font(scale.label_strong).color(ink))
                .child(text(preset_millis(preset)).font(scale.caption).color(quiet)),
        )
}

/// Una celda de la leyenda de movimiento: un nombre y su explicación.
fn motion_legend_cell(title: &'static str, body: &'static str, k: &Kit) -> El {
    let scale = k.ty.scale();
    col().grow(1.0).shrink().min_w(0.0).gap(2.0)
        .child(text(title).font(scale.label_strong).color(k.c.text_accent))
        .child(text(body).font(scale.caption).color(k.c.text_muted).wrap())
}

/// La sección Movimiento: siete botones, la curva activa y un chip que viaja con ella.
fn motion_view(state: &State, k: &Kit) -> El {
    let scale = k.ty.scale();
    let index = state.motion.min(presets::ALL.len() - 1);
    let preset = presets::ALL[index];
    let mut buttons = row().key("motion-presets").w_full().equal_columns(7).gap(6.0);
    for (i, candidate) in presets::ALL.iter().enumerate() {
        buttons = buttons.child(motion_button(i, *candidate, state, k));
    }
    let chip = el().key("motion-chip").size(36.0, 36.0)
        .radius(k.radius.sm)
        .center()
        .fill(k.c.bg_accent)
        .child(text("Aa").font(scale.body_strong).color(k.c.text_contrast))
        .offset(if state.motion_far { 560.0 } else { 0.0 }, 0.0)
        .offset_motion(preset.curve);
    let track = row().key("motion-track").w(600.0).h(48.0).padding(6.0)
        .radius(k.radius.md)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_muted)
        .clip_soft(0.0)
        .child(chip);
    let stage = k.elevate(
        col().key("motion-stage").w_full().padding(10.0).gap(8.0)
            .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
            .child(
                row().key("motion-head").w_full().gap(8.0).center_y()
                    .child(text("Curva activa").font(scale.label_strong).color(k.c.text_muted))
                    .child(Badge::new(preset.name).variant(BadgeVariant::Accent).build(k).key("motion-active"))
                    .child(text(preset_millis(preset)).font(scale.caption).color(k.c.text_muted))
                    .child(el().grow(1.0))
                    .child(
                        text("Reduce Motion respeta el sistema")
                            .font(scale.caption)
                            .color(k.c.text_faint),
                    ),
            )
            .child(
                text(preset_curve(preset))
                    .key("motion-curve")
                    .font(scale.body)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(row().key("motion-track-row").w_full().justify_center().child(track)),
        &k.elevation.raised,
    );
    let mut table = col().key("motion-table").w_full().gap(0.0);
    for (i, candidate) in presets::ALL.iter().enumerate() {
        table = table.child(
            row().key(format!("motion-row-{i}")).w_full().h(22.0).gap(10.0).center_y()
                .child(
                    text(format!("{}. {}", i + 1, candidate.name))
                        .font(scale.label_strong)
                        .color(if i == index { k.c.text_accent } else { k.c.text_base })
                        .w(96.0),
                )
                .child(
                    text(format!("{} · {}", preset_kind(*candidate), decimal(candidate.duration(), 2)))
                        .font(scale.mono_small)
                        .color(k.c.text_muted)
                        .w(132.0),
                )
                .child(
                    text(PRESET_USE[i])
                        .font(scale.caption)
                        .color(k.c.text_muted)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }
    col().key("motion").w_full().grow(1.0).shrink().min_h(0.0).padding(12.0).gap(10.0)
        .child(buttons)
        .child(stage)
        .child(
            k.elevate(
                col().key("motion-sheet").w_full().padding(10.0).gap(6.0)
                    .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
                    .child(
                        row().h(17.0).gap(8.0).center_y()
                            .child(text("Los siete presets").font(scale.label_strong).color(k.c.text_muted))
                            .child(el().grow(1.0))
                            .child(text("duración lógica").font(scale.caption).color(k.c.text_faint)),
                    )
                    .child(table),
                &k.elevation.raised,
            ),
        )
        .child(
            k.elevate(
                row().key("motion-legend").w_full().padding(10.0).gap(18.0).items_start()
                    .radius(k.radius.lg).fill(k.c.bg_base).border(1.0, k.c.border_base)
                    .child(motion_legend_cell(
                        "instant",
                        "Corte en el mismo cuadro. Para lo que la mano ya movió.",
                        k,
                    ))
                    .child(motion_legend_cell(
                        "spring",
                        "Duración perceptual y rebote. Se interrumpe desde el punto y la velocidad actuales.",
                        k,
                    ))
                    .child(motion_legend_cell(
                        "Reduce Motion",
                        "Con la preferencia del sistema, el viaje se acorta y el color hace un crossfade.",
                        k,
                    )),
                &k.elevation.raised,
            ),
        )
        .child(el().grow(1.0))
}

/// La sección Ajustes: el panel completo del kit, aplicado en vivo y persistido.
fn settings_view(state: &State, k: &Kit, cx: &Cx<State>) -> El {
    let path = state
        .storage
        .as_ref()
        .map_or_else(|| "sin archivo (sólo en memoria)".to_owned(), |s| s.path().display().to_string());
    let system_dark = cx.system_dark();
    let panel = SettingsPanel::new(&state.prefs)
        .system_dark(system_dark)
        .storage_path(path)
        .defaults(factory_prefs())
        .build::<State>(k, move |s: &mut State, change| apply_setting(s, change, system_dark));
    // La escala Grande y la densidad Cómoda juntas hacen el panel más alto que la ventana.
    // Un viewport lo desplaza en vez de recortarlo; a la escala normal no hay barra que usar.
    // La barra de Windows 7 se pinta sobre el borde derecho: el panel deja 16 pt libres para
    // que los segmentados de la derecha no queden debajo de ella cuando hay desborde.
    let content = col().key("settings-content").w_full().pr(16.0).child(panel);
    let viewport = col().key("settings-scroll").w_full().h_full().min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(content);
    col().key("settings").w_full().grow(1.0).shrink().min_h(0.0).padding(14.0)
        .child(
            row().key("settings-rail").w_full().grow(1.0).min_h(0.0).justify_center()
                .child(
                    col().key("settings-column").w(600.0).h_full()
                        .child(viewport.scroll_bar_styled(ScrollBarStyle::win7(k))),
                ),
        )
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
            let gallery = if state.kit_kind == KitKind::Modern { "Galería Modern" } else { "Galería Win7" };
            StatusBar::new()
                .left(format!(
                    "{gallery} 96 DPI · Acento: {} · Último botón: {action}",
                    accent_name(state.accent)
                ))
                .badge(theme, theme_badge)
                .badge("AA", k.c.info)
                .right("Comandos · Botones · Campos · Estados")
                .build(k)
        }
        View::Type => StatusBar::new()
            .left(format!(
                "Tipografía · 12 tokens · cuerpo {:.0} pt · escala 1,2",
                k.ty.scale().body.size
            ))
            .badge(theme, theme_badge)
            .badge("AA", k.c.info)
            .right("display → mono_small · 96 DPI")
            .build(k),
        View::Controls => StatusBar::new()
            .left(format!(
                "Controles · 13 componentes · Página {} de 4 · Último: {}",
                state.page,
                if state.last_action.is_empty() { "sin acciones" } else { state.last_action }
            ))
            .badge(theme, theme_badge)
            .right("Normal · Hover · Deshabilitado")
            .build(k),
        View::Settings => {
            let file = state.storage.as_ref().map_or("sólo en memoria", |_| "prefs.cfg");
            StatusBar::new()
                .left(format!(
                    "Configuración · Tema: {} · Acento: {} · Texto: {}",
                    theme,
                    accent_name(state.accent),
                    state.prefs.font_scale
                ))
                .badge(theme, theme_badge)
                .badge(if state.storage.is_some() { "Persistente" } else { "Memoria" }, k.c.info)
                .right(format!("{file} · densidad {}", state.prefs.density))
                .build(k)
        }
        View::Motion => StatusBar::new()
            .left(format!(
                "Movimiento · {} · {} · {}",
                presets::ALL[state.motion.min(presets::ALL.len() - 1)].name,
                preset_kind(presets::ALL[state.motion.min(presets::ALL.len() - 1)]),
                preset_millis(presets::ALL[state.motion.min(presets::ALL.len() - 1)])
            ))
            .badge(theme, theme_badge)
            .badge("rune-motion", k.c.info)
            .right("7 presets · Reduce Motion respetado")
            .build(k),
    }
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let k = kit_for(state);
    let tabs = Tabs::new()
        .tab("verify", "Verificación")
        .tab("gallery", "Galería 96 DPI")
        .tab("type", "Tipografía")
        .tab("controls", "Controles")
        .tab("settings", "Ajustes")
        .tab("motion", "Movimiento")
        .active(state.view.id())
        .label("Vistas")
        .on_select::<State>(pick_view)
        .build(&k);
    let content = match state.view {
        View::Verify => verify_view(state, &k),
        View::Gallery => gallery_view(state, &k),
        View::Type => typography_view(state, &k),
        View::Controls => controls_view(state, &k),
        View::Settings => settings_view(state, &k, cx),
        View::Motion => motion_view(state, &k),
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
    set_dark(state, true);
    state.counter = 9;
    state.active = true;
}

fn gallery(state: &mut State) {
    state.view = View::Gallery;
    state.last_action = "Guardar";
}

fn gallery_dark(state: &mut State) {
    state.view = View::Gallery;
    set_dark(state, true);
    state.thick = false;
    state.last_action = "Eliminar";
}

/// Galería con otro esquema de acento: prueba que `Win7Accent` recolorea el kit entero.
fn gallery_emerald(state: &mut State) {
    state.view = View::Gallery;
    set_accent(state, Win7Accent::Emerald);
    state.last_action = "Verde azulado";
}

/// La misma galería que `gallery`, con el kit moderno en claro.
fn modern(state: &mut State) {
    gallery(state);
    state.kit_kind = KitKind::Modern;
}

/// La misma galería que `gallery-dark`, con el kit moderno en oscuro.
fn modern_dark(state: &mut State) {
    gallery_dark(state);
    state.kit_kind = KitKind::Modern;
}

fn modern_controls(state: &mut State) {
    controls_scene(state);
    state.kit_kind = KitKind::Modern;
}

fn modern_typography(state: &mut State) {
    type_scene(state);
    state.kit_kind = KitKind::Modern;
}

fn modern_settings(state: &mut State) {
    settings_scene(state);
    state.kit_kind = KitKind::Modern;
}

fn type_scene(state: &mut State) {
    state.view = View::Type;
}

fn type_dark(state: &mut State) {
    state.view = View::Type;
    set_dark(state, true);
}

fn controls_scene(state: &mut State) {
    state.view = View::Controls;
    state.banner = true;
}

fn controls_dark(state: &mut State) {
    state.view = View::Controls;
    state.banner = true;
    set_dark(state, true);
}

fn settings_scene(state: &mut State) {
    state.view = View::Settings;
}

fn settings_dark(state: &mut State) {
    state.view = View::Settings;
    set_dark(state, true);
}

fn settings_large(state: &mut State) {
    state.view = View::Settings;
    state.prefs.set_font_scale(FontScale::Large);
    state.prefs.set_density(Density::Comfortable);
}

fn motion_scene(state: &mut State) {
    state.view = View::Motion;
    state.motion = 6;
    state.motion_far = true;
}

fn motion_emerald(state: &mut State) {
    state.view = View::Motion;
    state.motion = 5;
    state.motion_far = true;
    set_accent(state, Win7Accent::Emerald);
}

type Scene = (&'static str, fn(&mut State));
static SCENES: &[Scene] = &[
    ("clicked", clicked),
    ("retro", retro),
    ("dark", dark),
    ("gallery", gallery),
    ("gallery-dark", gallery_dark),
    ("gallery-emerald", gallery_emerald),
    ("modern", modern),
    ("modern-dark", modern_dark),
    ("modern-controls", modern_controls),
    ("modern-typography", modern_typography),
    ("modern-settings", modern_settings),
    ("type", type_scene),
    ("type-dark", type_dark),
    ("controls", controls_scene),
    ("controls-dark", controls_dark),
    ("settings", settings_scene),
    ("settings-dark", settings_dark),
    ("settings-large", settings_large),
    ("motion", motion_scene),
    ("motion-emerald", motion_emerald),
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
        "verify-kit", "verify-kit-head", "verify-theme-badge", "verify-kit-details", "verify-accents",
        "gal-accent-0", "gal-accent-1", "gal-accent-2", "gal-accent-3", "gal-accent-4",
        "gal-accent-5", "gal-accent-6",
        "status-bar", "left", "right",
    ];

    /// Las claves de la galería que deben caber enteras, con sus dos temas.
    const GALLERY_KEYS: &[&str] = &[
        "win-titlebar", "tabs", "tab-0", "tab-1",
        "gal-command-bar", "gal-cmd-new", "gal-cmd-refresh", "gal-cmd-delete", "gal-cmd-kbd",
        "gal-card-buttons", "gal-btn-primary", "gal-btn-secondary", "gal-btn-ghost", "gal-btn-danger",
        "gal-card-fields", "gal-field-name", "gal-field-search",
        "gal-sw-shadows", "gal-sw-guides", "gal-ck-compact", "gal-ck-thick",
        "gal-card-mixed", "segment0", "segment1", "gal-badge-aa",
        "gal-accents", "gal-accent-0", "gal-accent-1", "gal-accent-2", "gal-accent-3",
        "gal-accent-4", "gal-accent-5", "gal-accent-6",
        "gal-stat-frames", "gal-stat-latency", "gal-stat-memory",
        "status-bar", "left", "right",
    ];

    /// La hoja de especimen completa: una fila, su nombre, su muestra y sus métricas.
    const TYPE_KEYS: &[&str] = &[
        "typography", "type-sheet", "type-badge", "type-rows",
        "type-row-0", "type-row-1", "type-row-2", "type-row-3", "type-row-4", "type-row-5",
        "type-row-6", "type-row-7", "type-row-8", "type-row-9", "type-row-10", "type-row-11",
        "type-name-0", "type-name-5", "type-name-11",
        "type-sample-0", "type-sample-4", "type-sample-9", "type-sample-11",
        "type-metrics-0", "type-metrics-11", "type-note", "type-dpi",
    ];

    /// Los controles nuevos, cada uno con su clave raíz única.
    const CONTROL_KEYS: &[&str] = &[
        "controls", "ctl-card-route", "ctl-route", "ctl-crumbs", "ctl-pagination",
        "ctl-columns", "ctl-left", "ctl-right",
        "ctl-card-progress", "ctl-progress-accent", "ctl-progress-sync", "ctl-stepper",
        "ctl-card-value", "ctl-slider", "ctl-slider-disabled", "ctl-number", "ctl-number-disabled",
        "ctl-card-disclosure", "ctl-btn-rest", "ctl-btn-hover", "ctl-btn-disabled", "ctl-accordion",
        "ctl-card-banner", "ctl-banner",
        "ctl-card-tabs", "ctl-tabs",
        "ctl-card-chips", "ctl-tag-open", "ctl-tag-saved", "ctl-tag-remove",
        "ctl-dot-online", "ctl-dot-busy", "ctl-dot-offline", "ctl-kbd-save", "ctl-kbd-close",
        "ctl-empty-wrap", "ctl-empty", "ctl-empty-action",
    ];

    /// El panel de configuración completo, con sus tres secciones y la fila de datos.
    const SETTINGS_KEYS: &[&str] = &[
        "settings", "settings-rail", "settings-column", "settings-scroll", "settings-content",
        "settings-panel", "settings-header",
        "settings-title", "settings-section-appearance", "settings-row-theme", "settings-theme",
        "settings-row-accent", "settings-accent",
        "settings-accent-cobalt", "settings-accent-emerald", "settings-accent-amber",
        "settings-accent-crimson", "settings-accent-slate", "settings-accent-violet",
        "settings-accent-teal",
        "settings-row-density", "settings-density", "settings-section-text",
        "settings-row-font-scale", "settings-font-scale", "settings-section-data",
        "settings-row-storage", "settings-storage", "settings-row-reset", "settings-reset",
    ];

    /// Los siete presets y la muestra que viaja.
    const MOTION_KEYS: &[&str] = &[
        "motion", "motion-presets",
        "motion-instant", "motion-fast", "motion-normal", "motion-slow", "motion-gentle",
        "motion-snappy", "motion-bouncy",
        "motion-stage", "motion-head", "motion-active", "motion-curve", "motion-track",
        "motion-chip", "motion-track-row", "motion-sheet", "motion-table", "motion-legend",
        "motion-row-0", "motion-row-1", "motion-row-2", "motion-row-3", "motion-row-4",
        "motion-row-5", "motion-row-6",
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

    /// El elemento de `key`. Una clave con `/` se busca por ruta (el sufijo de la ruta
    /// completa), como `Runtime::find`.
    fn element<'a>(elements: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
        let suffix = format!("/{key}");
        elements
            .iter()
            .find(|e| {
                if key.contains('/') {
                    e.path == key || e.path.ends_with(&suffix)
                } else {
                    e.key.as_deref() == Some(key)
                }
            })
            .unwrap_or_else(|| panic!("No aparece el elemento key={key}"))
    }

    fn rect_of(runtime: &Runtime<State>, key: &str) -> [f32; 4] {
        element(&runtime.elements(), key).rect
    }

    /// Cada clave dibuja entera: mide algo, su parte visible es todo su rect y el rect cae
    /// dentro de la ventana. Detecta recortes de un antecesor y desbordes del layout.
    fn assert_nothing_clipped(runtime: &Runtime<State>, keys: &[&str]) {
        let elements = runtime.elements();
        for key in keys {
            let e = element(&elements, key);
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
        element(&runtime.elements(), key).text.clone().unwrap_or_default()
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

    /// Un archivo de preferencias en %TEMP%, único por test, para no tocar el del usuario.
    fn scratch_storage(name: &str) -> (std::path::PathBuf, AppStorage) {
        let dir = std::env::temp_dir().join(format!("rune-win7-verify-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        assert!(std::fs::create_dir_all(&dir).is_ok(), "no se pudo crear {dir:?}");
        let path = dir.join("prefs.cfg");
        (dir, AppStorage::at_path(&path))
    }

    /// Un clic y un solo cuadro: deja ver una animación en tránsito.
    fn tap_once(runtime: &mut Runtime<State>, key: &str) {
        let Some((x, y)) = runtime.find(key) else {
            panic!("No aparece el elemento key={key}");
        };
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0 / 60.0);
    }

    fn frames(runtime: &mut Runtime<State>, count: usize) {
        for _ in 0..count {
            runtime.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn typography_sheet_lists_the_whole_scale() {
        let runtime = runtime_for(State { view: View::Type, ..State::default() });
        let names = [
            "display", "title", "heading", "subheading", "body", "body_strong",
            "label", "label_strong", "mono", "caption", "overline", "mono_small",
        ];
        for (index, name) in names.iter().enumerate() {
            assert_eq!(text_of(&runtime, &format!("type-name-{index}")), *name, "fila {index}");
            let sample = text_of(&runtime, &format!("type-sample-{index}"));
            assert!(!sample.is_empty(), "la muestra de {name} está vacía");
            let metrics = text_of(&runtime, &format!("type-metrics-{index}"));
            assert!(metrics.contains(" / ") && metrics.contains("·"), "{name}: métricas {metrics:?}");
        }
        assert_eq!(text_of(&runtime, "type-sample-0"), "Rune");

        // La jerarquía se mide: la muestra grande ocupa más alto que el cuerpo y que la captura.
        let display = rect_of(&runtime, "type-sample-0");
        let body = rect_of(&runtime, "type-sample-4");
        let caption = rect_of(&runtime, "type-sample-9");
        let mono = rect_of(&runtime, "type-sample-11");
        assert!(display[3] > body[3], "display {display:?} no supera a body {body:?}");
        assert!(body[3] > caption[3], "body {body:?} no supera a caption {caption:?}");
        assert!(caption[3] >= mono[3] - 0.5, "caption y mono_small comparten línea");
    }

    #[test]
    fn typography_fits_in_light_and_dark() {
        for dark in [false, true] {
            let state = State { view: View::Type, dark, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, TYPE_KEYS);
            let rows: Vec<String> = (0..12).map(|i| format!("type-row-{i}")).collect();
            let keys: Vec<&str> = rows.iter().map(String::as_str).collect();
            assert_disjoint(&runtime, &keys);
            let sheet = rect_of(&runtime, "type-sheet");
            let note = rect_of(&runtime, "type-note");
            assert!(note[1] >= sheet[1] + sheet[3], "dark={dark}: la nota no sigue a la hoja");
            assert!(note[1] + note[3] <= WINDOW.1 - 26.0, "dark={dark}: la nota se mete en la barra");
        }
    }

    #[test]
    fn controls_mount_every_new_component() {
        let runtime = runtime_for(State { view: View::Controls, ..State::default() });
        let elements = runtime.elements();
        for key in CONTROL_KEYS {
            let _ = element(&elements, key);
        }
        assert_eq!(element(&elements, "ctl-progress-accent").role, "progressbar");
        assert_eq!(element(&elements, "ctl-stepper").role, "list");
        assert_eq!(element(&elements, "ctl-slider").role, "slider");
        assert_eq!(element(&elements, "ctl-number").role, "spinbutton");
        assert_eq!(element(&elements, "ctl-crumbs").role, "navigation");
        assert_eq!(element(&elements, "ctl-pagination").role, "navigation");
        assert_eq!(element(&elements, "ctl-banner").role, "status");
        assert_eq!(element(&elements, "ctl-tabs").role, "tablist");
        assert_eq!(element(&elements, "ctl-tag-open").role, "listitem");
        assert_eq!(element(&elements, "ctl-dot-online").role, "status");
        assert_eq!(element(&elements, "ctl-accordion").role, "group");
        assert_eq!(element(&elements, "ctl-empty").role, "group");
        assert_eq!(
            element(&elements, "ctl-tag-remove").label.as_deref(),
            Some("Error"),
            "la etiqueta conserva su nombre accesible"
        );
        assert_eq!(
            element(&elements, "ctl-dot-busy").label.as_deref(),
            Some("Ocupado"),
            "el punto conserva su etiqueta"
        );
    }

    #[test]
    fn controls_fit_in_light_and_dark() {
        for dark in [false, true] {
            let state = State { view: View::Controls, dark, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, CONTROL_KEYS);
            assert_disjoint(&runtime, &["ctl-left", "ctl-right"]);
            assert_disjoint(&runtime, &["ctl-tag-open", "ctl-tag-saved", "ctl-tag-remove"]);
            assert_disjoint(&runtime, &["ctl-dot-online", "ctl-dot-busy", "ctl-dot-offline"]);
            assert_disjoint(&runtime, &["ctl-kbd-save", "ctl-kbd-close"]);
            // El estado vacío vive dentro de su tarjeta, no la desborda.
            let wrap = rect_of(&runtime, "ctl-empty-wrap");
            let empty = rect_of(&runtime, "ctl-empty");
            assert!(
                empty[1] + empty[3] <= wrap[1] + wrap[3] + 0.5,
                "dark={dark}: el estado vacío sale de su tarjeta: {empty:?} / {wrap:?}"
            );
        }
    }

    #[test]
    fn controls_react_to_presses() {
        let mut runtime = runtime_for(State { view: View::Controls, ..State::default() });
        assert_eq!(runtime.state.copies, 3.0);
        press(&mut runtime, "ctl-number/number-plus");
        assert_eq!(runtime.state.copies, 4.0);
        assert!(text_of(&runtime, "ctl-number/number-value/number-text").contains('4'));

        assert!(runtime.state.advanced);
        press(&mut runtime, "ctl-accordion/item0/trigger");
        assert!(!runtime.state.advanced, "el acordeón no cerró");
        press(&mut runtime, "ctl-accordion/item0/trigger");
        assert!(runtime.state.advanced, "el acordeón no abrió");

        press(&mut runtime, "ctl-tabs/tab-1");
        assert_eq!(runtime.state.demo_tab, 1);
        assert!(element(&runtime.elements(), "ctl-tabs/tab-1").item_selected);

        press(&mut runtime, "ctl-pagination/pagination-page3");
        assert_eq!(runtime.state.page, 3);
        press(&mut runtime, "ctl-crumbs/breadcrumb1");
        assert_eq!(runtime.state.last_action, "Componentes");
        press(&mut runtime, "ctl-tag-remove/tag-remove");
        assert_eq!(runtime.state.last_action, "Etiqueta quitada");
        press(&mut runtime, "ctl-empty-action");
        assert_eq!(runtime.state.last_action, "Filtros limpios");

        press(&mut runtime, "ctl-banner/banner-dismiss");
        assert!(!runtime.state.banner);
        assert!(runtime.find("ctl-banner-show").is_some(), "no aparece el botón para volver");
        press(&mut runtime, "ctl-banner-show");
        assert!(runtime.state.banner);

        let left = text_of(&runtime, "left");
        assert!(left.contains("Página 3"), "la barra no reporta la página: {left}");
        assert!(left.contains("Filtros limpios"), "la barra no reporta la acción: {left}");
    }

    #[test]
    fn settings_panel_mounts_in_its_own_tab() {
        let runtime = runtime_for(State { view: View::Settings, ..State::default() });
        let elements = runtime.elements();
        for key in SETTINGS_KEYS {
            let _ = element(&elements, key);
        }
        assert_eq!(element(&elements, "settings-panel").role, "group");
        assert_eq!(text_of(&runtime, "settings-title"), "Configuración");
        assert_eq!(
            element(&elements, "settings-section-appearance").label.as_deref(),
            Some("Apariencia")
        );
        assert_eq!(element(&elements, "settings-section-text").label.as_deref(), Some("Texto"));
        assert_eq!(element(&elements, "settings-section-data").label.as_deref(), Some("Datos"));
        let swatches = elements
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("settings-accent-")))
            .count();
        assert_eq!(swatches, Win7Accent::ALL.len(), "faltan muestras de acento");
    }

    #[test]
    fn settings_fits_in_light_and_dark() {
        for dark in [false, true] {
            let mut prefs = factory_prefs();
            prefs.set_theme(Theme::from_dark(dark), false);
            let state = State { view: View::Settings, dark, prefs, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, SETTINGS_KEYS);
            let panel = rect_of(&runtime, "settings-panel");
            assert!(
                panel[1] + panel[3] <= WINDOW.1 - 26.0 + 0.5,
                "dark={dark}: el panel se mete en la barra de estado: {panel:?}"
            );
        }
    }

    #[test]
    fn settings_scrolls_at_large_text_instead_of_clipping() {
        for density in [Density::Standard, Density::Comfortable] {
            let mut prefs = factory_prefs();
            prefs.set_font_scale(FontScale::Large);
            prefs.set_density(density);
            let state = State { view: View::Settings, prefs, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, &["settings", "settings-rail", "settings-scroll"]);
            let viewport = rect_of(&runtime, "settings-scroll");
            let panel = rect_of(&runtime, "settings-panel");
            assert!(
                panel[3] > viewport[3],
                "{density:?}: a escala grande el panel debería exceder el viewport: {panel:?} / {viewport:?}"
            );
            assert!(
                viewport[1] + viewport[3] <= WINDOW.1 - 26.0 + 0.5,
                "{density:?}: el viewport se mete en la barra de estado"
            );
        }
    }

    #[test]
    fn settings_apply_theme_and_accent_live_and_persist() {
        let (dir, storage) = scratch_storage("live");
        let path = storage.path().to_path_buf();
        let state = State { view: View::Settings, storage: Some(storage), ..State::default() };
        let mut runtime = runtime_for(state);
        assert!(!runtime.state.dark);

        press(&mut runtime, "settings-theme/segment1");
        assert!(runtime.state.dark, "el tema oscuro no se aplicó");
        assert_eq!(runtime.state.prefs.theme, Theme::Dark);
        settle(&mut runtime);
        let page = element(&runtime.elements(), "root").fill;
        assert!(page.luminance() < 0.2, "la ventana no se oscureció: {page:?}");

        press(&mut runtime, "settings-accent-emerald");
        assert_eq!(runtime.state.accent, Win7Accent::Emerald);
        assert_eq!(runtime.state.prefs.accent, "emerald");
        settle(&mut runtime);
        assert!(
            element(&runtime.elements(), "settings-accent-emerald").item_selected,
            "el acento elegido no queda marcado"
        );

        let loaded = WindowPrefs::load(&AppStorage::at_path(&path));
        assert!(loaded.dark, "el tema no se persistió");
        assert_eq!(loaded.accent, "emerald", "el acento no se persistió");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_density_and_font_scale_reach_the_kit() {
        let mut runtime = runtime_for(State { view: View::Settings, ..State::default() });
        let normal = Kit::win7(false);
        press(&mut runtime, "settings-density/segment0");
        assert_eq!(runtime.state.prefs.density, "compact");
        assert!(
            kit_for(&runtime.state).radius.md < normal.radius.md,
            "la densidad compacta no redujo los radios"
        );
        press(&mut runtime, "settings-font-scale/segment2");
        assert_eq!(runtime.state.prefs.font_scale, "115%");
        assert!(
            kit_for(&runtime.state).ty.ui.size > normal.ty.ui.size,
            "la escala grande no creció el texto"
        );
    }

    #[test]
    fn settings_reset_restores_the_factory_look_and_persists() {
        let (dir, storage) = scratch_storage("reset");
        let path = storage.path().to_path_buf();
        let mut prefs = factory_prefs();
        prefs.set_theme(Theme::Dark, false);
        prefs.set_accent_scheme(Win7Accent::Violet);
        let state = State {
            view: View::Settings,
            dark: true,
            accent: Win7Accent::Violet,
            prefs,
            storage: Some(storage),
            ..State::default()
        };
        let mut runtime = runtime_for(state);
        press(&mut runtime, "settings-reset");
        assert_eq!(runtime.state.prefs, factory_prefs(), "no volvió a fábrica");
        assert!(!runtime.state.dark, "el reset no volvió a claro");
        assert_eq!(runtime.state.accent, Win7Accent::Cobalt);

        let loaded = WindowPrefs::load(&AppStorage::at_path(&path));
        assert!(!loaded.dark);
        assert_eq!(loaded.accent, "cobalt");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn motion_presets_mount_and_fit() {
        let runtime = runtime_for(State { view: View::Motion, ..State::default() });
        let elements = runtime.elements();
        for key in MOTION_KEYS {
            let _ = element(&elements, key);
        }
        for preset in rune_motion::presets::ALL {
            let key = format!("motion-{}", preset.name);
            let expected = format!("Probar {}", preset.name);
            assert_eq!(
                element(&elements, &key).label.as_deref(),
                Some(expected.as_str()),
                "{key} no anuncia su acción"
            );
        }
        let curve = text_of(&runtime, "motion-curve");
        assert!(curve.contains("spring") && curve.contains("0,30"), "curva inesperada: {curve}");
        assert_eq!(
            element(&elements, "motion-active").label.as_deref(),
            Some("normal"),
            "el badge no nombra el preset activo"
        );

        for dark in [false, true] {
            let state = State { view: View::Motion, dark, ..State::default() };
            let runtime = runtime_for(state);
            assert_nothing_clipped(&runtime, MOTION_KEYS);
            assert_disjoint(
                &runtime,
                &[
                    "motion-instant", "motion-fast", "motion-normal", "motion-slow",
                    "motion-gentle", "motion-snappy", "motion-bouncy",
                ],
            );
            let track = rect_of(&runtime, "motion-track");
            let chip = rect_of(&runtime, "motion-chip");
            assert!(
                chip[0] >= track[0] && chip[0] + chip[2] <= track[0] + track[2] + 0.5,
                "dark={dark}: el chip se sale de la pista: {chip:?} / {track:?}"
            );
        }
    }

    #[test]
    fn motion_presets_travel_with_their_curve() {
        let mut runtime = runtime_for(State { view: View::Motion, ..State::default() });
        let start = runtime.presented("motion-chip").expect("sin chip").0[0];
        let track = rect_of(&runtime, "motion-track");
        assert!((start - (track[0] + 6.0)).abs() < 0.5, "el chip no arranca a la izquierda: {start}");

        // Instant llega en el primer cuadro.
        tap_once(&mut runtime, "motion-instant");
        frames(&mut runtime, 2);
        let far = runtime.presented("motion-chip").expect("sin chip").0[0];
        assert!(far > start + 500.0, "instant no llegó al extremo: {far}");
        assert_eq!(runtime.state.motion, 0);
        assert_eq!(
            text_of(&runtime, "motion-curve"),
            "instant · sin transición, llega en el mismo cuadro"
        );

        // Normal tarda: a dos cuadros está a mitad de camino, y a los 2 s descansa en el origen.
        tap_once(&mut runtime, "motion-normal");
        frames(&mut runtime, 2);
        let mid = runtime.presented("motion-chip").expect("sin chip").0[0];
        assert!(mid > start + 1.0 && mid < far - 1.0, "normal no está en tránsito: {mid}");
        frames(&mut runtime, 120);
        let back = runtime.presented("motion-chip").expect("sin chip").0[0];
        assert!((back - start).abs() < 1.0, "normal no volvió al origen: {back}");

        // Bouncy cruza el rebote y termina en el extremo.
        tap_once(&mut runtime, "motion-bouncy");
        frames(&mut runtime, 120);
        let ended = runtime.presented("motion-chip").expect("sin chip").0[0];
        assert!((ended - far).abs() < 1.0, "bouncy no terminó en el extremo: {ended}");
        assert_eq!(runtime.state.motion, 6);
        assert!(text_of(&runtime, "motion-curve").contains("rebote 0,30"));
    }

    #[test]
    fn every_tab_reports_its_own_status() {
        let mut runtime = new_runtime();
        for index in 0..6 {
            assert!(runtime.find(&format!("tab-{index}")).is_some(), "falta tab-{index}");
        }
        let expected = [
            ("tab-2", View::Type, "Tipografía"),
            ("tab-3", View::Controls, "Controles"),
            ("tab-4", View::Settings, "Configuración"),
            ("tab-5", View::Motion, "Movimiento"),
            ("tab-1", View::Gallery, "Galería"),
            ("tab-0", View::Verify, "Perfil"),
        ];
        for (tab, view, word) in expected {
            press(&mut runtime, tab);
            assert_eq!(runtime.state.view, view, "{tab} abrió otra vista");
            let left = text_of(&runtime, "left");
            assert!(left.contains(word), "{tab}: la barra dice {left:?}, falta {word:?}");
        }
    }

    #[test]
    fn text_tokens_clear_wcag_aa_in_both_appearances() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            // text_faint cubre pistas y texto deshabilitado: el kit le exige 3:1 porque los
            // controles deshabilitados no son texto esencial. Sobre página y tarjeta, donde
            // sí se lee, debe llegar a AA.
            let pairs = [
                ("text_base sobre page", k.c.text_base, k.c.page, 7.0),
                ("text_base sobre bg_base", k.c.text_base, k.c.bg_base, 7.0),
                ("text_base sobre layer_02", k.c.text_base, k.c.layer_02, 7.0),
                ("text_muted sobre page", k.c.text_muted, k.c.page, 4.5),
                ("text_muted sobre bg_base", k.c.text_muted, k.c.bg_base, 4.5),
                ("text_muted sobre layer_02", k.c.text_muted, k.c.layer_02, 4.5),
                ("text_faint sobre page", k.c.text_faint, k.c.page, 4.5),
                ("text_faint sobre bg_base", k.c.text_faint, k.c.bg_base, 4.5),
                ("text_inverse sobre bg_inverse", k.c.text_inverse, k.c.bg_inverse, 4.5),
                ("success fg sobre bg", k.c.success.fg, k.c.success.bg, 4.5),
                ("warning fg sobre bg", k.c.warning.fg, k.c.warning.bg, 4.5),
                ("danger fg sobre bg", k.c.danger.fg, k.c.danger.bg, 4.5),
                ("info fg sobre bg", k.c.info.fg, k.c.info.bg, 4.5),
            ];
            for (name, ink, surface, min) in pairs {
                let ratio = contrast(ink, surface);
                assert!(ratio >= min, "dark={dark}: {name} es {ratio:.2}:1, mínimo {min}");
            }
            // Cada acento lleva su tinta y se lee como texto en la página y en la tarjeta.
            for accent in Win7Accent::ALL {
                let k = Kit::win7_with_accent(dark, accent);
                let ink = contrast(k.c.text_contrast, k.c.bg_accent);
                assert!(ink >= 4.5, "dark={dark} {accent:?}: tinta sobre acento {ink:.2}:1");
                let on_page = contrast(k.c.text_accent, k.c.page);
                assert!(on_page >= 4.5, "dark={dark} {accent:?}: acento sobre página {on_page:.2}:1");
                let on_card = contrast(k.c.text_accent, k.c.bg_base);
                assert!(on_card >= 4.5, "dark={dark} {accent:?}: acento sobre tarjeta {on_card:.2}:1");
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
