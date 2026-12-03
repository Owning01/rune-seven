//! Nombres de archivo. Sin FFI, para poder probarlos sin provocar un crash.

/// La fecha UTC de un dump, con resolución de segundos.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Stamp {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

impl Stamp {
    /// Convierte segundos desde el epoch de Unix a una fecha UTC.
    pub(crate) fn from_unix(secs: u64) -> Stamp {
        let days = (secs / 86_400) as i64;
        let remaining = secs % 86_400;
        let (year, month, day) = civil_from_days(days);
        Stamp {
            year,
            month,
            day,
            hour: (remaining / 3_600) as u32,
            minute: (remaining % 3_600 / 60) as u32,
            second: (remaining % 60) as u32,
        }
    }

    /// `20261203T153045Z`.
    pub(crate) fn text(self) -> String {
        format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Saca del nombre de la app todo lo que Windows no acepta en un nombre de archivo.
pub(crate) fn sanitize_app(app: &str) -> String {
    let cleaned: String = app
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed.chars().all(|ch| ch == '_') {
        "app".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// `app-1234-20261203T153045Z.dmp`.
pub(crate) fn dump_name(app: &str, pid: u32, stamp: Stamp) -> String {
    format!("{}-{pid}-{}.dmp", sanitize_app(app), stamp.text())
}

/// `app-1234-20261203T153045Z.panic.txt`.
pub(crate) fn panic_name(app: &str, pid: u32, stamp: Stamp) -> String {
    format!("{}-{pid}-{}.panic.txt", sanitize_app(app), stamp.text())
}

/// Días desde 1970-01-01 a año/mes/día del calendario gregoriano (algoritmo de Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Stamp {
        Stamp {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    #[test]
    fn epoch_is_1970_01_01() {
        assert_eq!(Stamp::from_unix(0), stamp(1970, 1, 1, 0, 0, 0));
        assert_eq!(Stamp::from_unix(0).text(), "19700101T000000Z");
    }

    #[test]
    fn known_dates_are_utc() {
        assert_eq!(Stamp::from_unix(1_767_225_600), stamp(2026, 1, 1, 0, 0, 0));
        assert_eq!(Stamp::from_unix(1_709_164_800), stamp(2024, 2, 29, 0, 0, 0));
        assert_eq!(
            Stamp::from_unix(1_767_270_896),
            stamp(2026, 1, 1, 12, 34, 56)
        );
    }

    #[test]
    fn dump_name_has_app_pid_timestamp_and_extension() {
        let name = dump_name("mi-app", 4321, stamp(2026, 12, 3, 15, 30, 45));
        assert_eq!(name, "mi-app-4321-20261203T153045Z.dmp");
        assert!(name.contains("-4321-"));
        assert!(name.ends_with(".dmp"));
        assert_eq!(
            std::path::Path::new(&name).extension(),
            Some(std::ffi::OsStr::new("dmp"))
        );
    }

    #[test]
    fn panic_name_is_text_not_a_dump() {
        let name = panic_name("mi-app", 4321, stamp(2026, 12, 3, 15, 30, 45));
        assert_eq!(name, "mi-app-4321-20261203T153045Z.panic.txt");
        assert!(name.ends_with(".txt"));
        assert!(!name.ends_with(".dmp"));
    }

    #[test]
    fn separators_and_reserved_characters_become_underscores() {
        assert_eq!(sanitize_app("mi/app v2"), "mi_app_v2");
        assert_eq!(sanitize_app("a\\b:c*d?e\"f<g>h|i"), "a_b_c_d_e_f_g_h_i");
        assert_eq!(sanitize_app("Mi Ápp"), "Mi_Ápp");
    }

    #[test]
    fn empty_or_dot_only_names_fall_back_to_app() {
        assert_eq!(sanitize_app(""), "app");
        assert_eq!(sanitize_app("..."), "app");
        assert_eq!(sanitize_app("  "), "app");
        assert_eq!(
            dump_name("", 7, stamp(2026, 1, 1, 0, 0, 0)),
            "app-7-20260101T000000Z.dmp"
        );
    }
}
