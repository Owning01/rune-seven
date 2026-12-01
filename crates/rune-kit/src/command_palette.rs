//! Command palette: una lista fuzzy de comandos sobre un overlay centrado.
//!
//! \`\`\`ignore
//! let mut state = CommandPaletteState { query: "nuev".into(), selected: 0, open: true, ..Default::default() };
//! CommandPalette::new(&state, &commands).build(&kit);
//! \`\`\`
//!
//! El componente pinta el estado que recibe. Para que responda a teclado, la app registra un
//! host con [\`CommandPalette::host\`]: el acceso a su estado y qué hacer con el id elegido.
//! \`CommandPaletteState::take()\` devuelve ese id una vez y cierra la paleta.

use std::rc::Rc;

use rune::{Color, El, Key, KeyEvent, Mods, Tx, col, el, icon, row, text, text_input};

use crate::Kit;

/// Un comando de la paleta. \`keywords\` admite palabras sueltas sin acentos ni mayúsculas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub id: &'static str,
    pub label: String,
    pub hint: Option<String>,
    pub shortcut: Option<String>,
    pub keywords: String,
}

impl Command {
    pub fn new(id: &'static str, label: impl Into<String>) -> Self {
        Self { id, label: label.into(), hint: None, shortcut: None, keywords: String::new() }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }
    pub fn keywords(mut self, keywords: impl Into<String>) -> Self {
        self.keywords = keywords.into();
        self
    }
}

/// Estado de la paleta. \`pending\` lo escribe \`select()\` y lo consume \`take()\`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandPaletteState {
    pub query: String,
    pub selected: usize,
    pub open: bool,
    pub pending: Option<&'static str>,
}

impl CommandPaletteState {
    pub fn new() -> Self {
        Self::default()
    }
    /// Crea una paleta abierta con una consulta inicial.
    pub fn with_query(query: impl Into<String>) -> Self {
        Self { query: query.into(), selected: 0, open: true, pending: None }
    }

    /// Ordena los comandos por parecido con la consulta: primero los contiguos y los que
    /// empiezan palabra, y a igual puntuación por label. La consulta vacía devuelve todos en
    /// el orden dado.
    pub fn filtered<'a>(&self, cmds: &'a [Command]) -> Vec<&'a Command> {
        let query = fold(&self.query);
        if query.trim().is_empty() {
            return cmds.iter().collect();
        }
        let mut matches: Vec<(&Command, i32, usize)> = cmds
            .iter()
            .enumerate()
            .filter_map(|(i, cmd)| score(&query, &fold(&format!("{} {}", cmd.label, cmd.keywords))).map(|s| (cmd, s, i)))
            .collect();
        matches.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label.cmp(&b.0.label)).then(a.2.cmp(&b.2)));
        matches.into_iter().map(|(cmd, _, _)| cmd).collect()
    }

    /// Mueve la fila elegida, sin salir de \`0..len\`. Con cero filas vuelve a cero.
    pub fn move_selection(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let last = len - 1;
        let current = self.selected.min(last) as isize;
        self.selected = (current + delta).clamp(0, last as isize) as usize;
    }

    /// Recuerda el id de la fila elegida para que \`take()\` lo devuelva.
    pub fn select(&mut self, cmds: &[Command]) -> Option<&'static str> {
        let id = self.filtered(cmds).get(self.selected).map(|cmd| cmd.id);
        self.pending = id;
        id
    }

    /// Devuelve el id pendiente una vez y cierra la paleta. Sin resultados, \`None\`.
    /// Deja la consulta limpia: al reabrir, la paleta no arranca con la búsqueda anterior
    /// ni con una fila elegida que ya no corresponde.
    pub fn take(&mut self) -> Option<&'static str> {
        let id = self.pending.take();
        self.open = false;
        self.query.clear();
        self.selected = 0;
        id
    }
}

/// Filas que muestra la paleta a la vez. La lista completa sigue accesible: la ventana
/// se corre para que la fila elegida nunca quede fuera de la vista.
const PALETTE_ROWS: usize = 8;

/// Primera fila visible para que la elegida quede dentro de la ventana.
fn window_start(selected: usize, total: usize) -> usize {
    if total > PALETTE_ROWS {
        (selected + 1).saturating_sub(PALETTE_ROWS).min(total - PALETTE_ROWS)
    } else {
        0
    }
}

