//! Textos de la interfaz y deteccion de idioma, sin dependencias ni archivos en runtime.
//!
//! El catalogo de fabrica vive en este archivo. Catalog guarda los textos del
//! usuario por separado: al cambiar de idioma con set_lang, los overrides siguen
//! vigentes porque no se mezclan con la tabla de fabrica.

use std::collections::BTreeMap;

/// Idioma de la interfaz.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Lang {
    /// Espanol.
    #[default]
    Es,
    /// Ingles.
    En,
}

// Las dos tablas tienen las mismas claves y en el mismo orden. get busca en la
// del idioma activo y devuelve la clave textual si no la encuentra.
const ES: &[(&str, &str)] = &[
    ("app.save", "Guardar"),
    ("app.cancel", "Cancelar"),
    ("app.delete", "Eliminar"),
    ("app.search", "Buscar"),
    ("app.retry", "Reintentar"),
    ("app.close", "Cerrar"),
    ("app.open", "Abrir"),
    ("app.new", "Nuevo"),
    ("app.edit", "Editar"),
    ("app.ok", "Aceptar"),
    ("app.back", "Volver"),
    ("app.next", "Siguiente"),
    ("app.previous", "Anterior"),
    ("app.loading", "Cargando"),
    ("form.required", "Este campo es obligatorio"),
    ("form.invalid", "El valor no es válido"),
    ("form.invalid_email", "Introduce un correo válido"),
    ("form.password_mismatch", "Las contraseñas no coinciden"),
    ("form.saved", "Cambios guardados"),
    ("form.unsaved", "Hay cambios sin guardar"),
    ("table.empty", "No hay datos"),
    ("table.rows", "Elementos"),
    ("table.rows.one", "{n} elemento"),
    ("table.rows.other", "{n} elementos"),
    ("table.selected.one", "{n} fila seleccionada"),
    ("table.selected.other", "{n} filas seleccionadas"),
    ("table.loading", "Cargando datos"),
    ("theme.light", "Claro"),
    ("theme.dark", "Oscuro"),
    ("theme.system", "Según el sistema"),
    ("error.io", "Error de E/S"),
    ("error.corrupt", "El archivo está dañado"),
    ("error.not_found", "No se encontro el archivo"),
    ("error.permission", "Permiso denegado"),
    ("error.network", "Error de red"),
    ("error.unknown", "Error desconocido"),
    ("confirm.delete", "¿Eliminar este elemento?"),
    ("confirm.discard", "¿Descartar los cambios sin guardar?"),
    ("confirm.yes", "Sí, eliminar"),
    ("confirm.no", "No, cancelar"),
    ("update.available", "Hay una actualización disponible"),
    ("update.downloading", "Descargando actualización"),
    ("update.failed", "No se pudo actualizar"),
    ("update.restart", "Reiniciar para aplicar"),
    ("license.expired", "La licencia venció"),
    ("license.wrong_machine", "Esta licencia es para otro equipo"),
    ("license.invalid", "Licencia no válida"),
    ("common.yes", "Sí"),
    ("common.no", "No"),
];

