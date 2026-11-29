//! Auditoría de compatibilidad con Windows 7 SP1 para ejecutables PE32 y PE32+.
//!
//! API pública: [`audit_file`] y [`audit_bytes`]. El análisis es puro Rust, sin
//! dependencias externas y sin lecturas fuera de los límites del archivo.
//!
//! El informe incluye DLLs importadas, manifiesto, presencia de ícono
//! (`RT_GROUP_ICON`) y de versión (`RT_VERSION`), tipos de recurso de `.rsrc` y
//! el desglose de bytes por sección PE para ver qué engorda el `.exe`.

pub mod pe;
pub mod win7_db;

pub use pe::{ResourceType, Section};

use std::path::Path;

/// Arquitectura declarada por la cabecera COFF y el Optional Header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    X86,
    X64,
}

impl Architecture {
    /// Nombre corto de la arquitectura.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::X86 => "x86",
            Self::X64 => "x64",
        }
    }
}

/// Una DLL importada y todos sus símbolos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedDll {
    pub name: String,
    /// Nombres de símbolo. Los ordinales se representan como `#123`.
    pub symbols: Vec<String>,
}

/// Hallazgo bloqueante o advertencia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditIssue {
    pub code: &'static str,
    pub message: String,
}

/// Opciones de la auditoría.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuditOptions {
    /// Convierte la ausencia o incompletitud del manifiesto en error.
    pub require_manifest: bool,
    /// Convierte la ausencia de RT_GROUP_ICON en error.
    pub require_icon: bool,
    /// Convierte la ausencia de RT_VERSION en error.
    pub require_version: bool,
}

/// Resultado completo de la auditoría.
#[derive(Debug, Clone)]
pub struct AuditReport {
    pub file: String,
    pub size_bytes: usize,
    pub architecture: Architecture,
    pub machine: u16,
    pub os_version: (u16, u16),
    pub subsystem_version: (u16, u16),
    pub subsystem: u16,
    pub imports: Vec<ImportedDll>,
    pub delay_imports: Vec<ImportedDll>,
    pub manifest: Option<String>,
    pub manifest_win7: bool,
    pub manifest_comctl6: bool,
    /// True cuando el .exe tiene ícono embebido (RT_GROUP_ICON).
    pub has_icon: bool,
    /// True cuando el .exe tiene RT_VERSION (VS_VERSION_INFO).
    pub has_version: bool,
    /// Tipos de recurso de .rsrc con cantidad de hojas y bytes.
    pub resources: Vec<ResourceType>,
    /// Secciones PE con nombre y tamaños, para ver qué engorda el .exe.
    pub sections: Vec<Section>,
    pub errors: Vec<AuditIssue>,
    pub warnings: Vec<AuditIssue>,
    pub passed: bool,
}

/// Audita un archivo en disco con las opciones por defecto.
pub fn audit_file(path: &Path) -> Result<AuditReport, String> {
    audit_file_with_options(path, &AuditOptions::default())
}

/// Audita un archivo en disco con opciones explícitas.
pub fn audit_file_with_options(path: &Path, options: &AuditOptions) -> Result<AuditReport, String> {
    let data = std::fs::read(path)
        .map_err(|error| format!("no se pudo leer {}: {error}", path.display()))?;
    let mut report = audit_bytes_with_options(&data, options)?;
    report.file = path.to_string_lossy().into_owned();
    Ok(report)
}

/// Audita bytes en memoria con las opciones por defecto.
pub fn audit_bytes(data: &[u8]) -> Result<AuditReport, String> {
    audit_bytes_with_options(data, &AuditOptions::default())
}

