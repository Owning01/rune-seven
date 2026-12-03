//! Helper de build.rs de una línea para apps Rune en Windows 7 SP1.
//!
//! Entrada mínima:
//!
//! ~~~text
//! // build.rs
//! fn main() {
//!     rune_win7_build::setup();
//! }
//! ~~~
//!
//! Con configuración explícita:
//!
//! ~~~text
//! // build.rs
//! fn main() {
//!     rune_win7_build::Win7Build::new()
//!         .subsystem_windows()
//!         .app_name("Mi App")
//!         .product_name("Mi Producto")
//!         .company_name("Runew7")
//!         .icon_ico("assets/app.ico")
//!         .apply();
//! }
//! ~~~
//!
//! El helper solo actúa cuando el destino es Windows con el entorno MSVC. En
//! ese caso enlaza los YY-Thunks vendados para x64/x86, fija el subsistema y la
//! versión de sistema operativo a 6.01, y empotra:
//!
//! - Un manifiesto que activa ComCtl32 v6 y declara compatibilidad con Windows 7.
//! - Un icono multi-resolución: 48x48, 32x32 y 16x16 en DIB de 32 bpp.
//! - El recurso RT_VERSION con VS_VERSION_INFO: FileVersion, ProductName,
//!   CompanyName, FileDescription y LegalCopyright.
//!
//! Los objetos YY-Thunks viven comprimidos en
//! `vendor/yy-thunks/<arch>/YY_Thunks_for_Win7.obj.gz` y se descomprimen a
//! `OUT_DIR` antes de enlazarlos.
//!
//! Todo se genera en Rust puro desde el propio build.rs: no se invoca rc.exe ni
//! cvtres.exe, y la única dependencia es flate2, también en Rust puro. Por eso
//! no hay decodificador de PNG: para un icono propio se usa un .ico ya compilado con
//! icon_ico, o el icono procedural con un acento de color propio.

mod coff_res;
mod ico;
mod manifest;
mod version;

use std::io::Read;
use std::path::{Path, PathBuf};

/// Subsistema del ejecutable final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subsystem {
    /// Interfaz gráfica: /SUBSYSTEM:WINDOWS y /ENTRY:mainCRTStartup.
    Windows,
    /// Consola: /SUBSYSTEM:CONSOLE.
    Console,
}

/// Configuración del enlazado para Windows 7 SP1.
#[derive(Clone, Debug)]
pub struct Win7Build {
    subsystem: Subsystem,
    app_name: String,
    dpi_aware: bool,
    thunks: bool,
    manifest: bool,
    icon_ico: Option<PathBuf>,
    default_icon: bool,
    icon_accent: Option<(u8, u8, u8)>,
    os_version: (u8, u8),
    enable_version: bool,
    file_version: Option<(u16, u16, u16, u16)>,
    product_name: Option<String>,
    file_description: Option<String>,
    company_name: Option<String>,
    copyright: Option<String>,
}

impl Default for Win7Build {
    fn default() -> Self {
        Self::new()
    }
}

impl Win7Build {
    /// Crea la configuración predeterminada.
    ///
    /// Valores iniciales: subsistema Windows, DPI consciente, YY-Thunks,
    /// manifiesto, icono por defecto y recurso de versión activados; versión
    /// de sistema operativo (6, 1).
    pub fn new() -> Self {
        Self {
            subsystem: Subsystem::Windows,
            app_name: String::from("RuneApp"),
            dpi_aware: true,
            thunks: true,
            manifest: true,
            icon_ico: None,
            default_icon: true,
            icon_accent: None,
            os_version: (6, 1),
            enable_version: true,
            file_version: None,
            product_name: None,
            file_description: None,
            company_name: None,
            copyright: None,
        }
    }

    /// Selecciona el subsistema del ejecutable.
    pub fn subsystem(mut self, subsystem: Subsystem) -> Self {
        self.subsystem = subsystem;
        self
    }

    /// Selecciona el subsistema gráfico.
    pub fn subsystem_windows(self) -> Self {
        self.subsystem(Subsystem::Windows)
    }

    /// Selecciona el subsistema de consola.
    pub fn subsystem_console(self) -> Self {
        self.subsystem(Subsystem::Console)
    }

