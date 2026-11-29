//! Field (`@opencode/ui` forms/field): label (with optional info icon), prefix, control, suffix,
//! and the hint and error lines under them.

use rune::{El, Icon, col, icon, row, text};

use crate::Kit;

pub static INFO: Icon = Icon {
    name: "kit-field-info",
    view: 16.0,
    body: r#"<path fill-rule="evenodd" d="M13 13H3V3H13V13ZM6.46777 6.81641V7.81641H7.5791V11.3721H8.5791V6.81641H6.46777ZM7.30078 4.62891V5.62891H8.85645V4.62891H7.30078Z" fill="currentColor"/>"#,
};

pub struct Field {
    label: Option<String>,
    info: bool,
    prefix: Option<String>,
    suffix: Option<String>,
    hint: Option<String>,
    error: Option<String>,
    control: Option<El>,
}

impl Field {
    pub fn new() -> Field {
        Field { label: None, info: false, prefix: None, suffix: None, hint: None, error: None, control: None }
    }
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// Show the info icon after the label (its tooltip is a `Tooltip` the app mounts).
    pub fn info(mut self) -> Self {
        self.info = true;
        self
    }
    pub fn prefix(mut self, p: impl Into<String>) -> Self {
        self.prefix = Some(p.into());
        self
    }
    pub fn suffix(mut self, s: impl Into<String>) -> Self {
        self.suffix = Some(s.into());
        self
    }
    /// A quiet line under the control: where a value comes from, what it is used for. Read as
    /// part of the field's description, so assistive technology hears it on entering the group.
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    /// A validation message under the control, or `None` to clear it.
    ///
    /// Drawn as a strip in the theme's danger pair: `danger.bg` behind the message in
    /// `danger.fg`, so it reads at 96 DPI in light and dark kits alike. A kit that reserves
    /// `danger.fg` for ink on a solid red (Windows 7 paints it white) keeps both roles.
    /// Announced as it appears (`role="alert"` plus an assertive live region), and read again as
    /// the field's description.
    pub fn error(mut self, e: Option<String>) -> Self {
        self.error = e;
        self
    }
    /// The field's control (a `TextInput`, `TextArea`, ...), built with `invalid` set as needed.
    pub fn control(mut self, c: El) -> Self {
        self.control = Some(c);
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        // The group is named by the label and described by everything said around the control,
        // which a reader hears on entering it.
        let mut help: Vec<&str> = Vec::new();
        if let Some(h) = self.error.as_deref() {
            help.push(h);
        }
        if let Some(h) = self.hint.as_deref() {
            help.push(h);
        }
        if let Some(p) = self.prefix.as_deref() {
            help.push(p);
        }
        if let Some(s) = self.suffix.as_deref() {
            help.push(s);
        }
        let mut root = col().role("group").gap(8.0).w_full().items_start();
        root = root.description(help.join(". "));
        if let Some(l) = self.label {
            root = root.label(l.clone());
            let mut lab = row().key("label").w_full().min_h(16.0).gap(4.0).center_y().child(
                text(l).key("text").font(rune::TextStyle { line_height: 16.0, ..k.ty.ui_medium }).color(c.text_base),
            );
            if self.info {
                lab = lab.child(icon(&INFO, 16.0).key("info").color(c.icon_muted).a11y_hidden());
            }
            root = root.child(lab.a11y_hidden());
        }
        let aside = |key: &str, s: String| {
            text(s).key(key).w_full().min_h(11.0).font(k.ty.small.lh(11.0)).color(c.text_muted).a11y_hidden()
        };
        if let Some(p) = self.prefix {
            root = root.child(aside("prefix", p));
        }
        if let Some(control) = self.control {
            root = root.child(control);
        }
        if let Some(message) = self.error {
            // The strip: the theme's danger fill with its own ink, so the message is red on a
            // red-tinted plate instead of white on the card (Windows 7 reserves `danger.fg`).
            root = root.child(
                row()
                    .key("error")
                    .role("alert")
                    .label(message.clone())
                    .live_region(rune::LiveRegion::Assertive)
                    .w_full()
                    .min_h(18.0)
                    .px(6.0)
                    .center_y()
                    .radius(k.radius.xs)
                    .fill(c.danger.bg)
                    .border(0.5, c.danger.border)
                    .child(
                        text(message)
                            .key("error-text")
                            .w_full()
                            .wrap()
                            .min_h(13.0)
                            .font(k.ty.small_medium.lh(13.0))
                            .color(c.danger.fg)
                            .a11y_hidden(),
                    ),
            );
        }
        if let Some(hint) = self.hint {
            root = root.child(
                text(hint)
                    .key("hint")
                    .w_full()
                    .wrap()
                    .min_h(16.0)
                    .font(k.ty.caption())
                    .color(c.text_muted)
                    .a11y_hidden(),
            );
        }
        if let Some(s) = self.suffix {
            root = root.child(aside("suffix", s));
        }
        root
    }
}

