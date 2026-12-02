//! Select (`@opencode/ui` forms/select): an inline trigger and a listbox of menu items with a
//! check on the selected option, optionally grouped.

use rune::{El, Icon, TextStyle, Tx, col, el, icon, row, text};

use crate::menu::{Modal, dismissal, mount_dismiss};
use crate::overlay::{Placement, fit_scroll_bar, menu_anchor};

/// The listbox's tallest: its 4-point padding, six 30-point rows (28 tall, 2 apart), and most
/// of the seventh, whose label shows fading under the edge.
const LISTBOX_MAX_HEIGHT: f32 = 4.0 + 6.0 * 30.0 + 22.0;
use crate::{Kit, State, over, press_over, shadows};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SelectAppearance {
    /// The trigger the kit renders today: borderless, 24 points tall.
    #[default]
    Inline,
    /// The 280 point field look (`data-appearance` unset).
    Field,
}

type Choose = Box<dyn Fn(&str) -> Box<dyn FnOnce(El) -> El>>;

/// `Select::new("fruit", &FRUITS).current(s.fruit.as_deref()).open(..).on_choose(|s, v| ..)`.
pub struct Select {
    key: String,
    options: Vec<(Option<String>, String)>,
    details: Vec<Option<String>>,
    width: f32,
    current: Option<String>,
    placeholder: String,
    name: Option<String>,
    open: bool,
    invalid: bool,
    /// Ancho de la lista desplegable; vacio deja el del kit (160 a 368).
    list_width: Option<f32>,
    state: State,
    appearance: SelectAppearance,
    highlighted: Option<String>,
    placement: Placement,
    choose: Option<Choose>,
    toggle: Option<Box<dyn FnOnce(El) -> El>>,
    dismiss: Option<(El, Modal)>,
}

