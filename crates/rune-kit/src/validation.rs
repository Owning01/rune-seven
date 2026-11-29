//! Field validation for forms: small [`Rule`]s that compose into a [`FieldValidator`], and a
//! [`FormValidator`] that checks a whole form and returns one message per failing field, in
//! field-name order, ready for a `FormSection`.
//!
//! Rules skip an empty value unless they are [`required`]: an optional field stays quiet until
//! the user fills it in, and a required one reports the moment it is blank.
//!
//! A form is built by chaining [`FormValidator::required`] and [`FormValidator::rule`], one
//! entry per field, and checked with [`FormValidator::validate_pairs`] or
//! [`FormValidator::validate`]. The returned map holds one message per failing field, keyed by
//! the same name the screen gave that field.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// A test over a field's text, with the message to show when it fails. Build rules with
/// [`required`], [`min_len`], [`max_len`], [`numeric`], [`in_range`], [`email_like`] or
/// [`custom`].
#[derive(Clone)]
pub struct Rule {
    test: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    message: String,
    /// An empty value passes every rule but a required one.
    empty_ok: bool,
}

impl Rule {
    /// The same rule, run on an empty value too. Rules skip empty values by default so an
    /// optional field does not report before it is filled in.
    pub fn when_empty(mut self) -> Rule {
        self.empty_ok = false;
        self
    }

    /// The message shown when the rule fails.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Whether `value` passes the rule.
    pub fn allows(&self, value: &str) -> bool {
        if self.empty_ok && value.trim().is_empty() {
            return true;
        }
        (self.test)(value)
    }
}

impl fmt::Debug for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rule").field("message", &self.message).field("empty_ok", &self.empty_ok).finish()
    }
}

/// The value must not be blank. This is the one rule that fails on an empty value, so it
/// reports first when it is added first.
pub fn required(message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(|value: &str| !value.trim().is_empty()), message: message.into(), empty_ok: false }
}

/// The value must hold at least `chars` characters, counted as characters and not bytes.
pub fn min_len(chars: usize, message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(move |value: &str| value.chars().count() >= chars), message: message.into(), empty_ok: true }
}

/// The value must hold at most `chars` characters, counted as characters and not bytes.
pub fn max_len(chars: usize, message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(move |value: &str| value.chars().count() <= chars), message: message.into(), empty_ok: true }
}

/// The value must be a plain number: digits with an optional sign and at most one `.` or `,`,
/// with no thousands separators ("12", "-3", "12,50").
pub fn numeric(message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(|value: &str| is_numeric(value)), message: message.into(), empty_ok: true }
}

/// The value must be a number from `min` to `max`, both ends included. The bounds may come in
/// either order; the decimals take `.` or `,`, as [`numeric`].
pub fn in_range(min: f64, max: f64, message: impl Into<String>) -> Rule {
    let (low, high) = if min <= max { (min, max) } else { (max, min) };
    let test = move |value: &str| {
        is_numeric(value) && parse_number(value).is_some_and(|number| number >= low && number <= high)
    };
    Rule { test: Arc::new(test), message: message.into(), empty_ok: true }
}

/// The value must look like an email address: one `@`, something before it, and a domain with a
/// dot and a two-letter-or-longer last part. It is a form check, not a delivery check.
pub fn email_like(message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(|value: &str| looks_like_email(value)), message: message.into(), empty_ok: true }
}

/// Any test of your own. It skips an empty value like the other optional rules; add
/// [`Rule::when_empty`] to run it anyway.
pub fn custom(test: impl Fn(&str) -> bool + Send + Sync + 'static, message: impl Into<String>) -> Rule {
    Rule { test: Arc::new(test), message: message.into(), empty_ok: true }
}

/// The rules of one field, checked in the order they were added. The first failing rule's
/// message is the one [`FieldValidator::check`] returns.
#[derive(Clone, Debug, Default)]
pub struct FieldValidator {
    rules: Vec<Rule>,
}

impl FieldValidator {
    /// A field with no rules, which accepts anything.
    pub fn new() -> FieldValidator {
        FieldValidator { rules: Vec::new() }
    }

    /// A field with one more rule.
    pub fn rule(mut self, rule: Rule) -> FieldValidator {
        self.rules.push(rule);
        self
    }

    /// Adds [`required`].
    pub fn required(self, message: impl Into<String>) -> FieldValidator {
        self.rule(required(message))
    }

    /// Adds [`min_len`].
    pub fn min_len(self, chars: usize, message: impl Into<String>) -> FieldValidator {
        self.rule(min_len(chars, message))
    }

    /// Adds [`max_len`].
    pub fn max_len(self, chars: usize, message: impl Into<String>) -> FieldValidator {
        self.rule(max_len(chars, message))
    }

    /// Adds [`numeric`].
    pub fn numeric(self, message: impl Into<String>) -> FieldValidator {
        self.rule(numeric(message))
    }

    /// Adds [`in_range`].
    pub fn in_range(self, min: f64, max: f64, message: impl Into<String>) -> FieldValidator {
        self.rule(in_range(min, max, message))
    }

