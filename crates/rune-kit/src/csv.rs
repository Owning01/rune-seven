//! CSV y dinero, sin UI: codificar, decodificar, separadores y centavos.
//!
//! Los campos se entrecomillan sólo cuando hace falta. Excel abre el BOM y lee los acentos.

/// Codifica filas con el separador sep. Duplica la comilla y entrecomilla lo que contenga el
/// separador, una comilla o un salto de línea.
pub fn encode(rows: &[Vec<String>], sep: char) -> String {
    let mut out = String::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for (j, field) in row.iter().enumerate() {
            if j > 0 {
                out.push(sep);
            }
            if field.contains(sep) || field.contains('"') || field.contains('\n') || field.contains('\r') {
                out.push('"');
                for c in field.chars() {
                    if c == '"' {
                        out.push('"');
                    }
                    out.push(c);
                }
                out.push('"');
            } else {
                out.push_str(field);
            }
        }
    }
    out
}

/// Decodifica texto con BOM, CRLF, comillas dobladas y saltos dentro de comillas.
/// Una línea vacía al final no añade una fila.
pub fn decode(text: &str, sep: char) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut ended = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        ended = false;
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                '\r' if chars.peek() == Some(&'\n') => {
                    chars.next();
                    field.push('\n');
                }
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut field)),
            '\n' => {
                if field.ends_with('\r') {
                    field.pop();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                ended = true;
            }
            _ => field.push(c),
        }
    }
    if !ended || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Codifica con BOM UTF-8 delante: es lo que hace que Excel abra los acentos bien.
pub fn encode_with_bom(rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = vec![0xef, 0xbb, 0xbf];
    out.extend_from_slice(encode(rows, ',').as_bytes());
    out
}

/// Cuenta comas y puntos y comas fuera de comillas; gana el más frecuente.
pub fn guess_sep(text: &str) -> char {
    let mut commas = 0usize;
    let mut semis = 0usize;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                } else {
                    quoted = false;
                }
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => commas += 1,
            ';' => semis += 1,
            _ => {}
        }
    }
    if semis > commas { ';' } else { ',' }
}

/// Centavos a texto español: 123456 da 1.234,56.
pub fn to_money(cents: i64) -> String {
    let negative = cents < 0;
    let n = cents.unsigned_abs();
    let whole = (n / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(c);
    }
    format!("{}{},{:02}", if negative { "-" } else { "" }, grouped, n % 100)
}

/// Acepta 1.234,56, 1234.56, '$ 1.234,56' y '-1.234,56'. Devuelve centavos.
pub fn parse_money(s: &str) -> Option<i64> {
    let mut sign = 1i64;
    let mut clean = String::new();
    for c in s.trim().chars() {
        match c {
            '$' | '€' | '£' | ' ' | '\u{a0}' | '\t' => {}
            '-' if clean.is_empty() && sign > 0 => sign = -1,
            '+' if clean.is_empty() => {}
            '0'..='9' | '.' | ',' => clean.push(c),
            _ => return None,
        }
    }
    if !clean.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let commas = clean.matches(',').count();
    let dots = clean.matches('.').count();
    let decimal = if commas > 0 && dots > 0 {
        if clean.rfind(',')? > clean.rfind('.')? { ',' } else { '.' }
    } else if commas > 0 {
        let tail = clean.rsplit(',').next()?;
        if commas == 1 && tail.len() == 3 { '.' } else { ',' }
    } else if dots > 0 {
        let tail = clean.rsplit('.').next()?;
        if dots == 1 && tail.len() == 3 { ',' } else { '.' }
    } else {
        clean.push('.');
        '.'
    };
    let thousands = if decimal == ',' { '.' } else { ',' };
    let mut number = String::new();
    for c in clean.chars() {
        if c == thousands {
            continue;
        }
        number.push(if c == decimal { '.' } else { c });
    }
    let (int_part, frac_part) = number.split_once('.').unwrap_or((&number, ""));
    if int_part.is_empty() || !int_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if !frac_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(sign * (value * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_accents_separators_quotes_and_newlines() {
        let rows = vec![
            vec!["Nombre".into(), "Empresa".into()],
            vec!["José Álvarez".into(), "Café, S.A.".into()],
            vec![r#"Ana "La Jefa""#.into(), "Línea 1\nLínea 2".into()],
        ];
        let text = encode(&rows, ',');
        assert!(text.contains("\"Café, S.A.\""), "{text}");
        assert_eq!(decode(&text, ','), rows);
    }

    #[test]
    fn decode_tolerates_bom_crlf_and_doubled_quotes() {
        let rows = decode("\u{feff}a;b\r\n\"x;y\";\"d\"\"e\"\r\n", ';');
        assert_eq!(rows, vec![vec!["a", "b"], vec!["x;y", "d\"e"]]);
    }

    #[test]
    fn a_semicolon_file_is_detected_and_round_trips() {
        let text = "a;b;c\n1;2;3\n";
        assert_eq!(guess_sep(text), ';');
        assert_eq!(guess_sep("a,b\n1,2\n"), ',');
        assert_eq!(guess_sep("x,y;\"a,b\";z"), ';');
        let rows = decode(text, guess_sep(text));
        assert_eq!(encode(&rows, ';'), "a;b;c\n1;2;3");
    }

    #[test]
    fn bom_prefixed_bytes_open_in_excel() {
        let bytes = encode_with_bom(&[vec!["Á".into(), "ñ".into()]]);
        assert_eq!(&bytes[..3], &[0xef, 0xbb, 0xbf]);
        assert_eq!(decode(&String::from_utf8(bytes).unwrap_or_default(), ','), vec![vec!["Á", "ñ"]]);
    }

    #[test]
    fn money_parses_every_form_and_rejects_garbage() {
        assert_eq!(parse_money("1.234,56"), Some(123456));
        assert_eq!(parse_money("1234.56"), Some(123456));
        assert_eq!(parse_money("$ 1.234,56"), Some(123456));
        assert_eq!(parse_money("-1.234,56"), Some(-123456));
        assert_eq!(parse_money("€ 12"), Some(1200));
        for bad in ["", "abc", "1.2.3.4x", "1;2", "12-3"] {
            assert_eq!(parse_money(bad), None, "{bad:?} debería fallar");
        }
    }

    #[test]
    fn money_formats_negatives_with_grouped_thousands() {
        assert_eq!(to_money(123456), "1.234,56");
        assert_eq!(to_money(-123456), "-1.234,56");
        assert_eq!(to_money(5), "0,05");
        assert_eq!(to_money(0), "0,00");
    }
}
