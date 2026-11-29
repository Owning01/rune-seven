//! Formatters for what a window shows: Spanish thousands, currency, bytes, percentages,
//! durations and shortened text. Every function is pure, takes no state and allocates one
//! string.
//!
//! The Spanish number style splits thousands with a point (1.234.567). [`fmt_currency`] writes
//! the decimals after a comma (12.450,50); [`fmt_bytes`] and [`fmt_percent`] keep the point
//! (13.2 MB, 84.5%).

/// `n` with its thousands split by points: `1234567` is `"1.234.567"`.
pub fn fmt_number_es(n: i64) -> String {
    let mut out = String::with_capacity(24);
    if n < 0 {
        out.push('-');
    }
    out.push_str(&grouped(&n.unsigned_abs().to_string()));
    out
}

/// `amount` with `decimals` decimals after a comma, its thousands split by points and `symbol`
/// in front: `fmt_currency(12450.5, "$", 2)` is `"$ 12.450,50"`. The sign goes before the
/// symbol (`"-$ 5,00"`); a non-finite amount prints as `"$ --"`.
pub fn fmt_currency(amount: f64, symbol: &str, decimals: usize) -> String {
    let decimals = decimals.min(6);
    let Some((units, fraction)) = scaled_parts(amount, decimals) else {
        return if symbol.is_empty() { "--".to_owned() } else { format!("{symbol} --") };
    };
    let mut out = String::with_capacity(symbol.len() + 12 + decimals);
    if amount.is_sign_negative() && (units > 0 || fraction > 0) {
        out.push('-');
    }
    if !symbol.is_empty() {
        out.push_str(symbol);
        out.push(' ');
    }
    out.push_str(&grouped(&units.to_string()));
    if decimals > 0 {
        out.push(',');
        let fraction = fraction.to_string();
        for _ in fraction.len()..decimals {
            out.push('0');
        }
        out.push_str(&fraction);
    }
    out
}

/// `bytes` in the unit that keeps the number short, with three significant digits and no
/// trailing zero: `"512 B"`, `"420 KB"`, `"13.2 MB"`. A thousand is a KB, as storage makers
/// count it.
pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let mut decimals = significant_decimals(value);
    let mut rounded = round_to(value, decimals);
    // 999.999 KB is 1 MB, and a number that rounds up to a thousand belongs to the next unit.
    while rounded >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
        decimals = significant_decimals(value);
        rounded = round_to(value, decimals);
    }
    format!("{} {}", trim_zeros(rounded, decimals), UNITS[unit])
}

/// A ratio as a percentage: `fmt_percent(0.845, 1)` is `"84.5%"`. The point splits the
/// decimals, as the settings screens show it. A non-finite ratio prints as `"--"`.
pub fn fmt_percent(ratio: f32, decimals: usize) -> String {
    let decimals = decimals.min(6);
    let value = f64::from(ratio) * 100.0;
    if !value.is_finite() {
        return "--".to_owned();
    }
    let scale = 10f64.powi(decimals as i32);
    let rounded = (value * scale).round() / scale;
    // -0.0 prints as "-0.0"; a rounded zero is a zero.
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{rounded:.decimals$}%")
}

/// A duration the way a status bar shows it: `"14 ms"`, `"2.3 s"`, `"1m 05s"`, `"2h 04m"`.
/// Below ten seconds the seconds keep one decimal; from ten up they round to whole seconds.
pub fn fmt_duration_ms(ms: u64) -> String {
    if ms < 1_000 {
        return format!("{ms} ms");
    }
    if ms < 60_000 {
        if ms < 10_000 {
            return format!("{:.1} s", ms as f64 / 1000.0);
        }
        return format!("{} s", (ms + 500) / 1000);
    }
    let seconds = ms / 1000;
    if seconds < 3_600 {
        return format!("{}m {:02}s", seconds / 60, seconds % 60);
    }
    format!("{}h {:02}m", seconds / 3_600, (seconds % 3_600) / 60)
}

/// `s` cut to at most `max_chars` characters, the last one a `…`: `"hola mundo"` at eight is
/// `"hola mu…"`. Counts characters, not bytes, and never splits one.
pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// `digits` with a point every three from the right: `"1234567"` is `"1.234.567"`.
fn grouped(digits: &str) -> String {
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(bytes.len() + bytes.len() / 3);
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(*byte as char);
    }
    out
}

/// `amount` as whole units and the fraction below them, or None when it is not a number or is
/// too large to count.
fn scaled_parts(amount: f64, decimals: usize) -> Option<(u64, u64)> {
    if !amount.is_finite() {
        return None;
    }
    let factor = 10u64.pow(decimals as u32);
    let scaled = (amount.abs() * factor as f64).round();
    if scaled >= u64::MAX as f64 {
        return None;
    }
    let scaled = scaled as u64;
    Some((scaled / factor, scaled % factor))
}

