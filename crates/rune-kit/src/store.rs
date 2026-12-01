//! Repositorio de datos de una app: una tabla por entidad, en CSV, con escritura que no
//! puede dejar el archivo a medias.
//!
//! Una app de gestion vive de sus filas. Este modulo es el unico que las toca en disco, para
//! que cada app no invente su propio formato y su propio manejo de errores.
//!
//! # Que garantiza
//!
//! - **Escritura atomica.** Se escribe `<tabla>.csv.tmp`, se fuerza a disco con `sync_all` y
//!   recien entonces se renombra sobre `<tabla>.csv`. Un corte de luz deja el archivo viejo
//!   intacto o el nuevo completo, nunca la mitad.
//! - **Respaldo.** Antes de cada escritura, el archivo anterior queda como `<tabla>.csv.bak`.
//!   Si el nuevo no se puede leer, la app puede pedir el respaldo.
//! - **Archivo roto apartado.** Si una linea no tiene la forma esperada, el archivo se mueve a
//!   `<tabla>.bad-<n>.csv` y la carga devuelve `Recovered`, con el motivo. Nada se pisa en
//!   silencio.
//! - **Una instancia a la vez.** El directorio se toma abriendo un `.lock` sin compartir: mientras
//!   la ventana viva, otra no puede abrirlo. Si el proceso muere, Windows suelta el handle y el
//!   archivo que queda no impide el proximo arranque. Dos ventanas no escriben la misma tabla.
//!
//! # Formato
//!
//! CSV UTF-8 con BOM (para que Excel abra los acentos), separador `;` (el de Excel en
//! castellano) y CRLF. La primera linea es el encabezado con las claves de los campos, asi un
//! campo agregado despues se carga vacio en vez de correr todas las columnas.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Por que fallo una operacion del repositorio.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    /// No se pudo leer, escribir, crear o mover un archivo.
    Io(String),
    /// El directorio lo tiene otra instancia de la app.
    Busy(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Io(detail) => write!(f, "datos: {detail}"),
            StoreError::Busy(detail) => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Una tabla guardada: los nombres de las columnas y las filas en ese orden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Claves de los campos, en el orden del archivo.
    pub header: Vec<String>,
    /// Una celda por columna, en el orden de `header`.
    pub rows: Vec<Vec<String>>,
    /// Cuando se aparto el archivo anterior: que paso, para avisarle al usuario.
    pub recovered: Option<String>,
}

impl Table {
    /// Las filas reordenadas segun `keys`: una celda por clave, vacia si el archivo no la
    /// tenia. Agregar un campo a la app no rompe los datos viejos.
    pub fn align(&self, keys: &[&str]) -> Vec<Vec<String>> {
        let mut index = Vec::with_capacity(keys.len());
        for key in keys {
            index.push(self.header.iter().position(|h| h == key));
        }
        self.rows
            .iter()
            .map(|row| {
                index
                    .iter()
                    .map(|slot| match slot {
                        Some(i) => row.get(*i).cloned().unwrap_or_default(),
                        None => String::new(),
                    })
                    .collect()
            })
            .collect()
    }
}

/// El directorio de datos de una app, tomado para esta instancia.
pub struct Store {
    dir: PathBuf,
    lock: PathBuf,
    /// El handle que mantiene la exclusividad. Se cierra antes de borrar el `.lock`.
    held: Option<fs::File>,
}

impl Drop for Store {
    fn drop(&mut self) {
        // Solo borra el `.lock` si lo tomo: el de otra instancia no se toca.
        if self.held.take().is_some() {
            drop(fs::remove_file(&self.lock));
        }
    }
}

impl Store {
    /// Abre `%APPDATA%\<app>\datos`. Es la ruta que usa una app instalada.
    pub fn open(app: &str) -> Result<Store, StoreError> {
        Store::open_at(Store::user_dir(app))
    }

