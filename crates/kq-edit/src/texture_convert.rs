//! Texture conversion for Odyssey TPC, uncompressed Targa, and BC1/BC3 DDS.

use anyhow::{ensure, Context, Result as AnyResult};
use odyssey_formats::{bioware_dds, bioware_dds::BlockCompression, dds};

pub use odyssey_formats::tpc::{Cubemap, Flipbook, PixelFormat, Texture, TpcError};

/// Read a legacy DDS container without decoding or reordering its blocks.
pub fn from_dds(bytes: &[u8]) -> AnyResult<(Texture, &[u8])> {
    let (width, height, format, alpha_test, levels, trailing) = if bytes.starts_with(b"DDS ") {
        let image = dds::Texture::parse(bytes)?;
        (
            image.width,
            image.height,
            image.format,
            1.0,
            image.levels,
            &[][..],
        )
    } else {
        let image = bioware_dds::Texture::parse(bytes)?;
        let width = u16::try_from(image.width).context("BioWare DDS width exceeds TPC range")?;
        let height = u16::try_from(image.height).context("BioWare DDS height exceeds TPC range")?;
        let format = match image.compression {
            BlockCompression::Bc1 => PixelFormat::Bc1,
            BlockCompression::Bc3 => PixelFormat::Bc3,
        };
        (
            width,
            height,
            format,
            image.alpha(),
            image.levels,
            image.trailing,
        )
    };
    let mut levels = levels.into_iter();
    let first = levels.next().context("DDS has no base level")?;
    let mut texture = Texture::new(width, height, format, first.to_vec());
    texture.alpha_test = alpha_test;
    texture.levels.extend(levels.map(<[u8]>::to_vec));
    Ok((texture, trailing))
}

/// Wrap a compressed texture in the legacy Microsoft DDS container.
pub fn to_dds(texture: &Texture, trailing: &[u8]) -> AnyResult<Vec<u8>> {
    ensure!(
        trailing.is_empty(),
        "Microsoft DDS cannot retain the source's opaque suffix"
    );
    Ok(dds::encode(
        texture.width,
        texture.height,
        texture.format,
        &texture.levels,
    )?)
}

/// Write a compact BioWare DDS, preserving the alpha word and native suffix.
pub fn to_bioware_dds(texture: &Texture, trailing: &[u8]) -> AnyResult<Vec<u8>> {
    let compression = match texture.format {
        PixelFormat::Bc1 => BlockCompression::Bc1,
        PixelFormat::Bc3 => BlockCompression::Bc3,
        _ => anyhow::bail!("BioWare DDS output requires BC1 or BC3 blocks"),
    };
    Ok(bioware_dds::Texture {
        width: texture.width.into(),
        height: texture.height.into(),
        compression,
        alpha_bits: texture.alpha_test.to_bits(),
        levels: texture.levels.iter().map(Vec::as_slice).collect(),
        trailing,
    }
    .to_bytes()?)
}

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

/// Export one 2D texture level to an uncompressed TGA image.
/// The mip chain and embedded TXI remain in the source texture.
pub fn to_tga(texture: &Texture, level: usize) -> Result<Vec<u8>, TpcError> {
    to_tga_with_origin(texture, level, false)
}

/// Export the stored rows and set the corresponding Targa origin flag.
pub fn to_tga_with_origin(
    texture: &Texture,
    level: usize,
    top_left: bool,
) -> Result<Vec<u8>, TpcError> {
    let mip = texture.decode_mip(level)?;
    let (data_type, stride, alpha) = match mip.format {
        PixelFormat::Gray => (3, 1, 0),
        PixelFormat::Rgb => (2, 3, 0),
        PixelFormat::Rgba => (2, 4, 8),
        _ => return Err(TpcError("TPC mip did not decode to pixels")),
    };
    let mut bytes = vec![0; TGA_HEADER_SIZE];
    bytes[2] = data_type;
    bytes[12..14].copy_from_slice(&mip.width.to_le_bytes());
    bytes[14..16].copy_from_slice(&mip.height.to_le_bytes());
    bytes[16] = (stride * 8) as u8;
    bytes[17] = alpha | (u8::from(top_left) << 5);
    bytes.extend_from_slice(&mip.pixels);
    if stride > 1 {
        for pixel in bytes[TGA_HEADER_SIZE..].chunks_exact_mut(stride) {
            pixel.swap(0, 2);
        }
    }
    Ok(bytes)
}
