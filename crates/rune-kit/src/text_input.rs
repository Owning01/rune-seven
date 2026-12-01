//! TextInput and Textarea (`@opencode/ui` forms/text-input, forms/textarea), and the older
//! TextField (`components/text-field`).

use rune::{Color, El, Icon, RichStyle, Span, TextEdit, TextStyle, Tx, col, el, icon, row, text, text_input};

use crate::{Acts, Kit, State, over, press_over, shadows};

fn kit_rich_style(k: &Kit) -> RichStyle {
    RichStyle {
        link: k.c.text_accent,
        code_fg: None,
        code_bg: k.c.layer_03,
        code_block_bg: k.c.layer_02,
        quote_bar: k.c.border_strong,
        marker: Some(k.c.text_muted),
    }
}

/// The red a field draws when it is invalid: the most saturated of the theme's danger inks.
///
/// A kit that reserves `danger.fg` for ink on a solid red (Windows 7 paints it white) would
/// otherwise outline an invalid field in white, invisible on a light card; and a kit that tints
/// its danger ink for text would lose the red on the border. Taking the most colourful of the
/// three tokens gives a red edge, red error text and a red caret in both themes.
pub(crate) fn danger_ink(k: &Kit) -> Color {
    let c = &k.c;
    // Squared Oklab chroma: 0 for white, black and greys, high for a status hue.
    let chroma = |x: Color| {
        let [_, a, b, _] = x.to_oklab();
        a.mul_add(a, b * b)
    };
    let mut best = c.danger.border;
    for cand in [c.danger.icon, c.danger.fg] {
        if chroma(cand) > chroma(best) {
            best = cand;
        }
    }
    best
}

/// Shared shell painting: sheen over the base, button elevation, hover overlay, focus/invalid
/// outline, and the flat well a disabled field takes.
///
/// Every state lands on the same tried surface, so a 96 DPI screen shows the difference in the
/// fill instead of a translucent glow: rest is the card, hover and press step into the ink by
/// the kit's overlay alphas (10% and 20% on Windows 7), and disabled is the kit's own flat
/// `surface_disabled` well, a trace darker than the card.
fn shell(k: &Kit, e: El, sheen: [f32; 2], state: State, invalid: bool, focused: bool) -> El {
    let c = &k.c;
    let danger = danger_ink(k);
    // An invalid field keeps its card, steps 10% into the danger hue and takes a one point red
    // edge: the shape of the error reads at 96 DPI, where an alpha ring or a glow would not.
    let fill = if invalid {
        over(k.alpha(danger, 0.10), c.bg_base)
    } else {
        match state {
            State::Disabled => c.surface_disabled,
            State::Pressed => over(c.pressed, c.bg_base),
            State::Hover => over(c.hover, c.bg_base),
            _ => c.bg_base,
        }
    };
    let mut e = e.radius(k.radius.md).fill(fill).token_motion(k.motion.control);
    if state == State::Disabled {
        // Flat: no sheen, no shadow, and the theme's own trace of an edge.
        return e.border(1.0, c.border_disabled);
    }
    e = e.gradient(k.light(sheen[0]), k.light(sheen[1]));
    if invalid {
        e = e.outline(1.0, 0.0, danger);
    } else if focused || state == State::Focus {
        // The editor inside takes the focus, so the box rings around it: a two point ring one
        // point outside the frame, drawn only while the box or its editor is focused. The one
        // point outline stays underneath for a gallery's forced \`State::Focus\`, where no
        // element actually holds focus and the ring would not paint.
        e = e.focus_ring_within(2.0, 1.0, c.border_focus).outline(1.0, 0.0, c.border_focus);
    } else {
        // A kit that lifts field boxes defines them with their elevation. A flat kit paints no
        // ring and no shadow, so a card-coloured field would have no edge at all: there the
        // one point rule takes the place of the elevation.
        let flat = !k.sheen;
        e = shadows(k, e, &k.elevation.button_neutral);
        if flat {
            e = e.border(1.0, c.border_weak);
        }
        if state == State::Rest {
            e = e.hover(c.hover);
        }
    }
    e
}

/// The rich-text builders every field forwards to its inner text element.
macro_rules! rich_forwarders {
    () => {
        pub fn spans(mut self, spans: impl Into<Vec<Span>>) -> Self {
            let spans = spans.into();
            self.edits.visual(move |e| e.spans(spans));
            self
        }
        pub fn decorations(self, spans: impl Into<Vec<Span>>) -> Self {
            self.spans(spans)
        }
        pub fn rich_style(mut self, style: RichStyle) -> Self {
            self.edits.visual(move |e| e.rich_style(style));
            self
        }
        /// See [`El::pill_icon`](rune::El::pill_icon).
        pub fn pill_icon(mut self, icon: impl Fn(&str) -> Option<&'static Icon> + 'static) -> Self {
            self.edits.visual(move |e| e.pill_icon(icon));
            self
        }
        /// See [`El::pill_style`](rune::El::pill_style).
        pub fn pill_style(mut self, style: impl Fn(&str) -> rune::PillStyle + 'static) -> Self {
            self.edits.visual(move |e| e.pill_style(style));
            self
        }
        /// See [`El::pill_colors`](rune::El::pill_colors).
        pub fn pill_colors(mut self, bg: Color, fg: Option<Color>) -> Self {
            self.edits.visual(move |e| e.pill_colors(bg, fg));
            self
        }
    };
}

/// Edit bindings collected for the inner text field.
#[derive(Default)]
struct EditActs {
    handlers: Vec<Box<dyn FnOnce(El) -> El>>,
    visual: Vec<Box<dyn FnOnce(El) -> El>>,
}