impl Select {
    pub fn new<S: AsRef<str>>(key: impl Into<String>, options: &[S]) -> Select {
        Select {
            key: key.into(),
            options: options.iter().map(|o| (None, o.as_ref().to_owned())).collect(),
            details: Vec::new(),
            width: 280.0,
            current: None,
            placeholder: String::new(),
            name: None,
            open: false,
            invalid: false,
            list_width: None,
            state: State::Rest,
            appearance: SelectAppearance::Inline,
            highlighted: None,
            placement: Placement::BottomEnd,
            choose: None,
            toggle: None,
            dismiss: None,
        }
    }
    /// Options under section headers: `(group, option)` pairs, in order.
    pub fn grouped(key: impl Into<String>, options: &[(&str, &str)]) -> Select {
        let mut s = Select::new::<&str>(key, &[]);
        s.options = options.iter().map(|(g, o)| (Some((*g).to_owned()), (*o).to_owned())).collect();
        s
    }
    /// Secondary text after each option (in option order; `None` for none).
    pub fn details<S: AsRef<str>>(mut self, d: &[Option<S>]) -> Self {
        self.details = d.iter().map(|x| x.as_ref().map(|s| s.as_ref().to_owned())).collect();
        self
    }
    /// The field trigger's width in points (default 280).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn current(mut self, c: Option<&str>) -> Self {
        self.current = c.map(str::to_owned);
        self
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    /// The accessible name: what the choice is for ("Model"). Assistive technology reads the
    /// chosen option as its value. Without it the placeholder names the select.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.name = Some(l.into());
        self
    }
    pub fn open(mut self, o: bool) -> Self {
        self.open = o;
        self
    }
    pub fn invalid(mut self, i: bool) -> Self {
        self.invalid = i;
        self
    }
    pub fn appearance(mut self, a: SelectAppearance) -> Self {
        self.appearance = a;
        self
    }
    /// The keyboard-highlighted option while open.
    pub fn highlighted(mut self, o: Option<&str>) -> Self {
        self.highlighted = o.map(str::to_owned);
        self
    }
    pub fn placement(mut self, p: Placement) -> Self {
        self.placement = p;
        self
    }
    pub fn state(mut self, s: State) -> Self {
        self.state = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if d {
            self.state = State::Disabled;
        }
        self
    }
    /// El ancho de la lista abierta. Sirve cuando las opciones son nombres largos y el campo es
    /// ancho: sin esto la lista mide 160 y corta el texto que hay que elegir.
    pub fn list_width(mut self, w: f32) -> Self {
        self.list_width = Some(w);
        self
    }
    /// The trigger's press (open or close the listbox).
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.toggle = Some(Box::new(move |e: El| e.on_press(f)));
        self
    }
    /// Presses outside and Escape close the listbox. While open it holds keyboard focus.
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.dismiss = Some(dismissal(format!("{}-scrim", self.key), f));
        self
    }
    /// Choosing an option: `f(state, option)`.
    pub fn on_choose<S: 'static>(mut self, f: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static) -> Self {
        self.choose = Some(Box::new(move |v: &str| {
            let (f, v) = (f.clone(), v.to_owned());
            Box::new(move |e: El| e.on_press_tx(move |s: &mut S, tx: &mut Tx| f(s, &v, tx)))
        }));
        self
    }

    /// The field alone, for an app that opens its own menu or picker on press (`on_toggle`):
    /// `open` still turns the chevron and highlights the field, but no listbox is built.
    pub fn trigger(mut self, k: &Kit) -> El {
        self.field(k)
    }

    pub fn build(mut self, k: &Kit, layer: &mut Vec<El>) -> El {
        let trigger = self.field(k);
        if self.state == State::Disabled || !self.open {
            return trigger;
        }
        let c = &k.c;
        let anchor_key = format!("{}-trigger", self.key);
        let modal = mount_dismiss(self.dismiss, layer);
        // About six and three-quarter rows tall at most, so a longer list shows its next row's label
        // fading under the edge and reads as one that scrolls (hex#840); consecutive options
        // sit 2 points apart, headers flush.
        let mut list = col().key("rows").padding(4.0).items_stretch();
        let mut group: Option<&str> = None;
        let mut after_item = false;
        let count = self.options.len();
        for (i, (g, o)) in self.options.iter().enumerate() {
            if g.as_deref() != group {
                group = g.as_deref();
                if let Some(g) = group {
                    list = list.child(
                        row()
                            .key(format!("group{i}"))
                            .h(28.0)
                            .px(12.0)
                            .center_y()
                            .child(text(g).font(k.ty.small_medium).color(c.text_faint)),
                    );
                    after_item = false;
                }
            }
            let selected = self.current.as_deref() == Some(o.as_str());
            let mut item = row()
                .key(format!("option{i}"))
                .role("option")
                .focusable(true)
                .focus_selected(selected)
                .label(o.clone())
                .position_in_set(i + 1, count)
                .h(28.0)
                .pl(12.0)
                .pr(6.0)
                .gap(8.0)
                .center_y()
                .radius(4.0)
                .mt(if after_item { 2.0 } else { 0.0 })
                .child(
                    text(o.clone())
                        .key("label")
                        .font(k.ty.ui_compact)
                        .color(c.text_base)
                        .grow(1.0)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
                .child(el().key("indicator").size(16.0, 16.0).center().a11y_hidden().child(
                    icon(k.glyph.check_small, 14.0).color(c.icon_base).opacity(if selected { 1.0 } else { 0.0 }),
                ));
            if let Some(d) = self.details.get(i).cloned().flatten() {
                item = item.description(d);
            }
            if self.highlighted.as_deref() == Some(o.as_str()) {
                item = item.fill(c.hover);
            } else {
                item = item.focus_highlight(c.hover);
            }
            if let Some(f) = &self.choose {
                item = f(o)(item);
            }
            list = list.child(item);
            after_item = true;
        }
        let mut content = shadows(
            k,
            col()
                .key(format!("{}-content", self.key))
                // Modal, so a reader hears a dialog: it's named as the select is.
                .label(self.name.clone().unwrap_or_else(|| self.placeholder.clone()))
                .focus_return(&anchor_key)
                .min_w(self.list_width.unwrap_or(160.0))
                .max_w(self.list_width.unwrap_or(368.0))
                .radius(6.0)
                .fill(c.layer_01)
                .child(
                    col()
                        .key("listbox")
                        .role("listbox")
                        .label(self.name.clone().unwrap_or_else(|| self.placeholder.clone()))
                        .focus_group()
                        .max_h(LISTBOX_MAX_HEIGHT)
                        .min_h(0.0)
                        .shrink()
                        .child(fit_scroll_bar(k, &self.key, list)),
                ),
            &k.elevation.floating,
        );
        if let Some(modal) = modal {
            content = modal(content);
        }
        layer.push(menu_anchor(k, content, &anchor_key, self.placement, 2.0));
        trigger
    }

    /// The closed or open field: label, chevron, and the press that toggles the listbox.
    fn field(&mut self, k: &Kit) -> El {
        let c = &k.c;
        let disabled = self.state == State::Disabled;
        let anchor_key = format!("{}-trigger", self.key);
        let red = self.invalid && !disabled && k.invalid_text;
        // The kit's own danger red: `danger.fg` is ink for a solid red in some themes
        // (Windows 7 paints it white), which would leave an invalid trigger with no edge.
        let danger = crate::text_input::danger_ink(k);
        let (label, ink) = match &self.current {
            Some(v) => (v.clone(), if disabled { c.text_faint } else if red { danger } else { c.text_base }),
            None => (self.placeholder.clone(), if red { danger } else { c.text_faint })
        };
        let glyph_ink = if disabled { c.icon_faint } else { c.icon_muted };
        let chevron: &'static Icon = if self.open { k.glyph.chevron_up } else { k.glyph.chevron_down };
        // Named for what it chooses, its value the chosen option; the text and chevron inside
        // show the same.
        let name = self.name.clone().unwrap_or_else(|| self.placeholder.clone());
        let mut trigger = row()
            .key(anchor_key.clone())
            .role("combobox")
            .label(name)
            .expanded(self.open)
            .disabled(disabled)
            .center_y()
            .focusable(!disabled)
            .focus_ring(1.0, 0.0, c.border_focus);
        if let Some(v) = &self.current {
            trigger = trigger.a11y_value(v.clone());
        }
        trigger = match self.appearance {
            SelectAppearance::Inline => {
                let font = TextStyle { line_height: 16.0, ..k.ty.ui_medium };
                let hover = self.state == State::Hover || self.open;
                let mut t = trigger
                    .h(24.0)
                    .pl(8.0)
                    .pr(4.0)
                    .py(4.0)
                    .gap(4.0)
                    .radius(k.radius.sm)
                    .child(text(label).key("value").font(font).color(ink).truncate().a11y_hidden())
                    .child(icon(chevron, 16.0).key("chevron").color(glyph_ink).a11y_hidden());
                // Inline has no bezel at rest. A disabled one goes back to the bare surface with
                // faint ink, not the grey well a field takes: on the page the well and a hover
                // wash land on the same level, so a fill would make the two states look alike.
                if !disabled {
                    if hover {
                        t = t.fill(c.hover);
                    } else if self.state == State::Pressed {
                        t = t.fill(c.pressed);
                    } else {
                        t = t.hover(c.hover).press(press_over(c.hover, c.pressed));
                    }
                }
                t
            }
            SelectAppearance::Field => {
                let open_or_hover = self.open || self.state == State::Hover;
                let fill = if disabled {
                    c.surface_disabled
                } else if open_or_hover {
                    over(c.hover, c.bg_base)
                } else if self.state == State::Pressed {
                    over(c.pressed, c.bg_base)
                } else {
                    c.bg_base
                };
                let mut t = trigger
                    .w(self.width)
                    .h(28.0)
                    .pr(6.0)
                    .gap(8.0)
                    .radius(k.radius.md)
                    .fill(fill)
                    .gradient(k.light(0.02), k.light(0.0))
                    .child(
                        row()
                            .key("value")
                            .grow(1.0)
                            .shrink()
                            .pl(8.0)
                            .child(text(label).font(k.ty.ui_compact).color(ink).truncate())
                            .a11y_hidden(),
                    )
                    .child(
                        el().size(20.0, 20.0)
                            .center()
                            .child(icon(chevron, 16.0).key("chevron").color(glyph_ink))
                            .a11y_hidden(),
                    );
                if disabled {
                    return t.border(1.0, c.border_disabled);
                }
                if self.invalid {
                    t = t.outline(1.0, 0.0, danger);
                } else if self.state == State::Focus && !self.open {
                    t = t.outline(1.0, 0.0, c.border_focus);
                } else {
                    t = shadows(k, t, &k.elevation.button_neutral);
                    if self.state == State::Rest && !self.open {
                        t = t.hover(c.hover).press(press_over(c.hover, c.pressed));
                    }
                }
                t
            }
        };
        if disabled {
            return trigger;
        }
        if let Some(f) = self.toggle.take() {
            trigger = f(trigger);
        }
        trigger
    }
}