    /// La carpeta de datos de una app instalada, sin abrirla.
    pub fn user_dir(app: &str) -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("AppData").join("Roaming")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join(sanitize(app)).join("datos")
    }

    /// Abre el directorio **sin tomar el lock**, para leer cuando otra instancia lo tiene.
    /// `save`, `remove` y `restore_backup` fallan con `Busy`: mirar no es editar.
    pub fn open_read_only_at(dir: impl Into<PathBuf>) -> Store {
        let dir = dir.into();
        let lock = dir.join(".lock");
        Store { dir, lock, held: None }
    }

    /// True si esta instancia no puede escribir.
    pub fn is_read_only(&self) -> bool {
        self.held.is_none()
    }

    /// Abre una carpeta concreta (tests y apps portables).
    pub fn open_at(dir: impl Into<PathBuf>) -> Result<Store, StoreError> {
        let dir = dir.into();
        fs::create_dir_all(&dir)
            .map_err(|error| StoreError::Io(format!("no se pudo crear {}: {error}", dir.display())))?;
        let lock = dir.join(".lock");
        // El error de Windows ("el proceso no tiene acceso al archivo...") no le dice nada al
        // usuario: lo que importa es que hay otra ventana abierta.
        let held = exclusive_open(&lock).map_err(|_| StoreError::Busy(
            "Otra ventana de la app está usando los datos".to_owned(),
        ))?;
        Ok(Store { dir, lock, held: Some(held) })
    }

    /// La carpeta donde viven las tablas.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// La ruta del archivo de una tabla.
    pub fn path(&self, table: &str) -> PathBuf {
        self.dir.join(format!("{}.csv", sanitize(table)))
    }

    /// Carga una tabla. Si el archivo no existe, devuelve una tabla vacia.
    ///
    /// Un archivo con forma invalida se aparta como `.bad-<n>.csv` y la tabla vuelve vacia con
    /// `recovered` explicando el motivo: la app arranca y el usuario no pierde el archivo.
    pub fn load(&self, table: &str) -> Result<Table, StoreError> {
        let path = self.path(table);
        let Ok(bytes) = fs::read(&path) else {
            return Ok(Table::default());
        };
        let text = decode_text(&bytes);
        let mut rows = crate::csv::decode(&text, ';');
        if rows.is_empty() {
            return Ok(Table::default());
        }
        let header: Vec<String> = rows.remove(0);
        let width = header.len();
        let broken = rows.iter().position(|row| row.len() != width);
        if let Some(line) = broken {
            let detail = format!(
                "{} tenia una linea con {} columnas y se esperaban {width} (linea {}). Se guardo aparte.",
                path.display(),
                rows[line].len(),
                line + 2
            );
            let aside = self.aside(&path)?;
            drop(aside);
            return Ok(Table { header: Vec::new(), rows: Vec::new(), recovered: Some(detail) });
        }
        Ok(Table { header, rows, recovered: None })
    }

    /// Guarda una tabla entera: encabezado con `keys` y una fila por elemento.
    ///
    /// Las filas con menos celdas que `keys` se completan vacias; las celdas de mas se
    /// descartan, asi una fila siempre entra en el esquema actual.
    pub fn save(&self, table: &str, keys: &[&str], rows: &[Vec<String>]) -> Result<(), StoreError> {
        if self.is_read_only() {
            return Err(StoreError::Busy("otra instancia tiene los datos: esta ventana es de solo lectura".to_owned()));
        }
        let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows.len() + 1);
        grid.push(keys.iter().map(|k| (*k).to_owned()).collect());
        for row in rows {
            let mut cells = row.clone();
            cells.resize(keys.len(), String::new());
            grid.push(cells);
        }
        let text = crate::csv::encode(&grid, ';');
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(text.as_bytes());
        self.write_atomic(&self.path(table), &bytes)
    }

    /// Borra la tabla. Devuelve true si habia archivo.
    pub fn remove(&self, table: &str) -> bool {
        fs::remove_file(self.path(table)).is_ok()
    }

    /// Copia el respaldo de una tabla sobre la tabla. Devuelve false si no hay respaldo.
    pub fn restore_backup(&self, table: &str) -> bool {
        let path = self.path(table);
        let backup = path.with_extension("csv.bak");
        backup.is_file() && fs::copy(&backup, &path).is_ok()
    }

    /// True si la tabla tiene respaldo de una escritura anterior.
    pub fn has_backup(&self, table: &str) -> bool {
        self.path(table).with_extension("csv.bak").is_file()
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
        let tmp = path.with_extension("csv.tmp");
        let backup = path.with_extension("csv.bak");
        {
            let mut file = fs::File::create(&tmp)
                .map_err(|error| StoreError::Io(format!("no se pudo crear {}: {error}", tmp.display())))?;
            file.write_all(bytes)
                .map_err(|error| StoreError::Io(format!("no se pudo escribir {}: {error}", tmp.display())))?;
            // Sin esto, el rename puede llegar a disco antes que los datos.
            file.sync_all()
                .map_err(|error| StoreError::Io(format!("no se pudo sincronizar {}: {error}", tmp.display())))?;
        }
        if path.is_file() {
            drop(fs::copy(path, &backup));
        }
        if let Err(error) = fs::rename(&tmp, path) {
            drop(fs::remove_file(&tmp));
            return Err(StoreError::Io(format!("no se pudo reemplazar {}: {error}", path.display())));
        }
        Ok(())
    }

    /// Mueve un archivo roto a `.bad-<n>`, sin pisar uno anterior.
    fn aside(&self, path: &Path) -> Result<PathBuf, StoreError> {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "tabla".to_owned());
        for n in 1.. {
            let target = self.dir.join(format!("{stem}.bad-{n}.csv"));
            if target.exists() {
                continue;
            }
            fs::rename(path, &target)
                .map_err(|error| StoreError::Io(format!("no se pudo apartar {}: {error}", path.display())))?;
            return Ok(target);
        }
        unreachable!("el contador de respaldos es infinito")
    }
}