impl EditActs {
    fn edit<S: 'static>(&mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) {
        self.handlers.push(Box::new(move |e: El| e.on_edit(f)));
    }
    fn submit<S: 'static>(&mut self, f: impl Fn(&mut S, &mut Tx) + 'static) {
        self.handlers.push(Box::new(move |e: El| e.on_submit(f)));
    }
    fn key<S: 'static>(&mut self, f: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) {
        self.handlers.push(Box::new(move |e: El| e.on_input_key(f)));
    }
    fn change<S: 'static>(&mut self, f: impl Fn(&mut S, &mut Tx) + 'static) {
        self.handlers.push(Box::new(move |e: El| e.on_input_change(f)));
    }
    fn visual(&mut self, f: impl FnOnce(El) -> El + 'static) {
        self.visual.push(Box::new(f));
    }
    fn apply(self, mut e: El, disabled: bool) -> El {
        for f in self.visual {
            e = f(e);
        }
        if !disabled {
            for f in self.handlers {
                e = f(e);
            }
        }
        e
    }
}

/// What assistive technology reads for a field's editor: its name (the label, else the
/// placeholder), a description, and whether it can be used.
fn name_field(e: El, label: Option<&str>, placeholder: &str, description: Option<&str>, disabled: bool) -> El {
    let e = match label.filter(|l| !l.is_empty()).or(Some(placeholder).filter(|p| !p.is_empty())) {
        Some(name) => e.label(name),
        None => e,
    };
    e.description(description.unwrap_or_default()).disabled(disabled)
}

/// A single-line field: `TextInput::new(&s.name).placeholder("Name").on_edit(|s: &mut S| &mut s.name)`.
pub struct TextInput {
    edit: TextEdit,
    label: Option<String>,
    placeholder: String,
    large: bool,
    style: Option<TextStyle>,
    height: Option<f32>,
    width: Option<f32>,
    leading: Option<&'static Icon>,
    leading_size: f32,
    plain: bool,
    prefix: Option<El>,
    trailing: Option<El>,
    suffix: Option<El>,
    copy: bool,
    clear: bool,
    invalid: bool,
    active: Option<String>,
    state: State,
    edits: EditActs,
    copy_acts: Acts,
}