    /// Establece el nombre del producto en el manifiesto.
    pub fn app_name(mut self, app_name: impl Into<String>) -> Self {
        self.app_name = app_name.into();
        self
    }

    /// Activa o desactiva dpiAware y dpiAwareness en el manifiesto.
    pub fn dpi_aware(mut self, dpi_aware: bool) -> Self {
        self.dpi_aware = dpi_aware;
        self
    }

    /// Activa o desactiva la inclusión de YY-Thunks.
    pub fn enable_thunks(mut self, thunks: bool) -> Self {
        self.thunks = thunks;
        self
    }

    /// Activa o desactiva la generación y el enlazado del manifiesto.
    pub fn enable_manifest(mut self, manifest: bool) -> Self {
        self.manifest = manifest;
        self
    }

    /// Usa un archivo .ico propio en lugar del icono por defecto.
    ///
    /// El archivo se lee en apply() y se emite cargo:rerun-if-changed para
    /// que Cargo repita el enlazado cuando cambie. Si el archivo no existe o no
    /// es un .ico válido, se usa el icono por defecto cuando está activado.
    pub fn icon_ico(mut self, path: impl AsRef<Path>) -> Self {
        self.icon_ico = Some(path.as_ref().to_path_buf());
        self
    }

    /// Activa o desactiva el icono Rune generado en Rust puro.
    pub fn default_icon(mut self, enabled: bool) -> Self {
        self.default_icon = enabled;
        self
    }

    /// Fija el color de acento del icono por defecto.
    ///
    /// Cualquier RGB sirve: el degradado y el borde se derivan de ese color.
    /// No afecta a un .ico cargado con icon_ico.
    pub fn icon_accent(mut self, red: u8, green: u8, blue: u8) -> Self {
        self.icon_accent = Some((red, green, blue));
        self
    }

    /// Activa o desactiva el recurso RT_VERSION.
    ///
    /// Activo por defecto. Cuando no se fija una versión explícita se usa
    /// CARGO_PKG_VERSION del crate que compila el build.rs.
    pub fn enable_version(mut self, enabled: bool) -> Self {
        self.enable_version = enabled;
        self
    }

    /// Fija la versión del archivo y del producto.
    pub fn version(mut self, major: u16, minor: u16, patch: u16, build: u16) -> Self {
        self.file_version = Some((major, minor, patch, build));
        self
    }

    /// Fija la versión desde un texto como 1.2.3 o 1.2.3.4.
    ///
    /// Los componentes faltantes quedan en cero y los extra se ignoran.
    pub fn version_str(mut self, text: impl AsRef<str>) -> Self {
        self.file_version = Some(parse_version(text.as_ref()));
        self
    }

    /// Establece el ProductName del recurso de versión.
    pub fn product_name(mut self, name: impl Into<String>) -> Self {
        self.product_name = Some(name.into());
        self
    }

    /// Establece el FileDescription del recurso de versión.
    pub fn file_description(mut self, description: impl Into<String>) -> Self {
        self.file_description = Some(description.into());
        self
    }

    /// Establece el CompanyName del recurso de versión.
    pub fn company_name(mut self, company: impl Into<String>) -> Self {
        self.company_name = Some(company.into());
        self
    }

    /// Establece el LegalCopyright del recurso de versión.
    pub fn copyright(mut self, copyright: impl Into<String>) -> Self {
        self.copyright = Some(copyright.into());
        self
    }

