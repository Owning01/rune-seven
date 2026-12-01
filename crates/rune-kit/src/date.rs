//! Fechas civiles sin dependencias: validacion, aritmetica de dias y meses, y formato en espanol.
//!
//! Los dias civiles usan los algoritmos de Howard Hinnant (days_from_civil y
//! civil_from_days), con el 1 de enero de 1970 como dia 0. El dia de la semana sigue la
//! convencion de este modulo: 0 es lunes y 6 es domingo.

use std::time::{SystemTime, UNIX_EPOCH};

/// El anio minimo y el maximo que Date representa. Fuera de ahi la fecha gregoriana no
/// entra en un i32 y las conversiones recortaban el anio en silencio.
pub const MIN_YEAR: i32 = 1;
/// Ver MIN_YEAR.
pub const MAX_YEAR: i32 = 9999;

/// Una fecha del calendario gregoriano. month va de 1 a 12 y day del 1 al ultimo dia
/// de ese mes. Se construye con Date::new o Date::from_ymd.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// Dia de la semana, empezando el lunes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Weekday {
    /// Indice del dia: 0 lunes, 6 domingo.
    pub fn index(self) -> u8 {
        match self {
            Weekday::Mon => 0,
            Weekday::Tue => 1,
            Weekday::Wed => 2,
            Weekday::Thu => 3,
            Weekday::Fri => 4,
            Weekday::Sat => 5,
            Weekday::Sun => 6,
        }
    }
}

/// Un intervalo cerrado de fechas. DateRange::contains incluye ambos extremos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateRange {
    pub start: Date,
    pub end: Date,
}

impl DateRange {
    /// El intervalo entre dos fechas. Si start es posterior a end, el intervalo esta vacio.
    pub fn new(start: Date, end: Date) -> DateRange {
        DateRange { start, end }
    }

    /// Si date cae dentro del intervalo, extremos incluidos.
    pub fn contains(self, date: Date) -> bool {
        self.start <= date && date <= self.end
    }

    /// Si el intervalo no cubre ningun dia (start posterior a end).
    pub fn is_empty(self) -> bool {
        self.start > self.end
    }

    /// Cuantos dias cubre el intervalo, contando ambos extremos. Cero si esta vacio.
    pub fn len(self) -> i64 {
        if self.start > self.end {
            0
        } else {
            self.end.days_since_epoch() - self.start.days_since_epoch() + 1
        }
    }
}

impl Date {
    /// Construye una fecha, rechazando meses fuera de 1..=12 y dias que no existen en ese mes.
    pub fn new(y: i32, m: u8, d: u8) -> Option<Date> {
        if !(1..=12).contains(&m) || !(1..=Date::days_in_month(y, m)).contains(&d) {
            return None;
        }
        Some(Date { year: y, month: m, day: d })
    }

    /// Alias de Date::new, con el orden ano, mes, dia.
    pub fn from_ymd(y: i32, m: u8, d: u8) -> Option<Date> {
        Date::new(y, m, d)
    }

