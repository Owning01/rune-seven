//! CLI `win7-audit`: verifica que un PE sea compatible con Windows 7 SP1.

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use win7_audit::win7_db::subsystem_version_ok;
use win7_audit::{
    AuditOptions, AuditReport, audit_file_with_options, format_version, percent_of,
    subsystem_name,
};

fn usage() -> &'static str {
    "Uso: win7-audit <ruta-exe> [--json] [--require-manifest] [--require-icon] [--require-version]\n\n\
     Opciones:\n  \
     --json              Imprime el informe como JSON.\n  \
     --require-manifest  Hace obligatorio el manifiesto Win7 + ComCtl32 v6.\n  \
     --require-icon      Hace obligatorio el recurso RT_GROUP_ICON (ícono).\n  \
     --require-version   Hace obligatorio el recurso RT_VERSION (VS_VERSION_INFO).\n  \
     -h, --help          Muestra esta ayuda.\n\n\
     Código de salida: 0 = PASS, 1 = FAIL, 2 = error de entrada."
}

fn yes(value: bool) -> &'static str {
    if value { "SÍ" } else { "NO" }
}

fn render_text(report: &AuditReport) -> String {
    let mut out = String::new();

    out.push_str(&format!("Archivo: {}\n", report.file));
    out.push_str(&format!(
        "Tamaño: {} bytes ({:.2} MB)\n",
        report.size_bytes,
        report.size_bytes as f64 / (1024.0 * 1024.0)
    ));
    out.push_str(&format!(
        "Arquitectura: {} (machine {:#06x})\n",
        report.architecture.as_str(),
        report.machine
    ));
    out.push_str(&format!(
        "Versión de OS: {}\n",
        format_version(report.os_version)
    ));
    out.push_str(&format!(
        "Subsistema: {}\n",
        subsystem_name(report.subsystem)
    ));
    let version_state = if subsystem_version_ok(report.subsystem_version) {
        "OK"
    } else {
        "FAIL"
    };
    out.push_str(&format!(
        "Versión de subsistema: {} [{}]\n",
        format_version(report.subsystem_version),
        version_state
    ));
    out.push_str(&format!(
        "Manifiesto: {} | Win7 GUID: {} | ComCtl32 v6: {}\n",
        if report.manifest.is_some() {
            "presente"
        } else {
            "ausente"
        },
        yes(report.manifest_win7),
        yes(report.manifest_comctl6)
    ));
    out.push_str(&format!(
        "Icono: {} | Versión embebida: {}\n",
        if report.has_icon { "presente" } else { "ausente" },
        if report.has_version {
            "presente"
        } else {
            "ausente"
        }
    ));

    out.push_str(&format!("DLLs importadas ({}) :\n", report.imports.len()));
    for dll in &report.imports {
        out.push_str(&format!(
            "  - {} ({} símbolos)\n",
            dll.name,
            dll.symbols.len()
        ));
        for symbol in &dll.symbols {
            out.push_str(&format!("      {symbol}\n"));
        }
    }

    out.push_str(&format!(
        "DLLs delay-loaded ({}) :\n",
        report.delay_imports.len()
    ));
    for dll in &report.delay_imports {
        out.push_str(&format!(
            "  - {} ({} símbolos)\n",
            dll.name,
            dll.symbols.len()
        ));
    }

    out.push_str(&format!("Secciones PE ({}) :\n", report.sections.len()));
    for section in &report.sections {
        out.push_str(&format!(
            "  - {:<10} {:>9} bytes  {:>5.1} %\n",
            section.name,
            section.raw_size,
            percent_of(section.raw_size as usize, report.size_bytes)
        ));
    }

    if !report.resources.is_empty() {
        out.push_str(&format!("Recursos .rsrc ({}) :\n", report.resources.len()));
        for kind in &report.resources {
            out.push_str(&format!(
                "  - {} ({}): {} hojas, {} bytes\n",
                kind.name, kind.id, kind.leaves, kind.bytes
            ));
        }
    }

    out.push_str(&format!(
        "Errores bloqueantes ({}) :\n",
        report.errors.len()
    ));
    for issue in &report.errors {
        out.push_str(&format!("  [{}] {}\n", issue.code, issue.message));
    }

    out.push_str(&format!("Advertencias ({}) :\n", report.warnings.len()));
    for issue in &report.warnings {
        out.push_str(&format!("  [{}] {}\n", issue.code, issue.message));
    }

    out.push_str(&format!(
        "VEREDICTO: {}\n",
        if report.passed { "PASS" } else { "FAIL" }
    ));
    out
}

fn main() -> ExitCode {
    let mut path: Option<PathBuf> = None;
    let mut json = false;
    let mut require_manifest = false;
    let mut require_icon = false;
    let mut require_version = false;
    let mut help = false;
    let mut invalid: Option<String> = None;

    for argument in env::args_os().skip(1) {
        let text = argument.to_string_lossy();
        match text.as_ref() {
            "--json" => json = true,
            "--require-manifest" => require_manifest = true,
            "--require-icon" => require_icon = true,
            "--require-version" => require_version = true,
            "-h" | "--help" => help = true,
            value if value.starts_with('-') => {
                invalid = Some(format!("opción desconocida: {value}"));
            }
            value => {
                if path.is_some() {
                    invalid = Some("solo se acepta una ruta".to_string());
                } else {
                    path = Some(PathBuf::from(value));
                }
            }
        }
    }

    if help {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    if let Some(reason) = invalid {
        eprintln!("Error: {reason}\n\n{}", usage());
        return ExitCode::from(2);
    }
    let Some(path) = path else {
        eprintln!("Error: falta la ruta del ejecutable.\n\n{}", usage());
        return ExitCode::from(2);
    };

    let options = AuditOptions {
        require_manifest,
        require_icon,
        require_version,
    };
    let report = match audit_file_with_options(&path, &options) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::from(2);
        }
    };

    let output = if json {
        report.to_json()
    } else {
        render_text(&report)
    };
    let mut stdout = io::stdout().lock();
    drop(writeln!(stdout, "{output}"));
    drop(stdout.flush());

    if report.passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