/// Quita acentos y pasa a minúsculas (\`á\` → \`a\`, \`ñ\` → \`n\`).
fn fold(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'a' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'c' | 'ç' | 'ć' | 'č' => 'c',
            'e' | 'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' => 'e',
            'i' | 'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' => 'i',
            'n' | 'ñ' | 'ń' | 'ň' => 'n',
            'o' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => 'o',
            'u' | 'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => 'u',
            'y' | 'ý' | 'ÿ' => 'y',
            _ => c,
        })
        .collect()
}

/// Puntuación de una subsecuencia. La contigua vale más que el inicio de palabra: dos letras
/// seguidas en el label deben ganar a dos letras sueltas en posiciones de palabra.
fn score(query: &str, haystack: &str) -> Option<i32> {
    let needle: Vec<char> = query.trim().chars().collect();
    if needle.is_empty() {
        return Some(0);
    }
    let chars: Vec<char> = haystack.chars().collect();
    let (mut at, mut points, mut first, mut last) = (0usize, 0i32, None, None);
    for (i, c) in chars.iter().enumerate() {
        if at < needle.len() && *c == needle[at] {
            points += 10;
            if last == Some(i.wrapping_sub(1)) {
                points += 20;
            }
            if i == 0 {
                points += 24;
            } else if !chars[i - 1].is_alphanumeric() {
                points += 8;
            }
            match last {
                Some(previous) => points -= (i - previous - 1) as i32,
                None => first = Some(i),
            }
            last = Some(i);
            at += 1;
        }
    }
    if let Some(lead) = first {
        points -= lead as i32;
    }
    (at == needle.len()).then_some(points)
}

type Bind = Box<dyn FnOnce(El) -> El>;
type RowBind = Box<dyn Fn(El, usize) -> El>;

/// Overlay centrado con la paleta. Sin \`host\` pinta el estado; con él responde a teclado.
pub struct CommandPalette<'a> {
    state: &'a CommandPaletteState,
    cmds: &'a [Command],
    keys: Vec<Bind>,
    input: Vec<Bind>,
    rows: Vec<RowBind>,
    width: f32,
}

impl<'a> CommandPalette<'a> {
    pub fn new(state: &'a CommandPaletteState, cmds: &'a [Command]) -> Self {
        Self { state, cmds, keys: Vec::new(), input: Vec::new(), rows: Vec::new(), width: 420.0 }
    }

