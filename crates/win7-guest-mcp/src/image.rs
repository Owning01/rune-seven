//! Codificación PNG de los fotogramas capturados por GDI.

use crate::win32::CapturedImage;

/// Convierte una imagen RGB a PNG de 8 bits por canal.
pub fn encode_png(image: &CapturedImage) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(image.rgb.len().saturating_add(4096));
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| format!("png write_header: {error}"))?;
        writer
            .write_image_data(&image.rgb)
            .map_err(|error| format!("png write_image_data: {error}"))?;
        writer
            .finish()
            .map_err(|error| format!("png finish: {error}"))?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::encode_png;
    use crate::win32::CapturedImage;

    #[test]
    fn encodes_a_small_rgb_image() {
        let image = CapturedImage {
            width: 2,
            height: 1,
            rgb: vec![255, 0, 0, 0, 255, 0],
        };
        let png = encode_png(&image);
        assert!(png.is_ok(), "{}", png.err().unwrap_or_default());
        let bytes = png.unwrap_or_default();
        assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert!(bytes.windows(4).any(|w| w == b"IHDR"));
        assert!(bytes.windows(4).any(|w| w == b"IEND"));
    }
}