    /// Emite las directivas de Cargo y escribe el objeto de recursos.
    ///
    /// No hace nada cuando el destino no es Windows con MSVC, ni cuando la
    /// arquitectura no es x64 ni x86.
    pub fn apply(&self) {
        // Esta directiva debe emitirse aunque el destino no sea Windows.
        if let Some(path) = &self.icon_ico {
            println!("cargo:rerun-if-changed={}", path.display());
        }

        let Some(target_os) = cfg("CARGO_CFG_TARGET_OS") else {
            return;
        };
        if target_os != "windows" {
            return;
        }
        let Some(target_env) = cfg("CARGO_CFG_TARGET_ENV") else {
            return;
        };
        if target_env != "msvc" {
            return;
        }
        let Some(target_arch) = cfg("CARGO_CFG_TARGET_ARCH") else {
            return;
        };

        let (thunk_dir, coff_arch) = match target_arch.as_str() {
            "x86_64" => ("x64", coff_res::Arch::X64),
            "x86" => ("x86", coff_res::Arch::X86),
            _ => {
                println!("cargo:warning=rune-win7-build: arquitectura no soportada: {target_arch}");
                return;
            }
        };

        let version = format!("{}.{:02}", self.os_version.0, self.os_version.1);

        if self.thunks {
            match cfg("OUT_DIR") {
                Some(out_dir) => match unpack_thunk(thunk_dir, Path::new(&out_dir)) {
                    Ok(thunk) => println!("cargo:rustc-link-arg={}", thunk.display()),
                    Err(message) => println!("cargo:warning=rune-win7-build: {message}"),
                },
                None => println!(
                    "cargo:warning=rune-win7-build: OUT_DIR no está definido; no se enlazaron los YY-Thunks"
                ),
            }
        }

        match self.subsystem {
            Subsystem::Windows => {
                println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS,{version}");
                println!("cargo:rustc-link-arg=/ENTRY:mainCRTStartup");
            }
            Subsystem::Console => {
                println!("cargo:rustc-link-arg=/SUBSYSTEM:CONSOLE,{version}");
            }
        }
        println!("cargo:rustc-link-arg=/OSVERSION:{version}");
        println!("cargo:rustc-link-arg=/OPT:REF");
        println!("cargo:rustc-link-arg=/OPT:ICF");

        let xml = self
            .manifest
            .then(|| manifest::generate(&self.app_name, self.dpi_aware));
        let version_data = self.version_block();

        let mut entries = Vec::new();
        if let Some(path) = &self.icon_ico {
            match std::fs::read(path) {
                Ok(bytes) => match ico::parse(&bytes) {
                    Ok(parsed) => entries = parsed,
                    Err(error) => println!(
                        "cargo:warning=rune-win7-build: .ico inválido {}: {error}",
                        path.display()
                    ),
                },
                Err(error) => println!(
                    "cargo:warning=rune-win7-build: no se pudo leer {}: {error}",
                    path.display()
                ),
            }
        }
        if entries.is_empty() && self.default_icon {
            entries = ico::default_icon_entries_with_accent(
                self.icon_accent.map(|(red, green, blue)| [red, green, blue]),
            );
        }

        let group = if entries.is_empty() {
            None
        } else {
            Some(ico::group_icon_dir(&entries))
        };

        let mut resources: Vec<coff_res::Resource<'_>> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            resources.push(coff_res::Resource {
                type_id: coff_res::RT_ICON,
                name_id: u32::try_from(index + 1).unwrap_or(u32::MAX),
                lang_id: coff_res::LANGUAGE,
                data: &entry.image,
            });
        }
        if let Some(group) = &group {
            resources.push(coff_res::Resource {
                type_id: coff_res::RT_GROUP_ICON,
                name_id: 1,
                lang_id: coff_res::LANGUAGE,
                data: group,
            });
        }
        if let Some(data) = &version_data {
            resources.push(coff_res::Resource {
                type_id: coff_res::RT_VERSION,
                name_id: 1,
                lang_id: coff_res::LANGUAGE,
                data,
            });
        }
        if let Some(xml) = &xml {
            resources.push(coff_res::Resource {
                type_id: coff_res::RT_MANIFEST,
                name_id: 1,
                lang_id: coff_res::LANGUAGE,
                data: xml.as_bytes(),
            });
        }
        if resources.is_empty() {
            return;
        }

        let Some(out_dir) = cfg("OUT_DIR") else {
            println!("cargo:warning=rune-win7-build: OUT_DIR no está definido; no se empotraron los recursos");
            return;
        };
        let object = coff_res::build(coff_arch, &resources);
        let object_path = Path::new(&out_dir).join("rune_win7_resources.obj");
        match std::fs::write(&object_path, object) {
            Ok(()) => println!("cargo:rustc-link-arg={}", object_path.display()),
            Err(error) => println!(
                "cargo:warning=rune-win7-build: no se pudo escribir {}: {error}",
                object_path.display()
            ),
        }
    }

    /// Construye el blob RT_VERSION según la configuración resuelta.
    fn version_block(&self) -> Option<Vec<u8>> {
        if !self.enable_version {
            return None;
        }
        let file_version = self
            .file_version
            .or_else(|| cfg("CARGO_PKG_VERSION").as_deref().map(parse_version))
            .unwrap_or((0, 1, 0, 0));
        let product_name = self
            .product_name
            .clone()
            .or_else(|| cfg("CARGO_PKG_NAME"))
            .unwrap_or_else(|| self.app_name.clone());
        let file_description = self
            .file_description
            .clone()
            .unwrap_or_else(|| product_name.clone());
        Some(version::build(&version::VersionInfo {
            file_version,
            product_version: file_version,
            product_name,
            file_description,
            company_name: self.company_name.clone().unwrap_or_default(),
            legal_copyright: self.copyright.clone().unwrap_or_default(),
        }))
    }
}