    /// Ancho del panel, 420 puntos por defecto.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Conecta la paleta con el estado de la app: \`Esc\` cierra, las flechas mueven, \`Enter\`
    /// entrega el id al callback, y escribir cambia la consulta. Los clics en una fila hacen
    /// lo mismo que \`Enter\` sobre esa fila.
    pub fn host<S: 'static>(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut CommandPaletteState + 'static,
        on_take: impl Fn(&mut S, &'static str, &mut Tx) + 'static,
    ) -> Self {
        let access = Rc::new(access);
        let on_take = Rc::new(on_take);
        let cmds = Rc::new(self.cmds.to_vec());
        let (key_cmds, key_access, key_take) = (cmds.clone(), access.clone(), on_take.clone());
        let handle = Rc::new(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
            let state = key_access(s);
            if !state.open {
                return false;
            }
            match &ev.key {
                Key::Text(t) if !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !t.is_empty() => {
                    state.query.push_str(t);
                    state.selected = 0;
                    true
                }
                Key::Backspace => {
                    state.query.pop();
                    state.selected = 0;
                    true
                }
                Key::Escape => {
                    state.open = false;
                    true
                }
                Key::Down => {
                    let len = state.filtered(&key_cmds).len();
                    state.move_selection(1, len);
                    true
                }
                Key::Up => {
                    let len = state.filtered(&key_cmds).len();
                    state.move_selection(-1, len);
                    true
                }
                Key::Enter if !tx.key_repeat() => {
                    let id = {
                        state.select(&key_cmds);
                        state.take()
                    };
                    if let Some(id) = id {
                        key_take(s, id, tx);
                    }
                    true
                }
                _ => false,
            }
        });
        let key = handle.clone();
        self.keys.push(Box::new(move |e| e.on_key(move |s, ev, tx| key(s, ev, tx))));
        let input = handle.clone();
        self.input.push(Box::new(move |e| e.on_input_key(move |s, ev, tx| input(s, ev, tx))));
        let (cmds, access, on_take) = (cmds, access, on_take);
        self.rows.push(Box::new(move |e, i| {
            let (cmds, access, on_take) = (cmds.clone(), access.clone(), on_take.clone());
            e.on_press_tx(move |s: &mut S, tx: &mut Tx| {
                let id = {
                    let state = access(s);
                    state.selected = i;
                    state.select(&cmds);
                    state.take()
                };
                if let Some(id) = id {
                    on_take(s, id, tx);
                }
            })
        }));
        self
    }

    /// El overlay, listo para montar como capa de \`crate::root\`.
    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        if !self.state.open {
            return el().key("palette");
        }
        let shown = self.state.filtered(self.cmds);
        // La ventana se corre con la seleccion: con más de ocho coincidencias, tomar las
        // primeras ocho dejaba elegir por teclado una fila que no se veía.
        let start = window_start(self.state.selected, shown.len());
        let rows: Vec<_> = shown.iter().skip(start).take(PALETTE_ROWS).collect();

        let mut edit = rune::TextEdit::new(self.state.query.clone());
        edit.focused = true;
        let caret = edit.text.len();
        edit.set_caret(caret);
        let mut field = text_input(&edit, k.ty.ui)
            .key("palette-input")
            .single_line()
            .color(c.text_base)
            .grow(1.0)
            .min_w(0.0);
        for bind in self.input {
            field = bind(field);
        }
        let lead = icon(k.glyph.search, 14.0).color(c.icon_muted).a11y_hidden();
        let mut header = row()
            .key("palette-header")
            .w_full()
            .h(48.0)
            .px(14.0)
            .gap(10.0)
            .center_y()
            .child(lead)
            .child(field);
        if self.state.query.is_empty() {
            header = header.child(text("Buscar comandos…").font(k.ty.ui).color(c.text_faint).a11y_hidden());
        }
        header = header.child(crate::Kbd::new("Esc").build(k));

        let mut list = col().key("palette-list").role("listbox").label("Comandos").w_full().gap(2.0);
        for (i, cmd) in rows.iter().enumerate() {
            let index = start + i;
            let chosen = index == self.state.selected;
            let mut item = row()
                .key(format!("palette-item-{}", cmd.id))
                .role("option")
                .label(cmd.label.clone())
                .description(cmd.hint.clone().unwrap_or_default())
                .position_in_set(index + 1, shown.len())
                .focus_selected(chosen)
                .w_full()
                .min_h(34.0)
                .px(10.0)
                .py(4.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if chosen { c.layer_02 } else { Color::TRANSPARENT });
            let mut label = col().grow(1.0).min_w(0.0).gap(1.0);
            label = label.child(
                text(cmd.label.clone())
                    .font(k.ty.ui)
                    .color(c.text_base)
                    .truncate()
                    .a11y_hidden(),
            );
            if let Some(hint) = &cmd.hint {
                label = label.child(text(hint.clone()).font(k.ty.caption()).color(c.text_muted).truncate().a11y_hidden());
            }
            item = item.child(label);
            if let Some(shortcut) = &cmd.shortcut {
                item = item.child(crate::Kbd::new(shortcut.clone()).build(k));
            }
            for bind in &self.rows {
                item = bind(item, index);
            }
            list = list.child(item);
        }
        if rows.is_empty() {
            list = list.child(
                row()
                    .key("palette-empty")
                    .w_full()
                    .h(48.0)
                    .center()
                    .child(text("Sin resultados").font(k.ty.ui).color(c.text_muted)),
            );
        }

        let mut panel = col()
            .key("palette")
            .role("dialog")
            .label("Paleta de comandos")
            .w(self.width.max(240.0))
            .radius(k.radius.lg)
            .fill(c.bg_base)
            .child(header)
            .child(el().key("palette-divider").h(1.0).w_full().fill(c.border_weak))
            .child(row().key("palette-results").w_full().px(8.0).py(8.0).child(list));
        if k.sheen {
            panel = panel.border(1.0, c.border_weak);
        }
        let panel = k.elevate(panel, &k.elevation.floating);
        let mut overlay = el()
            .key("palette-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(16.0)
            .center()
            .child(panel)
            .focusable(true);
        for bind in self.keys {
            overlay = bind(overlay);
        }
        overlay
    }
}

