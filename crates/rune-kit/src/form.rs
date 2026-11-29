//! FormSection: a titled form with label/control rows, per-field error messages from
//! [`FormErrors`] and an action bar at the foot.
//!
//! ```ignore
//! FormSection::new("Printer")
//!     .description("Where jobs are sent.")
//!     .field("Name", "name", TextField::new("Name", &name).build(&k))
//!     .field("Port", "port", TextField::new("Port", &port).build(&k))
//!     .errors(&errors)
//!     .action(Button::new("Save").build(&k))
//!     .build(&k)
//! ```

use rune::{El, col, row, text};

use crate::app_logic::FormErrors;
use crate::{Divider, Kit};

enum Row {
    Field { label: String, field: Option<String>, control: El },
    Custom(El),
}

/// A group of form rows. Each row puts its label over a fixed 140 pt gutter and its control in
/// the rest, with the field's error message under the control when [`FormErrors`] holds one.
pub struct FormSection {
    title: Option<String>,
    description: Option<String>,
    rows: Vec<Row>,
    errors: FormErrors,
    actions: Vec<El>,
    label_width: f32,
}

impl FormSection {
    /// A section with a heading.
    pub fn new(title: impl Into<String>) -> FormSection {
        FormSection {
            title: Some(title.into()),
            description: None,
            rows: Vec::new(),
            errors: FormErrors::new(),
            actions: Vec::new(),
            label_width: 140.0,
        }
    }

    /// A quiet line under the heading saying what the section is for.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }

    /// A label and its control, without an error slot.
    pub fn row(mut self, label: impl Into<String>, control: El) -> Self {
        self.rows.push(Row::Field { label: label.into(), field: None, control });
        self
    }

    /// A label, its control and the error slot that reads `field` from [`Self::errors`].
    pub fn field(mut self, label: impl Into<String>, field: impl Into<String>, control: El) -> Self {
        self.rows.push(Row::Field { label: label.into(), field: Some(field.into()), control });
        self
    }

    /// Anything else in the body, across its full width: a hint, a divider, a group of checks.
    pub fn child(mut self, e: El) -> Self {
        self.rows.push(Row::Custom(e));
        self
    }

    /// The errors the fields show. Call it after the validation that fills them.
    pub fn errors(mut self, errors: &FormErrors) -> Self {
        self.errors = errors.clone();
        self
    }

    /// A button in the action bar at the foot.
    pub fn action(mut self, e: El) -> Self {
        self.actions.push(e);
        self
    }

    /// The width of the label gutter (default 140 pt).
    pub fn label_width(mut self, w: f32) -> Self {
        self.label_width = if w.is_finite() && w > 0.0 { w } else { 140.0 };
        self
    }

    pub fn build(self, k: &Kit) -> El {
        let c = &k.c;
        let mut section = col().key("form-section").role("group").w_full().gap(16.0);
        if let Some(title) = &self.title {
            section = section.label(title.clone());
        }
        if self.title.is_some() || self.description.is_some() {
            let mut header = col().key("form-header").w_full().gap(4.0);
            if let Some(t) = self.title {
                header = header.child(text(t).key("form-title").font(k.ty.ui_medium).color(c.text_base));
            }
            if let Some(d) = self.description {
                header = header.child(text(d).key("form-description").font(k.ty.small).color(c.text_muted).wrap());
            }
            section = section.child(header);
        }
        let mut body = col().key("form-rows").w_full().gap(12.0);
        for (i, item) in self.rows.into_iter().enumerate() {
            match item {
                Row::Custom(e) => body = body.child(e),
                Row::Field { label, field, control } => {
                    let error = field.as_deref().and_then(|f| self.errors.get(f)).map(str::to_owned);
                    let described = error.clone().unwrap_or_default();
                    let mut line = row()
                        .key(format!("form-row-{i}"))
                        .role("group")
                        .label(label.clone())
                        .description(described)
                        .w_full()
                        .gap(12.0)
                        .items_start()
                        .child(
                            text(label)
                                .key(format!("form-label-{i}"))
                                .w(self.label_width)
                                .pt(4.0)
                                .font(k.ty.ui)
                                .color(c.text_muted)
                                .truncate(),
                        );
                    let mut cell = col().key(format!("form-control-{i}")).grow(1.0).min_w(0.0).gap(4.0).child(control);
                    if let (Some(field), Some(message)) = (field, error) {
                        cell = cell.child(
                            text(message)
                                .key(format!("form-error-{field}"))
                                .font(k.ty.small)
                                .color(c.danger.fg)
                                .wrap(),
                        );
                    }
                    line = line.child(cell);
                    body = body.child(line);
                }
            }
        }
        section = section.child(body);
        if !self.actions.is_empty() {
            section = section.child(
                col()
                    .key("form-footer")
                    .w_full()
                    .gap(12.0)
                    .child(Divider::horizontal().build(k))
                    .child(row().key("form-actions").w_full().gap(8.0).justify_end().children(self.actions)),
            );
        }
        section
    }
}