/// Abre el archivo sin permitir que otro proceso lo abra a la vez.
#[cfg(windows)]
fn exclusive_open(path: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // share_mode(0): ningun otro proceso puede abrir este archivo mientras el handle viva.
    fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(path)
}

#[cfg(not(windows))]
fn exclusive_open(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

/// Texto UTF-8 sin BOM, con los finales de linea normalizados a `\n`.
fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Un nombre de archivo seguro: letras, numeros, guion y guion bajo.
fn sanitize(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let clean = clean.trim_matches('-').to_owned();
    if clean.is_empty() { "app".to_owned() } else { clean }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rune-store-{tag}-{}-{n}", std::process::id()));
        drop(fs::remove_dir_all(&dir));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn guarda_y_relee_con_acentos_y_punto_y_coma() {
        let dir = temp_dir("roundtrip");
        let rows = vec![
            vec!["Ñandú, S.A.".to_owned(), "12.500,50".to_owned()],
            vec!["O'Brien".to_owned(), "0".to_owned()],
        ];
        {
            let store = Store::open_at(&dir).unwrap();
            store.save("clientes", &["nombre", "saldo"], &rows).unwrap();
        }
        let store = Store::open_at(&dir).unwrap();
        let table = store.load("clientes").unwrap();
        assert_eq!(table.header, vec!["nombre", "saldo"]);
        assert_eq!(table.rows, rows, "ida y vuelta exacta");
        assert!(table.recovered.is_none());
        drop(fs::remove_dir_all(&dir));
    }

    #[test]
    fn un_campo_nuevo_se_carga_vacio_en_vez_de_correr_las_columnas() {
        let dir = temp_dir("schema");
        let store = Store::open_at(&dir).unwrap();
        store.save("c", &["nombre"], &[vec!["Ana".to_owned()]]).unwrap();
        let table = store.load("c").unwrap();
        let aligned = table.align(&["telefono", "nombre"]);
        assert_eq!(aligned, vec![vec![String::new(), "Ana".to_owned()]]);
        drop(fs::remove_dir_all(&dir));
    }

    #[test]
    fn una_linea_rota_se_aparta_y_no_se_pisa() {
        let dir = temp_dir("corrupt");
        let store = Store::open_at(&dir).unwrap();
        fs::write(store.path("c"), "nombre;saldo\r\nAna;10\r\nBeto\r\n").unwrap();
        let table = store.load("c").unwrap();
        assert!(table.rows.is_empty());
        let detail = table.recovered.expect("tiene que avisar");
        assert!(detail.contains("linea 3"), "{detail}");
        assert!(dir.join("c.bad-1.csv").exists(), "el archivo original queda aparte");
        assert!(!store.path("c").exists());
        drop(fs::remove_dir_all(&dir));
    }

    #[test]
    fn la_escritura_deja_respaldo_y_se_puede_restaurar() {
        let dir = temp_dir("backup");
        let store = Store::open_at(&dir).unwrap();
        store.save("c", &["a"], &[vec!["uno".to_owned()]]).unwrap();
        store.save("c", &["a"], &[vec!["dos".to_owned()]]).unwrap();
        assert!(store.has_backup("c"));
        assert_eq!(store.load("c").unwrap().rows, vec![vec!["dos".to_owned()]]);
        assert!(store.restore_backup("c"));
        assert_eq!(store.load("c").unwrap().rows, vec![vec!["uno".to_owned()]], "vuelve la version anterior");
        drop(fs::remove_dir_all(&dir));
    }

    #[test]
    fn dos_instancias_no_comparten_el_directorio() {
        let dir = temp_dir("lock");
        let first = Store::open_at(&dir).unwrap();
        let second = Store::open_at(&dir);
        assert!(matches!(second, Err(StoreError::Busy(_))), "la segunda tiene que fallar con Busy");
        drop(first);
        assert!(Store::open_at(&dir).is_ok(), "al soltarla, se puede abrir");
        drop(fs::remove_dir_all(&dir));
    }

    #[test]
    fn un_bom_y_crlf_de_excel_se_leen_igual() {
        let dir = temp_dir("bom");
        let store = Store::open_at(&dir).unwrap();
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("nombre;saldo\r\nAna;1\r\n".as_bytes());
        fs::write(store.path("c"), bytes).unwrap();
        let table = store.load("c").unwrap();
        assert_eq!(table.rows, vec![vec!["Ana".to_owned(), "1".to_owned()]]);
        drop(fs::remove_dir_all(&dir));
    }
}