/// Equivalente a Win7Build::new().apply().
pub fn setup() {
    Win7Build::new().apply();
}

/// Descomprime el objeto YY-Thunks vendorado y devuelve la ruta a enlazar.
///
/// La copia vive en `OUT_DIR/yy-thunks/<arch>/` y solo se reescribe cuando
/// cambia el tamaño del objeto descomprimido.
fn unpack_thunk(arch: &str, out_dir: &Path) -> Result<PathBuf, String> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("vendor")
        .join("yy-thunks")
        .join(arch)
        .join("YY_Thunks_for_Win7.obj.gz");
    println!("cargo:rerun-if-changed={}", source.display());
    let compressed = std::fs::read(&source)
        .map_err(|error| format!("falta el objeto YY-Thunks: {}: {error}", source.display()))?;
    let mut decoder = flate2::read::GzDecoder::new(compressed.as_slice());
    let mut bytes = Vec::new();
    decoder
        .read_to_end(&mut bytes)
        .map_err(|error| format!("objeto YY-Thunks corrupto: {}: {error}", source.display()))?;
    if bytes.is_empty() {
        return Err(format!("objeto YY-Thunks vacío: {}", source.display()));
    }
    let directory = out_dir.join("yy-thunks").join(arch);
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("no se pudo crear {}: {error}", directory.display()))?;
    let target = directory.join("YY_Thunks_for_Win7.obj");
    let current =
        std::fs::metadata(&target).is_ok_and(|metadata| metadata.len() == bytes.len() as u64);
    if !current {
        std::fs::write(&target, &bytes)
            .map_err(|error| format!("no se pudo escribir {}: {error}", target.display()))?;
    }
    Ok(target)
}

/// Convierte un texto de versión en cuatro componentes numéricos.
///
/// Acepta 1.2.3, 1.2.3.4 y sufijos como 1.2.3-beta: solo se leen los dígitos
/// iniciales de cada componente y lo que sobra se descarta.
fn parse_version(text: &str) -> (u16, u16, u16, u16) {
    let mut parts = [0u16; 4];
    for (index, chunk) in text.split(['.', '-', '+']).take(4).enumerate() {
        let digits: String = chunk.chars().take_while(char::is_ascii_digit).collect();
        parts[index] = digits.parse::<u16>().unwrap_or(0);
    }
    (parts[0], parts[1], parts[2], parts[3])
}

/// Lee una variable de entorno de Cargo sin usar std::env::var.
fn cfg(name: &str) -> Option<String> {
    std::env::var_os(name).and_then(|value| value.into_string().ok())
}

#[cfg(test)]
mod tests {
    use super::{Subsystem, Win7Build, parse_version, setup};
    use std::path::Path;

    fn wide_text(blob: &[u8]) -> String {
        let units: Vec<u16> = blob
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    }

    #[test]
    fn defaults_match_specification() {
        let build = Win7Build::new();
        assert_eq!(build.subsystem, Subsystem::Windows);
        assert_eq!(build.app_name, "RuneApp");
        assert!(build.dpi_aware);
        assert!(build.thunks);
        assert!(build.manifest);
        assert!(build.default_icon);
        assert!(build.enable_version);
        assert_eq!(build.icon_ico, None);
        assert_eq!(build.icon_accent, None);
        assert_eq!(build.file_version, None);
        assert_eq!(build.os_version, (6, 1));
    }

