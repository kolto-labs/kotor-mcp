//! Pixel-preserving conversion between Odyssey TPC and uncompressed Targa.

pub use odyssey_formats::tpc::{PixelFormat, Texture, TpcError};

const TGA_HEADER_SIZE: usize = 18;

/// Decode a grayscale or true-color TGA to a single Odyssey mip level.
/// TGA origin flags are normalized to bottom-left, left-to-right storage.
pub fn from_tga(bytes: &[u8]) -> Result<Texture, TpcError> {
    let header = bytes
        .get(..TGA_HEADER_SIZE)
        .ok_or(TpcError("truncated TGA header"))?;
    if header[1] != 0 || header[17] & 0xc0 != 0 {
        return Err(TpcError("color-mapped and interleaved TGA are unsupported"));
    }
    let attribute_bits = header[17] & 0x0f;
    let (format, stride) = match (header[2], header[16], attribute_bits) {
        (3, 8, 0) => (PixelFormat::Gray, 1),
        (2, 24, 0) => (PixelFormat::Rgb, 3),
        (2, 32, 0 | 8) => (PixelFormat::Rgba, 4),
        _ => return Err(TpcError("expected an uncompressed 8, 24, or 32-bit TGA")),
    };
    let width = u16::from_le_bytes(header[12..14].try_into().unwrap());
    let height = u16::from_le_bytes(header[14..16].try_into().unwrap());
    let size = format.level_size(width, height)?;
    let pixels = bytes
        .get(TGA_HEADER_SIZE + usize::from(header[0])..)
        .and_then(|data| data.get(..size))
        .ok_or(TpcError("truncated TGA image data"))?;
    let row_size = usize::from(width) * stride;
    let flipped_y = header[17] & 0x20 != 0;
    let flipped_x = header[17] & 0x10 != 0;
    let mut normalized = Vec::with_capacity(size);
    for row in 0..usize::from(height) {
        let input_y = if flipped_y {
            usize::from(height) - 1 - row
        } else {
            row
        };
        let source_row = &pixels[input_y * row_size..][..row_size];
        let output_start = normalized.len();
        normalized.extend_from_slice(source_row);
        let output_row = &mut normalized[output_start..];
        if flipped_x {
            output_row.reverse();
        }
        for pixel in output_row.chunks_exact_mut(stride) {
            if flipped_x {
                pixel.reverse();
            }
            if stride > 1 {
                pixel.swap(0, 2);
            }
            if stride == 4 && attribute_bits == 0 {
                pixel[3] = 255;
            }
        }
    }
    Ok(Texture::new(width, height, format, normalized))
}

/// Export a chosen level of a grayscale or true-color texture to a TGA image.
/// The mip chain and embedded TXI remain in the source texture.
pub fn to_tga(texture: &Texture, level: usize) -> Result<Vec<u8>, TpcError> {
    let pixels = texture
        .levels
        .get(level)
        .ok_or(TpcError("TPC mip level does not exist"))?;
    let (data_type, stride, alpha) = match texture.format {
        PixelFormat::Gray => (3, 1, 0),
        PixelFormat::Rgb => (2, 3, 0),
        PixelFormat::Rgba => (2, 4, 8),
        _ => {
            return Err(TpcError(
                "TPC-to-TGA requires grayscale, RGB, or RGBA pixels",
            ))
        }
    };
    let max_levels = u16::BITS - texture.width.max(texture.height).leading_zeros();
    if level >= max_levels as usize || texture.width == 0 || texture.height == 0 {
        return Err(TpcError("TPC mip level is outside the texture's mip chain"));
    }
    let width = (texture.width >> level).max(1);
    let height = (texture.height >> level).max(1);
    if texture.format.level_size(width, height)? != pixels.len() {
        return Err(TpcError("TPC mip data size does not match its dimensions"));
    }
    let mut bytes = vec![0; TGA_HEADER_SIZE];
    bytes[2] = data_type;
    bytes[12..14].copy_from_slice(&width.to_le_bytes());
    bytes[14..16].copy_from_slice(&height.to_le_bytes());
    bytes[16] = (stride * 8) as u8;
    bytes[17] = alpha;
    bytes.extend_from_slice(pixels);
    if stride > 1 {
        for pixel in bytes[TGA_HEADER_SIZE..].chunks_exact_mut(stride) {
            pixel.swap(0, 2);
        }
    }
    Ok(bytes)
}