/// Maneja una tecla sobre un estado y una lista sin montar el componente. Útil cuando la app
/// quiere gestionar el teclado en \`on_key\` en vez de usar [\`CommandPalette::host\`].
pub fn handle_key(state: &mut CommandPaletteState, cmds: &[Command], ev: &KeyEvent) -> bool {
    match &ev.key {
        Key::Escape => {
            state.open = false;
            true
        }
        Key::Down => {
            let len = state.filtered(cmds).len();
            state.move_selection(1, len);
            true
        }
        Key::Up => {
            let len = state.filtered(cmds).len();
            state.move_selection(-1, len);
            true
        }
        Key::Enter => {
            state.select(cmds);
            state.take().is_some()
        }
        _ => false,
    }
}

/// Modificadores que no deben escribir texto en la consulta.
pub fn typing_allowed(mods: Mods) -> bool {
    !mods.ctrl && !mods.cmd && !mods.alt
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime, text as plain_text};

    fn cmds() -> Vec<Command> {
        vec![
            Command::new("new-contact", "Nuevo contacto").keywords("crear alta persona"),
            Command::new("contacts", "Contacto").keywords("lista agenda"),
            Command::new("new-group", "Nuevo grupo").keywords("alta equipo"),
            Command::new("refresh", "Actualizar").shortcut("F5"),
            Command::new("save", "Guardar").shortcut("Ctrl+S"),
            Command::new("open", "Abrir"),
            Command::new("print", "Imprimir"),
            Command::new("copy", "Copiar"),
            Command::new("paste", "Pegar"),
            Command::new("cut", "Cortar"),
        ]
    }

    #[test]
    fn fuzzy_finds_without_accents_and_in_order() {
        let list = cmds();
        let mut state = CommandPaletteState::with_query("nuev");
        let found = state.filtered(&list);
        assert_eq!(found[0].id, "new-contact");
        assert_eq!(found[1].id, "new-group");

        state.query = "cnt".into();
        assert!(state.filtered(&list).iter().any(|c| c.id == "contacts"));

        state.query = "cónt".into();
        assert_eq!(state.filtered(&list)[0].id, "contacts");

        state.query.clear();
        assert_eq!(state.filtered(&list).len(), list.len());
    }

    #[test]
    fn contiguous_matches_rank_first_and_ties_sort_by_label() {
        let list = vec![Command::new("scattered", "Nuevo contacto"), Command::new("joined", "Contacto nuevo")];
        let state = CommandPaletteState::with_query("contacto");
        let found = state.filtered(&list);
        assert_eq!(found[0].id, "joined", "la coincidencia contigua gana");

        let tied = vec![Command::new("z", "Zeta"), Command::new("a", "Alfa")];
        let state = CommandPaletteState::with_query("a");
        let found = state.filtered(&tied);
        assert_eq!(found[0].label, "Alfa");
        assert_eq!(found[1].label, "Zeta");
    }

    #[test]
    fn enter_returns_the_selected_id_and_closes() {
        let list = cmds();
        let mut state = CommandPaletteState::with_query("nuev");
        state.select(&list);
        assert_eq!(state.take(), Some("new-contact"));
        assert!(!state.open);
        assert_eq!(state.take(), None, "un id se entrega una sola vez");

        let mut empty = CommandPaletteState::with_query("zzzzz");
        assert_eq!(empty.select(&list), None);
        assert_eq!(empty.take(), None);
    }

    #[test]
    fn arrows_stay_in_range() {
        let list = cmds();
        let mut state = CommandPaletteState::new();
        let len = state.filtered(&list).len();
        for _ in 0..len + 4 {
            state.move_selection(1, len);
            assert!(state.selected < len);
        }
        assert_eq!(state.selected, len - 1, "abajo para en la última fila");
        for _ in 0..len + 4 {
            state.move_selection(-1, len);
        }
        assert_eq!(state.selected, 0, "arriba para en la primera fila");
        state.move_selection(-3, 0);
        assert_eq!(state.selected, 0, "sin resultados no hay selección");
    }

    #[derive(Default)]
    struct App {
        palette: CommandPaletteState,
        wizard: crate::WizardState,
        taken: Option<&'static str>,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        let list = cmds();
        let wizard = crate::Wizard::new(&s.wizard)
            .title("Nuevo contacto")
            .subtitle("Paso 1 de 3")
            .content(plain_text("Contenido del paso").key("preview-content"))
            .build(&k);
        let palette = CommandPalette::new(&s.palette, &list).build(&k);
        crate::root(wizard, [palette])
    }

    fn runtime() -> Runtime<App> {
        let mut rt = Runtime::new(
            App {
                palette: CommandPaletteState::with_query("nuev"),
                wizard: crate::WizardState { step: 0, steps: 3, can_back: false, can_next: true, next_label: "Siguiente".into() },
                taken: None,
            },
            view,
            (800.0, 600.0),
            Env::new(false, 1.0),
        );
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    #[test]
    fn render_draws_at_most_eight_rows_with_the_selected_fill() {
        let rt = runtime();
        let k = Kit::win7(false);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert!(at("palette").is_some());
        assert!(at("palette-input").is_some());
        let rows: Vec<_> = els
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("palette-item-")))
            .collect();
        assert!(!rows.is_empty(), "la consulta 'nuev' deja una fila");
        assert!(rows.len() <= PALETTE_ROWS, "no debe dibujar más de {PALETTE_ROWS}: {}", rows.len());
        assert_eq!(rows[0].fill, k.c.layer_02, "la fila elegida usa layer_02");
        let panel = at("palette").unwrap_or_else(|| panic!("sin panel"));
        assert!((panel.rect[2] - 420.0).abs() < 2.0, "ancho de la paleta: {:?}", panel.rect);
        assert!((panel.rect[0] + panel.rect[2] / 2.0 - 400.0).abs() < 1.0, "centrada");
    }

    #[test]
    fn la_ventana_de_la_paleta_sigue_a_la_seleccion() {
        assert_eq!(window_start(0, 20), 0);
        assert_eq!(window_start(7, 20), 0);
        assert_eq!(window_start(8, 20), 1);
        assert_eq!(window_start(19, 20), 12);
        assert_eq!(window_start(3, 5), 0, "sin desborde no se corre");
        assert_eq!(window_start(0, 0), 0);
    }

    #[test]
    fn both_palette_and_wizard_fit_in_an_800_by_600_window() {
        let rt = runtime();
        for el in rt.elements() {
            assert!(el.rect[0] >= -0.5 && el.rect[1] >= -0.5, "fuera por la izquierda/arriba: {:?}", el.rect);
            assert!(
                el.rect[0] + el.rect[2] <= 800.5 && el.rect[1] + el.rect[3] <= 600.5,
                "{} se sale de la ventana: {:?}",
                el.key.as_deref().unwrap_or(el.trace_name.unwrap_or("?")),
                el.rect
            );
        }
        assert!(rt.find("palette").is_some());
        assert!(rt.find("wizard").is_some());
    }

    #[test]
    fn typing_and_keys_change_the_state_through_the_host() {
        fn hosted(s: &App, _: &mut Cx<App>) -> El {
            let k = Kit::win7(false);
            let list = cmds();
            let palette = CommandPalette::new(&s.palette, &list)
                .host(|s: &mut App| &mut s.palette, |s: &mut App, id, _| s.taken = Some(id))
                .build(&k);
            crate::root(col().key("page").child(plain_text("fondo")), [palette])
        }
        let mut rt = Runtime::new(App { palette: CommandPaletteState::with_query(""), ..App::default() }, hosted, (800.0, 600.0), Env::new(false, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let key = |rt: &mut Runtime<App>, k: Key, mods: Mods| {
            rt.key(KeyEvent { key: k, mods });
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
        };
        key(&mut rt, Key::Text("nuev".into()), Mods::default());
        assert_eq!(rt.state.palette.query, "nuev");
        key(&mut rt, Key::Down, Mods::default());
        assert_eq!(rt.state.palette.selected, 1);
        key(&mut rt, Key::Enter, Mods::default());
        assert_eq!(rt.state.taken, Some("new-group"), "Enter entrega el id elegido");
        assert!(!rt.state.palette.open, "Enter cierra la paleta");
        key(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.palette.open);
    }
}