    /// La fecha del sistema, convertida a dias desde el 1 de enero de 1970.
    /// Leer el reloj es el contrato de esta funcion; no hay un reloj inyectado en la API.
    #[allow(clippy::disallowed_methods)]
    pub fn today() -> Date {
        let days = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_secs() / 86_400).unwrap_or(i64::MAX),
            Err(e) => -i64::try_from(e.duration().as_secs() / 86_400).unwrap_or(i64::MAX) - 1,
        };
        Date::from_days_since_epoch(days)
    }

    /// La fecha correspondiente al dia days desde el 1 de enero de 1970.
    pub fn from_days_since_epoch(days: i64) -> Date {
        civil_from_days(days)
    }

    /// Dias desde el 1 de enero de 1970 hasta esta fecha.
    pub fn days_since_epoch(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// Suma (o resta) dias, cruzando meses y anos.
    pub fn add_days(self, n: i64) -> Date {
        Date::from_days_since_epoch(self.days_since_epoch().saturating_add(n))
    }

    /// Suma (o resta) meses. Si el dia no existe en el mes destino, se recorta al ultimo dia.
    pub fn add_months(self, n: i32) -> Date {
        let total = i64::from(self.year) * 12 + i64::from(self.month.saturating_sub(1)) + i64::from(n);
        let year = total.div_euclid(12).clamp(i64::from(MIN_YEAR), i64::from(MAX_YEAR));
        let month = total.rem_euclid(12) + 1;
        let day = self.day.min(Date::days_in_month(year as i32, month as u8));
        Date { year: year as i32, month: month as u8, day }
    }

    /// El dia de la semana, con lunes = 0.
    pub fn weekday(self) -> Weekday {
        let index = self.days_since_epoch().rem_euclid(7) as u8;
        match index {
            0 => Weekday::Thu,
            1 => Weekday::Fri,
            2 => Weekday::Sat,
            3 => Weekday::Sun,
            4 => Weekday::Mon,
            5 => Weekday::Tue,
            _ => Weekday::Wed,
        }
    }

    /// El ultimo dia del mes, teniendo en cuenta anos bisiestos.
    pub fn days_in_month(y: i32, m: u8) -> u8 {
        match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if Date::is_leap(y) => 29,
            2 => 28,
            _ => 0,
        }
    }

    /// Gregoriano: divisible por 4, salvo los siglos que no son divisibles por 400.
    pub fn is_leap(y: i32) -> bool {
        y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
    }

    /// "2026-11-30", con ano de cuatro cifras.
    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Parsea "AAAA-MM-DD". Rechaza cualquier otra forma o una fecha inexistente.
    pub fn parse_iso(s: &str) -> Option<Date> {
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        if !b[..4].iter().chain(&b[5..7]).chain(&b[8..]).all(u8::is_ascii_digit) {
            return None;
        }
        let y = std::str::from_utf8(&b[..4]).ok()?.parse::<i32>().ok()?;
        let m = std::str::from_utf8(&b[5..7]).ok()?.parse::<u8>().ok()?;
        let d = std::str::from_utf8(&b[8..]).ok()?.parse::<u8>().ok()?;
        Date::new(y, m, d)
    }

    /// "30/11/2026", con dia y mes de dos cifras.
    pub fn format_es(self) -> String {
        format!("{:02}/{:02}/{:04}", self.day, self.month, self.year)
    }

    /// El mes en espanol, con inicial mayuscula. Meses fuera de 1..=12 dan cadena vacia.
    pub fn month_name_es(m: u8) -> &'static str {
        match m {
            1 => "Enero",
            2 => "Febrero",
            3 => "Marzo",
            4 => "Abril",
            5 => "Mayo",
            6 => "Junio",
            7 => "Julio",
            8 => "Agosto",
            9 => "Septiembre",
            10 => "Octubre",
            11 => "Noviembre",
            12 => "Diciembre",
            _ => "",
        }
    }

    /// El dia de la semana en espanol, con inicial mayuscula.
    pub fn weekday_name_es(w: Weekday) -> &'static str {
        match w {
            Weekday::Mon => "Lunes",
            Weekday::Tue => "Martes",
            Weekday::Wed => "Miércoles",
            Weekday::Thu => "Jueves",
            Weekday::Fri => "Viernes",
            Weekday::Sat => "Sábado",
            Weekday::Sun => "Domingo",
        }
    }
}

