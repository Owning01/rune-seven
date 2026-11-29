//! Parser PE32 y PE32+ sin dependencias externas y libre de panics.
//!
//! Cada lectura pasa por `read_u16`, `read_u32`, `read_u64` o `read_slice`, que
//! comprueban los límites antes de indexar. Las tablas se recorren con un
//! máximo de entradas para evitar bucles infinitos en archivos corruptos.
//!
//! El directorio `.rsrc` se recorre completo y se exige EXACTAMENTE tres
//! niveles (tipo → nombre → idioma → `IMAGE_RESOURCE_DATA_ENTRY`) en todos los
//! tipos. Un cuarto nivel devuelve error porque Windows rechaza ese ejecutable
//! con `ERROR_BAD_EXE_FORMAT` (error 193).

use crate::{Architecture, ImportedDll};

/// Datos relevantes extraídos de la cabecera y las tablas PE.
#[derive(Debug, Clone)]
pub struct PeInfo {
    pub architecture: Architecture,
    pub machine: u16,
    pub os_version: (u16, u16),
    pub subsystem_version: (u16, u16),
    pub subsystem: u16,
    pub image_base: u64,
    pub imports: Vec<ImportedDll>,
    pub delay_imports: Vec<ImportedDll>,
    pub manifest: Option<String>,
    /// True cuando existe RT_GROUP_ICON con al menos un recurso hoja.
    pub has_icon: bool,
    /// True cuando existe RT_VERSION con al menos un recurso hoja.
    pub has_version: bool,
    /// Tipos de recurso de .rsrc, ordenados por ID ascendente.
    pub resources: Vec<ResourceType>,
    /// Secciones PE con nombre y tamaños, en el orden del archivo.
    pub sections: Vec<Section>,
}

/// Un tipo de recurso del directorio .rsrc (por ejemplo RT_ICON o RT_MANIFEST).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceType {
    /// Identificador numérico del tipo.
    pub id: u32,
    /// Nombre simbólico cuando el ID es conocido.
    pub name: &'static str,
    /// Cantidad de recursos hoja (cada par nombre + idioma).
    pub leaves: usize,
    /// Bytes totales declarados por los blobs de este tipo.
    pub bytes: usize,
    /// RVA del primer blob del tipo.
    pub first_rva: u32,
    /// Tamaño del primer blob del tipo.
    pub first_size: u32,
}

/// Nombre simbólico de un tipo de recurso según windows.h.
pub fn resource_type_name(id: u32) -> &'static str {
    match id {
        1 => "RT_CURSOR",
        2 => "RT_BITMAP",
        3 => "RT_ICON",
        4 => "RT_MENU",
        5 => "RT_DIALOG",
        6 => "RT_STRING",
        7 => "RT_FONTDIR",
        8 => "RT_FONT",
        9 => "RT_ACCELERATOR",
        10 => "RT_RCDATA",
        11 => "RT_MESSAGETABLE",
        12 => "RT_GROUP_CURSOR",
        14 => "RT_GROUP_ICON",
        16 => "RT_VERSION",
        17 => "RT_DLGINCLUDE",
        19 => "RT_PLUGPLAY",
        20 => "RT_VXD",
        21 => "RT_ANICURSOR",
        22 => "RT_ANIICON",
        23 => "RT_HTML",
        24 => "RT_MANIFEST",
        _ => "desconocido",
    }
}

/// Cabecera de sección tal como se usa para traducir RVA a offset de archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Nombre de la sección sin los ceros de relleno.
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_size: u32,
    pub raw_offset: u32,
}

const MAX_SECTIONS: usize = 4096;
const MAX_RESOURCE_TYPES: usize = 64;
const MAX_RESOURCE_LEAVES: usize = 8192;
const MAX_DESCRIPTORS: usize = 4096;
const MAX_SYMBOLS: usize = 65_536;
const MAX_STRING_LEN: usize = 4096;
const MAX_RESOURCE_ENTRIES: usize = 2048;
const MAX_MANIFEST_BYTES: usize = 16 * 1024 * 1024;

/// Devuelve un segmento con chequeo de desbordamiento y de límites.
pub fn read_slice<'a>(
    data: &'a [u8],
    offset: usize,
    len: usize,
    what: &str,
) -> Result<&'a [u8], String> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| format!("{what}: desbordamiento de offset"))?;
    data.get(offset..end).ok_or_else(|| {
        format!(
            "{what}: fuera de límites (offset {offset}, longitud {len}, tamaño {})",
            data.len()
        )
    })
}