impl TextInput {
    pub fn secure(mut self) -> Self {
        self.edit.set_secure(true);
        self
    }
    pub fn revealed(mut self, revealed: bool) -> Self {
        self.edit.set_revealed(revealed);
        self.edits.visual(move |e| e.revealed(revealed));
        self
    }
    pub fn animate_edit_layout(mut self) -> Self {
        self.edits.handlers.push(Box::new(El::animate_edit_layout));
        self
    }
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.edits.change(f);
        self
    }
    pub fn on_key<S: 'static>(mut self, f: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.edits.key(f);
        self
    }
    pub fn new(edit: &TextEdit) -> TextInput {
        TextInput {
            edit: edit.clone(),
            label: None,
            placeholder: String::new(),
            large: false,
            style: None,
            height: None,
            width: Some(280.0),
            leading: None,
            leading_size: 16.0,
            plain: false,
            prefix: None,
            trailing: None,
            suffix: None,
            copy: false,
            clear: false,
            invalid: false,
            active: None,
            state: State::Rest,
            edits: EditActs::default(),
            copy_acts: Acts::default(),
        }
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    /// The accessible name ("Search", "Email"), when no visible label names the field. Without
    /// it the placeholder names it.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// `appearance="large"`: 32 points tall.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    /// The text's type, in place of `ui_compact` (13 / 16): typed text, placeholder, caret and
    /// selection all follow it. Unless [`Self::height`] sets one, the box grows to fit, to the
    /// style's line height plus 12 points if that's taller than 28 (32 with [`Self::large`]),
    /// e.g. `.text_style(TextStyle::new(17.0, 400.0).lh(24.0)).height(56.0)` for a launcher field.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }
    /// The box's height in points, in place of 28 (32 with [`Self::large`]) or the fit to
    /// [`Self::text_style`]. Clamped to at least the text style's line height.
    pub fn height(mut self, points: f32) -> Self {
        self.height = Some(points.max(1.0));
        self
    }
    /// Width in points (default 280); `None` fills the parent.
    pub fn width(mut self, w: Option<f32>) -> Self {
        self.width = w;
        self
    }
    pub fn leading_icon(mut self, i: &'static Icon) -> Self {
        self.leading = Some(i);
        self
    }
    /// The leading icon's side in points (default 16). The icon stays vertically centred in the
    /// box and the text's start moves with it.
    pub fn leading_icon_size(mut self, points: f32) -> Self {
        self.leading_size = points.max(1.0);
        self
    }
    /// A borderless field for sitting inside something else, such as a header: no fill, sheen,
    /// shadow, border, hover tint or focus outline, so the surrounding view is the context.
    /// Focus shows only as the caret and selection, and an invalid field only as red text.
    /// Everything else works as in the boxed field, including press-anywhere focus, the
    /// leading icon, trailing slot, copy and clear buttons, and the same inner padding (8 points
    /// before the leading icon or 2 before the text, 8 after the trailing end; the clear button
    /// reaches the right edge). Width and height still apply; use `.width(None)` to fill the
    /// parent. A disabled plain field is dimmed.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
    /// Trailing accessory element (e.g. a badge, hint, or reveal/copy buttons).
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }
    pub fn copy_button(mut self) -> Self {
        self.copy = true;
        self
    }
    /// A leading `Ãƒâ€”` button that clears the field. The press reaches [`Self::on_action`], so
    /// the app sets its editor's text empty there; the button reaches the field's right edge.
    pub fn clear_button(mut self) -> Self {
        self.clear = true;
        self
    }
    pub fn invalid(mut self, i: bool) -> Self {
        self.invalid = i;
        self
    }
    /// Marks the field invalid: a one point red edge, a 10% red tint under the card and, when
    /// the kit sets `invalid_text` or the field is [`Self::plain`], red text, placeholder and
    /// caret. The same state as [`Self::invalid`], named for validation call sites.
    pub fn error(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    /// A leading accessory, before the leading icon and the text: a currency sign, a filter
    /// glyph, a picker. `.prefix(text("$").font(k.ty.ui).color(k.c.text_muted))`.
    pub fn prefix(mut self, e: El) -> Self {
        self.prefix = Some(e);
        self
    }
    /// A trailing accessory, after the text and before [`Self::trailing`] and the copy or
    /// clear button: a unit, a count, a validity tick.
    pub fn suffix(mut self, e: El) -> Self {
        self.suffix = Some(e);
        self
    }
    /// A magnifier in front of the text, for a filter or search field: shorthand for
    /// `.leading_icon(k.glyph.search)`.
    pub fn search_icon(mut self, k: &Kit) -> Self {
        self.leading = Some(k.glyph.search);
        self
    }
    /// The suggestion this field's arrow keys highlight, by its key (`aria-activedescendant`):
    /// focus stays in the field and a screen reader reads the highlighted row.
    pub fn active_descendant(mut self, key: Option<impl Into<String>>) -> Self {
        self.active = key.map(Into::into);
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
    pub fn on_edit<S: 'static>(mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        self.edits.edit(f);
        self
    }
    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.edits.submit(f);
        self
    }
    /// The trailing copy or clear button's press.
    pub fn on_action<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.copy_acts.press_tx(f);
        self
    }
    rich_forwarders!();

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let disabled = self.state == State::Disabled;
        let red = self.invalid && !disabled && (k.invalid_text || self.plain);
        let danger = danger_ink(k);
        // A disabled reader still needs to read the value, so the ink steps down to the theme's
        // faint role instead of the box fading its children.
        let ink = if disabled {
            c.text_faint
        } else if red {
            danger
        } else {
            c.text_base
        };
        let hint = if red { danger } else { c.text_faint };
        let style = self.style.unwrap_or(k.ty.ui_compact);
        let base: f32 = if self.large { 32.0 } else { 28.0 };
        let height = self.height.map_or_else(|| base.max(style.line_px() + 12.0), |h| h.max(style.line_px()));
        let field = text_input(&self.edit, style)
            .single_line()
            .key("input")
            .grow(1.0)
            .shrink()
            .color(ink)
            .rich_style(kit_rich_style(k))
            .placeholder(self.placeholder.clone(), hint)
            .caret(ink, k.selection());
        // A borderless field has no box to outline, so it draws the keyboard ring itself: it is
        // the focused element, and the ring stays one point outside its text box.
        let field = if self.plain && !disabled { field.focus_ring(2.0, 1.0, c.border_focus) } else { field };
        let mut field =
            name_field(field, self.label.as_deref(), &self.placeholder, None, disabled).invalid(self.invalid);
        if let Some(key) = self.active.clone() {
            field = field.active_descendant(key);
        }
        let field = self.edits.apply(field, disabled);
        let mut value = row().key("value").grow(1.0).shrink().gap(6.0).center_y();
        let mut lead = false;
        if let Some(p) = self.prefix {
            value = value.child(el().key("prefix").pl(8.0).center_y().child(p));
            lead = true;
        }
        if let Some(i) = self.leading {
            value = value.child(
                el().key("leading")
                    .pl(if lead { 0.0 } else { 8.0 })
                    .center()
                    .child(icon(i, self.leading_size).color(c.icon_muted))
                    .a11y_hidden(),
            );
        } else if !lead {
            value = value.child(el().w(2.0));
        }
        value = value.child(field);
        // The editor inside carries the name; the box only routes presses to it.
        let mut e = row().role("textbox").h(height).pr(8.0).gap(8.0).child(value);
        e = match self.width {
            Some(w) => e.w(w),
            None => e.w_full(),
        };
        if let Some(s) = self.suffix {
            e = e.child(row().key("suffix").self_center().center_y().child(s));
        }
        if let Some(t) = self.trailing {
            e = e.child(row().key("trailing").self_center().center_y().child(t));
        }
        if (self.copy && !self.edit.is_secure()) || self.clear {
            let (glyph, side, radius) =
                if self.clear { (k.glyph.clear, 28.0, k.radius.md) } else { (k.glyph.copy, 20.0, k.radius.sm) };
            // Un boton adentro del campo no es parada de Tab: con foco propio, el clic le
            // robaba el foco al editor y habia que volver a hacer clic para seguir
            // escribiendo. Copiar tambien esta en Ctrl+C y limpiar en Ctrl+A + Supr.
            let mut b = row()
                .key("action")
                .role("button")
                .label(if self.clear { "Clear" } else { "Copy" })
                .size(side, side)
                .self_center()
                .center()
                .radius(radius)
                .focusable(false)
                .child(icon(glyph, 16.0).color(c.icon_muted))
                .disabled(disabled);
            if self.clear {
                b = b.mr(-8.0);
            }
            if !disabled {
                b = self.copy_acts.apply(b.hit().hover(c.hover).press(crate::press_over(c.hover, c.pressed)), true);
            }
            e = e.child(b);
        }
        if self.plain {
            return if disabled { e.dim(0.5) } else { e };
        }
        shell(k, e, [0.06, 0.02], self.state, self.invalid && !disabled, self.edit.focused && !disabled)
    }
}

/// A multi-line field (`Textarea`): 80 points tall at least, 13/1.35 type, 8 points of padding.
pub struct TextArea {
    edit: TextEdit,
    label: Option<String>,
    placeholder: String,
    width: Option<f32>,
    rows: usize,
    grow: Option<(usize, usize)>,
    max_height: Option<f32>,
    invalid: bool,
    state: State,
    edits: EditActs,
}

