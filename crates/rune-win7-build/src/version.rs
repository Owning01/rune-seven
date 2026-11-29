//! Generación del recurso VS_VERSION_INFO (RT_VERSION) en Rust puro.
//!
//! La estructura es un árbol de bloques alineados a 4 bytes:
//!
//! - VS_VERSION_INFO: raíz, wType = 0, wValueLength = 52.
//!   - VS_FIXEDFILEINFO: 52 bytes binarios con firma 0xFEEF04BD.
//!   - StringFileInfo (wType = 1):
//!     - 040904B0 (idioma 0x0409 y code page 0x04B0).
//!       - CompanyName, FileDescription, FileVersion, LegalCopyright,
//!         ProductName y ProductVersion.
//!   - VarFileInfo (wType = 1):
//!     - Translation (wType = 0, valor 0x04B00409).
//!
//! Cada bloque mide 6 + clave UTF-16LE + padding + valor + hijos, y su
//! wLength incluye el padding final. Para las cadenas, wValueLength cuenta
//! unidades UTF-16 incluido el terminador NUL. El resultado es el blob exacto
//! que Windows espera dentro de un recurso RT_VERSION; no se invoca rc.exe.

/// Firma de VS_FIXEDFILEINFO.
pub(crate) const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;
/// Versión de la estructura VS_FIXEDFILEINFO.
const VS_FFI_STRUCVERSION: u32 = 0x0001_0000;
/// VS_FFI_FILEFLAGSMASK.
const FILE_FLAGS_MASK: u32 = 0x003F;
/// VOS_NT_WINDOWS32.
const VOS_NT_WINDOWS32: u32 = 0x0004_0004;
/// VFT_APP.
const VFT_APP: u32 = 1;
/// Identificador de idioma de los recursos: inglés de EE. UU.
pub(crate) const LANGUAGE: u16 = 0x0409;
/// Code page Unicode (1200).
pub(crate) const CODEPAGE: u16 = 0x04B0;
/// Tamaño en bytes de VS_FIXEDFILEINFO.
pub(crate) const FIXED_FILE_INFO_LEN: u16 = 52;

/// Datos que se escriben en el recurso de versión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VersionInfo {
    /// Versión del archivo: mayor, menor, parche, build.
    pub(crate) file_version: (u16, u16, u16, u16),
    /// Versión del producto. Normalmente igual a la del archivo.
    pub(crate) product_version: (u16, u16, u16, u16),
    /// Nombre del producto visible en las propiedades del .exe.
    pub(crate) product_name: String,
    /// Descripción del archivo. Si está vacía se usa el nombre del producto.
    pub(crate) file_description: String,
    /// Empresa u autor. Si está vacía, la cadena se omite.
    pub(crate) company_name: String,
    /// Copyright. Si está vacío, la cadena se omite.
    pub(crate) legal_copyright: String,
}

/// Redondea una longitud al múltiplo de 4 superior.
fn align4(len: usize) -> usize {
    len.div_ceil(4) * 4
}

/// Escribe un u16 little-endian al final del búfer.
fn put_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Escribe un u32 little-endian al final del búfer.
fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Escribe una clave UTF-16LE terminada en NUL al final del búfer.
fn put_key(body: &mut Vec<u8>, key: &str) {
    for unit in key.encode_utf16() {
        body.extend_from_slice(&unit.to_le_bytes());
    }
    body.extend_from_slice(&[0, 0]);
}

/// Agrega ceros hasta que el bloque completo quede alineado a 4 bytes.
///
/// La alineación se mide desde el inicio del bloque, que arranca con los tres
/// WORD de cabecera (6 bytes); por eso el prefijo es 6 y no cero.
fn pad_to_dword(body: &mut Vec<u8>) {
    let total = 6usize.saturating_add(body.len());
    let padded = align4(total);
    body.resize(body.len().saturating_add(padded - total), 0);
}

/// Serializa un bloque con hijos y valor binario.
///
/// wLength se calcula sobre el resultado final, ya con el padding.
fn encode_block(key: &str, kind: u16, value_len: u16, value: &[u8], children: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    put_key(&mut body, key);
    pad_to_dword(&mut body);
    body.extend_from_slice(value);
    pad_to_dword(&mut body);
    body.extend_from_slice(children);
    pad_to_dword(&mut body);

    let total = 6usize
        .checked_add(body.len())
        .and_then(|len| u16::try_from(len).ok())
        .unwrap_or(u16::MAX);
    let mut out = Vec::with_capacity(usize::from(total));
    put_u16(&mut out, total);
    put_u16(&mut out, value_len);
    put_u16(&mut out, kind);
    out.extend_from_slice(&body);
    out
}