/// Lee un entero little-endian de 16 bits.
pub fn read_u16(data: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = read_slice(data, offset, 2, "u16")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Lee un entero little-endian de 32 bits.
pub fn read_u32(data: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = read_slice(data, offset, 4, "u32")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Lee un entero little-endian de 64 bits.
pub fn read_u64(data: &[u8], offset: usize) -> Result<u64, String> {
    let bytes = read_slice(data, offset, 8, "u64")?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

/// Traduce una RVA a un offset del archivo.
///
/// Primero busca la sección que contiene la RVA. Si la RVA cae en los headers
/// y no pertenece a ninguna sección, se usa directamente. Devuelve `None`
/// cuando los datos están sin inicializar o fuera del archivo.
pub fn rva_to_offset(
    rva: u32,
    sections: &[Section],
    size_of_headers: u32,
    data_len: usize,
) -> Option<usize> {
    for section in sections {
        if rva < section.virtual_address {
            continue;
        }
        let delta = rva - section.virtual_address;
        let span = section.virtual_size.max(section.raw_size);
        if delta >= span {
            continue;
        }
        if delta >= section.raw_size {
            return None;
        }
        let offset = (section.raw_offset as u64).checked_add(u64::from(delta))?;
        if offset >= data_len as u64 {
            return None;
        }
        return usize::try_from(offset).ok();
    }

    let header_offset = u64::from(rva);
    if header_offset < u64::from(size_of_headers) && header_offset < data_len as u64 {
        usize::try_from(header_offset).ok()
    } else {
        None
    }
}

fn read_cstr(data: &[u8], offset: usize, what: &str) -> Result<String, String> {
    let tail = data
        .get(offset..)
        .ok_or_else(|| format!("{what}: offset {offset} fuera de límites"))?;
    let end = tail
        .iter()
        .take(MAX_STRING_LEN)
        .position(|byte| *byte == 0)
        .ok_or_else(|| format!("{what}: falta el terminador NUL"))?;
    Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
}

fn va_to_rva(value: u32, image_base: u64) -> u32 {
    let address = u64::from(value);
    if address >= image_base {
        u32::try_from(address - image_base).unwrap_or(value)
    } else {
        value
    }
}

/// Parsea una tabla de thunks y devuelve los símbolos importados.
fn parse_thunks(
    data: &[u8],
    sections: &[Section],
    size_of_headers: u32,
    table_offset: usize,
    is64: bool,
    image_base: u64,
    use_va: bool,
) -> Result<Vec<String>, String> {
    let step = if is64 { 8usize } else { 4usize };
    let ordinal_flag = if is64 { 1u64 << 63 } else { 1u64 << 31 };
    let mut symbols = Vec::new();

    for index in 0..MAX_SYMBOLS {
        let advance = index
            .checked_mul(step)
            .ok_or_else(|| "tabla de thunks: desbordamiento de índice".to_string())?;
        let offset = table_offset
            .checked_add(advance)
            .ok_or_else(|| "tabla de thunks: desbordamiento de offset".to_string())?;

        let value = if is64 {
            read_u64(data, offset)?
        } else {
            u64::from(read_u32(data, offset)?)
        };
        if value == 0 {
            break;
        }

        if value & ordinal_flag != 0 && (value & !ordinal_flag) <= 0xFFFF {
            let ordinal = (value & 0xFFFF) as u16;
            symbols.push(format!("#{ordinal}"));
            continue;
        }

        let raw_rva = if use_va && value >= image_base {
            value - image_base
        } else {
            value
        };
        let name_rva = u32::try_from(raw_rva)
            .map_err(|_| format!("RVA de símbolo fuera de rango: {value:#x}"))?;
        let name_offset = rva_to_offset(name_rva, sections, size_of_headers, data.len())
            .ok_or_else(|| format!("RVA de símbolo no mapeada: {name_rva:#x}"))?;
        read_u16(data, name_offset)?;
        let string_offset = name_offset
            .checked_add(2)
            .ok_or_else(|| "nombre de símbolo: desbordamiento de offset".to_string())?;
        let name = read_cstr(data, string_offset, "nombre de símbolo")?;
        symbols.push(name);
    }

    Ok(symbols)
}

fn parse_import_table(
    data: &[u8],
    sections: &[Section],
    size_of_headers: u32,
    directory: (u32, u32),
    is64: bool,
    image_base: u64,
) -> Result<Vec<ImportedDll>, String> {
    let (rva, size) = directory;
    let mut result = Vec::new();
    if rva == 0 {
        return Ok(result);
    }

    let base = rva_to_offset(rva, sections, size_of_headers, data.len())
        .ok_or_else(|| format!("tabla de importaciones: RVA {rva:#x} no mapeada"))?;
    let limit = if size == 0 {
        MAX_DESCRIPTORS
    } else {
        (size as usize / 20).min(MAX_DESCRIPTORS)
    };

    for index in 0..limit {
        let advance = index
            .checked_mul(20)
            .ok_or_else(|| "descriptor de importación: desbordamiento de índice".to_string())?;
        let offset = base
            .checked_add(advance)
            .ok_or_else(|| "descriptor de importación: desbordamiento de offset".to_string())?;

        let original_first_thunk = read_u32(data, offset)?;
        let name_rva = read_u32(data, offset + 12)?;
        let first_thunk = read_u32(data, offset + 16)?;

        if original_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            break;
        }
        if name_rva == 0 {
            return Err("descriptor de importación sin nombre de DLL".to_string());
        }

        let name_offset = rva_to_offset(name_rva, sections, size_of_headers, data.len())
            .ok_or_else(|| format!("nombre de DLL importada: RVA {name_rva:#x} no mapeada"))?;
        let name = read_cstr(data, name_offset, "nombre de DLL importada")?;

        let thunk_rva = if original_first_thunk != 0 {
            original_first_thunk
        } else {
            first_thunk
        };
        let symbols = if thunk_rva == 0 {
            Vec::new()
        } else {
            let thunk_offset = rva_to_offset(thunk_rva, sections, size_of_headers, data.len())
                .ok_or_else(|| format!("tabla de thunks: RVA {thunk_rva:#x} no mapeada"))?;
            parse_thunks(
                data,
                sections,
                size_of_headers,
                thunk_offset,
                is64,
                image_base,
                false,
            )?
        };

        result.push(ImportedDll { name, symbols });
    }

    Ok(result)
}

fn parse_delay_imports(
    data: &[u8],
    sections: &[Section],
    size_of_headers: u32,
    directory: (u32, u32),
    is64: bool,
    image_base: u64,
) -> Result<Vec<ImportedDll>, String> {
    let (rva, size) = directory;
    let mut result = Vec::new();
    if rva == 0 {
        return Ok(result);
    }

    let base = rva_to_offset(rva, sections, size_of_headers, data.len())
        .ok_or_else(|| format!("tabla de delay-imports: RVA {rva:#x} no mapeada"))?;
    let limit = if size == 0 {
        MAX_DESCRIPTORS
    } else {
        (size as usize / 32).min(MAX_DESCRIPTORS)
    };

    for index in 0..limit {
        let advance = index
            .checked_mul(32)
            .ok_or_else(|| "descriptor de delay-import: desbordamiento de índice".to_string())?;
        let offset = base
            .checked_add(advance)
            .ok_or_else(|| "descriptor de delay-import: desbordamiento de offset".to_string())?;

        let attributes = read_u32(data, offset)?;
        let name_field = read_u32(data, offset + 4)?;
        let iat_field = read_u32(data, offset + 12)?;
        let int_field = read_u32(data, offset + 16)?;

        if attributes == 0 && name_field == 0 && iat_field == 0 && int_field == 0 {
            break;
        }
        if name_field == 0 {
            return Err("descriptor de delay-import sin nombre de DLL".to_string());
        }

        // grAttrs & 1 == dlattrRva: campos en RVA. Si no, campos en VA y
        // hay que restar ImageBase. Es el caso típico de los delay-loads x86.
        let use_rva = attributes & 1 != 0;
        let name_rva = if use_rva {
            name_field
        } else {
            va_to_rva(name_field, image_base)
        };
        let name_offset = rva_to_offset(name_rva, sections, size_of_headers, data.len())
            .ok_or_else(|| format!("nombre de DLL delay-loaded: RVA {name_rva:#x} no mapeada"))?;
        let name = read_cstr(data, name_offset, "nombre de DLL delay-loaded")?;

        let thunk_field = if int_field != 0 { int_field } else { iat_field };
        let symbols = if thunk_field == 0 {
            Vec::new()
        } else {
            let thunk_rva = if use_rva {
                thunk_field
            } else {
                va_to_rva(thunk_field, image_base)
            };
            let thunk_offset = rva_to_offset(thunk_rva, sections, size_of_headers, data.len())
                .ok_or_else(|| format!("thunks de delay-import: RVA {thunk_rva:#x} no mapeada"))?;
            parse_thunks(
                data,
                sections,
                size_of_headers,
                thunk_offset,
                is64,
                image_base,
                !use_rva,
            )?
        };

        result.push(ImportedDll { name, symbols });
    }

    Ok(result)
}

fn resource_entries(data: &[u8], dir_offset: usize) -> Result<Vec<(u32, u32)>, String> {
    let named = u32::from(read_u16(data, dir_offset + 12)?);
    let identified = u32::from(read_u16(data, dir_offset + 14)?);
    let count = named.saturating_add(identified) as usize;
    if count > MAX_RESOURCE_ENTRIES {
        return Err(format!("directorio de recursos con {count} entradas"));
    }

    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let offset = dir_offset
            .checked_add(16)
            .and_then(|value| value.checked_add(index.checked_mul(8)?))
            .ok_or_else(|| "directorio de recursos: desbordamiento de offset".to_string())?;
        entries.push((read_u32(data, offset)?, read_u32(data, offset + 4)?));
    }
    Ok(entries)
}

fn resource_offset(base: usize, field: u32, data_len: usize) -> Result<usize, String> {
    let relative = (field & 0x7FFF_FFFF) as usize;
    let offset = base
        .checked_add(relative)
        .ok_or_else(|| "recurso: desbordamiento de offset".to_string())?;
    if offset >= data_len {
        return Err(format!("recurso: offset {offset} fuera de límites"));
    }
    Ok(offset)
}

/// Recorre el directorio de recursos y valida que tenga exactamente tres niveles.
///
/// Nivel 1: tipo. Nivel 2: nombre o ID. Nivel 3: idioma, que debe apuntar
/// directo a un `IMAGE_RESOURCE_DATA_ENTRY`. Un cuarto nivel hace que Windows
/// rechace el ejecutable con `ERROR_BAD_EXE_FORMAT` (error 193), así que se
/// informa como error bloqueante para cualquier tipo, no solo para
/// `RT_MANIFEST`.
fn walk_resources(
    data: &[u8],
    sections: &[Section],
    size_of_headers: u32,
    rva: u32,
) -> Result<Vec<ResourceType>, String> {
    if rva == 0 {
        return Ok(Vec::new());
    }
    let Some(base) = rva_to_offset(rva, sections, size_of_headers, data.len()) else {
        return Err(format!("directorio de recursos: RVA {rva:#x} no mapeada"));
    };

    let root = resource_entries(data, base)?;
    let mut types = Vec::new();
    let mut leaves_total = 0usize;

    for (type_id, target) in root {
        // Una entrada con el bit alto es un nombre con cadena, no un ID.
        if type_id & 0x8000_0000 != 0 {
            continue;
        }
        if types.len() >= MAX_RESOURCE_TYPES {
            return Err(format!(
                "directorio de recursos con más de {MAX_RESOURCE_TYPES} tipos"
            ));
        }
        if target & 0x8000_0000 == 0 {
            return Err(format!(
                "directorio de recursos inválido: el tipo {type_id} no apunta a un subdirectorio"
            ));
        }
        let type_dir = resource_offset(base, target, data.len())?;
        let names = resource_entries(data, type_dir)?;
        let type_name = resource_type_name(type_id);
        let mut leaves = 0usize;
        let mut bytes = 0usize;
        let mut first: Option<(u32, u32)> = None;

        for (name_id, name_target) in names {
            if name_target & 0x8000_0000 == 0 {
                return Err(format!(
                    "directorio de recursos inválido: el tipo {type_id} ({type_name}) tiene una entrada de nombre que no es subdirectorio"
                ));
            }
            let lang_dir = resource_offset(base, name_target, data.len())?;
            for (lang_id, lang_target) in resource_entries(data, lang_dir)? {
                if lang_target & 0x8000_0000 != 0 {
                    return Err(format!(
                        "árbol .rsrc inválido en el tipo {type_id} ({type_name}), nombre {name_id}, idioma {lang_id}: hay un 4º nivel de directorio y Windows exige exactamente 3 niveles (el .exe falla con error 193)"
                    ));
                }
                let entry_offset = resource_offset(base, lang_target, data.len())?;
                let data_rva = read_u32(data, entry_offset)?;
                let size = read_u32(data, entry_offset + 4)?;
                leaves = leaves.saturating_add(1);
                leaves_total = leaves_total.saturating_add(1);
                if leaves_total > MAX_RESOURCE_LEAVES {
                    return Err(format!(
                        "directorio de recursos con más de {MAX_RESOURCE_LEAVES} recursos hoja"
                    ));
                }
                bytes = bytes.saturating_add(size as usize);
                if first.is_none() {
                    first = Some((data_rva, size));
                }
            }
        }

        let (first_rva, first_size) = first.unwrap_or((0, 0));
        types.push(ResourceType {
            id: type_id,
            name: type_name,
            leaves,
            bytes,
            first_rva,
            first_size,
        });
    }

    Ok(types)
}

/// Extrae el primer recurso `RT_MANIFEST` ya localizado por `walk_resources`.
fn extract_manifest(
    data: &[u8],
    sections: &[Section],
    size_of_headers: u32,
    resources: &[ResourceType],
) -> Result<Option<String>, String> {
    let Some(manifest) = resources
        .iter()
        .find(|kind| kind.id == 24 && kind.leaves > 0)
    else {
        return Ok(None);
    };
    if manifest.first_size == 0 || manifest.first_size as usize > MAX_MANIFEST_BYTES {
        return Ok(None);
    }
    let Some(payload_offset) =
        rva_to_offset(manifest.first_rva, sections, size_of_headers, data.len())
    else {
        return Ok(None);
    };
    let bytes = read_slice(
        data,
        payload_offset,
        manifest.first_size as usize,
        "recurso RT_MANIFEST",
    )?;
    let mut xml = String::from_utf8_lossy(bytes).into_owned();
    if xml.starts_with('\u{feff}') {
        xml.remove(0);
    }
    Ok(Some(xml))
}

fn data_directory(data: &[u8], base: usize, count: usize, index: usize) -> Option<(u32, u32)> {
    if index >= count {
        return None;
    }
    let offset = base.checked_add(index.checked_mul(8)?)?;
    let next = offset.checked_add(4)?;
    Some((read_u32(data, offset).ok()?, read_u32(data, next).ok()?))
}

/// Parsea una imagen PE32 o PE32+ y devuelve su información de compatibilidad.
pub fn parse(data: &[u8]) -> Result<PeInfo, String> {
    if data.len() < 64 {
        return Err("archivo demasiado corto para la cabecera DOS".to_string());
    }
    if read_slice(data, 0, 2, "firma DOS")? != b"MZ" {
        return Err("firma DOS inválida: se esperaba MZ".to_string());
    }

    let pe_offset = read_u32(data, 0x3C)? as usize;
    if read_slice(data, pe_offset, 4, "firma PE")? != b"PE\0\0" {
        return Err("firma PE inválida: se esperaba PE\\0\\0".to_string());
    }

    let coff = pe_offset
        .checked_add(4)
        .ok_or_else(|| "cabecera COFF: desbordamiento de offset".to_string())?;
    let machine = read_u16(data, coff)?;
    let number_of_sections = read_u16(data, coff + 2)?;
    let optional_size = u32::from(read_u16(data, coff + 16)?);
    let optional = coff
        .checked_add(20)
        .ok_or_else(|| "cabecera opcional: desbordamiento de offset".to_string())?;
    read_slice(data, optional, optional_size as usize, "cabecera opcional")?;

    let magic = read_u16(data, optional)?;
    let (architecture, is64, directory_offset, count_offset) = match magic {
        0x10B => (Architecture::X86, false, 96usize, 92usize),
        0x20B => (Architecture::X64, true, 112usize, 108usize),
        other => {
            return Err(format!(
                "magic de cabecera opcional desconocido: {other:#06x}"
            ));
        }
    };
    match (machine, is64) {
        (0x014C, false) | (0x8664, true) => {}
        (0x014C, true) => return Err("machine x86 con Optional Header PE32+".to_string()),
        (0x8664, false) => return Err("machine x64 con Optional Header PE32".to_string()),
        other => return Err(format!("machine no soportada: {:#06x}", other.0)),
    }
    if (optional_size as usize) < directory_offset + 8 {
        return Err(format!(
            "cabecera opcional demasiado corta: {} bytes",
            optional_size
        ));
    }

    let os_version = (
        read_u16(data, optional + 40)?,
        read_u16(data, optional + 42)?,
    );
    let subsystem_version = (
        read_u16(data, optional + 48)?,
        read_u16(data, optional + 50)?,
    );
    let subsystem = read_u16(data, optional + 68)?;
    let size_of_headers = read_u32(data, optional + 60)?;
    let image_base = if is64 {
        read_u64(data, optional + 24)?
    } else {
        u64::from(read_u32(data, optional + 28)?)
    };

    if number_of_sections as usize > MAX_SECTIONS {
        return Err(format!("demasiadas secciones: {number_of_sections}"));
    }
    let section_table = optional
        .checked_add(optional_size as usize)
        .ok_or_else(|| "tabla de secciones: desbordamiento de offset".to_string())?;
    let section_count = number_of_sections as usize;
    read_slice(
        data,
        section_table,
        section_count * 40,
        "tabla de secciones",
    )?;
    let mut sections = Vec::with_capacity(section_count);
    for index in 0..section_count {
        let offset = section_table + index * 40;
        let raw_name = read_slice(data, offset, 8, "nombre de sección")?;
        let end = raw_name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(raw_name.len());
        sections.push(Section {
            name: String::from_utf8_lossy(&raw_name[..end]).into_owned(),
            virtual_address: read_u32(data, offset + 12)?,
            virtual_size: read_u32(data, offset + 8)?,
            raw_size: read_u32(data, offset + 16)?,
            raw_offset: read_u32(data, offset + 20)?,
        });
    }

    let raw_count = read_u32(data, optional + count_offset)? as usize;
    let available = (optional_size as usize - directory_offset) / 8;
    let directory_count = raw_count.min(available).min(16);
    let directory =
        |index: usize| data_directory(data, optional + directory_offset, directory_count, index);

    let imports = match directory(1) {
        Some(entry) => {
            parse_import_table(data, &sections, size_of_headers, entry, is64, image_base)?
        }
        None => Vec::new(),
    };
    let delay_imports = match directory(13) {
        Some(entry) => {
            parse_delay_imports(data, &sections, size_of_headers, entry, is64, image_base)?
        }
        None => Vec::new(),
    };
    let resources = match directory(2) {
        Some((rva, _)) => walk_resources(data, &sections, size_of_headers, rva)?,
        None => Vec::new(),
    };
    let has_icon = resources
        .iter()
        .any(|kind| kind.id == 14 && kind.leaves > 0);
    let has_version = resources
        .iter()
        .any(|kind| kind.id == 16 && kind.leaves > 0);
    let manifest = extract_manifest(data, &sections, size_of_headers, &resources)?;

    Ok(PeInfo {
        architecture,
        machine,
        os_version,
        subsystem_version,
        subsystem,
        image_base,
        imports,
        delay_imports,
        manifest,
        has_icon,
        has_version,
        resources,
        sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buffer: &mut [u8], offset: usize, value: u16) {
        let bytes = value.to_le_bytes();
        buffer[offset] = bytes[0];
        buffer[offset + 1] = bytes[1];
    }

    fn put_u32(buffer: &mut [u8], offset: usize, value: u32) {
        let bytes = value.to_le_bytes();
        buffer[offset] = bytes[0];
        buffer[offset + 1] = bytes[1];
        buffer[offset + 2] = bytes[2];
        buffer[offset + 3] = bytes[3];
    }

    fn put_str(buffer: &mut [u8], offset: usize, text: &str) {
        buffer[offset..offset + text.len()].copy_from_slice(text.as_bytes());
        buffer[offset + text.len()] = 0;
    }

    /// PE32 mínimo: una importación estática, un delay-load en modo VA y un manifiesto.
    fn synthetic_pe32(manifest: &str) -> Vec<u8> {
        let mut buffer = vec![0u8; 0x6000];
        buffer[0] = b'M';
        buffer[1] = b'Z';
        put_u32(&mut buffer, 0x3C, 0x80);
        put_u32(&mut buffer, 0x80, 0x0000_4550);

        let coff = 0x84;
        put_u16(&mut buffer, coff, 0x014C);
        put_u16(&mut buffer, coff + 2, 1);
        put_u16(&mut buffer, coff + 16, 224);

        let optional = 0x98;
        put_u16(&mut buffer, optional, 0x10B);
        put_u32(&mut buffer, optional + 28, 0x0040_0000);
        put_u32(&mut buffer, optional + 32, 0x1000);
        put_u32(&mut buffer, optional + 36, 0x200);
        put_u16(&mut buffer, optional + 40, 6);
        put_u16(&mut buffer, optional + 42, 1);
        put_u16(&mut buffer, optional + 48, 6);
        put_u16(&mut buffer, optional + 50, 1);
        put_u32(&mut buffer, optional + 60, 0x200);
        put_u16(&mut buffer, optional + 68, 3);
        put_u32(&mut buffer, optional + 92, 16);

        let directories = optional + 96;
        put_u32(&mut buffer, directories + 8, 0x2000);
        put_u32(&mut buffer, directories + 12, 40);
        put_u32(&mut buffer, directories + 16, 0x3000);
        put_u32(&mut buffer, directories + 20, 0x100);
        put_u32(&mut buffer, directories + 13 * 8, 0x4000);
        put_u32(&mut buffer, directories + 13 * 8 + 4, 64);

        let section = optional + 224;
        put_str(&mut buffer, section, ".idata");
        put_u32(&mut buffer, section + 8, 0x5000);
        put_u32(&mut buffer, section + 12, 0x1000);
        put_u32(&mut buffer, section + 16, 0x5000);
        put_u32(&mut buffer, section + 20, 0x1000);

        // Import descriptor: OriginalFirstThunk = 0x2100, Name = 0x2200.
        put_u32(&mut buffer, 0x2000, 0x2100);
        put_u32(&mut buffer, 0x2000 + 12, 0x2200);
        put_u32(&mut buffer, 0x2000 + 16, 0x2300);
        put_u32(&mut buffer, 0x2100, 0x2400);
        put_u32(&mut buffer, 0x2104, 0x8000_0005);
        put_str(&mut buffer, 0x2200, "KERNEL32.dll");
        put_u32(&mut buffer, 0x2300, 0x2400);
        put_u16(&mut buffer, 0x2400, 0);
        put_str(&mut buffer, 0x2402, "CreateFileW");

        // Delay descriptor con grAttrs = 0: los campos son VA (ImageBase + RVA).
        put_u32(&mut buffer, 0x4000 + 4, 0x0040_4200);
        put_u32(&mut buffer, 0x4000 + 12, 0x0040_4300);
        put_u32(&mut buffer, 0x4000 + 16, 0x0040_4100);
        put_u32(&mut buffer, 0x4100, 0x0040_4400);
        put_str(&mut buffer, 0x4200, "user32.dll");
        put_u16(&mut buffer, 0x4400, 0);
        put_str(&mut buffer, 0x4402, "MessageBoxW");

        // Resource directory: raíz -> tipo 24 -> ID 1 -> idioma 1033 -> datos.
        put_u16(&mut buffer, 0x3000 + 14, 1);
        put_u32(&mut buffer, 0x3010, 24);
        put_u32(&mut buffer, 0x3014, 0x8000_0020);
        put_u16(&mut buffer, 0x3020 + 14, 1);
        put_u32(&mut buffer, 0x3030, 1);
        put_u32(&mut buffer, 0x3034, 0x8000_0040);
        put_u16(&mut buffer, 0x3040 + 14, 1);
        put_u32(&mut buffer, 0x3050, 1033);
        put_u32(&mut buffer, 0x3054, 0x60);
        put_u32(&mut buffer, 0x3060, 0x5000);
        put_u32(&mut buffer, 0x3064, manifest.len() as u32);
        buffer[0x5000..0x5000 + manifest.len()].copy_from_slice(manifest.as_bytes());

        buffer
    }

    #[test]
    fn parses_synthetic_pe32_imports_delay_and_manifest() {
        let manifest = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<assembly><compatibility><supportedOS Id=\"{35138b9a-5d96-4fbd-8e2d-a2440225f93a}\"/>\
</compatibility><dependency><dependentAssembly><assemblyIdentity \
name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\"/>\
</dependentAssembly></dependency></assembly>";
        let data = synthetic_pe32(manifest);
        let info = parse(&data).expect("el PE sintético debe parsearse");

        assert_eq!(info.architecture, Architecture::X86);
        assert_eq!(info.machine, 0x014C);
        assert_eq!(info.os_version, (6, 1));
        assert_eq!(info.subsystem_version, (6, 1));
        assert_eq!(info.subsystem, 3);
        assert_eq!(info.image_base, 0x0040_0000);
        assert_eq!(info.imports.len(), 1);
        assert_eq!(info.imports[0].name, "KERNEL32.dll");
        assert_eq!(info.imports[0].symbols, vec!["CreateFileW", "#5"]);
        assert_eq!(info.delay_imports.len(), 1);
        assert_eq!(info.delay_imports[0].name, "user32.dll");
        assert_eq!(info.delay_imports[0].symbols, vec!["MessageBoxW"]);
        assert_eq!(info.manifest.as_deref(), Some(manifest));
        assert!(!info.has_icon);
        assert!(!info.has_version);
        assert_eq!(info.resources.len(), 1);
        assert_eq!(info.resources[0].id, 24);
        assert_eq!(info.resources[0].name, "RT_MANIFEST");
        assert_eq!(info.resources[0].leaves, 1);
        assert_eq!(info.resources[0].bytes, manifest.len());
        assert_eq!(info.sections.len(), 1);
        assert_eq!(info.sections[0].name, ".idata");
        assert_eq!(info.sections[0].raw_size, 0x5000);
        assert_eq!(info.sections[0].virtual_address, 0x1000);
    }

    #[test]
    fn reports_icon_and_version_resources_by_type_id() {
        // El mismo árbol con el tipo raíz cambiado a RT_GROUP_ICON (14).
        let mut icon = synthetic_pe32("x");
        put_u32(&mut icon, 0x3010, 14);
        let info = parse(&icon).expect("árbol de 3 niveles debe parsearse");
        assert!(info.has_icon);
        assert!(!info.has_version);
        assert_eq!(info.resources[0].name, "RT_GROUP_ICON");
        assert_eq!(info.manifest, None);

        // Y con RT_VERSION (16).
        let mut version = synthetic_pe32("x");
        put_u32(&mut version, 0x3010, 16);
        let info = parse(&version).expect("árbol de 3 niveles debe parsearse");
        assert!(info.has_version);
        assert!(!info.has_icon);
        assert_eq!(info.resources[0].name, "RT_VERSION");
    }

    #[test]
    fn rejects_fourth_level_in_any_resource_type() {
        for type_id in [3u32, 14, 16, 24] {
            let mut data = synthetic_pe32("x");
            put_u32(&mut data, 0x3010, type_id);
            // Nivel 3 marcado como directorio: cuarto nivel de anidamiento.
            put_u32(&mut data, 0x3054, 0x8000_0040);
            let error = parse(&data).expect_err("el cuarto nivel debe rechazarse");
            assert!(
                error.contains("4º nivel"),
                "mensaje inesperado para el tipo {type_id}: {error}"
            );
            assert!(
                error.contains(&format!("tipo {type_id}")),
                "el mensaje debe nombrar el tipo {type_id}: {error}"
            );
        }
    }

    #[test]
    fn corrupt_inputs_return_error_without_panic() {
        assert!(parse(&[]).is_err());
        assert!(parse(b"MZ").is_err());
        assert!(parse(b"MZza").is_err());

        let mut bad = synthetic_pe32("x");
        put_u32(&mut bad, 0x3C, 0x7FFF_FFF0);
        assert!(parse(&bad).is_err());

        let mut bad = synthetic_pe32("x");
        bad.truncate(64);
        assert!(parse(&bad).is_err());

        let mut bad = synthetic_pe32("x");
        bad[0] = b'X';
        assert!(parse(&bad).is_err());

        let mut bad = synthetic_pe32("x");
        put_u16(&mut bad, 0x98, 0x0107);
        assert!(parse(&bad).is_err());

        let mut bad = synthetic_pe32("x");
        put_u32(&mut bad, 0x98 + 96 + 8, 0x00FF_FFFF);
        assert!(parse(&bad).is_err());

        // Árbol .rsrc de 4 niveles (el nivel 3 marca DATA_IS_DIRECTORY): debe rechazarse.
        let mut four_level = synthetic_pe32("x");
        put_u32(&mut four_level, 0x3054, 0x8000_0040);
        assert!(parse(&four_level).is_err());
    }
}