/// Audita bytes en memoria con opciones explícitas.
pub fn audit_bytes_with_options(
    data: &[u8],
    options: &AuditOptions,
) -> Result<AuditReport, String> {
    let pe = pe::parse(data)?;

    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let subsystem = pe.subsystem_version;
    if !win7_db::subsystem_version_ok(subsystem) {
        push_issue(
            &mut errors,
            AuditIssue {
                code: "SUBSYSTEM_VERSION",
                message: format!(
                    "versión de subsistema {}.{:02} superior a 6.01",
                    subsystem.0, subsystem.1
                ),
            },
        );
    }

    for dll in &pe.imports {
        match win7_db::classify_dll(&dll.name) {
            win7_db::DllVerdict::Ok => {}
            win7_db::DllVerdict::Forbidden(reason) => push_issue(
                &mut errors,
                AuditIssue {
                    code: "FORBIDDEN_DLL",
                    message: format!("{}: {reason}", dll.name),
                },
            ),
            win7_db::DllVerdict::Crt(reason) => push_issue(
                &mut errors,
                AuditIssue {
                    code: "CRT_DLL",
                    message: format!("{}: {reason}", dll.name),
                },
            ),
        }

        for symbol in &dll.symbols {
            if symbol.starts_with('#') {
                continue;
            }
            if let Some(reason) = win7_db::win8_symbol(&dll.name, symbol) {
                push_issue(
                    &mut errors,
                    AuditIssue {
                        code: "WIN8_SYMBOL",
                        message: format!("{}::{}: {reason}", dll.name, symbol),
                    },
                );
            }
        }
    }

    for dll in &pe.delay_imports {
        push_issue(
            &mut warnings,
            AuditIssue {
                code: "DELAY_LOAD",
                message: format!(
                    "delay-load de {} ({} símbolos): se resuelve en tiempo de ejecución",
                    dll.name,
                    dll.symbols.len()
                ),
            },
        );
        if !matches!(win7_db::classify_dll(&dll.name), win7_db::DllVerdict::Ok) {
            push_issue(
                &mut warnings,
                AuditIssue {
                    code: "DELAY_FORBIDDEN_DLL",
                    message: format!("delay-load de {} no disponible en Win7 limpio", dll.name),
                },
            );
        }
        for symbol in &dll.symbols {
            if symbol.starts_with('#') {
                continue;
            }
            if win7_db::win8_symbol(&dll.name, symbol).is_some() {
                push_issue(
                    &mut warnings,
                    AuditIssue {
                        code: "DELAY_WIN8_SYMBOL",
                        message: format!(
                            "delay-load de {}::{} no disponible en Win7",
                            dll.name, symbol
                        ),
                    },
                );
            }
        }
    }

    let manifest_win7 = pe
        .manifest
        .as_deref()
        .is_some_and(win7_db::manifest_has_win7);
    let manifest_comctl6 = pe
        .manifest
        .as_deref()
        .is_some_and(win7_db::manifest_has_comctl6);

    let manifest_issues = [
        (
            "MANIFEST_MISSING",
            "falta el recurso RT_MANIFEST con soporte declarado para Windows 7",
            pe.manifest.is_none(),
        ),
        (
            "MANIFEST_WIN7",
            "el manifiesto no declara el GUID de Windows 7",
            pe.manifest.is_some() && !manifest_win7,
        ),
        (
            "MANIFEST_COMCTL6",
            "el manifiesto no declara Microsoft.Windows.Common-Controls 6.0.0.0",
            pe.manifest.is_some() && !manifest_comctl6,
        ),
    ];

    for (code, message, present) in manifest_issues {
        if !present {
            continue;
        }
        let issue = AuditIssue {
            code,
            message: message.to_string(),
        };
        if options.require_manifest {
            push_issue(&mut errors, issue);
        } else {
            push_issue(&mut warnings, issue);
        }
    }

    let resource_issues = [
        (
            "ICON_MISSING",
            "falta el recurso RT_GROUP_ICON: el .exe no muestra ícono en el Explorador",
            pe.has_icon,
            options.require_icon,
        ),
        (
            "VERSION_MISSING",
            "falta el recurso RT_VERSION: el .exe no muestra versión en sus propiedades",
            pe.has_version,
            options.require_version,
        ),
    ];

    for (code, message, present, required) in resource_issues {
        if present {
            continue;
        }
        let issue = AuditIssue {
            code,
            message: message.to_string(),
        };
        if required {
            push_issue(&mut errors, issue);
        } else {
            push_issue(&mut warnings, issue);
        }
    }

    let passed = errors.is_empty();

    Ok(AuditReport {
        file: "<memoria>".to_string(),
        size_bytes: data.len(),
        architecture: pe.architecture,
        machine: pe.machine,
        os_version: pe.os_version,
        subsystem_version: pe.subsystem_version,
        subsystem: pe.subsystem,
        imports: pe.imports,
        delay_imports: pe.delay_imports,
        manifest: pe.manifest,
        manifest_win7,
        manifest_comctl6,
        has_icon: pe.has_icon,
        has_version: pe.has_version,
        resources: pe.resources,
        sections: pe.sections,
        errors,
        warnings,
        passed,
    })
}