    #[test]
    fn builder_methods_override_defaults() {
        let build = Win7Build::default()
            .subsystem(Subsystem::Console)
            .app_name("Otra App")
            .dpi_aware(false)
            .enable_thunks(false)
            .enable_manifest(false)
            .enable_version(false)
            .default_icon(false)
            .icon_accent(220, 38, 38)
            .version(1, 2, 3, 4)
            .product_name("Producto")
            .file_description("Descripción")
            .company_name("Empresa")
            .copyright("MIT")
            .icon_ico("assets/icono.ico");
        assert_eq!(build.subsystem, Subsystem::Console);
        assert_eq!(build.app_name, "Otra App");
        assert!(!build.dpi_aware);
        assert!(!build.thunks);
        assert!(!build.manifest);
        assert!(!build.enable_version);
        assert!(!build.default_icon);
        assert_eq!(build.icon_accent, Some((220, 38, 38)));
        assert_eq!(build.file_version, Some((1, 2, 3, 4)));
        assert_eq!(build.product_name.as_deref(), Some("Producto"));
        assert_eq!(build.file_description.as_deref(), Some("Descripción"));
        assert_eq!(build.company_name.as_deref(), Some("Empresa"));
        assert_eq!(build.copyright.as_deref(), Some("MIT"));
        assert_eq!(build.icon_ico.as_deref(), Some(Path::new("assets/icono.ico")));
        assert_eq!(
            Win7Build::new().subsystem_windows().subsystem,
            Subsystem::Windows
        );
        assert!(Win7Build::new().default_icon(true).default_icon);
    }

    #[test]
    fn version_block_defaults_to_cargo_package_version() {
        let build = Win7Build::new();
        let block = build.version_block().expect("versión activada por defecto");
        let text = wide_text(&block);
        assert!(text.contains("VS_VERSION_INFO"));
        let (major, minor, patch, build) = parse_version(env!("CARGO_PKG_VERSION"));
        let expected = format!("{major}.{minor}.{patch}.{build}");
        assert!(text.contains(&expected), "usa CARGO_PKG_VERSION del crate");
        assert!(text.contains(env!("CARGO_PKG_NAME")), "usa CARGO_PKG_NAME");
    }

    #[test]
    fn explicit_version_and_strings_win_over_environment() {
        let build = Win7Build::new()
            .version(4, 5, 6, 7)
            .product_name("Mi Producto")
            .company_name("Runew7")
            .copyright("MIT");
        let block = build.version_block().expect("versión activada");
        let text = wide_text(&block);
        assert!(text.contains("4.5.6.7"));
        assert!(text.contains("Mi Producto"));
        assert!(text.contains("Runew7"));
        assert!(text.contains("MIT"));
    }

    #[test]
    fn version_can_be_disabled() {
        assert!(
            Win7Build::new().enable_version(false).version_block().is_none()
        );
    }

    #[test]
    fn parses_version_strings() {
        assert_eq!(parse_version("1.2.3"), (1, 2, 3, 0));
        assert_eq!(parse_version("1.2.3.4"), (1, 2, 3, 4));
        assert_eq!(parse_version("10.0.19041.1"), (10, 0, 19041, 1));
        assert_eq!(parse_version("1.2.3-beta.5"), (1, 2, 3, 0));
        assert_eq!(parse_version("1.2.3+build"), (1, 2, 3, 0));
        assert_eq!(parse_version("sin números"), (0, 0, 0, 0));
        assert_eq!(parse_version(""), (0, 0, 0, 0));
        assert_eq!(parse_version("1.2.3.4.5"), (1, 2, 3, 4));
        assert_eq!(Win7Build::new().version_str("2.5.1").file_version, Some((2, 5, 1, 0)));
    }

    #[test]
    fn apply_is_noop_without_windows_msvc_target() {
        // En el host de pruebas estas variables no describen un destino MSVC.
        // La llamada debe terminar sin producir archivos ni pánicos.
        setup();
        Win7Build::new().subsystem_console().apply();
        Win7Build::new().icon_ico("no-existe.ico").apply();
    }
}