/// Dias desde 1970-01-01 hasta la fecha civil. Howard Hinnant, days_from_civil.
fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = i64::from(y) - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Fecha civil correspondiente a los dias desde 1970-01-01. Howard Hinnant,
/// civil_from_days. El algoritmo produce siempre un mes y un dia validos.
fn civil_from_days(days: i64) -> Date {
    // Fuera de 1..=9999 el anio no entra en i32 y el cast truncaba en silencio: la fecha
    // salia con un anio inventado. Se recorta al limite representable.
    let days = days.clamp(days_from_civil(MIN_YEAR, 1, 1), days_from_civil(MAX_YEAR, 12, 31));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += if m <= 2 { 1 } else { 0 };
    Date { year: y as i32, month: m as u8, day: d as u8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_years_follow_the_gregorian_rule() {
        assert!(!Date::is_leap(1900));
        assert!(Date::is_leap(2000));
        assert!(Date::is_leap(2024));
        assert_eq!(Date::days_in_month(1900, 2), 28);
        assert_eq!(Date::days_in_month(2000, 2), 29);
        assert_eq!(Date::days_in_month(2024, 2), 29);
        assert!(Date::new(1900, 2, 29).is_none());
        assert!(Date::new(2024, 2, 29).is_some());
    }

    #[test]
    fn adding_one_day_crosses_the_leap_day() {
        let d = Date::from_ymd(2024, 2, 29).unwrap_or_else(|| panic!("febrero 29 valido"));
        assert_eq!(d.add_days(1), Date::from_ymd(2024, 3, 1).unwrap_or_else(|| panic!("marzo 1")));
        assert_eq!(Date::from_ymd(1900, 3, 1).unwrap_or_else(|| panic!("marzo 1")).add_days(-1).iso(), "1900-02-28");
    }

    #[test]
    fn days_since_epoch_roundtrips() {
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2024, 2, 29), (2026, 11, 30), (1899, 12, 31)] {
            let date = Date::from_ymd(y, m, d).unwrap_or_else(|| panic!("fecha valida"));
            assert_eq!(date.add_days(0), date);
            assert_eq!(Date::from_days_since_epoch(date.days_since_epoch()), date);
        }
        assert_eq!(Date::from_ymd(1970, 1, 1).map_or(-1, Date::days_since_epoch), 0);
        assert_eq!(Date::from_ymd(1970, 1, 2).map_or(-1, Date::days_since_epoch), 1);
        assert_eq!(Date::from_ymd(1969, 12, 31).map_or(0, Date::days_since_epoch), -1);
    }

    #[test]
    fn adding_one_month_clips_to_the_last_day() {
        let jan = Date::from_ymd(2024, 1, 31).unwrap_or_else(|| panic!("enero 31"));
        assert_eq!(jan.add_months(1), Date::from_ymd(2024, 2, 29).unwrap_or_else(|| panic!("febrero 29")));
        assert_eq!(jan.add_months(2), Date::from_ymd(2024, 3, 31).unwrap_or_else(|| panic!("marzo 31")));
        assert_eq!(jan.add_months(13), Date::from_ymd(2025, 2, 28).unwrap_or_else(|| panic!("febrero 28")));
        assert_eq!(jan.add_months(-1), Date::from_ymd(2023, 12, 31).unwrap_or_else(|| panic!("diciembre 31")));
    }

    #[test]
    fn iso_parsing_accepts_only_real_dates() {
        let date = Date::from_ymd(2026, 11, 30).unwrap_or_else(|| panic!("fecha valida"));
        assert_eq!(date.iso(), "2026-11-30");
        assert_eq!(Date::parse_iso("2026-11-30"), Some(date));
        assert_eq!(date.format_es(), "30/11/2026");
        for bad in ["2026-2-30", "2026-02-30", "2026/11/30", "2026-11-3", "2026-11-30x", "2026-00-10", "2026-13-01", "abcd-11-30", ""] {
            assert_eq!(Date::parse_iso(bad), None, "rechaza {bad}");
        }
        assert_eq!(Date::parse_iso("2024-02-29").map(|d| d.iso()), Some("2024-02-29".to_owned()));
        assert_eq!(Date::parse_iso("1900-02-29"), None);
    }

    #[test]
    fn today_is_a_recent_date_without_pinning_it() {
        let today = Date::today();
        assert!((2000..=2100).contains(&today.year), "ano {year}", year = today.year);
        assert!(Date::new(today.year, today.month, today.day).is_some());
    }

    #[test]
    fn weekday_and_ranges() {
        let thu = Date::from_ymd(2024, 2, 1).unwrap_or_else(|| panic!("1 de febrero"));
        assert_eq!(thu.weekday(), Weekday::Thu);
        assert_eq!(Date::weekday_name_es(Weekday::Thu), "Jueves");
        assert_eq!(Date::month_name_es(11), "Noviembre");
        assert_eq!(Date::month_name_es(13), "");
        let range = DateRange::new(Date::from_ymd(2024, 2, 28).unwrap_or_else(|| panic!("28 feb")), Date::from_ymd(2024, 3, 1).unwrap_or_else(|| panic!("1 mar")));
        assert!(range.contains(thu.add_days(27)));
        assert!(!range.contains(thu));
        assert_eq!(range.len(), 3);
    }
}