/// How many decimals keep three significant digits: two below ten, one below a hundred, none
/// above.
fn significant_decimals(value: f64) -> usize {
    if value < 10.0 {
        2
    } else if value < 100.0 {
        1
    } else {
        0
    }
}

/// `value` rounded half away from zero to `decimals` decimals.
fn round_to(value: f64, decimals: usize) -> f64 {
    let scale = 10f64.powi(decimals as i32);
    (value * scale).round() / scale
}

/// `value` with `decimals` decimals and the trailing zeros dropped: `13.20` is `"13.2"` and
/// `420.0` is `"420"`.
fn trim_zeros(value: f64, decimals: usize) -> String {
    let mut out = format!("{value:.decimals$}");
    if out.contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_by_threes() {
        assert_eq!(fmt_number_es(0), "0");
        assert_eq!(fmt_number_es(7), "7");
        assert_eq!(fmt_number_es(999), "999");
        assert_eq!(fmt_number_es(1000), "1.000");
        assert_eq!(fmt_number_es(1234567), "1.234.567");
        assert_eq!(fmt_number_es(-1234567), "-1.234.567");
        assert_eq!(fmt_number_es(1_000_000_000), "1.000.000.000");
        assert_eq!(fmt_number_es(i64::MAX), "9.223.372.036.854.775.807");
        assert_eq!(fmt_number_es(i64::MIN), "-9.223.372.036.854.775.808");
    }

    #[test]
    fn currency_puts_the_decimals_after_a_comma() {
        assert_eq!(fmt_currency(12450.5, "$", 2), "$ 12.450,50");
        assert_eq!(fmt_currency(0.0, "$", 2), "$ 0,00");
        assert_eq!(fmt_currency(5.0, "$", 0), "$ 5");
        assert_eq!(fmt_currency(-5.0, "$", 0), "-$ 5");
        assert_eq!(fmt_currency(-1234.567, "$", 2), "-$ 1.234,57");
        assert_eq!(fmt_currency(12450.5, "", 2), "12.450,50");
        assert_eq!(fmt_currency(f64::NAN, "$", 2), "$ --");
        assert_eq!(fmt_currency(f64::INFINITY, "$", 2), "$ --");
        // A rounded zero is not a negative number.
        assert_eq!(fmt_currency(-0.001, "$", 2), "$ 0,00");
    }

    #[test]
    fn bytes_pick_the_shortest_unit() {
        assert_eq!(fmt_bytes(0), "0 B");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(999), "999 B");
        assert_eq!(fmt_bytes(1000), "1 KB");
        assert_eq!(fmt_bytes(1500), "1.5 KB");
        assert_eq!(fmt_bytes(420_000), "420 KB");
        assert_eq!(fmt_bytes(13_200_000), "13.2 MB");
        assert_eq!(fmt_bytes(999_999), "1 MB");
        assert_eq!(fmt_bytes(2_500_000_000), "2.5 GB");
        assert!(fmt_bytes(u64::MAX).ends_with(" EB"), "the largest count lands in exabytes: {}", fmt_bytes(u64::MAX));
    }

    #[test]
    fn percents_keep_the_point() {
        assert_eq!(fmt_percent(0.845, 1), "84.5%");
        assert_eq!(fmt_percent(1.0, 0), "100%");
        assert_eq!(fmt_percent(0.0, 0), "0%");
        assert_eq!(fmt_percent(-0.5, 0), "-50%");
        assert_eq!(fmt_percent(-0.0, 1), "0.0%");
        assert_eq!(fmt_percent(0.333, 2), "33.30%", "the decimals asked for are kept");
        assert_eq!(fmt_percent(f32::NAN, 0), "--");
    }

    #[test]
    fn durations_read_as_a_status_bar() {
        assert_eq!(fmt_duration_ms(0), "0 ms");
        assert_eq!(fmt_duration_ms(14), "14 ms");
        assert_eq!(fmt_duration_ms(999), "999 ms");
        assert_eq!(fmt_duration_ms(2300), "2.3 s");
        assert_eq!(fmt_duration_ms(10_500), "11 s");
        assert_eq!(fmt_duration_ms(65_000), "1m 05s");
        assert_eq!(fmt_duration_ms(3_600_000), "1h 00m");
        assert_eq!(fmt_duration_ms(7_440_000), "2h 04m");
    }

    #[test]
    fn truncation_counts_characters() {
        assert_eq!(truncate_ellipsis("hola mundo", 8), "hola mu…");
        assert_eq!(truncate_ellipsis("hola", 8), "hola");
        assert_eq!(truncate_ellipsis("hola", 4), "hola");
        assert_eq!(truncate_ellipsis("hola", 1), "…");
        assert_eq!(truncate_ellipsis("hola", 0), "");
        // One character is one count, even when it is four bytes.
        assert_eq!(truncate_ellipsis("🦀🦀🦀", 2), "🦀…");
        assert_eq!(truncate_ellipsis("año nuevo", 4), "año…");
    }
}