impl TextArea {
    /// Protect the model like a password field. Hidden non-empty values use a fixed one-line
    /// mask. Clicks and unshifted navigation move to the end; shifted navigation selects all.
    /// Typing/paste append, or replace the whole value if selected; Backspace deletes at the
    /// end. Reveal to edit an interior position. Enter inserts a newline; Cmd/Ctrl+Enter submits.
    pub fn secure(mut self) -> Self {
        self.edit.set_secure(true);
        self
    }
    /// Show the text without enabling undo, copy, cut, IME or accessibility text.
    /// Toggling preserves the model selection until a hidden edit or navigation occurs.
    pub fn revealed(mut self, revealed: bool) -> Self {
        self.edit.set_revealed(revealed);
        self.edits.visual(move |e| e.revealed(revealed));
        self
    }
    pub fn new(edit: &TextEdit) -> TextArea {
        TextArea {
            edit: edit.clone(),
            label: None,
            placeholder: String::new(),
            width: Some(280.0),
            rows: 3,
            grow: None,
            max_height: None,
            invalid: false,
            state: State::Rest,
            edits: EditActs::default(),
        }
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    /// The accessible name, as [`TextInput::label`].
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    pub fn width(mut self, w: Option<f32>) -> Self {
        self.width = w;
        self
    }
    pub fn rows(mut self, r: usize) -> Self {
        self.rows = r.max(1);
        self
    }
    /// Fit the text: at least `min_rows` lines tall, growing with each wrapped line up to
    /// `max_rows`, then scrolling inside with the caret kept in view. The height springs on
    /// the kit's control motion.
    pub fn auto_grow(mut self, min_rows: usize, max_rows: usize) -> Self {
        let min = min_rows.max(1);
        self.grow = Some((min, max_rows.max(min)));
        self
    }
    /// Cap the field's height and scroll overflowing text. With [`TextArea::auto_grow`],
    /// also stop growing at this many points of text.
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = Some(h);
        self
    }
    pub fn animate_edit_layout(mut self) -> Self {
        self.edits.handlers.push(Box::new(El::animate_edit_layout));
        self
    }
    /// See [`El::wrap_anywhere`](rune::El::wrap_anywhere).
    pub fn wrap_anywhere(mut self) -> Self {
        self.edits.visual(El::wrap_anywhere);
        self
    }
    pub fn invalid(mut self, i: bool) -> Self {
        self.invalid = i;
        self
    }
    /// Marks the field invalid, as [`TextInput::error`]: a one point red edge and a 10% red
    /// tint, plus red text and placeholder when the kit sets `invalid_text`.
    pub fn error(mut self, on: bool) -> Self {
        self.invalid = on;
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
    pub fn on_edit<S: 'static>(mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        self.edits.edit(f);
        self
    }
    pub fn on_submit<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.edits.submit(f);
        self
    }
    pub fn on_key<S: 'static>(mut self, f: impl Fn(&mut S, &rune::KeyEvent, &mut Tx) -> bool + 'static) -> Self {
        self.edits.key(f);
        self
    }
    pub fn on_change<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.edits.change(f);
        self
    }
    rich_forwarders!();

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let disabled = self.state == State::Disabled;
        // One and a third of the body size, on a whole point: at 96 DPI a half-point line
        // drops alternating baselines and clips the ascending accents of the first row. The
        // size follows the kit's font scale instead of a hard-coded 13.
        let style = TextStyle { line_height: (k.ty.ui.size * 1.35).round(), ..k.ty.ui };
        let red = self.invalid && !disabled && k.invalid_text;
        let danger = danger_ink(k);
        let ink = if disabled {
            c.text_faint
        } else if red {
            danger
        } else {
            c.text_base
        };
        let hint = if red { danger } else { c.text_faint };
        let field = text_input(&self.edit, style)
            .key("input")
            .w_full()
            .color(ink)
            .rich_style(kit_rich_style(k))
            .placeholder(self.placeholder.clone(), hint)
            .caret(ink, k.selection());
        let field = name_field(field, self.label.as_deref(), &self.placeholder, None, disabled);
        let field = self.edits.apply(field, disabled);
        let line = style.line_px();
        let mut e = col().role("textbox").padding(8.0);
        e = if let Some((min_rows, max_rows)) = self.grow {
            let viewport = rune::auto_grow(field, min_rows, max_rows);
            e.child(match self.max_height {
                Some(h) => viewport.max_h(h.min(max_rows as f32 * line).max(line)),
                None => viewport,
            })
        } else if let Some(h) = self.max_height {
            let max_inner = (h - 16.0).max(line);
            let min_inner = (self.rows as f32 * line).max(80.0 - 16.0).min(max_inner);
            let viewport = col()
                .key("scroll")
                .w_full()
                .shrink()
                .min_h(min_inner)
                .max_h(max_inner)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(field.animate_edit_layout());
            e.min_h(min_inner + 16.0).child(viewport)
        } else {
            // A <textarea rows=3>: rows of its line height plus padding, at least 80.
            e.min_h((self.rows as f32 * line + 16.0).max(80.0)).child(field)
        };
        e = match self.width {
            Some(w) => e.w(w),
            None => e.w_full(),
        };
        shell(k, e, [0.02, 0.0], self.state, self.invalid && !disabled, self.edit.focused && !disabled)
    }
}

/// The older labelled field (`components/text-field`): label over a bordered 32 point input.
pub struct TextField {
    label: String,
    edit: TextEdit,
    placeholder: String,
    hide_label: bool,
    ghost: bool,
    multiline: bool,
    copyable: bool,
    prefix: Option<El>,
    trailing: Option<El>,
    suffix: Option<El>,
    invalid: bool,
    error: Option<String>,
    state: State,
    edits: EditActs,
    copy_acts: Acts,
}

