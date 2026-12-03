//! Generador en Rust puro de un objeto COFF con recursos PE (`RT_ICON`,
//! `RT_GROUP_ICON`, `RT_VERSION` y `RT_MANIFEST`). No usa `rc.exe`,
//! `cvtres.exe` ni dependencias externas.
//!
//! El objeto tiene dos secciones:
//!
//! - `.rsrc$01`: el árbol de directorios (Raíz → Tipo → Nombre → Idioma →
//!   `IMAGE_RESOURCE_DATA_ENTRY`).
//! - `.rsrc$02`: los blobs de datos, alineados a 4 bytes.
//!
//! Cada `IMAGE_RESOURCE_DATA_ENTRY` guarda su desplazamiento dentro de
//! `.rsrc$02` y lleva una relocación `ADDR32NB`/`DIR32NB`. `link.exe` fusiona
//! ambas secciones en `.rsrc` y resuelve `RVA(.rsrc$02) + desplazamiento`.
//!
//! Los tipos del directorio raíz se ordenan de menor a mayor. Windows exige
//! este orden para que `FindResourceW`, `LoadIconW`, `GetFileVersionInfoW` y el
//! Explorador encuentren los recursos:
//! `3 (RT_ICON) < 14 (RT_GROUP_ICON) < 16 (RT_VERSION) < 24 (RT_MANIFEST)`.
//!
//! El árbol tiene EXACTAMENTE tres niveles (tipo → nombre → idioma →
//! `IMAGE_RESOURCE_DATA_ENTRY`). Un cuarto nivel hace que Windows rechace el
//! ejecutable con `ERROR_BAD_EXE_FORMAT` (error 193).

use std::collections::BTreeMap;

/// Arquitectura de destino del objeto COFF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arch {
    /// AMD64 (`IMAGE_FILE_MACHINE_AMD64`).
    X64,
    /// i386 (`IMAGE_FILE_MACHINE_I386`).
    X86,
}

impl Arch {
    /// Número de máquina del encabezado COFF.
    const fn machine(self) -> u16 {
        match self {
            Self::X64 => 0x8664,
            Self::X86 => 0x014c,
        }
    }

    /// Tipo de relocación usada para `OffsetToData`.
    const fn reloc_type(self) -> u16 {
        match self {
            // IMAGE_REL_AMD64_ADDR32NB
            Self::X64 => 0x0003,
            // IMAGE_REL_I386_DIR32NB
            Self::X86 => 0x0007,
        }
    }
}

/// Un recurso que debe entrar en el objeto.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resource<'a> {
    /// Tipo: `RT_ICON` (3), `RT_GROUP_ICON` (14), `RT_VERSION` (16) o
    /// `RT_MANIFEST` (24).
    pub(crate) type_id: u32,
    /// Identificador numérico dentro del tipo.
    pub(crate) name_id: u32,
    /// Identificador de idioma.
    pub(crate) lang_id: u32,
    /// Contenido del recurso.
    pub(crate) data: &'a [u8],
}

/// `RT_ICON`.
pub(crate) const RT_ICON: u32 = 3;
/// `RT_GROUP_ICON`.
pub(crate) const RT_GROUP_ICON: u32 = 14;
/// `RT_VERSION`.
pub(crate) const RT_VERSION: u32 = 16;
/// `RT_MANIFEST`.
pub(crate) const RT_MANIFEST: u32 = 24;
/// `LANG_EN_US`.
pub(crate) const LANGUAGE: u32 = 0x0409;

const COFF_HEADER_LEN: usize = 20;
const SECTION_HEADER_LEN: usize = 40;
const RELOC_LEN: usize = 10;
const SYMBOL_LEN: usize = 18;
const STRING_TABLE_LEN: usize = 4;

/// `IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_ALIGN_4BYTES | IMAGE_SCN_MEM_READ`
const SECTION_CHARACTERISTICS: u32 = 0x4030_0040;
/// `IMAGE_SYM_CLASS_STATIC`.
const SYM_CLASS_STATIC: u8 = 3;
/// `IMAGE_RESOURCE_DATA_IS_DIRECTORY`.
const DATA_IS_DIRECTORY: u32 = 0x8000_0000;