    /// Adds [`email_like`].
    pub fn email_like(self, message: impl Into<String>) -> FieldValidator {
        self.rule(email_like(message))
    }

    /// The rules in the order they run.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// Whether `value` passes every rule.
    pub fn is_valid(&self, value: &str) -> bool {
        self.check(value).is_none()
    }

    /// The first message `value` earns, or None when it passes.
    pub fn check(&self, value: &str) -> Option<String> {
        self.rules.iter().find(|rule| !rule.allows(value)).map(|rule| rule.message.clone())
    }

    /// Every message `value` earns, in rule order.
    pub fn check_all(&self, value: &str) -> Vec<String> {
        self.rules.iter().filter(|rule| !rule.allows(value)).map(|rule| rule.message().to_owned()).collect()
    }
}

/// A form's fields and their rules. [`FormValidator::validate`] returns one message per failing
/// field, keyed by field name, which is what a `FormSection` shows under each control.
#[derive(Clone, Debug, Default)]
pub struct FormValidator {
    fields: BTreeMap<String, FieldValidator>,
}

impl FormValidator {
    /// A form with no fields.
    pub fn new() -> FormValidator {
        FormValidator { fields: BTreeMap::new() }
    }

    /// Registers `validator` for `name`, replacing an earlier one.
    pub fn field(mut self, name: impl Into<String>, validator: FieldValidator) -> FormValidator {
        self.fields.insert(name.into(), validator);
        self
    }

    /// Adds one rule to `name`, creating the field's validator when it is new.
    pub fn rule(mut self, name: impl Into<String>, rule: Rule) -> FormValidator {
        self.fields.entry(name.into()).or_default().rules.push(rule);
        self
    }

    /// Adds [`required`] to `name`.
    pub fn required(self, name: impl Into<String>, message: impl Into<String>) -> FormValidator {
        self.rule(name, required(message))
    }

    /// The fields and their rules, by name.
    pub fn fields(&self) -> &BTreeMap<String, FieldValidator> {
        &self.fields
    }

    /// One message per failing field, in field-name order. A field missing from `values` is
    /// checked as empty, so a required one still reports; fields without rules never do.
    pub fn validate(&self, values: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut errors = BTreeMap::new();
        for (name, validator) in &self.fields {
            let value = values.get(name).map(String::as_str).unwrap_or("");
            if let Some(message) = validator.check(value) {
                errors.insert(name.clone(), message);
            }
        }
        errors
    }

    /// [`FormValidator::validate`] over the pairs of a form, so a screen does not build a map
    /// first.
    pub fn validate_pairs<'a, I>(&self, values: I) -> BTreeMap<String, String>
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let values: BTreeMap<&str, &str> = values.into_iter().collect();
        let mut errors = BTreeMap::new();
        for (name, validator) in &self.fields {
            let value = values.get(name.as_str()).copied().unwrap_or("");
            if let Some(message) = validator.check(value) {
                errors.insert(name.clone(), message);
            }
        }
        errors
    }

    /// Whether every field passes.
    pub fn is_valid(&self, values: &BTreeMap<String, String>) -> bool {
        self.validate(values).is_empty()
    }
}

/// A sign and then digits, with at most one `.` or `,` that is not at either end.
fn is_numeric(value: &str) -> bool {
    let value = strip_sign(value.trim());
    if value.is_empty() {
        return false;
    }
    let mut separators = 0;
    let mut digits = 0;
    for c in value.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' | ',' => {
                separators += 1;
                if separators > 1 {
                    return false;
                }
            }
            _ => return false,
        }
    }
    digits > 0 && !value.ends_with('.') && !value.ends_with(',')
}

/// The digits of a number without its sign.
fn strip_sign(value: &str) -> &str {
    value.strip_prefix('-').or_else(|| value.strip_prefix('+')).unwrap_or(value)
}

/// The number in a field: a point or a comma splits the decimals, and no thousands separators
/// are read.
fn parse_number(value: &str) -> Option<f64> {
    let value = value.trim();
    let (negative, digits) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    };
    let digits = if digits.contains(',') && !digits.contains('.') { digits.replace(',', ".") } else { digits.to_owned() };
    let number = digits.parse::<f64>().ok()?;
    Some(if negative { -number } else { number })
}

