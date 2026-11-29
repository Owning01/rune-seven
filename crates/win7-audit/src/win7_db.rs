//! Baseline de compatibilidad con Windows 7 SP1.
//!
//! Clasifica DLLs y símbolos que no existen en una instalación limpia de
//! Windows 7 SP1, y valida el manifiesto embebido.

/// Resultado de clasificar una DLL importada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DllVerdict {
    Ok,
    Forbidden(&'static str),
    Crt(&'static str),
}

/// DLLs introducidas en Windows 8 o posteriores.
const FORBIDDEN_DLLS: &[&str] = &[
    "d3d12.dll",
    "dcomp.dll",
    "bcryptprimitives.dll",
    "shcore.dll",
    "combase.dll",
    "twinapi.dll",
    "twinapi.appcore.dll",
    "vulkan-1.dll",
    "d3dcompiler_47.dll",
];

/// CRT dinámicos que exigen VC++ Redistributable instalado.
const CRT_DLLS: &[&str] = &[
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "ucrtbase.dll",
    "concrt140.dll",
];

/// Símbolos inequívocamente posteriores a Windows 7, válidos para cualquier DLL.
const GLOBAL_WIN8_SYMBOLS: &[&str] = &[
    "waitonaddress",
    "wakebyaddresssingle",
    "wakebyaddressall",
    "getsystemtimepreciseasfiletime",
    "processprng",
];

/// Símbolos posteriores a Windows 7 agrupados por DLL del sistema.
const SYMBOLS_BY_DLL: &[(&str, &[&str])] = &[
    (
        "kernel32.dll",
        &[
            "setthreaddescription",
            "getthreaddescription",
            "virtualalloc2",
            "mapviewoffile3",
            "prefetchvirtualmemory",
            "createfile2",
            "copyfile2",
            "discardvirtualmemory",
            "offervirtualmemory",
            "setprocessinformation",
            "setthreadinformation",
            "getthreadinformation",
            "setthreadselectedcpusets",
            "getcurrentthreadstacklimits",
            "getoverlappedresultex",
        ],
    ),
    (
        "kernelbase.dll",
        &[
            "setthreaddescription",
            "getthreaddescription",
            "virtualalloc2",
            "mapviewoffile3",
            "prefetchvirtualmemory",
            "createfile2",
            "copyfile2",
            "discardvirtualmemory",
            "offervirtualmemory",
            "setprocessinformation",
            "setthreadinformation",
            "getthreadinformation",
            "setthreadselectedcpusets",
            "getcurrentthreadstacklimits",
            "getoverlappedresultex",
            "waitonaddress",
            "wakebyaddresssingle",
            "wakebyaddressall",
            "getsystemtimepreciseasfiletime",
        ],
    ),
    (
        "user32.dll",
        &[
            "setprocessdpiawarenesscontext",
            "getdpiforwindow",
            "getdpiforsystem",
            "adjustwindowrectexfordpi",
            "enablenonclientdpiscaling",
            "getsystemmetricsfordpi",
            "aredpiawarenesscontextsequal",
            "getthreaddpiawarenesscontext",
            "setthreaddpiawarenesscontext",
        ],
    ),
    (
        "ntdll.dll",
        &[
            "processprng",
            "rtlprocessprng",
            "waitonaddress",
            "wakebyaddresssingle",
            "wakebyaddressall",
        ],
    ),
    ("dwmapi.dll", &[]),
    ("advapi32.dll", &[]),
    ("shell32.dll", &[]),
    ("gdi32.dll", &[]),
    ("ws2_32.dll", &[]),
    ("bcrypt.dll", &["processprng"]),
    ("ole32.dll", &["roinitialize", "rouninitialize"]),
    (
        "shcore.dll",
        &[
            "setprocessdpiawareness",
            "getdpiformonitor",
            "getscalefactorformonitor",
        ],
    ),
    ("combase.dll", &["roinitialize", "rouninitialize"]),
    ("dcomp.dll", &["dcompositioncreatedevice"]),
    ("dxgi.dll", &["createdxgifactory2"]),
];

const WIN7_GUID: &str = "{35138b9a-5d96-4fbd-8e2d-a2440225f93a}";

fn normalize_dll_name(name: &str) -> String {
    let trimmed = name.trim();
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    file.to_ascii_lowercase()
}

/// Comprueba que la versión de subsistema sea como máximo 6.01.
pub fn subsystem_version_ok(version: (u16, u16)) -> bool {
    version.0 < 6 || (version.0 == 6 && version.1 <= 1)
}

/// Clasifica una DLL según el baseline de Windows 7 SP1.
pub fn classify_dll(name: &str) -> DllVerdict {
    let base = normalize_dll_name(name);

    if base.starts_with("api-ms-win-") {
        return DllVerdict::Forbidden("API set de Windows 8+: no existe en Win7 sin KB/redist");
    }
    if base.starts_with("ext-ms-") {
        return DllVerdict::Forbidden("API set extendido de Windows 8+: no existe en Win7 limpio");
    }
    if CRT_DLLS.contains(&base.as_str()) {
        return DllVerdict::Crt(
            "CRT dinámico: exige VC++ Redistributable; compilar con +crt-static",
        );
    }
    if FORBIDDEN_DLLS.contains(&base.as_str()) {
        return DllVerdict::Forbidden("DLL introducida después de Windows 7");
    }

    DllVerdict::Ok
}

/// Devuelve el motivo si un símbolo no está disponible en Windows 7 SP1.
pub fn win8_symbol(dll: &str, symbol: &str) -> Option<&'static str> {
    let name = symbol.trim().to_ascii_lowercase();
    if GLOBAL_WIN8_SYMBOLS.contains(&name.as_str()) {
        return Some("símbolo disponible solo en Windows 8 o posterior");
    }

    let base = normalize_dll_name(dll);
    for (known_dll, symbols) in SYMBOLS_BY_DLL {
        if *known_dll == base && symbols.contains(&name.as_str()) {
            return Some("símbolo disponible solo en Windows 8 o posterior");
        }
    }

    None
}

