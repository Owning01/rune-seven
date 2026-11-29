//! Lectura de archivos `.ico` y generación procedural del icono por defecto.
//!
//! Todo se hace en Rust puro. Un `.ico` contiene un `ICONDIR` de 6 bytes, una
//! tabla de `ICONDIRENTRY` de 16 bytes y los blobs de imagen. Para el recurso
//! `RT_GROUP_ICON` de PE hace falta un `GRPICONDIR`: la misma tabla, pero con
//! un `nID` de 16 bits en lugar del desplazamiento al blob.
//!
//! El icono por defecto se dibuja con distancias firmadas. Cada imagen es un
//! DIB de 32 bpp con `BITMAPINFOHEADER`, píxeles BGRA bottom-up y máscara AND.
//!
//! El acento de color es configurable: cualquier RGB se usa como color base y
//! de ahí se derivan el degradado y el borde. El tamaño por defecto incluye
//! 48x48, 32x32 y 16x16 para que el Explorador de Windows 7 elija el adecuado.
//!
//! No hay decodificador de PNG: el crate mantiene cero dependencias externas.
//! Para íconos propios se usa un `.ico` ya compilado con `icon_ico(path)`.

/// Una imagen dentro de un `.ico`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IconEntry {
    /// Ancho original del `ICONDIRENTRY` (0 significa 256).
    pub(crate) width: u8,
    /// Alto original del `ICONDIRENTRY` (0 significa 256).
    pub(crate) height: u8,
    /// Número de colores de la paleta; 0 cuando no hay paleta.
    pub(crate) color_count: u8,
    /// Planos del `ICONDIRENTRY`.
    pub(crate) planes: u16,
    /// Bits por píxel del `ICONDIRENTRY`.
    pub(crate) bit_count: u16,
    /// Blob exacto: DIB completo o PNG embebido.
    pub(crate) image: Vec<u8>,
}

/// Error al interpretar un `.ico`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IcoError {
    /// Faltan los 6 bytes del `ICONDIR`.
    ShortHeader,
    /// `ICONDIR.idReserved` no es cero.
    Reserved(u16),
    /// `ICONDIR.idType` no es 1 (icono).
    Type(u16),
    /// `ICONDIR.idCount` es cero.
    Empty,
    /// La tabla de entradas no cabe en el archivo.
    ShortDirectory,
    /// El blob de una entrada está fuera del archivo o es vacío.
    ImageRange(usize),
}

impl std::fmt::Display for IcoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ShortHeader => f.write_str("ICONDIR incompleto"),
            Self::Reserved(value) => write!(f, "idReserved inválido: {value}"),
            Self::Type(value) => write!(f, "idType no es icono: {value}"),
            Self::Empty => f.write_str("el .ico no tiene imágenes"),
            Self::ShortDirectory => f.write_str("tabla ICONDIRENTRY incompleta"),
            Self::ImageRange(index) => write!(f, "blob fuera de rango en la entrada {index}"),
        }
    }
}

/// Escribe un `u16` little-endian.
fn put_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Escribe un `u32` little-endian.
fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

/// Lee un `u16` little-endian.
fn u16_at(data: &[u8], at: usize) -> u16 {
    let bytes = [data[at], data[at + 1]];
    u16::from_le_bytes(bytes)
}

/// Lee un `u32` little-endian.
fn u32_at(data: &[u8], at: usize) -> u32 {
    let bytes = [data[at], data[at + 1], data[at + 2], data[at + 3]];
    u32::from_le_bytes(bytes)
}

/// Parsea un `.ico` y devuelve sus imágenes en el orden del archivo.
///
/// Los blobs se copian sin interpretarlos: pueden ser DIB o PNG. Los campos
/// `width`, `height`, `planes` y `bit_count` se conservan tal cual para que el
/// `GRPICONDIR` resultante coincida con el `ICONDIR` original.
pub(crate) fn parse(data: &[u8]) -> Result<Vec<IconEntry>, IcoError> {
    if data.len() < 6 {
        return Err(IcoError::ShortHeader);
    }
    let reserved = u16_at(data, 0);
    if reserved != 0 {
        return Err(IcoError::Reserved(reserved));
    }
    let kind = u16_at(data, 2);
    if kind != 1 {
        return Err(IcoError::Type(kind));
    }
    let count = u16_at(data, 4) as usize;
    if count == 0 {
        return Err(IcoError::Empty);
    }
    let table_len = 6usize
        .checked_add(count.checked_mul(16).ok_or(IcoError::ShortDirectory)?)
        .ok_or(IcoError::ShortDirectory)?;
    if data.len() < table_len {
        return Err(IcoError::ShortDirectory);
    }

    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let at = 6 + index * 16;
        let bytes_in_res = u32_at(data, at + 8);
        let image_offset = u32_at(data, at + 12);
        let start = usize::try_from(image_offset).unwrap_or(usize::MAX);
        let len = usize::try_from(bytes_in_res).unwrap_or(usize::MAX);
        let end = start.checked_add(len).ok_or(IcoError::ImageRange(index))?;
        let image = data.get(start..end).ok_or(IcoError::ImageRange(index))?;
        if image.is_empty() {
            return Err(IcoError::ImageRange(index));
        }
        entries.push(IconEntry {
            width: data[at],
            height: data[at + 1],
            color_count: data[at + 2],
            planes: u16_at(data, at + 4),
            bit_count: u16_at(data, at + 6),
            image: image.to_vec(),
        });
    }
    Ok(entries)
}