impl Default for Field {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use rune::{Color, Cx, El, Env, Runtime, col};
    use serde_json::Value;

    use super::*;

    const W: f32 = 480.0;
    const H: f32 = 320.0;

    /// WCAG 2 contrast on opaque colours.
    fn contrast(a: Color, b: Color) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
        if v["key"] == key {
            return Some(v);
        }
        v["children"].as_array()?.iter().find_map(|c| find(c, key))
    }

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().items_start().w_full().gap(16.0).child(
            Field::new()
                .label("Token")
                .info()
                .prefix("From the dashboard")
                .suffix("Stored in the keychain")
                .hint("Found on your account page")
                .error(Some("A token is required".to_owned()))
                .control(rune::el().key("input").w_full().h(24.0))
                .build(&k)
                .key("token"),
        )
    }

    fn view_without_error(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        col().items_start().w_full().child(
            Field::new()
                .label("Name")
                .error(None)
                .control(rune::el().key("input").w_full().h(24.0))
                .build(&k)
                .key("name"),
        )
    }

    #[test]
    fn a_field_draws_its_hint_and_its_error_strip() {
        let k = Kit::win7(false);
        let mut rt = Runtime::new((), view, (W, H), Env::new(false, 1.0));
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key)).cloned();
        for key in ["token", "label", "text", "info", "prefix", "input", "error", "error-text", "hint", "suffix"] {
            assert!(at(key).is_some(), "missing {key}");
        }
        let error = at("error").unwrap_or_else(|| panic!("no error strip"));
        assert_eq!(error.role, "alert");
        assert_eq!(error.label.as_deref(), Some("A token is required"));
        assert_eq!(error.fill, k.c.danger.bg, "the strip carries the danger fill");
        assert_eq!(error.radius, k.radius.xs);
        let message = at("error-text").unwrap_or_else(|| panic!("no error text"));
        assert_eq!(message.text.as_deref(), Some("A token is required"));
        assert_eq!(message.text_color, Some(k.c.danger.fg), "the message carries the danger ink");
        let hint = at("hint").unwrap_or_else(|| panic!("no hint"));
        assert_eq!(hint.text.as_deref(), Some("Found on your account page"));
        assert_eq!(hint.text_color, Some(k.c.text_muted));
        let input = at("input").unwrap_or_else(|| panic!("no input"));
        assert!(error.rect[1] > input.rect[1], "the strip sits under the control");
    }

    #[test]
    fn a_field_reads_its_hint_and_error_and_drops_the_strip_when_cleared() {
        let mut rt = Runtime::new((), view, (W, H), Env::new(false, 1.0));
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let token = find(&tree, "token").unwrap_or_else(|| panic!("no token group"));
        assert_eq!(token["role"], "group");
        assert_eq!(token["name"], "Token");
        assert_eq!(
            token["description"],
            "A token is required. Found on your account page. From the dashboard. Stored in the keychain"
        );
        let error = find(&tree, "error").unwrap_or_else(|| panic!("no error node"));
        let states: Vec<&str> =
            error["states"].as_array().map(|s| s.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        assert!(states.contains(&"live-assertive"), "an error is announced as it appears: {states:?}");

        let mut clear = Runtime::new((), view_without_error, (W, H), Env::new(false, 1.0));
        clear.frame(0.0);
        assert!(!clear.elements().iter().any(|e| e.key.as_deref() == Some("error")), "error(None) draws no strip");
        let tree = clear.accessibility_json();
        let name = find(&tree, "name").unwrap_or_else(|| panic!("no name group"));
        assert!(name["description"].as_str().unwrap_or_default().is_empty(), "no hint, no description");
    }

    #[test]
    fn the_error_pair_and_muted_hints_clear_wcag_aa_at_96_dpi() {
        for dark in [false, true] {
            let k = Kit::win7(dark);
            let strip = contrast(k.c.danger.fg, k.c.danger.bg);
            assert!(strip >= 4.5, "dark={dark}: the error message on its strip is {strip:.2}:1");
            let hint = contrast(k.c.text_muted, k.c.bg_base);
            assert!(hint >= 4.5, "dark={dark}: a hint on the card is {hint:.2}:1");
        }
    }
}