/// True si el manifiesto declara el GUID de compatibilidad con Windows 7.
pub fn manifest_has_win7(xml: &str) -> bool {
    let lower = xml.to_ascii_lowercase();
    lower.contains("supportedos") && lower.contains(WIN7_GUID)
}

/// True si el manifiesto declara Common Controls v6.
pub fn manifest_has_comctl6(xml: &str) -> bool {
    let lower = xml.to_ascii_lowercase();
    lower.contains("microsoft.windows.common-controls") && lower.contains("6.0.0.0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_blocking_dlls() {
        for name in [
            "d3d12.dll",
            "dcomp.dll",
            "bcryptprimitives.dll",
            "shcore.dll",
            "combase.dll",
            "twinapi.dll",
            "twinapi.appcore.dll",
            "vulkan-1.dll",
            "d3dcompiler_47.dll",
        ] {
            assert_ne!(classify_dll(name), DllVerdict::Ok, "{name}");
        }

        for name in [
            "vcruntime140.dll",
            "vcruntime140_1.dll",
            "msvcp140.dll",
            "ucrtbase.dll",
            "concrt140.dll",
        ] {
            assert!(matches!(classify_dll(name), DllVerdict::Crt(_)), "{name}");
        }

        assert!(matches!(
            classify_dll("api-ms-win-core-synch-l1-2-0.dll"),
            DllVerdict::Forbidden(_)
        ));
        assert!(matches!(
            classify_dll("EXT-MS-WIN-FOO.DLL"),
            DllVerdict::Forbidden(_)
        ));
        assert_eq!(classify_dll("kernel32.dll"), DllVerdict::Ok);
        assert_eq!(
            classify_dll("C:\\Windows\\System32\\user32.dll"),
            DllVerdict::Ok
        );
    }

    #[test]
    fn detects_win8_only_symbols() {
        assert!(win8_symbol("kernel32.dll", "WaitOnAddress").is_some());
        assert!(win8_symbol("kernel32.dll", "ProcessPrng").is_some());
        assert!(win8_symbol("bcryptprimitives.dll", "ProcessPrng").is_some());
        assert!(win8_symbol("user32.dll", "GetDpiForWindow").is_some());
        assert!(win8_symbol("advapi32.dll", "GetSystemTimePreciseAsFileTime").is_some());

        assert!(win8_symbol("kernel32.dll", "CreateFileW").is_none());
        assert!(win8_symbol("gdi32.dll", "BitBlt").is_none());
        assert!(win8_symbol("user32.dll", "CreateWindowExW").is_none());
        assert!(win8_symbol("kernel32.dll", "#5").is_none());
    }

    #[test]
    fn validates_manifest() {
        let xml = "<assembly><compatibility><supportedOS Id=\"{35138B9A-5D96-4FBD-8E2D-A2440225F93A}\"/></compatibility><dependency><dependentAssembly><assemblyIdentity name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\"/></dependentAssembly></dependency></assembly>";
        assert!(manifest_has_win7(xml));
        assert!(manifest_has_comctl6(xml));

        assert!(!manifest_has_win7("<assembly/>"));
        assert!(!manifest_has_comctl6("<assembly/>"));
    }

    #[test]
    fn validates_subsystem_version() {
        assert!(subsystem_version_ok((6, 1)));
        assert!(subsystem_version_ok((6, 0)));
        assert!(subsystem_version_ok((5, 1)));
        assert!(!subsystem_version_ok((6, 2)));
        assert!(!subsystem_version_ok((10, 0)));
    }
}