#[cfg(test)]
mod tests {
    use rune::{Color, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};

    use super::*;
    use crate::TextInput;

    #[derive(Default)]
    struct App {
        open: bool,
        off: bool,
        chose: usize,
        closed: usize,
        focus: String,
    }

    const FRUITS: [&str; 3] = ["Apple", "Pear", "Plum"];

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let k = Kit::win7(false);
        let mut layer = Vec::new();
        let select = Select::new("fruit", &FRUITS)
            .current(Some("Pear"))
            .label("Fruit")
            .appearance(SelectAppearance::Field)
            .open(s.open)
            .disabled(s.off)
            .on_toggle(|s: &mut App| s.open = !s.open)
            .on_close(|s: &mut App| {
                s.open = false;
                s.closed += 1;
            })
            .on_choose(|s: &mut App, v: &str, _| {
                s.chose += 1;
                s.focus = v.to_owned();
                s.open = false;
            })
            .build(&k, &mut layer);
        crate::root(
            col().w(360.0).gap(8.0).items_start().child(select).child(
                TextInput::new(&rune::TextEdit::default()).label("After").width(None).build(&k).key("after"),
            ),
            layer,
        )
    }

    fn mounted(app: App) -> Runtime<App> {
        let mut rt = Runtime::new(app, view, (400.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    fn at<S>(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    fn key(rt: &mut Runtime<App>, k: Key, mods: Mods) {
        rt.key(KeyEvent { key: k, mods });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
    }

    fn levels(a: Color, b: Color) -> i32 {
        let byte = |v: f32| (rune::color::srgb_encode(v) * 255.0).round() as i32;
        [a.r, a.g, a.b].into_iter().zip([b.r, b.g, b.b]).map(|(x, y)| (byte(x) - byte(y)).abs()).max().unwrap_or(0)
    }

    #[test]
    fn escape_closes_an_open_select_and_chooses_nothing() {
        let mut rt = mounted(App { open: true, ..App::default() });
        assert!(at(&rt, "fruit-content").is_some(), "the listbox is mounted while open");
        key(&mut rt, Key::Escape, Mods::default());
        assert_eq!(rt.state.closed, 1, "Escape asked the app to close it");
        assert_eq!(rt.state.chose, 0, "and chose nothing");
        assert!(!rt.state.open);
        assert!(
            at(&rt, "fruit-content").map_or(true, |e| e.exiting),
            "the listbox is on its way out"
        );
    }

    #[test]
    fn a_disabled_select_is_not_focusable_and_opens_nothing() {
        let mut rt = mounted(App { off: true, open: true, ..App::default() });
        let trigger = at(&rt, "fruit-trigger").unwrap_or_else(|| panic!("no trigger"));
        assert!(!trigger.focusable, "a disabled trigger leaves the tab order");
        assert!(at(&rt, "fruit-content").is_none(), "and mounts no listbox");
        let (x, y) = (trigger.rect[0] + trigger.rect[2] * 0.5, trigger.rect[1] + trigger.rect[3] * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.open, "a press on it ran no toggle: the app's state is what it was");
        key(&mut rt, Key::Escape, Mods::default());
        assert_eq!(rt.state.closed, 0, "and it holds no keyboard");
    }

    struct One {
        appearance: SelectAppearance,
        state: State,
    }

    fn one(s: &One, _: &mut Cx<One>) -> El {
        let k = Kit::win7(false);
        let mut layer = Vec::new();
        col().w(320.0).child(
            Select::new("state", &FRUITS)
                .current(Some("Pear"))
                .appearance(s.appearance)
                .state(s.state)
                .build(&k, &mut layer)
                .key("state-trigger"),
        )
    }

    fn state_fills(appearance: SelectAppearance) -> Vec<(State, Color)> {
        [State::Rest, State::Hover, State::Pressed, State::Disabled]
            .into_iter()
            .map(|state| {
                let mut rt = Runtime::new(One { appearance, state }, one, (400.0, 200.0), Env::new(false, 1.0));
                rt.frame(0.0);
                let fill = at(&rt, "state-trigger").unwrap_or_else(|| panic!("no trigger")).fill;
                (state, fill)
            })
            .collect()
    }

    fn label_ink(appearance: SelectAppearance, state: State) -> Option<Color> {
        let mut rt = Runtime::new(One { appearance, state }, one, (400.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let trigger = at(&rt, "state-trigger")?;
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("value") && e.path.starts_with(&trigger.path))
            .and_then(|e| e.text_color)
    }

    #[test]
    fn the_select_states_step_apart_by_at_least_three_levels() {
        let k = Kit::win7(false);
        for appearance in [SelectAppearance::Inline, SelectAppearance::Field] {
            let fills = state_fills(appearance);
            let fill = |state: State| fills.iter().find(|(s, _)| *s == state).map(|(_, c)| *c).unwrap();
            let (rest, hover, press, disabled) = (fill(State::Rest), fill(State::Hover), fill(State::Pressed), fill(State::Disabled));
            // Inline sits on the page and paints its states as overlays; a field sits on a card
            // and owns an opaque fill. Composite each over the surface it really lands on.
            let base = match appearance {
                SelectAppearance::Inline => k.c.page,
                SelectAppearance::Field => k.c.bg_base,
            };
            let comp = |c: Color| if c.a < 0.999 { over(c, base) } else { c };
            let mut pairs = vec![
                (comp(rest), comp(hover), "rest to hover"),
                (comp(hover), comp(press), "hover to press"),
                (comp(hover), comp(disabled), "hover to disabled"),
            ];
            if appearance == SelectAppearance::Field {
                assert_eq!(disabled, k.c.surface_disabled, "a disabled field takes the well");
                pairs.push((comp(rest), comp(disabled), "rest to disabled"));
            } else {
                assert_eq!(disabled.a, 0.0, "a disabled inline trigger has no wash to mistake for hover");
                let live = label_ink(appearance, State::Rest).unwrap_or_else(|| panic!("no live label"));
                let off = label_ink(appearance, State::Disabled).unwrap_or_else(|| panic!("no disabled label"));
                assert_eq!(off, k.c.text_faint, "its label goes faint");
                assert!(levels(live, off) >= 3, "rest to disabled ink moves {} levels", levels(live, off));
            }
            for (a, b, what) in pairs {
                assert!(levels(a, b) >= 3, "{appearance:?}: {what} moves {} levels", levels(a, b));
            }
        }
    }

    #[test]
    fn the_select_trigger_is_a_focus_stop_with_its_own_name_and_value() {
        let rt = mounted(App::default());
        let trigger = at(&rt, "fruit-trigger").unwrap_or_else(|| panic!("no trigger"));
        assert!(trigger.focusable, "the closed trigger takes the keyboard");
        assert_eq!(trigger.role, "combobox");
        assert_eq!(trigger.label.as_deref(), Some("Fruit"));
    }

    #[test]
    fn space_and_the_arrows_open_the_listbox_from_the_keyboard() {
        let mut rt = mounted(App::default());
        let (x, y) = rt.find("fruit-trigger").unwrap_or_else(|| panic!("no trigger"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(0.0);
        assert!(!rt.state.open, "the press opened and Escape closed it");
        key(&mut rt, Key::Text(" ".into()), Mods::default());
        assert!(rt.state.open, "Space opens the focused trigger");
        assert!(at(&rt, "fruit-content").is_some());
        key(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.open, "Escape closed it again");
        key(&mut rt, Key::Down, Mods::default());
        assert!(rt.state.open, "Down opens it, as a popup button does");
    }
}