fn push_issue(list: &mut Vec<AuditIssue>, issue: AuditIssue) {
    let duplicated = list
        .iter()
        .any(|existing| existing.code == issue.code && existing.message == issue.message);
    if !duplicated {
        list.push(issue);
    }
}

/// Versión con dos dígitos en el componente menor (`6.01`).
pub fn format_version(version: (u16, u16)) -> String {
    format!("{}.{:02}", version.0, version.1)
}

/// Etiqueta legible del subsistema Win32.
pub fn subsystem_name(subsystem: u16) -> &'static str {
    match subsystem {
        2 => "GUI",
        3 => "Console",
        _ => "Other",
    }
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    out.push_str(&json_escape(value));
    out.push('"');
}

fn push_json_dlls(out: &mut String, dlls: &[ImportedDll]) {
    out.push('[');
    for (index, dll) in dlls.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_json_string(out, &dll.name);
        out.push_str(",\"symbols\":[");
        for (symbol_index, symbol) in dll.symbols.iter().enumerate() {
            if symbol_index > 0 {
                out.push(',');
            }
            push_json_string(out, symbol);
        }
        out.push_str("]}");
    }
    out.push(']');
}

fn push_json_issues(out: &mut String, issues: &[AuditIssue]) {
    out.push('[');
    for (index, issue) in issues.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"code\":");
        push_json_string(out, issue.code);
        out.push_str(",\"message\":");
        push_json_string(out, &issue.message);
        out.push('}');
    }
    out.push(']');
}

/// Porcentaje de una parte sobre el total; con total cero devuelve 0.
pub fn percent_of(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

/// Devuelve el valor como literal JSON entre comillas.
fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    push_json_string(&mut out, value);
    out
}

fn push_json_sections(out: &mut String, sections: &[Section], total: usize) {
    out.push('[');
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"name":{},"raw_size":{},"virtual_size":{},"percent":{:.2}}}"#,
            json_string(&section.name),
            section.raw_size,
            section.virtual_size,
            percent_of(section.raw_size as usize, total)
        ));
    }
    out.push(']');
}

fn push_json_resources(out: &mut String, resources: &[ResourceType]) {
    out.push('[');
    for (index, kind) in resources.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            r#"{{"type":{},"name":{},"leaves":{},"bytes":{}}}"#,
            kind.id,
            json_string(kind.name),
            kind.leaves,
            kind.bytes
        ));
    }
    out.push(']');
}

impl AuditReport {
    /// Serializa el informe a JSON sin dependencias externas.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(2048);
        out.push_str("{\n  \"file\": ");
        push_json_string(&mut out, &self.file);
        out.push_str(&format!(",\n  \"size_bytes\": {}", self.size_bytes));
        out.push_str(&format!(
            ",\n  \"size_mb\": {:.2}",
            self.size_bytes as f64 / (1024.0 * 1024.0)
        ));
        out.push_str(&format!(
            ",\n  \"architecture\": \"{}\"",
            self.architecture.as_str()
        ));
        out.push_str(&format!(",\n  \"machine\": \"{:#06x}\"", self.machine));
        out.push_str(&format!(
            ",\n  \"os_version\": \"{}\"",
            format_version(self.os_version)
        ));
        out.push_str(&format!(
            ",\n  \"subsystem_version\": \"{}\"",
            format_version(self.subsystem_version)
        ));
        out.push_str(&format!(
            ",\n  \"subsystem\": \"{}\"",
            subsystem_name(self.subsystem)
        ));
        out.push_str(&format!(
            ",\n  \"manifest\": {{\"present\": {}, \"win7_guid\": {}, \"comctl32_v6\": {}}}",
            self.manifest.is_some(),
            self.manifest_win7,
            self.manifest_comctl6
        ));
        out.push_str(&format!(
            ",\n  \"icon\": {{\"present\": {}}}",
            self.has_icon
        ));
        out.push_str(&format!(
            ",\n  \"version_info\": {{\"present\": {}}}",
            self.has_version
        ));
        out.push_str(",\n  \"resources\": ");
        push_json_resources(&mut out, &self.resources);
        out.push_str(",\n  \"sections\": ");
        push_json_sections(&mut out, &self.sections, self.size_bytes);
        out.push_str(",\n  \"imports\": ");
        push_json_dlls(&mut out, &self.imports);
        out.push_str(",\n  \"delay_imports\": ");
        push_json_dlls(&mut out, &self.delay_imports);
        out.push_str(",\n  \"errors\": ");
        push_json_issues(&mut out, &self.errors);
        out.push_str(",\n  \"warnings\": ");
        push_json_issues(&mut out, &self.warnings);
        out.push_str(&format!(
            ",\n  \"passed\": {},\n  \"verdict\": \"{}\"\n}}\n",
            self.passed,
            if self.passed { "PASS" } else { "FAIL" }
        ));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audits_current_executable() {
        let path = std::env::current_exe().expect("ruta del ejecutable de test");
        let report = audit_file(&path).expect("auditoría del ejecutable de test");

        assert!(matches!(
            report.architecture,
            Architecture::X86 | Architecture::X64
        ));
        assert_eq!(report.subsystem, 3);
        assert_eq!(
            report.machine,
            if report.architecture == Architecture::X64 {
                0x8664
            } else {
                0x014C
            }
        );
        assert!(
            report
                .imports
                .iter()
                .any(|dll| dll.name.eq_ignore_ascii_case("kernel32.dll"))
        );
        assert!(!report.imports.is_empty());
        assert!(!report.errors.iter().any(|issue| issue.code == "PARSE"));
    }