/// Construye el bloque `GRPICONDIR` para el recurso `RT_GROUP_ICON`.
///
/// Los `nID` se asignan en orden `1..=N` y coinciden con los nombres de los
/// recursos `RT_ICON` que genera `coff_res`.
pub(crate) fn group_icon_dir(entries: &[IconEntry]) -> Vec<u8> {
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    let mut out = Vec::with_capacity(6 + 14 * entries.len());
    put_u16(&mut out, 0); // idReserved
    put_u16(&mut out, 1); // idType
    put_u16(&mut out, count);
    for (index, entry) in entries.iter().take(usize::from(count)).enumerate() {
        out.push(entry.width);
        out.push(entry.height);
        out.push(entry.color_count);
        out.push(0); // bReserved
        put_u16(&mut out, entry.planes);
        put_u16(&mut out, entry.bit_count);
        put_u32(&mut out, u32::try_from(entry.image.len()).unwrap_or(u32::MAX));
        put_u16(&mut out, u16::try_from(index + 1).unwrap_or(u16::MAX)); // nID
    }
    out
}

/// Distancia firmada a un rectángulo.
fn sd_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32) -> f32 {
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)
}

/// Distancia firmada a un rectángulo de esquinas redondeadas.
fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Distancia firmada a un segmento de recta.
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let t = ((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy);
    let t = t.clamp(0.0, 1.0);
    (px - (ax + t * vx)).hypot(py - (ay + t * vy))
}

/// Distancia en píxeles al monograma R (unión de cinco trazos).
fn monogram_sdf(px: f32, py: f32, size: f32) -> f32 {
    let center = size * 0.5;
    let scale = center - 1.0;
    let nx = (px - center) / scale;
    let ny = (py - center) / scale;
    let stem = sd_box(nx, ny, -0.32, 0.0, 0.13, 0.62);
    let top = sd_box(nx, ny, 0.10, -0.50, 0.35, 0.12);
    let middle = sd_box(nx, ny, 0.05, -0.02, 0.30, 0.11);
    let bowl = sd_box(nx, ny, 0.32, -0.26, 0.13, 0.25);
    let leg = sd_segment(nx, ny, -0.18, 0.02, 0.46, 0.62) - 0.10;
    stem.min(top).min(middle).min(bowl).min(leg) * scale
}

/// Cubrimiento de un píxel según su distancia firmada.
fn coverage(distance: f32, antialias: bool) -> f32 {
    if antialias {
        (0.5 - distance).clamp(0.0, 1.0)
    } else if distance < 0.0 {
        1.0
    } else {
        0.0
    }
}

/// Interpola linealmente entre dos colores RGB.
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Azul cobalto por defecto (`#2563EB`).
pub(crate) const DEFAULT_ACCENT: [u8; 3] = [37, 99, 235];

/// Deriva del acento el color base, el extremo oscuro y el borde claro.
fn accent_palette(accent: Option<[u8; 3]>) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let base = accent.unwrap_or(DEFAULT_ACCENT);
    let base = [
        f32::from(base[0]),
        f32::from(base[1]),
        f32::from(base[2]),
    ];
    let dark = mix(base, [0.0, 0.0, 0.0], 0.26);
    let light = mix(base, [255.0, 255.0, 255.0], 0.45);
    (base, dark, light)
}

/// Dibuja una imagen RGBA de arriba abajo (`size * size * 4` bytes).
fn render_rgba(size: usize, antialias: bool, accent: Option<[u8; 3]>) -> Vec<u8> {
    const WHITE: [f32; 3] = [255.0, 255.0, 255.0];
    let (cobalt, indigo, border) = accent_palette(accent);

    let dimension = size as f32;
    let center = dimension * 0.5;
    let half = center - 0.25;
    let radius = dimension * 0.18;
    let mut rgba = Vec::with_capacity(size * size * 4);

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let background = sd_round_box(px, py, center, center, half, half, radius);
            let alpha = coverage(background, antialias);

            let gradient = mix(cobalt, indigo, ((px + py) / (2.0 * dimension)).clamp(0.0, 1.0));
            let edge = (-background).clamp(0.0, 2.0) / 2.0;
            let border_mix = (1.0 - edge) * 0.8;
            let base = mix(gradient, border, border_mix);

            let letter = coverage(monogram_sdf(px, py, dimension), antialias);
            let color = mix(base, WHITE, letter);

            rgba.push(color[0].round() as u8); // R
            rgba.push(color[1].round() as u8); // G
            rgba.push(color[2].round() as u8); // B
            rgba.push((alpha * 255.0).round() as u8); // A
        }
    }
    rgba
}