impl TextField {
    pub fn new(label: impl Into<String>, edit: &TextEdit) -> TextField {
        TextField {
            label: label.into(),
            edit: edit.clone(),
            placeholder: String::new(),
            hide_label: false,
            ghost: false,
            multiline: false,
            copyable: false,
            prefix: None,
            trailing: None,
            suffix: None,
            invalid: false,
            error: None,
            state: State::Rest,
            edits: EditActs::default(),
            copy_acts: Acts::default(),
        }
    }
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = p.into();
        self
    }
    pub fn hide_label(mut self) -> Self {
        self.hide_label = true;
        self
    }
    pub fn ghost(mut self) -> Self {
        self.ghost = true;
        self
    }
    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }
    pub fn copyable(mut self) -> Self {
        self.copyable = true;
        self
    }
    /// Trailing accessory element inside the field's box.
    pub fn trailing(mut self, e: El) -> Self {
        self.trailing = Some(e);
        self
    }
    /// A leading accessory inside the field's box, before the text (a currency sign, a
    /// picker).
    pub fn prefix(mut self, e: El) -> Self {
        self.prefix = Some(e);
        self
    }
    /// A trailing accessory right after the text, before [`Self::trailing`] and the copy
    /// button.
    pub fn suffix(mut self, e: El) -> Self {
        self.suffix = Some(e);
        self
    }
    /// The red edge and tint of an invalid value, without a message: the value keeps the
    /// field's own ink. Use [`Self::error`] to show the sentence under the box as well.
    pub fn invalid(mut self, on: bool) -> Self {
        self.invalid = on;
        self
    }
    /// The trailing copy button's press.
    pub fn on_action<S: 'static>(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.copy_acts.press_tx(f);
        self
    }
    /// The sentence under the box, announced as it appears and read again as the field's
    /// description. It also marks the field invalid: red edge, tint and message.
    pub fn error(mut self, e: impl Into<String>) -> Self {
        self.error = Some(e.into());
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        if d {
            self.state = State::Disabled;
        }
        self
    }
    pub fn on_edit<S: 'static>(mut self, f: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + 'static) -> Self {
        self.edits.edit(f);
        self
    }
    rich_forwarders!();

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let disabled = self.state == State::Disabled;
        let danger = danger_ink(k);
        // The kit's body face, so the field follows FontScale and the whole-point line grid.
        let body = k.ty.ui;
        let ink = if disabled { c.text_faint } else { c.text_strong };
        let field = text_input(&self.edit, body)
            .key("input")
            .grow(1.0)
            .shrink()
            .color(ink)
            .rich_style(kit_rich_style(k))
            .placeholder(self.placeholder.clone(), if disabled { c.text_faint } else { c.text_weak })
            .caret(ink, k.selection());
        let field = if self.multiline { field } else { field.single_line() };
        // A borderless field draws the keyboard ring itself, like a plain TextInput: the editor
        // is the focused element, and its box has no other outline to show it.
        let field = if self.ghost && !disabled { field.focus_ring(2.0, 1.0, c.border_focus) } else { field };
        // The error describes the editor; the label above names it.
        let field = name_field(
            field,
            Some(self.label.as_str()),
            &self.placeholder,
            self.error.as_deref(),
            self.state == State::Disabled,
        );
        let field = self.edits.apply(field, self.state == State::Disabled);
        let mut wrapper = row()
            .key("wrapper")
            .w_full()
            .min_h(32.0)
            .px(12.0)
            .py(if self.multiline { 6.0 } else { 0.0 })
            .center_y();
        if let Some(p) = self.prefix {
            wrapper = wrapper.child(row().key("prefix").self_center().center_y().pr(8.0).child(p));
        }
        wrapper = wrapper.child(field);
        if !self.ghost {
            // The invalid box keeps the card and takes the theme's red: `danger.bg` is a solid
            // red in some kits (Windows 7's close button), which would swallow the value.
            let (fill, border) = if self.error.is_some() || self.invalid {
                (over(k.alpha(danger, 0.10), c.bg_base), danger)
            } else if disabled {
                (c.surface_disabled, c.border_disabled)
            } else {
                (c.bg_base, c.border_weak)
            };
            wrapper = wrapper.radius(k.radius.md).fill(fill).border(1.0, border);
            if self.state == State::Focus {
                wrapper = wrapper.outline(1.0, 0.0, c.border_focus);
            } else if !disabled && !self.invalid && self.error.is_none() {
                wrapper = wrapper.hover(c.hover).press(press_over(c.hover, c.pressed));
            }
        } else if disabled {
            wrapper = wrapper.dim(0.5);
        }
        if let Some(s) = self.suffix {
            wrapper = wrapper.child(row().key("suffix").self_center().center_y().pl(8.0).child(s));
        }
        if let Some(t) = self.trailing {
            wrapper = wrapper.child(row().key("trailing").self_center().center_y().child(t));
        }
        if self.copyable {
            let mut b = row()
                .key("copy")
                .role("button")
                .label("Copy")
                .size(24.0, 24.0)
                .center()
                .radius(k.radius.md)
                .focusable(!disabled)
                .focus_ring(2.0, 0.0, c.border_focus)
                .hover(c.hover)
                .child(icon(k.glyph.copy, 16.0).color(c.std_icon))
                .disabled(disabled);
            if !disabled {
                b = self.copy_acts.apply(b.hit().hover(c.hover).press(crate::press_over(c.hover, c.pressed)), true);
            }
            wrapper = wrapper.pr(4.0).child(b);
        }
        let mut root = col().role("textbox").gap(8.0).w_full();
        if !self.hide_label {
            root = root.child(
                text(self.label.clone())
                    .key("label")
                    .font(k.ty.text_xsmall_medium)
                    .color(if disabled { c.text_faint } else { c.text_weak })
                    .a11y_hidden(),
            );
        }
        root = root.child(wrapper);
        if let Some(e) = &self.error {
            // Announced as it appears, and read again as the field's description. It wraps to
            // the field's width instead of running past the column, where a clip would cut the
            // end of the sentence off.
            root = root.child(
                text(e.clone())
                    .key("error")
                    .w_full()
                    .wrap()
                    .font(k.ty.text_xsmall_medium)
                    .color(danger)
                    .live_region(rune::LiveRegion::Assertive),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, TextEdit, col, text};

    use super::*;

    /// The Windows 7 preset keeps `danger.fg` white, for ink on its solid close-button red: a
    /// field that drew its invalid edge in that ink would be invisible on the light card.
    #[derive(Default)]
    struct App {
        name: TextEdit,
        plain: bool,
        red_text: bool,
    }

    fn view(s: &App, _: &mut Cx<App>) -> El {
        let mut k = Kit::win7(false);
        k.invalid_text = s.red_text;
        let mut field = TextInput::new(&s.name)
            .placeholder("Amount")
            .label("Amount")
            .prefix(text("$"))
            .suffix(text("kg"))
            .error(true)
            .on_edit(|s: &mut App| &mut s.name);
        if s.plain {
            field = field.plain();
        }
        col().items_start().child(field.build(&k).key("amount"))
    }

    fn searched(s: &TextEdit, _: &mut Cx<TextEdit>) -> El {
        let k = Kit::win7(true);
        col().child(TextInput::new(s).placeholder("Search").search_icon(&k).build(&k).key("search"))
    }

    fn older(s: &TextEdit, _: &mut Cx<TextEdit>) -> El {
        let k = Kit::win7(false);
        col().items_start().child(
            TextField::new("Amount", s)
                .placeholder("Amount")
                .error("Required")
                .prefix(text("$"))
                .build(&k)
                .key("older"),
        )
    }

    fn runtime(state: App) -> Runtime<App> {
        let mut rt = Runtime::new(state, view, (400.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn an_error_field_takes_the_danger_tint_its_red_text_and_both_slots() {
        let app = App { red_text: true, ..App::default() };
        let red = {
            let mut k = Kit::win7(false);
            k.invalid_text = true;
            danger_ink(&k)
        };
        let rt = runtime(app);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        let amount = at("amount").unwrap_or_else(|| panic!("no field"));
        let k = Kit::win7(false);
        assert_eq!(amount.fill, over(k.alpha(red, 0.10), k.c.bg_base), "the card steps into the danger hue");
        assert_ne!(amount.fill, k.c.bg_base, "an invalid field is not the plain card");
        let input = at("input").unwrap_or_else(|| panic!("no editor"));
        assert_eq!(input.text_color, Some(red), "the value reads in the theme's danger red");
        let (prefix, suffix) = (
            at("prefix").unwrap_or_else(|| panic!("no prefix")),
            at("suffix").unwrap_or_else(|| panic!("no suffix")),
        );
        assert!(prefix.rect[0] < input.rect[0], "the prefix leads the text");
        assert!(suffix.rect[0] >= input.rect[0] + input.rect[2], "the suffix follows it");
        assert!(prefix.rect[0] >= amount.rect[0] && suffix.rect[0] + suffix.rect[2] <= amount.rect[0] + amount.rect[2]);
    }

    #[test]
    fn an_invalid_field_without_red_text_keeps_its_ink() {
        let rt = runtime(App::default());
        let els = rt.elements();
        let k = Kit::win7(false);
        let input = els.iter().find(|e| e.key.as_deref() == Some("input")).unwrap_or_else(|| panic!("no editor"));
        assert_eq!(input.text_color, Some(k.c.text_base), "`invalid_text` off leaves the ink alone");
        assert_ne!(danger_ink(&k), k.c.danger.fg, "the danger red is not the kit's white danger ink");
    }

    #[test]
    fn pressing_an_error_field_focuses_it_and_typing_reaches_the_model() {
        let mut rt = runtime(App { red_text: true, ..App::default() });
        let (x, y) = rt.find("amount").unwrap_or_else(|| panic!("no field"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        for c in ["1", "2"] {
            rt.key(KeyEvent { key: Key::Text(c.into()), mods: Mods::default() });
            rt.frame(0.0);
        }
        assert_eq!(rt.state.name.text, "12", "the press reached the editor inside the box");
        let els = rt.elements();
        let input = els.iter().find(|e| e.key.as_deref() == Some("input")).unwrap_or_else(|| panic!("no editor"));
        assert!(input.focused, "the editor holds the keyboard");
        assert!(input.caret.is_some(), "and draws its caret");
    }

    #[test]
    fn a_plain_error_field_writes_its_value_in_the_theme_red() {
        let rt = runtime(App { plain: true, ..App::default() });
        let els = rt.elements();
        let k = Kit::win7(false);
        let input = els.iter().find(|e| e.key.as_deref() == Some("input")).unwrap_or_else(|| panic!("no editor"));
        assert_eq!(input.text_color, Some(danger_ink(&k)), "a borderless field says it with red text");
    }

    #[test]
    fn the_search_shorthand_puts_the_magnifier_before_the_text() {
        let mut rt = Runtime::new(TextEdit::default(), searched, (300.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let lead = els
            .iter()
            .find(|e| e.key.as_deref() == Some("leading"))
            .unwrap_or_else(|| panic!("no magnifier"));
        let input = els.iter().find(|e| e.key.as_deref() == Some("input")).unwrap_or_else(|| panic!("no editor"));
        assert!(lead.rect[0] < input.rect[0]);
        assert_eq!(lead.rect[2], 8.0 + 16.0, "the box's 8 point inset and the 16 point glyph");
    }

    #[test]
    fn the_older_fields_error_reads_in_the_danger_red_and_keeps_its_prefix() {
        let mut rt = Runtime::new(TextEdit::default(), older, (300.0, 120.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let k = Kit::win7(false);
        let message = els.iter().find(|e| e.key.as_deref() == Some("error")).unwrap_or_else(|| panic!("no error"));
        assert_eq!(message.text.as_deref(), Some("Required"));
        assert_eq!(message.text_color, Some(danger_ink(&k)));
        assert_ne!(message.text_color, Some(k.c.danger.fg), "not the white that ink on red needs");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("prefix")));
    }

    /// The largest per-channel sRGB step between two colours, in 8-bit levels. At 96 DPI a step
    /// under three levels rounds into the state beside it.
    fn levels(a: Color, b: Color) -> i32 {
        let byte = |v: f32| (rune::color::srgb_encode(v) * 255.0).round() as i32;
        [a.r, a.g, a.b].into_iter().zip([b.r, b.g, b.b]).map(|(x, y)| (byte(x) - byte(y)).abs()).max().unwrap_or(0)
    }

    fn four_states(_: &(), cx: &mut Cx<()>) -> El {
        let k = Kit::win7(cx.system_dark());
        let edit = TextEdit::new("Value");
        let mut list = col().w(320.0).gap(8.0).items_start();
        for (key, state) in
            [("rest", State::Rest), ("hover", State::Hover), ("press", State::Pressed), ("disabled", State::Disabled)]
        {
            list = list.child(TextInput::new(&edit).label("Amount").state(state).build(&k).key(key));
        }
        list
    }

    #[test]
    fn the_four_field_states_step_apart_by_at_least_three_levels() {
        for dark in [false, true] {
            let mut k = Kit::win7(dark);
            k.invalid_text = false;
            let mut rt = Runtime::new((), four_states, (400.0, 200.0), Env::new(dark, 1.0));
            rt.frame(0.0);
            let els = rt.elements();
            let fill = |key: &str| {
                els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).fill
            };
            let (rest, hover, press, disabled) = (fill("rest"), fill("hover"), fill("press"), fill("disabled"));
            assert_eq!(hover, over(k.c.hover, k.c.bg_base), "dark={dark}: hover is the kit overlay on the card");
            assert_eq!(press, over(k.c.pressed, k.c.bg_base), "dark={dark}: press steps the overlay again");
            assert_eq!(disabled, k.c.surface_disabled, "dark={dark}: a disabled field takes the flat well");
            for (a, b, what) in [
                (rest, hover, "rest to hover"),
                (hover, press, "hover to press"),
                (rest, disabled, "rest to disabled"),
                (hover, disabled, "hover to disabled"),
            ] {
                assert!(levels(a, b) >= 3, "dark={dark}: {what} moves {} levels", levels(a, b));
            }
            let off = els.iter().find(|e| e.key.as_deref() == Some("disabled")).unwrap_or_else(|| panic!("no box"));
            let ink = els
                .iter()
                .find(|e| e.key.as_deref() == Some("input") && e.path.starts_with(&off.path))
                .unwrap_or_else(|| panic!("no editor inside the disabled box"));
            assert_eq!(
                ink.text_color,
                Some(k.c.text_faint),
                "dark={dark}: a disabled value keeps the faint ink, so it is read, not erased"
            );
        }
    }

    struct Typing {
        amount: TextEdit,
        other: TextEdit,
    }

    fn typing(s: &Typing, _: &mut Cx<Typing>) -> El {
        let k = Kit::win7(false);
        col().w(320.0).gap(8.0).items_start()
            .child(TextInput::new(&s.amount).label("Amount").on_edit(|s: &mut Typing| &mut s.amount).build(&k).key("amount"))
            .child(TextInput::new(&s.other).label("Other").on_edit(|s: &mut Typing| &mut s.other).build(&k).key("other"))
    }

    fn focused_typing(text: &str, env_scale: f32) -> Runtime<Typing> {
        let state = Typing { amount: TextEdit::new(text), other: TextEdit::default() };
        let mut rt = Runtime::new(state, typing, (400.0, 200.0), Env::new(true, env_scale));
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<Typing>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    }

    fn press(rt: &mut Runtime<Typing>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(0.0);
    }

    #[test]
    fn home_and_end_put_the_caret_on_both_edges_of_the_value() {
        let mut rt = focused_typing("Office", 1.0);
        click(&mut rt, "amount");
        assert_eq!(rt.state.amount.focus, 6, "a press puts the caret where it landed");
        press(&mut rt, Key::Home, Mods::default());
        assert_eq!(rt.state.amount.focus, 0, "Home goes to the first character");
        press(&mut rt, Key::End, Mods::default());
        assert_eq!(rt.state.amount.focus, 6, "End goes to the last");
        assert_eq!(rt.state.amount.text, "Office", "moving the caret edited nothing");
        // A second line is not a thing here: End stops at the value's own edge, not past it.
        assert_eq!(rt.state.amount.selected(), "");
    }

    #[test]
    fn select_all_copy_cut_and_paste_reach_the_model_and_the_clipboard() {
        let clip = rune::clipboard::memory();
        let mut rt = focused_typing("Office", 1.0);
        rt.use_clipboard(&clip);
        click(&mut rt, "amount");
        press(&mut rt, Key::Command('a'), Mods { cmd: true, ..Mods::default() });
        assert_eq!(rt.state.amount.selected(), "Office", "Ctrl+A selects the whole value");
        let copied = |clip: &rune::clipboard::MemoryClipboard| clip.text().map(|t| t.to_string());
        press(&mut rt, Key::Command('c'), Mods { cmd: true, ..Mods::default() });
        assert_eq!(copied(&clip).as_deref(), Some("Office"), "Ctrl+C puts the selection on the clipboard");
        assert_eq!(rt.state.amount.text, "Office", "and leaves the value alone");
        press(&mut rt, Key::Command('x'), Mods { cmd: true, ..Mods::default() });
        assert_eq!(rt.state.amount.text, "", "Ctrl+X takes the selection out of the field");
        assert_eq!(copied(&clip).as_deref(), Some("Office"), "after putting it on the clipboard");
        rt.paste("Past");
        rt.frame(0.0);
        assert_eq!(rt.state.amount.text, "Past", "a paste lands where the caret is");
        rt.paste("ed!");
        rt.frame(0.0);
        assert_eq!(rt.state.amount.text, "Pasted!", "and appends at the end");
        // The clipboard is the field's, not the app's: the other field is untouched.
        assert_eq!(rt.state.other.text, "");
    }

    #[test]
    fn a_disabled_field_takes_no_typing_and_no_tab_stop() {
        struct Two {
            live: TextEdit,
            off: TextEdit,
        }
        fn view(s: &Two, _: &mut Cx<Two>) -> El {
            let k = Kit::win7(false);
            col().w(320.0).gap(8.0).items_start()
                .child(TextInput::new(&s.off).label("Off").disabled(true).on_edit(|s: &mut Two| &mut s.off).build(&k).key("off"))
                .child(TextInput::new(&s.live).label("Live").on_edit(|s: &mut Two| &mut s.live).build(&k).key("live"))
        }
        let mut rt = Runtime::new(
            Two { live: TextEdit::default(), off: TextEdit::new("kept") },
            view,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("off").unwrap_or_else(|| panic!("no off field"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.off.text, "kept", "a press on a disabled field changed nothing");
        assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("input") && e.focused && e.text.as_deref() == Some("kept")));
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(0.0);
        let els = rt.elements();
        let path = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.path.clone());
        let (live, off) = (path("live").unwrap_or_default(), path("off").unwrap_or_default());
        let focused = els.iter().find(|e| e.focused).map(|e| e.path.clone());
        assert!(
            focused.as_deref().is_some_and(|p| p.starts_with(&live)),
            "Tab reaches the live field's editor: {focused:?}"
        );
        assert!(focused.as_deref().is_some_and(|p| !p.starts_with(&off)), "and skips the disabled one");
        rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
        rt.frame(0.0);
        assert_eq!(rt.state.live.text, "x", "typing goes to the field that has focus");
        assert_eq!(rt.state.off.text, "kept", "the disabled value never changes");
    }

    /// A long message, a caption hint and the kit's default field: the help has to wrap inside
    /// the column and sit under the box, not run out of the right edge or off the bottom.
    fn help(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let edit = TextEdit::default();
        col().w(260.0).items_start().child(
            TextField::new("Token", &edit)
                .placeholder("Token")
                .error("A token is required and the one you pasted has expired; get a new one from the dashboard")
                .build(&k)
                .key("older"),
        )
    }

    #[test]
    fn a_field_with_help_keeps_the_message_wrapped_under_the_box() {
        let mut rt = Runtime::new((), help, (320.0, 300.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let (root, wrapper, error) = (at("older").rect, at("wrapper").rect, at("error").rect);
        assert!(error[1] >= wrapper[1] + wrapper[3], "the help sits under the box, not inside it");
        assert_eq!(error[0], wrapper[0], "and starts at the field's left edge");
        assert!(error[2] <= root[2] + 0.5, "the message wraps inside the column: {} of {}", error[2], root[2]);
        assert!(error[3] > k_line(), "a sentence that long takes more than one line");
        assert!(error[1] + error[3] <= root[1] + root[3] + 0.5, "and stays inside the field's own height");
        // The box is tall enough for its own line: 32 points for the 21 point body and 12 of
        // padding, so no ascender or descender is cut at 96 DPI.
        let k = Kit::win7(false);
        assert!(wrapper[3] >= k.ty.ui.line_px() + 8.0, "the box holds a whole line and its padding");
        assert!(k.ty.ui.line_px().fract() == 0.0, "on a whole point at 96 DPI");
    }

    struct Copying {
        edit: TextEdit,
        copies: usize,
    }

    fn copying(s: &Copying, _: &mut Cx<Copying>) -> El {
        let k = Kit::win7(false);
        col().w(320.0).items_start().child(
            TextInput::new(&s.edit)
                .label("Path")
                .copy_button()
                .on_edit(|s: &mut Copying| &mut s.edit)
                .on_action(|s: &mut Copying, _| s.copies += 1)
                .build(&k)
                .key("path"),
        )
    }

    #[test]
    fn the_field_button_is_not_a_tab_stop_and_a_press_still_copies() {
        let mut rt = Runtime::new(
            Copying { edit: TextEdit::new("C:\\Temp"), copies: 0 },
            copying,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        rt.frame(0.0);
        let els = rt.elements();
        let path = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.path.clone());
        let box_path = path("path").unwrap_or_default();
        let focused = els.iter().find(|e| e.focused).map(|e| e.path.clone());
        assert!(focused.as_deref().is_some_and(|p| p.starts_with(&box_path)), "Tab reaches the field's editor");
        // El boton no puede quedar entre el editor y el campo siguiente: su clic no debe
        // mover el foco, y el teclado ya tiene Ctrl+C.
        let action = els
            .iter()
            .find(|e| e.key.as_deref() == Some("action"))
            .unwrap_or_else(|| panic!("sin boton en el campo"));
        assert!(!action.focusable, "el boton del campo no entra en el orden de Tab");
        let (x, y) = rt.find("action").unwrap_or_else(|| panic!("sin boton"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert_eq!(rt.state.copies, 1, "el clic copia igual");
        assert!(rt.state.edit.focused, "y el editor conserva el foco");
    }

    fn k_line() -> f32 {
        Kit::win7(false).ty.ui.line_px()
    }

    fn scaled_field(_: &(), _: &mut Cx<()>) -> El {
        // The largest font the kit offers: the box and the textarea must grow with it.
        let mut k = Kit::win7(false);
        k = k.with_font_scale(crate::FontScale::Large);
        let edit = TextEdit::new("Value");
        col().w(320.0).gap(8.0).items_start()
            .child(TextInput::new(&edit).label("Amount").text_style(k.ty.scale().body).build(&k).key("box"))
            .child(TextArea::new(&edit).rows(3).build(&k).key("area"))
    }

    #[test]
    fn a_field_grows_past_its_line_at_every_font_scale() {
        let mut rt = Runtime::new((), scaled_field, (400.0, 300.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let k = Kit::win7(false).with_font_scale(crate::FontScale::Large);
        let boxed = els.iter().find(|e| e.key.as_deref() == Some("box")).unwrap_or_else(|| panic!("no box"));
        assert!(
            boxed.rect[3] >= k.ty.scale().body.line_px() + 12.0,
            "{} must hold a {} point line plus 6 above and below",
            boxed.rect[3],
            k.ty.scale().body.line_px()
        );
        let area = els.iter().find(|e| e.key.as_deref() == Some("area")).unwrap_or_else(|| panic!("no area"));
        // The textarea's own line: one and a third of the body size, on a whole point.
        let line = (k.ty.ui.size * 1.35).round();
        assert_eq!(line.fract(), 0.0, "the line lands on a whole point at 96 DPI");
        assert!(area.rect[3] >= 80.0, "the 80 point floor still holds");
        assert!(area.rect[3] >= 3.0 * line + 16.0, "and the three rows plus padding");
        let input = els.iter().find(|e| e.key.as_deref() == Some("input")).unwrap_or_else(|| panic!("no editor"));
        assert!(input.rect[3] >= line || input.rect[3] >= 3.0 * line, "the textarea's rows are not cut");
        assert!(input.rect[1] + input.rect[3] <= area.rect[1] + area.rect[3] - 7.0, "and stay inside the padding");
    }
}
