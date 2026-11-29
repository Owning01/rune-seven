//! Generación del XML de manifiesto de aplicación para Windows 7 y superior.
//!
//! El manifiesto declara compatibilidad con Windows 7/8/8.1/10, dependencia de
//! ComCtl32 v6 (necesario para `SetWindowSubclass` en Windows 7), nivel de
//! ejecución `asInvoker` y, opcionalmente, conciencia de DPI.

/// Windows 7.
const WIN7_GUID: &str = "{35138b9a-5d96-4fbd-8e2d-a2440225f93a}";
/// Windows 8.
const WIN8_GUID: &str = "{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}";
/// Windows 8.1.
const WIN81_GUID: &str = "{1f676c76-80e1-4239-95bb-83d0f6d0da78}";
/// Windows 10 y Windows 11.
const WIN10_GUID: &str = "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}";

/// Sanitiza el nombre de la aplicación para usarlo como `assemblyIdentity`.
///
/// Solo se conservan letras ASCII, dígitos, guion, guion bajo y punto. Cualquier
/// otro carácter se sustituye por `_`. El resultado nunca está vacío.
pub(crate) fn sanitize_name(app_name: &str) -> String {
    let mut name = String::with_capacity(app_name.len());
    for ch in app_name.chars().take(64) {
        let valid = ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.');
        name.push(if valid { ch } else { '_' });
    }
    if name.is_empty() {
        name.push_str("RuneApp");
    }
    name
}

/// Escapa los cinco caracteres que tienen significado especial en XML.
pub(crate) fn escape_attribute(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Genera el manifiesto XML completo, terminado en una nueva línea.
pub(crate) fn generate(app_name: &str, dpi_aware: bool) -> String {
    let name = escape_attribute(&sanitize_name(app_name));
    let dpi = if dpi_aware {
        concat!(
            "    <application xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n",
            "      <windowsSettings>\n",
            "        <dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/PM</dpiAware>\n",
            "        <dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2, PerMonitor</dpiAwareness>\n",
            "      </windowsSettings>\n",
            "    </application>\n"
        )
    } else {
        ""
    };

    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">\n",
            "  <assemblyIdentity type=\"win32\" name=\"{name}\" version=\"1.0.0.0\" processorArchitecture=\"*\" />\n",
            "  <compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\">\n",
            "    <application>\n",
            "      <supportedOS Id=\"{win7}\" />\n",
            "      <supportedOS Id=\"{win8}\" />\n",
            "      <supportedOS Id=\"{win81}\" />\n",
            "      <supportedOS Id=\"{win10}\" />\n",
            "    </application>\n",
            "  </compatibility>\n",
            "  <dependency>\n",
            "    <dependentAssembly>\n",
            "      <assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\" />\n",
            "    </dependentAssembly>\n",
            "  </dependency>\n",
            "  <trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n",
            "    <security>\n",
            "      <requestedPrivileges>\n",
            "        <requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\" />\n",
            "      </requestedPrivileges>\n",
            "    </security>\n",
            "  </trustInfo>\n",
            "{dpi}",
            "</assembly>\n"
        ),
        name = name,
        win7 = WIN7_GUID,
        win8 = WIN8_GUID,
        win81 = WIN81_GUID,
        win10 = WIN10_GUID,
        dpi = dpi,
    )
}

#[cfg(test)]
mod tests {
    use super::{WIN7_GUID, WIN8_GUID, WIN81_GUID, WIN10_GUID, escape_attribute, generate, sanitize_name};

    /// Comprueba que todas las etiquetas se abren y cierran en orden.
    fn assert_well_formed(xml: &str) {
        let mut stack: Vec<&str> = Vec::new();
        let mut rest = xml;
        while let Some(start) = rest.find('<') {
            let after = &rest[start + 1..];
            let end = after.find('>').expect("tag sin cierre");
            let raw = &after[..end];
            let token = raw.trim();
            if let Some(name) = token.strip_prefix('/') {
                let open = stack.pop().expect("cierre sin apertura");
                assert_eq!(open, name.trim(), "etiquetas desbalanceadas");
            } else if token.starts_with('?') || token.starts_with('!') {
                // Declaración XML o comentario: sin efecto en la pila.
            } else {
                let name = token.split_whitespace().next().expect("etiqueta vacía");
                let name = name.strip_suffix('/').unwrap_or(name);
                if !token.ends_with('/') {
                    stack.push(name);
                }
            }
            rest = &after[end + 1..];
        }
        assert!(stack.is_empty(), "etiquetas sin cerrar: {stack:?}");
    }

    #[test]
    fn includes_all_supported_os_guids() {
        let xml = generate("TestApp", true);
        for guid in [WIN7_GUID, WIN8_GUID, WIN81_GUID, WIN10_GUID] {
            assert!(xml.contains(&format!("Id=\"{guid}\"")), "falta {guid}");
        }
        assert_eq!(xml.matches("<supportedOS ").count(), 4);
    }

    #[test]
    fn includes_comctl_v6_dependency() {
        let xml = generate("TestApp", true);
        assert!(xml.contains("name=\"Microsoft.Windows.Common-Controls\""));
        assert!(xml.contains("version=\"6.0.0.0\""));
        assert!(xml.contains("publicKeyToken=\"6595b64144ccf1df\""));
        assert!(xml.contains("processorArchitecture=\"*\""));
        assert!(xml.contains("<dependency>"));
        assert!(xml.contains("<dependentAssembly>"));
    }

    #[test]
    fn includes_trust_info() {
        let xml = generate("TestApp", true);
        assert!(xml.contains("<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\">"));
        assert!(xml.contains("level=\"asInvoker\""));
        assert!(xml.contains("uiAccess=\"false\""));
    }

    #[test]
    fn dpi_block_depends_on_flag() {
        let with_dpi = generate("TestApp", true);
        assert!(with_dpi.contains("<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/PM</dpiAware>"));
        assert!(with_dpi.contains("<dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2, PerMonitor</dpiAwareness>"));

        let without_dpi = generate("TestApp", false);
        assert!(!without_dpi.contains("dpiAware"));
        assert!(!without_dpi.contains("dpiAwareness"));
    }

    #[test]
    fn sanitizes_application_name() {
        assert_eq!(sanitize_name("Mi App&Co"), "Mi_App_Co");
        assert_eq!(sanitize_name(""), "RuneApp");
        assert_eq!(sanitize_name(&"a".repeat(100)).len(), 64);
        let xml = generate("Mi App&Co", true);
        assert!(xml.contains("name=\"Mi_App_Co\""));
        assert!(!xml.contains("App&Co"));
    }

    #[test]
    fn escapes_xml_attribute_values() {
        assert_eq!(escape_attribute("a&b<c>\"d'e"), "a&amp;b&lt;c&gt;&quot;d&apos;e");
    }

    #[test]
    fn generated_xml_is_well_formed() {
        for dpi in [true, false] {
            let xml = generate("Rune & <App>", dpi);
            assert_well_formed(&xml);
            assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"));
            assert!(xml.ends_with("</assembly>\n"));
        }
    }
}