/// Serializa una imagen como DIB de 32 bpp con máscara AND.
///
/// El header tiene `biHeight = size * 2`: primero van `size` filas bottom-up
/// de píxeles BGRA y después `size` filas bottom-up de la máscara de 1 bpp.
fn render_dib(size: usize, antialias: bool, accent: Option<[u8; 3]>) -> Vec<u8> {
    const HEADER_LEN: usize = 40;
    let rgba = render_rgba(size, antialias, accent);
    let stride = size.div_ceil(32) * 4;
    let mut dib = Vec::with_capacity(HEADER_LEN + size * size * 4 + size * stride);

    put_u32(&mut dib, 40); // biSize
    put_u32(&mut dib, size as u32); // biWidth
    put_u32(&mut dib, (size * 2) as u32); // biHeight: XOR + AND
    put_u16(&mut dib, 1); // biPlanes
    put_u16(&mut dib, 32); // biBitCount
    put_u32(&mut dib, 0); // biCompression: BI_RGB
    put_u32(&mut dib, (size * size * 4) as u32); // biSizeImage
    put_u32(&mut dib, 0); // biXPelsPerMeter
    put_u32(&mut dib, 0); // biYPelsPerMeter
    put_u32(&mut dib, 0); // biClrUsed
    put_u32(&mut dib, 0); // biClrImportant

    // Píxeles XOR, de la fila inferior a la superior.
    for y in (0..size).rev() {
        for x in 0..size {
            let at = (y * size + x) * 4;
            dib.push(rgba[at + 2]); // B
            dib.push(rgba[at + 1]); // G
            dib.push(rgba[at]); // R
            dib.push(rgba[at + 3]); // A
        }
    }

    // Máscara AND: un bit por píxel, MSB primero, también bottom-up.
    for y in (0..size).rev() {
        for row_byte in 0..stride {
            let mut byte = 0u8;
            for bit in 0..8 {
                let x = row_byte * 8 + bit;
                if x < size && y < size && rgba[(y * size + x) * 4 + 3] < 128 {
                    byte |= 1 << (7 - bit);
                }
            }
            dib.push(byte);
        }
    }
    dib
}

/// Genera el icono Rune por defecto: 48x48 y 32x32 antialiaseados, 16x16 nítido.
#[cfg(test)]
pub(crate) fn default_icon_entries() -> Vec<IconEntry> {
    default_icon_entries_with_accent(None)
}