/// Serializa una cadena: wType = 1 y wValueLength en unidades UTF-16.
fn encode_string(key: &str, text: &str) -> Vec<u8> {
    let mut value = Vec::new();
    let mut units = 0u16;
    for unit in text.encode_utf16() {
        value.extend_from_slice(&unit.to_le_bytes());
        units = units.saturating_add(1);
    }
    value.extend_from_slice(&[0, 0]);
    encode_block(key, 1, units.saturating_add(1), &value, &[])
}

/// Empaqueta una versión de cuatro componentes en dos DWORD.
fn pack_version(version: (u16, u16, u16, u16)) -> (u32, u32) {
    let high = (u32::from(version.0) << 16) | u32::from(version.1);
    let low = (u32::from(version.2) << 16) | u32::from(version.3);
    (high, low)
}

/// Serializa los 52 bytes de VS_FIXEDFILEINFO.
fn encode_fixed_file_info(info: &VersionInfo) -> Vec<u8> {
    let (file_high, file_low) = pack_version(info.file_version);
    let (product_high, product_low) = pack_version(info.product_version);
    let mut out = Vec::with_capacity(usize::from(FIXED_FILE_INFO_LEN));
    put_u32(&mut out, VS_FFI_SIGNATURE);
    put_u32(&mut out, VS_FFI_STRUCVERSION);
    put_u32(&mut out, file_high);
    put_u32(&mut out, file_low);
    put_u32(&mut out, product_high);
    put_u32(&mut out, product_low);
    put_u32(&mut out, FILE_FLAGS_MASK);
    put_u32(&mut out, 0);
    put_u32(&mut out, VOS_NT_WINDOWS32);
    put_u32(&mut out, VFT_APP);
    put_u32(&mut out, 0); // dwFileSubtype
    put_u32(&mut out, 0); // dwFileDateMS
    put_u32(&mut out, 0); // dwFileDateLS
    out
}

/// Texto de versión con los cuatro componentes separados por puntos.
pub(crate) fn format_file_version(version: (u16, u16, u16, u16)) -> String {
    format!("{}.{}.{}.{}", version.0, version.1, version.2, version.3)
}