const EN: &[(&str, &str)] = &[
    ("app.save", "Save"),
    ("app.cancel", "Cancel"),
    ("app.delete", "Delete"),
    ("app.search", "Search"),
    ("app.retry", "Retry"),
    ("app.close", "Close"),
    ("app.open", "Open"),
    ("app.new", "New"),
    ("app.edit", "Edit"),
    ("app.ok", "OK"),
    ("app.back", "Back"),
    ("app.next", "Next"),
    ("app.previous", "Previous"),
    ("app.loading", "Loading"),
    ("form.required", "This field is required"),
    ("form.invalid", "The value is invalid"),
    ("form.invalid_email", "Enter a valid email address"),
    ("form.password_mismatch", "Passwords do not match"),
    ("form.saved", "Changes saved"),
    ("form.unsaved", "There are unsaved changes"),
    ("table.empty", "No data"),
    ("table.rows", "Items"),
    ("table.rows.one", "{n} item"),
    ("table.rows.other", "{n} items"),
    ("table.selected.one", "{n} row selected"),
    ("table.selected.other", "{n} rows selected"),
    ("table.loading", "Loading data"),
    ("theme.light", "Light"),
    ("theme.dark", "Dark"),
    ("theme.system", "System"),
    ("error.io", "I/O error"),
    ("error.corrupt", "The file is corrupt"),
    ("error.not_found", "File not found"),
    ("error.permission", "Permission denied"),
    ("error.network", "Network error"),
    ("error.unknown", "Unknown error"),
    ("confirm.delete", "Delete this item?"),
    ("confirm.discard", "Discard unsaved changes?"),
    ("confirm.yes", "Yes, delete"),
    ("confirm.no", "No, cancel"),
    ("update.available", "An update is available"),
    ("update.downloading", "Downloading update"),
    ("update.failed", "Update failed"),
    ("update.restart", "Restart to apply"),
    ("license.expired", "The license has expired"),
    ("license.wrong_machine", "This license is for another machine"),
    ("license.invalid", "Invalid license"),
    ("common.yes", "Yes"),
    ("common.no", "No"),
];

/// Textos de un idioma, con overrides del usuario opcionales.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    lang: Lang,
    overrides: BTreeMap<String, String>,
}

impl Catalog {
    /// Crea un catalogo con los textos de fabrica del idioma dado.
    pub fn new(lang: Lang) -> Catalog {
        Catalog { lang, overrides: BTreeMap::new() }
    }

    /// Devuelve el texto del override, el de fabrica o la propia clave, en ese orden.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(text) = self.overrides.get(key) {
            return text.as_str();
        }
        let table = match self.lang {
            Lang::Es => ES,
            Lang::En => EN,
        };
        for (k, text) in table {
            if *k == key {
                return text;
            }
        }
        key
    }

    /// Anade o reemplaza un texto del usuario. Afecta a los dos idiomas.
    pub fn set(&mut self, key: &str, text: &str) {
        self.overrides.insert(key.to_owned(), text.to_owned());
    }

    /// Idioma activo.
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Cambia el idioma sin borrar los overrides del usuario.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }
}

/// Un marcador y su valor, para t: Var("name", "Ana").
pub struct Var<'a>(pub &'a str, pub &'a str);