impl Default for FormSection {
    fn default() -> Self {
        Self::new("")
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, TextEdit, col, el};

    use super::*;
    use crate::{Button, TextField};

    const W: f32 = 640.0;
    const H: f32 = 480.0;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(false);
        let name = TextEdit::new("Office printer");
        let port = TextEdit::new("nine");
        let mut errors = FormErrors::new();
        errors.require_number("port", "nine", "Enter a port number");
        let section = FormSection::new("Printer")
            .description("Where the job goes.")
            .field("Name", "name", TextField::new("Name", &name).build(&k).key("f-name"))
            .field("Port", "port", TextField::new("Port", &port).build(&k).key("f-port"))
            .row("Driver", el().key("f-driver").size(120.0, 24.0))
            .errors(&errors)
            .action(Button::new("Save").build(&k).key("f-save"))
            .build(&k);
        col().items_start().child(section)
    }

    #[test]
    fn a_form_section_lays_out_labels_controls_and_errors() {
        let mut rt = Runtime::new((), view, (W, H), Env { system_dark: false, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        for key in
            ["form-section", "form-header", "form-title", "form-description", "form-rows", "form-label-0", "f-name", "form-error-port", "form-footer", "form-actions", "f-save"]
        {
            assert!(at(key).is_some(), "missing {key}");
        }
        assert!(at("form-error-name").is_none(), "a valid field shows no message");
        let error = at("form-error-port").unwrap_or_else(|| panic!("no port error"));
        assert_eq!(error.text.as_deref(), Some("Enter a port number"));
        let label = at("form-label-0").unwrap_or_else(|| panic!("no label"));
        let control = at("f-name").unwrap_or_else(|| panic!("no control"));
        assert_eq!(label.rect[2], 140.0);
        assert_eq!(control.rect[0], label.rect[0] + 140.0 + 12.0, "the control follows the gutter");
        let row = at("form-row-1").unwrap_or_else(|| panic!("no row"));
        assert_eq!(row.role, "group");
        assert_eq!(row.label.as_deref(), Some("Port"));
        assert!(row.rect[3] > 30.0, "the error line makes the row taller");
        let actions = at("form-actions").unwrap_or_else(|| panic!("no actions"));
        let save = at("f-save").unwrap_or_else(|| panic!("no save"));
        assert!((save.rect[0] + save.rect[2] - (actions.rect[0] + actions.rect[2])).abs() < 0.01);
    }

    fn minimal_view(_: &(), _: &mut Cx<()>) -> El {
        let k = Kit::win7(true);
        col().items_start().child(FormSection::new("Bare").build(&k))
    }

    #[test]
    fn a_form_section_without_actions_or_fields_still_draws_its_heading() {
        let mut rt = Runtime::new((), minimal_view, (W, H), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let els = rt.elements();
        let at = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key));
        assert_eq!(at("form-title").and_then(|e| e.text.clone()).as_deref(), Some("Bare"));
        assert!(at("form-footer").is_none());
        assert!(at("form-description").is_none());
        assert!(at("form-rows").is_some_and(|e| e.rect[3] <= 1.0), "an empty body takes no room");
    }
}