/// Genera el blob completo del recurso RT_VERSION.
///
/// Las cadenas vacías de empresa y copyright se omiten; FileVersion,
/// ProductVersion, ProductName y FileDescription siempre se escriben.
pub(crate) fn build(info: &VersionInfo) -> Vec<u8> {
    let table_key = format!("{:04X}{:04X}", LANGUAGE, CODEPAGE);

    let mut strings = Vec::new();
    if !info.company_name.is_empty() {
        strings.extend_from_slice(&encode_string("CompanyName", &info.company_name));
    }
    let description = if info.file_description.is_empty() {
        info.product_name.as_str()
    } else {
        info.file_description.as_str()
    };
    if !description.is_empty() {
        strings.extend_from_slice(&encode_string("FileDescription", description));
    }
    strings.extend_from_slice(&encode_string(
        "FileVersion",
        &format_file_version(info.file_version),
    ));
    if !info.legal_copyright.is_empty() {
        strings.extend_from_slice(&encode_string("LegalCopyright", &info.legal_copyright));
    }
    if !info.product_name.is_empty() {
        strings.extend_from_slice(&encode_string("ProductName", &info.product_name));
    }
    strings.extend_from_slice(&encode_string(
        "ProductVersion",
        &format_file_version(info.product_version),
    ));

    let string_table = encode_block(&table_key, 1, 0, &[], &strings);
    let string_file_info = encode_block("StringFileInfo", 1, 0, &[], &string_table);

    // DWORD Translation: idioma en el word bajo, code page en el word alto.
    let translation = (u32::from(CODEPAGE) << 16) | u32::from(LANGUAGE);
    let var = encode_block("Translation", 0, 4, &translation.to_le_bytes(), &[]);
    let var_file_info = encode_block("VarFileInfo", 1, 0, &[], &var);

    let mut children = Vec::with_capacity(string_file_info.len() + var_file_info.len());
    children.extend_from_slice(&string_file_info);
    children.extend_from_slice(&var_file_info);

    let fixed = encode_fixed_file_info(info);
    encode_block("VS_VERSION_INFO", 0, FIXED_FILE_INFO_LEN, &fixed, &children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> VersionInfo {
        VersionInfo {
            file_version: (1, 2, 3, 4),
            product_version: (1, 2, 0, 0),
            product_name: "Mi Producto".to_string(),
            file_description: "Prueba".to_string(),
            company_name: "Runew7".to_string(),
            legal_copyright: "MIT".to_string(),
        }
    }

    fn u16_at(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    /// Devuelve la clave UTF-16LE del bloque que empieza en offset.
    fn key_at(bytes: &[u8], offset: usize) -> String {
        let mut units = Vec::new();
        let mut at = offset + 6;
        loop {
            let unit = u16_at(bytes, at);
            if unit == 0 {
                break;
            }
            units.push(unit);
            at += 2;
        }
        String::from_utf16_lossy(&units)
    }

    /// Desplazamiento del valor (o de los hijos) de un bloque.
    fn value_at(bytes: &[u8], offset: usize) -> usize {
        let mut at = offset + 6;
        while u16_at(bytes, at) != 0 {
            at += 2;
        }
        at += 2;
        at.div_ceil(4) * 4
    }

    /// Texto UTF-16LE del blob completo, para buscar claves.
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
    fn root_block_has_valid_header_and_length() {
        let blob = build(&sample());
        assert_eq!(blob.len() % 4, 0, "el bloque debe terminar alineado");
        assert_eq!(usize::from(u16_at(&blob, 0)), blob.len(), "wLength exacto");
        assert_eq!(u16_at(&blob, 2), FIXED_FILE_INFO_LEN, "wValueLength raíz");
        assert_eq!(u16_at(&blob, 4), 0, "wType raíz es binario");
        assert_eq!(key_at(&blob, 0), "VS_VERSION_INFO");
    }

    #[test]
    fn fixed_file_info_has_signature_and_versions() {
        let blob = build(&sample());
        let value = value_at(&blob, 0);
        assert_eq!(u32_at(&blob, value), VS_FFI_SIGNATURE);
        assert_eq!(u32_at(&blob, value + 4), VS_FFI_STRUCVERSION);
        assert_eq!(u32_at(&blob, value + 8), 0x0001_0002);
        assert_eq!(u32_at(&blob, value + 12), 0x0003_0004);
        assert_eq!(u32_at(&blob, value + 16), 0x0001_0002);
        assert_eq!(u32_at(&blob, value + 20), 0);
        assert_eq!(u32_at(&blob, value + 24), FILE_FLAGS_MASK);
        assert_eq!(u32_at(&blob, value + 32), VOS_NT_WINDOWS32);
        assert_eq!(u32_at(&blob, value + 36), VFT_APP);
        assert_eq!(usize::from(FIXED_FILE_INFO_LEN), 52);
    }

    #[test]
    fn string_file_info_contains_declared_strings() {
        let blob = build(&sample());
        let text = wide_text(&blob);
        for key in [
            "StringFileInfo",
            "040904B0",
            "CompanyName",
            "FileDescription",
            "FileVersion",
            "LegalCopyright",
            "ProductName",
            "ProductVersion",
        ] {
            assert!(text.contains(key), "falta la clave {key}");
        }
        assert!(text.contains("Mi Producto"));
        assert!(text.contains("Runew7"));
        assert!(text.contains("1.2.3.4"));
        assert!(text.contains("1.2.0.0"));
    }

    #[test]
    fn var_file_info_translation_uses_language_then_codepage() {
        let blob = build(&sample());
        let translation = (0..blob.len().saturating_sub(4))
            .step_by(2)
            .find(|offset| key_at(&blob, *offset) == "Translation")
            .expect("bloque Translation presente");
        assert_eq!(u16_at(&blob, translation + 2), 4, "wValueLength = 4 bytes");
        assert_eq!(u16_at(&blob, translation + 4), 0, "wType binario");
        assert_eq!(u32_at(&blob, value_at(&blob, translation)), 0x04B0_0409);
    }

    #[test]
    fn empty_optional_strings_are_omitted() {
        let info = VersionInfo {
            company_name: String::new(),
            legal_copyright: String::new(),
            file_description: String::new(),
            ..sample()
        };
        let blob = build(&info);
        let text = wide_text(&blob);
        assert!(!text.contains("CompanyName"));
        assert!(!text.contains("LegalCopyright"));
        assert!(text.contains("FileDescription"));
        assert!(text.contains("Mi Producto"), "usa el nombre del producto");
    }

    #[test]
    fn version_formatting_keeps_all_components() {
        assert_eq!(format_file_version((1, 2, 3, 4)), "1.2.3.4");
        assert_eq!(format_file_version((0, 0, 0, 0)), "0.0.0.0");
    }
}