/// Longitud de un `IMAGE_RESOURCE_DIRECTORY`.
const DIRECTORY_LEN: u32 = 16;
/// Longitud de un `IMAGE_RESOURCE_DIRECTORY_ENTRY`.
const ENTRY_LEN: u32 = 8;
/// Longitud de un `IMAGE_RESOURCE_DATA_ENTRY`.
const DATA_ENTRY_LEN: u32 = 16;

/// Un idioma dentro de un nombre.
#[derive(Clone, Copy)]
struct LangPlan {
    id: u32,
    data_entry_off: u32,
    data_index: usize,
}

/// Un nombre dentro de un tipo.
struct NamePlan {
    id: u32,
    lang_dir_off: u32,
    langs: Vec<LangPlan>,
}

/// Un tipo dentro de la raíz.
struct TypePlan {
    id: u32,
    dir_off: u32,
    names: Vec<NamePlan>,
}

/// Redondea una longitud al múltiplo de 4 superior.
fn align4(len: usize) -> usize {
    len.div_ceil(4) * 4
}

/// Escribe un `u16` little-endian al final del búfer.
fn put_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Escribe un `i16` little-endian al final del búfer.
fn put_i16(buf: &mut Vec<u8>, value: i16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Escribe un `u32` little-endian al final del búfer.
fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Calcula los desplazamientos de todos los directorios de `.rsrc$01`.
///
/// Agrupa los recursos por tipo y nombre con `BTreeMap`, lo que garantiza el
/// orden numérico ascendente que exige Windows en el directorio raíz.
fn plan_resources(sorted: &[Resource<'_>]) -> (u32, Vec<TypePlan>, u32) {
    let mut by_type: BTreeMap<u32, BTreeMap<u32, Vec<(u32, usize)>>> = BTreeMap::new();
    for (index, resource) in sorted.iter().enumerate() {
        by_type
            .entry(resource.type_id)
            .or_default()
            .entry(resource.name_id)
            .or_default()
            .push((resource.lang_id, index));
    }

    let mut offset = 0u32;
    let root_off = offset;
    offset += DIRECTORY_LEN + ENTRY_LEN * by_type.len() as u32;
    let mut types = Vec::with_capacity(by_type.len());

    for (type_id, names) in by_type {
        let dir_off = offset;
        offset += DIRECTORY_LEN + ENTRY_LEN * names.len() as u32;
        let mut type_plan = TypePlan {
            id: type_id,
            dir_off,
            names: Vec::with_capacity(names.len()),
        };

        for (name_id, langs) in names {
            let lang_dir_off = offset;
            offset += DIRECTORY_LEN + ENTRY_LEN * langs.len() as u32;
            let mut name_plan = NamePlan {
                id: name_id,
                lang_dir_off,
                langs: Vec::with_capacity(langs.len()),
            };

            for (lang_id, data_index) in langs {
                let data_entry_off = offset;
                offset += DATA_ENTRY_LEN;
                name_plan.langs.push(LangPlan {
                    id: lang_id,
                    data_entry_off,
                    data_index,
                });
            }
            type_plan.names.push(name_plan);
        }
        types.push(type_plan);
    }

    (root_off, types, offset)
}

/// Escribe una cabecera de directorio con `count` entradas por ID.
fn write_directory(buf: &mut [u8], off: usize, count: usize) {
    let dir = &mut buf[off..off + DIRECTORY_LEN as usize];
    dir[12..14].copy_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    dir[14..16].copy_from_slice(&count.to_le_bytes()); // NumberOfIdEntries
}

/// Escribe una entrada de directorio con un ID entero.
fn write_entry(buf: &mut [u8], off: usize, id: u32, target: u32, is_directory: bool) {
    let entry = &mut buf[off..off + ENTRY_LEN as usize];
    entry[0..4].copy_from_slice(&id.to_le_bytes());
    let offset_to_data = if is_directory {
        target | DATA_IS_DIRECTORY
    } else {
        target
    };
    entry[4..8].copy_from_slice(&offset_to_data.to_le_bytes());
}

/// Escribe un `IMAGE_RESOURCE_DATA_ENTRY`.
///
/// `OffsetToData` guarda el desplazamiento en `.rsrc$02`; la relocación suma
/// la RVA de la sección cuando `link.exe` resuelve el símbolo.
fn write_data_entry(buf: &mut [u8], off: usize, offset_in_section2: u32, size: u32) {
    let entry = &mut buf[off..off + DATA_ENTRY_LEN as usize];
    entry[0..4].copy_from_slice(&offset_in_section2.to_le_bytes());
    entry[4..8].copy_from_slice(&size.to_le_bytes());
    // CodePage y Reserved permanecen a cero.
}

/// Escribe una cabecera de sección COFF de 40 bytes.
fn write_section_header(
    out: &mut Vec<u8>,
    name: &[u8; 8],
    size: u32,
    raw_pointer: u32,
    reloc_pointer: u32,
    number_of_relocations: u16,
) {
    out.extend_from_slice(name);
    put_u32(out, 0); // VirtualSize
    put_u32(out, 0); // VirtualAddress
    put_u32(out, size); // SizeOfRawData
    put_u32(out, raw_pointer); // PointerToRawData
    put_u32(out, reloc_pointer); // PointerToRelocations
    put_u32(out, 0); // PointerToLinenumbers
    put_u16(out, number_of_relocations);
    put_u16(out, 0); // NumberOfLinenumbers
    put_u32(out, SECTION_CHARACTERISTICS);
}

/// Genera el objeto COFF completo.
///
/// El orden de `resources` es irrelevante: se ordenan por tipo, nombre e
/// idioma antes de construir el árbol.
pub(crate) fn build(arch: Arch, resources: &[Resource<'_>]) -> Vec<u8> {
    if resources.is_empty() {
        return Vec::new();
    }

    let mut sorted = resources.to_vec();
    sorted.sort_by_key(|resource| (resource.type_id, resource.name_id, resource.lang_id));
    let (root_off, types, section1_len) = plan_resources(&sorted);
    let mut section1 = vec![0u8; section1_len as usize];

    write_directory(&mut section1, root_off as usize, types.len());
    for (index, kind) in types.iter().enumerate() {
        write_entry(
            &mut section1,
            root_off as usize + DIRECTORY_LEN as usize + ENTRY_LEN as usize * index,
            kind.id,
            kind.dir_off,
            true,
        );
        write_directory(&mut section1, kind.dir_off as usize, kind.names.len());

        for (name_index, name) in kind.names.iter().enumerate() {
            write_entry(
                &mut section1,
                kind.dir_off as usize + DIRECTORY_LEN as usize + ENTRY_LEN as usize * name_index,
                name.id,
                name.lang_dir_off,
                true,
            );
            write_directory(&mut section1, name.lang_dir_off as usize, name.langs.len());

            for (lang_index, lang) in name.langs.iter().enumerate() {
                write_entry(
                    &mut section1,
                    name.lang_dir_off as usize
                        + DIRECTORY_LEN as usize
                        + ENTRY_LEN as usize * lang_index,
                    lang.id,
                    lang.data_entry_off,
                    false,
                );
            }
        }
    }

    // Concatena los blobs en `.rsrc$02` y recuerda su desplazamiento exacto.
    let mut section2 = Vec::new();
    let mut data_offsets = vec![0u32; sorted.len()];
    for (index, resource) in sorted.iter().enumerate() {
        section2.resize(section2.len() + (4 - section2.len() % 4) % 4, 0);
        data_offsets[index] = section2.len() as u32;
        section2.extend_from_slice(resource.data);
    }
    section2.resize(section2.len() + (4 - section2.len() % 4) % 4, 0);

    for kind in &types {
        for name in &kind.names {
            for lang in &name.langs {
                let size = u32::try_from(sorted[lang.data_index].data.len()).unwrap_or(u32::MAX);
                write_data_entry(
                    &mut section1,
                    lang.data_entry_off as usize,
                    data_offsets[lang.data_index],
                    size,
                );
            }
        }
    }

    let number_of_resources = u16::try_from(sorted.len()).unwrap_or(u16::MAX);
    let section1_pointer = COFF_HEADER_LEN + 2 * SECTION_HEADER_LEN;
    let section2_pointer = section1_pointer + section1.len();
    let reloc_pointer = section2_pointer + section2.len();
    let symbol_pointer = reloc_pointer + align4(RELOC_LEN * usize::from(number_of_resources));
    let string_table_pointer = symbol_pointer + SYMBOL_LEN;

    let mut out = Vec::with_capacity(string_table_pointer + STRING_TABLE_LEN);

    // IMAGE_FILE_HEADER.
    put_u16(&mut out, arch.machine());
    put_u16(&mut out, 2); // NumberOfSections
    put_u32(&mut out, 0); // TimeDateStamp
    put_u32(&mut out, symbol_pointer as u32); // PointerToSymbolTable
    put_u32(&mut out, 1); // NumberOfSymbols
    put_u16(&mut out, 0); // SizeOfOptionalHeader
    put_u16(&mut out, 0); // Characteristics

    write_section_header(
        &mut out,
        b".rsrc$01",
        section1.len() as u32,
        section1_pointer as u32,
        reloc_pointer as u32,
        number_of_resources,
    );
    write_section_header(
        &mut out,
        b".rsrc$02",
        section2.len() as u32,
        section2_pointer as u32,
        0,
        0,
    );

    out.extend_from_slice(&section1);
    out.extend_from_slice(&section2);

    // Una relocación por IMAGE_RESOURCE_DATA_ENTRY. El valor ya escrito en
    // OffsetToData actúa como addend: RVA(.rsrc$02) + desplazamiento.
    for kind in &types {
        for name in &kind.names {
            for lang in &name.langs {
                put_u32(&mut out, lang.data_entry_off);
                put_u32(&mut out, 0); // SymbolTableIndex: símbolo de sección 0
                put_u16(&mut out, arch.reloc_type());
            }
        }
    }
    out.resize(symbol_pointer, 0); // alineación a 4 bytes

    // IMAGE_SYMBOL para la sección 2 (`.rsrc$02`).
    out.extend_from_slice(b".rsrc$02");
    put_u32(&mut out, 0); // Value
    put_i16(&mut out, 2); // SectionNumber
    put_u16(&mut out, 0); // Type
    out.push(SYM_CLASS_STATIC);
    out.push(0); // NumberOfAuxSymbols

    // Tabla de cadenas vacía.
    put_u32(&mut out, STRING_TABLE_LEN as u32);
    out
}

#[cfg(test)]
mod tests {
    use super::{
        Arch, COFF_HEADER_LEN, DATA_ENTRY_LEN, ENTRY_LEN, LANGUAGE, RT_GROUP_ICON, RT_ICON,
        RT_MANIFEST, RT_VERSION, RELOC_LEN, SECTION_CHARACTERISTICS, STRING_TABLE_LEN, SYMBOL_LEN,
        build, align4,
    };
    use crate::ico::{default_icon_entries, group_icon_dir};

    fn u16_at(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
    }

    fn u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }

    fn i16_at(bytes: &[u8], offset: usize) -> i16 {
        i16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
    }

    /// Recursos de prueba: iconos, grupo, versión y manifiesto, sin ordenar.
    struct Fixture {
        manifest: String,
        icons: Vec<crate::ico::IconEntry>,
        group: Vec<u8>,
        version: Vec<u8>,
    }

    impl Fixture {
        fn new() -> Self {
            let manifest = crate::manifest::generate("TestApp", true);
            let icons = default_icon_entries();
            let group = group_icon_dir(&icons);
            let version = crate::version::build(&crate::version::VersionInfo {
                file_version: (1, 2, 3, 4),
                product_version: (1, 2, 3, 4),
                product_name: "TestApp".to_string(),
                file_description: "TestApp".to_string(),
                company_name: "Runew7".to_string(),
                legal_copyright: String::new(),
            });
            Self {
                manifest,
                icons,
                group,
                version,
            }
        }

        fn resources(&self) -> Vec<super::Resource<'_>> {
            vec![
                super::Resource {
                    type_id: RT_MANIFEST,
                    name_id: 1,
                    lang_id: LANGUAGE,
                    data: self.manifest.as_bytes(),
                },
                super::Resource {
                    type_id: RT_ICON,
                    name_id: 2,
                    lang_id: LANGUAGE,
                    data: &self.icons[1].image,
                },
                super::Resource {
                    type_id: RT_ICON,
                    name_id: 1,
                    lang_id: LANGUAGE,
                    data: &self.icons[0].image,
                },
                super::Resource {
                    type_id: RT_VERSION,
                    name_id: 1,
                    lang_id: LANGUAGE,
                    data: &self.version,
                },
                super::Resource {
                    type_id: RT_GROUP_ICON,
                    name_id: 1,
                    lang_id: LANGUAGE,
                    data: &self.group,
                },
            ]
        }
    }

    /// Recorre el árbol de recursos y devuelve `(tipo, nombre, idioma, offset_data_entry)`.
    fn walk_tree(sec1: &[u8]) -> Vec<(u32, u32, u32, u32)> {
        let mut found = Vec::new();
        assert_eq!(u16_at(sec1, 12), 0, "sin entradas con nombre");
        let types = u16_at(sec1, 14) as usize;
        for ti in 0..types {
            let type_entry = 16 + ENTRY_LEN as usize * ti;
            let type_id = u32_at(sec1, type_entry);
            assert_ne!(u32_at(sec1, type_entry + 4) & 0x8000_0000, 0);
            let type_dir = (u32_at(sec1, type_entry + 4) & 0x7fff_ffff) as usize;

            let names = u16_at(sec1, type_dir + 14) as usize;
            for ni in 0..names {
                let name_entry = type_dir + 16 + ENTRY_LEN as usize * ni;
                let name_id = u32_at(sec1, name_entry);
                assert_ne!(u32_at(sec1, name_entry + 4) & 0x8000_0000, 0);
                let lang_dir = (u32_at(sec1, name_entry + 4) & 0x7fff_ffff) as usize;

                let langs = u16_at(sec1, lang_dir + 14) as usize;
                for li in 0..langs {
                    let lang_entry = lang_dir + 16 + ENTRY_LEN as usize * li;
                    let lang_id = u32_at(sec1, lang_entry);
                    let data_off = u32_at(sec1, lang_entry + 4);
                    assert_eq!(data_off & 0x8000_0000, 0);
                    found.push((type_id, name_id, lang_id, data_off));
                }
            }
        }
        found
    }

    fn assert_coff_layout(arch: Arch, expected_machine: u16, expected_reloc: u16) {
        let fixture = Fixture::new();
        let obj = build(arch, &fixture.resources());

        // IMAGE_FILE_HEADER.
        assert_eq!(u16_at(&obj, 0), expected_machine);
        assert_eq!(u16_at(&obj, 2), 2, "deben ser 2 secciones");
        assert_eq!(u32_at(&obj, 4), 0, "TimeDateStamp");
        let symbol_pointer = u32_at(&obj, 8) as usize;
        assert_eq!(u32_at(&obj, 12), 1, "un solo símbolo de sección");
        assert_eq!(u16_at(&obj, 16), 0);
        assert_eq!(u16_at(&obj, 18), 0);

        // Cabeceras de sección.
        assert_eq!(&obj[20..28], b".rsrc$01");
        assert_eq!(&obj[60..68], b".rsrc$02");
        let sec1_size = u32_at(&obj, 20 + 16) as usize;
        let sec1_ptr = u32_at(&obj, 20 + 20) as usize;
        let sec1_reloc_ptr = u32_at(&obj, 20 + 24) as usize;
        assert_eq!(u16_at(&obj, 20 + 32), 5, "una relocación por recurso");
        assert_eq!(u32_at(&obj, 20 + 36), SECTION_CHARACTERISTICS);
        assert_eq!(sec1_ptr, COFF_HEADER_LEN + 80);

        let sec2_size = u32_at(&obj, 60 + 16) as usize;
        let sec2_ptr = u32_at(&obj, 60 + 20) as usize;
        assert_eq!(u32_at(&obj, 60 + 24), 0);
        assert_eq!(u16_at(&obj, 60 + 32), 0);
        assert_eq!(sec2_ptr, sec1_ptr + sec1_size);
        assert_eq!(sec2_size % 4, 0);
        assert_eq!(sec1_reloc_ptr, sec2_ptr + sec2_size);

        // El directorio raíz debe estar ordenado: 3, 14, 16, 24.
        let sec1 = &obj[sec1_ptr..sec1_ptr + sec1_size];
        assert_eq!(u16_at(sec1, 12), 0, "sin entradas con nombre");
        assert_eq!(u16_at(sec1, 14), 4, "cuatro tipos en la raíz");
        let types: Vec<u32> = (0..4).map(|i| u32_at(sec1, 16 + i * 8)).collect();
        assert_eq!(types, vec![RT_ICON, RT_GROUP_ICON, RT_VERSION, RT_MANIFEST]);

        let tree = walk_tree(sec1);
        assert_eq!(
            tree.iter().map(|&(t, n, l, _)| (t, n, l)).collect::<Vec<_>>(),
            vec![
                (RT_ICON, 1, LANGUAGE),
                (RT_ICON, 2, LANGUAGE),
                (RT_GROUP_ICON, 1, LANGUAGE),
                (RT_VERSION, 1, LANGUAGE),
                (RT_MANIFEST, 1, LANGUAGE),
            ]
        );

        // OffsetToData y Size apuntan a los bytes correctos de `.rsrc$02`.
        let sec2 = &obj[sec2_ptr..sec2_ptr + sec2_size];
        let expected: Vec<&[u8]> = vec![
            &fixture.icons[0].image,
            &fixture.icons[1].image,
            &fixture.group,
            &fixture.version,
            fixture.manifest.as_bytes(),
        ];
        for ((_, _, _, data_entry_off), want) in tree.iter().zip(expected) {
            let entry = *data_entry_off as usize;
            let offset = u32_at(sec1, entry) as usize;
            assert_eq!(u32_at(sec1, entry + 4) as usize, want.len());
            assert!(offset + want.len() <= sec2.len());
            assert_eq!(&sec2[offset..offset + want.len()], want);
        }

        // Relocaciones: una por data entry, con el addend ya escrito.
        for (index, (_, _, _, data_off)) in tree.iter().enumerate() {
            let reloc = sec1_reloc_ptr + RELOC_LEN * index;
            assert_eq!(u32_at(&obj, reloc), *data_off);
            assert_eq!(u32_at(&obj, reloc + 4), 0);
            assert_eq!(u16_at(&obj, reloc + 8), expected_reloc);
        }
        assert_eq!(sec1_reloc_ptr + align4(RELOC_LEN * 5), symbol_pointer);

        // Símbolo de sección y tabla de cadenas.
        assert_eq!(&obj[symbol_pointer..symbol_pointer + 8], b".rsrc$02");
        assert_eq!(i16_at(&obj, symbol_pointer + 12), 2);
        assert_eq!(obj[symbol_pointer + 16], 3);
        assert_eq!(obj[symbol_pointer + 17], 0);
        let strings = symbol_pointer + SYMBOL_LEN;
        assert_eq!(u32_at(&obj, strings), STRING_TABLE_LEN as u32);
        assert_eq!(obj.len(), strings + STRING_TABLE_LEN);
    }

    #[test]
    fn coff_x64_layout() {
        assert_coff_layout(Arch::X64, 0x8664, 0x0003);
    }

    #[test]
    fn coff_x86_layout() {
        assert_coff_layout(Arch::X86, 0x014c, 0x0007);
    }

    #[test]
    fn manifest_only_tree_matches_previous_layout() {
        let manifest = crate::manifest::generate("TestApp", true);
        let resources = [super::Resource {
            type_id: RT_MANIFEST,
            name_id: 1,
            lang_id: LANGUAGE,
            data: manifest.as_bytes(),
        }];
        let obj = build(Arch::X64, &resources);
        let sec1_ptr = u32_at(&obj, 20 + 20) as usize;
        let sec1_size = u32_at(&obj, 20 + 16) as usize;
        assert_eq!(sec1_size, 88);
        assert_eq!(u16_at(&obj, 20 + 32), 1);
        let sec1 = &obj[sec1_ptr..sec1_ptr + sec1_size];
        assert_eq!(u16_at(sec1, 14), 1);
        assert_eq!(u32_at(sec1, 16), RT_MANIFEST);
        let tree = walk_tree(sec1);
        assert_eq!(tree, vec![(RT_MANIFEST, 1, LANGUAGE, 72)]);
        assert_eq!(u32_at(sec1, 76), manifest.len() as u32);
    }

    #[test]
    fn icons_without_manifest_have_two_root_types() {
        let fixture = Fixture::new();
        let resources = vec![
            super::Resource {
                type_id: RT_GROUP_ICON,
                name_id: 1,
                lang_id: LANGUAGE,
                data: &fixture.group,
            },
            super::Resource {
                type_id: RT_ICON,
                name_id: 1,
                lang_id: LANGUAGE,
                data: &fixture.icons[0].image,
            },
        ];
        let obj = build(Arch::X64, &resources);
        let sec1_ptr = u32_at(&obj, 20 + 20) as usize;
        let sec1 = &obj[sec1_ptr..sec1_ptr + u32_at(&obj, 20 + 16) as usize];
        assert_eq!(u16_at(sec1, 14), 2);
        assert_eq!(u32_at(sec1, 16), RT_ICON);
        assert_eq!(u32_at(sec1, 24), RT_GROUP_ICON);
    }

    #[test]
    fn empty_resources_produce_no_object() {
        assert!(build(Arch::X64, &[]).is_empty());
    }

    #[test]
    fn data_entry_padding_is_aligned() {
        let fixture = Fixture::new();
        let obj = build(Arch::X86, &fixture.resources());
        let sec1_ptr = u32_at(&obj, 20 + 20) as usize;
        let sec2_ptr = u32_at(&obj, 60 + 20) as usize;
        let sec2_size = u32_at(&obj, 60 + 16) as usize;
        assert_eq!(sec2_size % 4, 0);
        let sec1 = &obj[sec1_ptr..sec1_ptr + u32_at(&obj, 20 + 16) as usize];
        for (_, _, _, data_off) in walk_tree(sec1) {
            assert_eq!(data_off as usize % 4, 0, "OffsetToData alineado");
        }
        assert_eq!(sec2_ptr % 4, 0);
        assert_eq!(DATA_ENTRY_LEN, 16);
    }

    #[test]
    fn vendor_objects_exist_and_have_coff_signature() {
        use std::io::Read;

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/yy-thunks");
        for (dir, machine) in [("x64", 0x8664u16), ("x86", 0x014cu16)] {
            let path = root.join(dir).join("YY_Thunks_for_Win7.obj.gz");
            let compressed = std::fs::read(&path).unwrap();
            let mut decoder = flate2::read::GzDecoder::new(compressed.as_slice());
            let mut bytes = Vec::new();
            decoder.read_to_end(&mut bytes).unwrap();
            assert!(bytes.len() > 1_000_000, "objeto demasiado pequeño: {path:?}");
            assert_eq!(u16_at(&bytes, 0), machine, "firma COFF inválida: {path:?}");
            assert!(u16_at(&bytes, 2) > 0, "sin secciones: {path:?}");
        }
    }
}