    #[test]
    fn audit_bytes_matches_audit_file() {
        let path = std::env::current_exe().expect("ruta del ejecutable de test");
        let from_file = audit_file(&path).expect("auditoría por archivo");
        let bytes = std::fs::read(&path).expect("lectura del ejecutable de test");
        let from_bytes = audit_bytes(&bytes).expect("auditoría por bytes");

        assert_eq!(from_file.passed, from_bytes.passed);
        assert_eq!(from_file.imports, from_bytes.imports);
        assert_eq!(from_file.subsystem_version, from_bytes.subsystem_version);
        assert!(from_file.to_json().contains("\"verdict\""));
    }

    #[test]
    fn require_manifest_makes_missing_manifest_blocking() {
        let path = std::env::current_exe().expect("ruta del ejecutable de test");
        let options = AuditOptions {
            require_manifest: true,
            ..AuditOptions::default()
        };
        let report = audit_file_with_options(&path, &options).expect("auditoría estricta");
        assert!(
            report
                .errors
                .iter()
                .any(|issue| issue.code == "MANIFEST_MISSING"
                    || issue.code == "MANIFEST_WIN7"
                    || issue.code == "MANIFEST_COMCTL6")
        );
        assert!(!report.passed);
    }

    #[test]
    fn require_icon_and_version_are_blocking_when_missing() {
        let path = std::env::current_exe().expect("ruta del ejecutable de test");
        let options = AuditOptions {
            require_icon: true,
            require_version: true,
            ..AuditOptions::default()
        };
        let report = audit_file_with_options(&path, &options).expect("auditoría estricta");
        // El binario de test de Cargo no lleva .rsrc generado.
        assert!(!report.has_icon);
        assert!(!report.has_version);
        assert!(report.errors.iter().any(|issue| issue.code == "ICON_MISSING"));
        assert!(
            report
                .errors
                .iter()
                .any(|issue| issue.code == "VERSION_MISSING")
        );
        assert!(!report.passed);
    }

    #[test]
    fn report_includes_section_breakdown_and_resources() {
        let path = std::env::current_exe().expect("ruta del ejecutable de test");
        let report = audit_file(&path).expect("auditoría del ejecutable de test");
        assert!(!report.sections.is_empty());
        let declared: usize = report
            .sections
            .iter()
            .map(|section| section.raw_size as usize)
            .sum();
        assert!(declared > 0);
        assert!(report.sections.iter().all(|section| !section.name.is_empty()));
        let json = report.to_json();
        for key in [
            "\"sections\"",
            "\"resources\"",
            "\"icon\"",
            "\"version_info\"",
            "\"percent\"",
        ] {
            assert!(json.contains(key), "falta {key} en el JSON");
        }
        assert_eq!(percent_of(1, 4), 25.0);
        assert_eq!(percent_of(5, 0), 0.0);
    }
}