/// Traduce key y reemplaza cada marcador {name} por el valor de vars.
/// Los marcadores sin valor y los textos sin cerrar quedan como estan.
pub fn t(cat: &Catalog, key: &str, vars: &[Var<'_>]) -> String {
    let text = cat.get(key);
    if vars.is_empty() || !text.contains('{') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match vars.iter().find(|v| v.0 == name) {
                    Some(v) => out.push_str(v.1),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                out.push_str(after);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Traduce la clave singular (n == 1) o la plural. Ambas pueden llevar {n}.
/// Solo hay dos formas: no se tratan las formas raras del ingles.
pub fn plural(cat: &Catalog, one: &str, other: &str, n: i64) -> String {
    let key = if n == 1 { one } else { other };
    let count = n.to_string();
    t(cat, key, &[Var("n", &count)])
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "C" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Decide segun el idioma de la interfaz de Windows y despues segun el locale.
/// 0x040A es es-ES; los demas locales espanoles comparten el idioma primario 0x0A.
fn detect_from(ui_lang: Option<u16>, locale: Option<&str>) -> Lang {
    if let Some(lang_id) = ui_lang
        && lang_id & 0x03ff == 0x000a
    {
        return Lang::Es;
    }
    if let Some(loc) = locale
        && loc.get(..2).is_some_and(|prefix| prefix.eq_ignore_ascii_case("es"))
    {
        return Lang::Es;
    }
    Lang::En
}

/// Detecta el idioma del equipo. Nunca falla: sin senales devuelve Lang::En.
pub fn detect() -> Lang {
    #[cfg(windows)]
    // SAFETY: la funcion de kernel32 no toma punteros y no tiene precondiciones.
    let ui_lang = Some(unsafe { GetUserDefaultUILanguage() });
    #[cfg(not(windows))]
    let ui_lang = None;

    let locale = ["LANG", "LC_ALL", "LC_MESSAGES", "LANGUAGE"]
        .iter()
        .find_map(|name| std::env::var_os(name).and_then(|value| value.into_string().ok()));
    detect_from(ui_lang, locale.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fabrica_tiene_dos_idiomas_completos() {
        assert!(ES.len() >= 40);
        assert_eq!(ES.len(), EN.len());
        for (es, en) in ES.iter().zip(EN.iter()) {
            assert_eq!(es.0, en.0);
            assert!(!es.1.is_empty());
            assert!(!en.1.is_empty());
        }
        for key in [
            "app.save",
            "app.cancel",
            "app.delete",
            "app.search",
            "app.retry",
            "app.close",
            "form.required",
            "form.invalid",
            "table.empty",
            "table.rows",
            "theme.light",
            "theme.dark",
            "error.io",
            "error.corrupt",
            "confirm.delete",
        ] {
            assert_ne!(Catalog::new(Lang::Es).get(key), key);
            assert_ne!(Catalog::new(Lang::En).get(key), key);
        }
    }

    #[test]
    fn get_devuelve_la_clave_si_no_existe() {
        let cat = Catalog::new(Lang::Es);
        assert_eq!(cat.get("no.esta"), "no.esta");
    }

    #[test]
    fn override_sigue_al_cambiar_de_idioma() {
        let mut cat = Catalog::new(Lang::Es);
        cat.set("app.save", "Grabar");
        assert_eq!(cat.get("app.save"), "Grabar");
        cat.set_lang(Lang::En);
        assert_eq!(cat.lang(), Lang::En);
        assert_eq!(cat.get("app.save"), "Grabar");
        assert_eq!(cat.get("app.cancel"), "Cancel");
        cat.set_lang(Lang::Es);
        assert_eq!(cat.get("app.save"), "Grabar");
    }

    #[test]
    fn t_interpola_y_deja_marcadores_desconocidos() {
        let cat = Catalog::new(Lang::Es);
        let out = t(&cat, "table.rows.one", &[Var("n", "7")]);
        assert_eq!(out, "7 elemento");
        let mut cat2 = cat;
        cat2.set("app.ok", "Hola {name}, tu {n} y {otro}");
        assert_eq!(t(&cat2, "app.ok", &[Var("name", "Ana"), Var("n", "3")]), "Hola Ana, tu 3 y {otro}");
        assert_eq!(t(&cat2, "app.ok", &[]), "Hola {name}, tu {n} y {otro}");
    }

    #[test]
    fn plural_usa_una_sola_forma_para_distinto_de_uno() {
        let es = Catalog::new(Lang::Es);
        assert_eq!(plural(&es, "table.rows.one", "table.rows.other", 1), "1 elemento");
        assert_eq!(plural(&es, "table.rows.one", "table.rows.other", 3), "3 elementos");
        let en = Catalog::new(Lang::En);
        assert_eq!(plural(&en, "table.rows.one", "table.rows.other", 1), "1 item");
        assert_eq!(plural(&en, "table.rows.one", "table.rows.other", 0), "0 items");
        assert_eq!(plural(&en, "table.rows.one", "table.rows.other", -2), "-2 items");
    }

    #[test]
    fn detect_from_prueba_langid_y_locale() {
        assert_eq!(detect_from(Some(0x040a), None), Lang::Es);
        assert_eq!(detect_from(Some(0x0c0a), None), Lang::Es);
        assert_eq!(detect_from(Some(0x0409), None), Lang::En);
        assert_eq!(detect_from(None, Some("es-AR")), Lang::Es);
        assert_eq!(detect_from(None, Some("EN_us")), Lang::En);
        assert_eq!(detect_from(None, None), Lang::En);
        let _ = detect();
    }
}