/// One at sign, a local part, and a domain with a dot and a last part of two or more
/// characters.
fn looks_like_email(value: &str) -> bool {
    let value = value.trim();
    if value.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = value.rsplit_once('@') else {
        return false;
    };
    if local.is_empty() || local.contains('@') || domain.is_empty() {
        return false;
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return false;
    }
    domain.contains('.') && domain.rsplit('.').next().is_some_and(|last| last.chars().count() >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_reports_only_a_blank_value() {
        let field = FieldValidator::new().required("Write a name.");
        assert_eq!(field.check("   "), Some("Write a name.".to_owned()));
        assert_eq!(field.check(""), Some("Write a name.".to_owned()));
        assert_eq!(field.check("Ana"), None);
        assert!(field.is_valid("Ana"));
    }

    #[test]
    fn optional_rules_skip_an_empty_value() {
        let field = FieldValidator::new().required("Required.").min_len(3, "Too short.").numeric("Digits only.");
        assert_eq!(field.check(""), Some("Required.".to_owned()));
        assert_eq!(field.check("123"), None);
        assert_eq!(field.check("abc"), Some("Digits only.".to_owned()));

        let optional = FieldValidator::new().min_len(6, "Too short.").numeric("Digits only.");
        assert_eq!(optional.check(""), None);
        assert_eq!(optional.check("12"), Some("Too short.".to_owned()));
        // The first failing rule is the message, so a short non-number reports the length.
        assert_eq!(optional.check("abc"), Some("Too short.".to_owned()));
        assert_eq!(optional.check("abcdef"), Some("Digits only.".to_owned()));
    }

    #[test]
    fn numbers_take_a_point_or_a_comma() {
        let range = in_range(1.0, 65535.0, "Out of range.");
        for good in ["1", "65535", "80.5", "80,5", " 9100 "] {
            assert!(range.allows(good), "{good} is in range");
        }
        for bad in ["0", "65536", "abc", "12.4.5", "1e3", "-1", "12,"] {
            assert!(!range.allows(bad), "{bad} is out of range");
        }
        assert!(numeric("Write digits.").allows("1234"));
        assert!(!numeric("Write digits.").allows("12a"));
        // The bounds may come in either order.
        assert!(in_range(10.0, 1.0, "Out of range.").allows("5"));
    }

    #[test]
    fn lengths_count_characters() {
        let rule = min_len(3, "Too short.");
        assert!(rule.allows("año"));
        assert!(!rule.allows("ñ"));
        assert!(max_len(2, "Too long.").allows("🦀🦀"));
        assert!(!max_len(2, "Too long.").allows("🦀🦀🦀"));
    }

    #[test]
    fn emails_need_one_at_and_a_dotted_domain() {
        let rule = email_like("Write an email.");
        for good in ["ana@example.com", "ana.perez@correo.com.ar", "a@b.co"] {
            assert!(rule.allows(good), "{good} looks like an email");
        }
        for bad in ["ana", "ana@", "@example.com", "ana@example", "ana@@example.com", "ana @example.com", "ana@.com", "ana@example..com", "ana@example.c"] {
            assert!(!rule.allows(bad), "{bad} does not");
        }
        assert!(rule.allows(""), "an optional field stays quiet");
    }

    #[test]
    fn a_rule_can_run_on_an_empty_value() {
        let rule = in_range(1.0, 10.0, "Out of range.").when_empty();
        assert!(!rule.allows(""));
        assert!(rule.allows("5"));
        assert_eq!(rule.message(), "Out of range.");
    }

    #[test]
    fn custom_takes_any_test() {
        let forbidden = "admin".to_owned();
        let rule = custom(move |value: &str| value != forbidden, "That name is taken.");
        assert!(rule.allows("ana"));
        assert!(!rule.allows("admin"));
        assert!(rule.allows(""));
    }

    #[test]
    fn check_all_lists_every_message_in_order() {
        let field = FieldValidator::new().min_len(6, "Too short.").email_like("Write an email.");
        assert_eq!(field.check_all("ana"), ["Too short.", "Write an email."]);
        assert_eq!(field.check_all("ana@example.com"), Vec::<String>::new());
        assert_eq!(field.rules().len(), 2);
    }

    #[test]
    fn form_reports_failing_fields_in_order() {
        let form = FormValidator::new()
            .required("name", "Write a name.")
            .rule("email", email_like("Write an email."))
            .rule("port", in_range(1.0, 65535.0, "Use a port from 1 to 65535."));

        let errors = form.validate_pairs([("name", ""), ("email", "ana@"), ("port", "70000")]);
        assert_eq!(errors.keys().map(String::as_str).collect::<Vec<_>>(), ["email", "name", "port"]);
        assert_eq!(errors["email"], "Write an email.");
        assert_eq!(errors["name"], "Write a name.");
        assert_eq!(errors["port"], "Use a port from 1 to 65535.");

        let errors = form.validate_pairs([("name", "Ana"), ("email", "ana@example.com"), ("port", "9100")]);
        assert!(errors.is_empty());
        let values = BTreeMap::from([
            ("name".to_owned(), "Ana".to_owned()),
            ("email".to_owned(), "ana@example.com".to_owned()),
            ("port".to_owned(), "9100".to_owned()),
        ]);
        assert!(form.is_valid(&values));

        // A field the values do not mention is checked as empty.
        let missing = form.validate_pairs([("email", "ana@example.com")]);
        assert_eq!(missing.get("name").map(String::as_str), Some("Write a name."));
        assert_eq!(missing.len(), 1);
    }

    #[test]
    fn form_keeps_one_validator_per_field() {
        let form = FormValidator::new()
            .field("job", FieldValidator::new().required("Write the job."))
            .rule("job", max_len(5, "Five characters at most."));
        let values = BTreeMap::from([("job".to_owned(), "reparacion".to_owned())]);
        assert_eq!(form.validate(&values)["job"], "Five characters at most.");
        assert_eq!(form.fields().len(), 1);
        assert_eq!(form.fields()["job"].rules().len(), 2);
    }
}