/// Igual que [`default_icon_entries`] con un color de acento opcional.
///
/// El orden de las imágenes es de mayor a menor: 48x48, 32x32 y 16x16. Ese
/// orden es el que el Explorador prefiere al construir la caché de íconos.
pub(crate) fn default_icon_entries_with_accent(accent: Option<[u8; 3]>) -> Vec<IconEntry> {
    const SIZES: [(usize, bool); 3] = [(48, true), (32, true), (16, false)];
    SIZES
        .iter()
        .map(|&(size, antialias)| IconEntry {
            width: u8::try_from(size).unwrap_or(0),
            height: u8::try_from(size).unwrap_or(0),
            color_count: 0,
            planes: 1,
            bit_count: 32,
            image: render_dib(size, antialias, accent),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        IcoError, default_icon_entries, default_icon_entries_with_accent, group_icon_dir, parse,
        u16_at, u32_at,
    };

    /// Construye un `.ico` sintético con dos blobs de longitudes 4 y 3.
    fn sample_ico() -> Vec<u8> {
        let mut data = vec![0u8, 0, 1, 0, 2, 0];
        // ICONDIRENTRY 1: 16x16, 4 bytes en el offset 38.
        data.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0]);
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&38u32.to_le_bytes());
        // ICONDIRENTRY 2: 32x32, 3 bytes en el offset 42.
        data.extend_from_slice(&[32, 32, 0, 0, 1, 0, 32, 0]);
        data.extend_from_slice(&3u32.to_le_bytes());
        data.extend_from_slice(&42u32.to_le_bytes());
        data.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7]);
        data
    }

    #[test]
    fn parse_extracts_entries_and_blobs() {
        let entries = parse(&sample_ico()).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].width, 16);
        assert_eq!(entries[0].height, 16);
        assert_eq!(entries[0].planes, 1);
        assert_eq!(entries[0].bit_count, 32);
        assert_eq!(entries[0].image, vec![1, 2, 3, 4]);
        assert_eq!(entries[1].width, 32);
        assert_eq!(entries[1].image, vec![5, 6, 7]);
    }

    #[test]
    fn parse_rejects_malformed_headers() {
        assert_eq!(parse(&[]), Err(IcoError::ShortHeader));
        assert_eq!(parse(&[0, 1, 1, 0, 1, 0]), Err(IcoError::Reserved(256)));
        assert_eq!(parse(&[0, 0, 2, 0, 1, 0]), Err(IcoError::Type(2)));
        assert_eq!(parse(&[0, 0, 1, 0, 0, 0]), Err(IcoError::Empty));
        assert_eq!(parse(&[0, 0, 1, 0, 1, 0]), Err(IcoError::ShortDirectory));
    }

    #[test]
    fn parse_rejects_out_of_range_blob() {
        let mut data = sample_ico();
        data[14..18].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(parse(&data), Err(IcoError::ImageRange(0)));
    }

    #[test]
    fn group_dir_uses_header_type_and_sequential_ids() {
        let entries = parse(&sample_ico()).unwrap();
        let group = group_icon_dir(&entries);
        assert_eq!(group.len(), 6 + 14 * 2);
        assert_eq!(u16_at(&group, 0), 0);
        assert_eq!(u16_at(&group, 2), 1);
        assert_eq!(u16_at(&group, 4), 2);
        assert_eq!(group[6], 16);
        assert_eq!(u16_at(&group, 6 + 12), 1); // nID de la primera
        assert_eq!(u16_at(&group, 20 + 12), 2); // nID de la segunda
        assert_eq!(u32_at(&group, 6 + 8), 4);
    }

    #[test]
    fn default_icon_has_three_valid_dibs() {
        let entries = default_icon_entries();
        assert_eq!(entries.len(), 3);
        for (entry, size) in entries.iter().zip([48usize, 32, 16]) {
            let dib = &entry.image;
            assert_eq!(entry.width as usize, size);
            assert_eq!(entry.height as usize, size);
            assert_eq!(entry.bit_count, 32);
            assert_eq!(u32_at(dib, 0), 40);
            assert_eq!(u32_at(dib, 4), size as u32);
            assert_eq!(u32_at(dib, 8), (size * 2) as u32);
            assert_eq!(u16_at(dib, 12), 1);
            assert_eq!(u16_at(dib, 14), 32);
            assert_eq!(u32_at(dib, 16), 0);
            assert_eq!(u32_at(dib, 20), (size * size * 4) as u32);
            let stride = size.div_ceil(32) * 4;
            assert_eq!(dib.len(), 40 + size * size * 4 + size * stride);
        }
    }

    #[test]
    fn default_icon_covers_the_three_windows_sizes() {
        let sizes: Vec<u8> = default_icon_entries()
            .iter()
            .map(|entry| entry.width)
            .collect();
        assert_eq!(sizes, vec![48, 32, 16]);
    }

    #[test]
    fn accent_changes_the_base_color_and_keeps_alpha() {
        let red = default_icon_entries_with_accent(Some([220, 38, 38]));
        let blue = default_icon_entries_with_accent(None);
        assert_eq!(red.len(), blue.len());
        let tinted = &red[1].image;
        let default = &blue[1].image;
        assert_ne!(tinted, default, "el acento debe cambiar los píxeles");
        // Fila central: el píxel central es opaco en los dos casos.
        let size = usize::from(red[1].width);
        let center = 40 + ((size / 2) * size + size / 2) * 4;
        assert_eq!(tinted[center + 3], 255);
        assert_eq!(default[center + 3], 255);
        // El fondo de un píxel fuera del monograma toma el color del acento:
        // con rojo R > B y con el cobalto por defecto B > R.
        let pixel = 40 + (size + 1) * 4;
        assert!(tinted[pixel + 2] > tinted[pixel], "acento rojo: R > B");
        assert!(default[pixel + 2] < default[pixel], "cobalto: B > R");
    }

    #[test]
    fn default_icon_is_opaque_in_the_center_and_clear_at_the_corner() {
        let entries = default_icon_entries();
        for entry in &entries {
            let size = entry.width as usize;
            // Fila superior: primer píxel (esquina redondeada) transparente.
            let top_left_alpha = entry.image[40 + 3];
            assert_eq!(top_left_alpha, 0, "esquina transparente en {size}x{size}");
            // Fila central, píxel central: totalmente opaco.
            let row = size / 2;
            let at = 40 + (row * size + size / 2) * 4 + 3;
            assert_eq!(entry.image[at], 255, "centro opaco en {size}x{size}");
        }
    }
}
