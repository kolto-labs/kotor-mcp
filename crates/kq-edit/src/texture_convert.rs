//! Texture conversion for Odyssey TPC, Targa, and BC1/BC3 DDS.

use anyhow::{ensure, Context, Result as AnyResult};
pub use odyssey_formats::bioware_dds::BlockCompression;
use odyssey_formats::{bioware_dds, dds, tpc::DecodedMip};

pub use odyssey_formats::tpc::{Cubemap, Flipbook, FrameGrid, PixelFormat, Texture, TpcError};

/// Return the embedded TXI bytes and mip count from a supported Odyssey TPC.
pub fn embedded_txi(bytes: &[u8]) -> Result<(Vec<u8>, usize), TpcError> {
    match Texture::parse(bytes) {
        Ok(texture) => Ok((texture.txi, texture.levels.len())),
        Err(flat_error) => {
            if let Ok(texture) = Cubemap::parse(bytes) {
                Ok((texture.txi, texture.faces[0].len()))
            } else if let Ok(texture) = Flipbook::parse_compatible(bytes) {
                Ok((texture.txi, texture.frames[0].len()))
            } else {
                Err(flat_error)
            }
        }
    }
}

pub struct DdsInput<'a> {
    pub texture: Texture,
    pub trailing: &'a [u8],
    pub dx10: Option<dds::Dx10>,
}

impl DdsInput<'_> {
    pub fn check_alpha_for_conversion(&self) -> AnyResult<()> {
        if let Some(metadata) = self.dx10 {
            ensure!(
                !matches!(
                    metadata.alpha_mode,
                    dds::AlphaMode::Premultiplied | dds::AlphaMode::Custom
                ),
                "DX10 DDS uses {:?} alpha; choose Microsoft DDS output to retain this mode",
                metadata.alpha_mode
            );
        }
        Ok(())
    }
}

/// Read a DDS surface without decoding or reordering its blocks.
pub fn read_dds(bytes: &[u8]) -> AnyResult<DdsInput<'_>> {
    let (width, height, format, alpha_test, levels, trailing, dx10) = if bytes.starts_with(b"DDS ")
    {
        let image = dds::Texture::parse(bytes)?;
        (
            image.width,
            image.height,
            image.format,
            1.0,
            image.levels,
            &[][..],
            image.dx10,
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
            None,
        )
    };
    let mut levels = levels.into_iter();
    let first = levels.next().context("DDS has no base level")?;
    let mut texture = Texture::new(width, height, format, first.to_vec());
    texture.alpha_test = alpha_test;
    texture.levels.extend(levels.map(<[u8]>::to_vec));
    Ok(DdsInput {
        texture,
        trailing,
        dx10,
    })
}

/// Read a DDS surface for use in an Odyssey texture.
pub fn from_dds(bytes: &[u8]) -> AnyResult<(Texture, &[u8])> {
    let input = read_dds(bytes)?;
    input.check_alpha_for_conversion()?;
    Ok((input.texture, input.trailing))
}

/// Wrap a compressed texture in a Microsoft DDS container with optional DX10 metadata.
pub fn to_dds(texture: &Texture, trailing: &[u8], dx10: Option<dds::Dx10>) -> AnyResult<Vec<u8>> {
    ensure!(
        trailing.is_empty(),
        "Microsoft DDS cannot retain the source's opaque suffix"
    );
    let Texture {
        width,
        height,
        format,
        levels,
        ..
    } = texture;
    Ok(match dx10 {
        Some(metadata) => dds::encode_dx10(*width, *height, *format, levels, metadata)?,
        None => dds::encode(*width, *height, *format, levels)?,
    })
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

/// Decode a raw or run-length encoded grayscale or true-color TGA.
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
        (3 | 11, 8, 0) => (PixelFormat::Gray, 1),
        (2 | 10, 24, 0) => (PixelFormat::Rgb, 3),
        (2 | 10, 32, 0 | 8) => (PixelFormat::Rgba, 4),
        _ => {
            return Err(TpcError(
                "expected an 8-bit grayscale or 24/32-bit true-color TGA",
            ))
        }
    };
    let width = u16::from_le_bytes(header[12..14].try_into().unwrap());
    let height = u16::from_le_bytes(header[14..16].try_into().unwrap());
    let size = format.level_size(width, height)?;
    let image_data = bytes
        .get(TGA_HEADER_SIZE + usize::from(header[0])..)
        .ok_or(TpcError("truncated TGA image data"))?;
    let decoded;
    let pixels = if matches!(header[2], 10 | 11) {
        decoded = decode_tga_rle(image_data, size, stride)?;
        decoded.as_slice()
    } else {
        image_data
            .get(..size)
            .ok_or(TpcError("truncated TGA image data"))?
    };
    let row_size = usize::from(width) * stride;
    let flipped_y = header[17] & 0x20 != 0;
    let flipped_x = header[17] & 0x10 != 0;
    let mut normalized = Vec::new();
    normalized
        .try_reserve_exact(size)
        .map_err(|_| TpcError("TGA pixel buffer is too large"))?;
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

fn decode_tga_rle(mut source: &[u8], size: usize, stride: usize) -> Result<Vec<u8>, TpcError> {
    let mut pixels = Vec::new();
    while pixels.len() < size {
        let (&header, rest) = source
            .split_first()
            .ok_or(TpcError("truncated TGA packet header"))?;
        let count = usize::from(header & 0x7f) + 1;
        let decoded_len = count * stride;
        if decoded_len > size - pixels.len() {
            return Err(TpcError("TGA packet exceeds the declared image dimensions"));
        }
        let is_run = header & 0x80 != 0;
        let packet_len = if is_run { stride } else { decoded_len };
        let packet = rest
            .get(..packet_len)
            .ok_or(TpcError("truncated TGA packet pixels"))?;
        pixels
            .try_reserve(decoded_len)
            .map_err(|_| TpcError("TGA pixel buffer is too large"))?;
        if is_run {
            for _ in 0..count {
                pixels.extend_from_slice(packet);
            }
        } else {
            pixels.extend_from_slice(packet);
        }
        source = &rest[packet_len..];
    }
    Ok(pixels)
}

/// Encode TGA artwork as BC1 or BC3 in native TPC row order.
pub fn compress_tga(
    bytes: &[u8],
    compression: BlockCompression,
    mipmaps: bool,
) -> AnyResult<Texture> {
    let image = from_tga(bytes)?;
    let (width, height) = (image.width, image.height);
    let mip_count = if mipmaps {
        (u16::BITS - width.max(height).leading_zeros()) as usize
    } else {
        1
    };
    compress_rgba(&into_rgba(image)?, width, height, compression, mip_count)
}

/// Encode one TGA frame with just the mip levels stored by a native flipbook.
pub fn compress_flipbook_frame(bytes: &[u8], compression: BlockCompression) -> AnyResult<Texture> {
    let image = from_tga(bytes)?;
    let (width, height) = (image.width, image.height);
    let mip_count = Flipbook::frame_mip_count(width, height);
    compress_rgba(&into_rgba(image)?, width, height, compression, mip_count)
}

/// Encode a TGA sheet as Odyssey frame chains in left-to-right, top-to-bottom order.
pub fn flipbook_from_tga_sheet(
    bytes: &[u8],
    columns: u16,
    rows: u16,
    compression: BlockCompression,
    txi: Vec<u8>,
) -> AnyResult<Flipbook> {
    let grid = compress_tga_grid(from_tga(bytes)?, columns, rows, compression)?;
    Ok(Flipbook::new(
        grid.width,
        grid.height,
        compressed_format(compression),
        grid.tiles,
        txi,
    ))
}

/// Encode six square TGA tiles in native face order, horizontally or vertically.
pub fn cubemap_from_tga_strip(bytes: &[u8], compression: BlockCompression) -> AnyResult<Cubemap> {
    let sheet = from_tga(bytes)?;
    let (width, height) = (u32::from(sheet.width), u32::from(sheet.height));
    let (columns, rows) = if width == height * 6 {
        (6, 1)
    } else if height == width * 6 {
        (1, 6)
    } else {
        anyhow::bail!("cubemap TGA strip must contain six squares in one row or column");
    };
    let grid = compress_tga_grid(sheet, columns, rows, compression)?;
    let faces = grid
        .tiles
        .try_into()
        .map_err(|_| anyhow::anyhow!("cubemap strip requires six faces"))?;
    Ok(Cubemap::new(
        grid.width,
        compressed_format(compression),
        faces,
    ))
}

struct CompressedGrid {
    width: u16,
    height: u16,
    tiles: Vec<Vec<Vec<u8>>>,
}

fn compress_tga_grid(
    sheet: Texture,
    columns: u16,
    rows: u16,
    compression: BlockCompression,
) -> AnyResult<CompressedGrid> {
    ensure!(
        columns > 0 && rows > 0 && sheet.width % columns == 0 && sheet.height % rows == 0,
        "TGA sheet dimensions must be divisible by the positive grid dimensions"
    );
    let (width, height) = (sheet.width / columns, sheet.height / rows);
    let sheet_stride = usize::from(sheet.width) * 4;
    let tile_stride = usize::from(width) * 4;
    let tile_height = usize::from(height);
    let mip_count = Flipbook::frame_mip_count(width, height);
    let pixels = into_rgba(sheet)?;
    let mut tiles = Vec::new();
    let mut tile = Vec::with_capacity(tile_height * tile_stride);
    // TGA decoding normalizes the entire image to bottom-origin rows.
    // Walk the tiles from the top, keeping each tile's native row order.
    for row in (0..usize::from(rows)).rev() {
        for column in 0..usize::from(columns) {
            tile.clear();
            for y in 0..tile_height {
                let offset = (row * tile_height + y) * sheet_stride + column * tile_stride;
                tile.extend_from_slice(&pixels[offset..offset + tile_stride]);
            }
            let frame = compress_rgba(&tile, width, height, compression, mip_count)?;
            tiles.push(frame.levels);
        }
    }
    Ok(CompressedGrid {
        width,
        height,
        tiles,
    })
}

fn into_rgba(image: Texture) -> AnyResult<Vec<u8>> {
    let base = image
        .levels
        .into_iter()
        .next()
        .context("TGA has no pixels")?;
    Ok(match image.format {
        PixelFormat::Gray => base.into_iter().flat_map(|v| [v, v, v, 255]).collect(),
        PixelFormat::Rgb => base
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        PixelFormat::Rgba => base,
        _ => anyhow::bail!("TGA input must contain uncompressed pixels"),
    })
}

fn compressed_format(compression: BlockCompression) -> PixelFormat {
    match compression {
        BlockCompression::Bc1 => PixelFormat::Bc1,
        BlockCompression::Bc3 => PixelFormat::Bc3,
    }
}

fn compress_rgba(
    pixels: &[u8],
    mut width: u16,
    mut height: u16,
    compression: BlockCompression,
    mip_count: usize,
) -> AnyResult<Texture> {
    let base = compression.encode_rgba(pixels, width.into(), height.into())?;
    let mut texture = Texture::new(width, height, compressed_format(compression), base);
    let mut mip: Option<Vec<u8>> = None;
    for _ in 1..mip_count {
        let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
        let next = downsample_rgba(
            mip.as_deref().unwrap_or(pixels),
            (width, height),
            (next_width, next_height),
        );
        (width, height) = (next_width, next_height);
        texture
            .levels
            .push(compression.encode_rgba(&next, width.into(), height.into())?);
        mip = Some(next);
    }
    Ok(texture)
}

/// Box filter in stored row order. Proportional bounds include the last
/// texel of odd-sized axes. Alpha weighting avoids bleeding invisible RGB.
fn downsample_rgba(
    pixels: &[u8],
    (width, height): (u16, u16),
    (next_width, next_height): (u16, u16),
) -> Vec<u8> {
    let (width, height) = (usize::from(width), usize::from(height));
    let (next_width, next_height) = (usize::from(next_width), usize::from(next_height));
    let mut output = Vec::with_capacity(next_width * next_height * 4);
    for y in 0..next_height {
        let rows = (y * height / next_height)..((y + 1) * height / next_height);
        for x in 0..next_width {
            let cols = (x * width / next_width)..((x + 1) * width / next_width);
            let mut sums = [0u32; 4];
            for row in rows.clone() {
                for col in cols.clone() {
                    let at = (row * width + col) * 4;
                    let pixel = &pixels[at..at + 4];
                    let alpha = u32::from(pixel[3]);
                    for channel in 0..3 {
                        sums[channel] += u32::from(pixel[channel]) * alpha;
                    }
                    sums[3] += alpha;
                }
            }
            let total = (rows.len() * cols.len()) as u32;
            let alpha_sum = sums[3];
            for &sum in &sums[..3] {
                let channel = (sum + alpha_sum / 2).checked_div(alpha_sum).unwrap_or(0);
                output.push(channel as u8);
            }
            output.push(((sums[3] + total / 2) / total) as u8);
        }
    }
    output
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
    let (mut bytes, stride) = tga_header(mip.width, mip.height, mip.format, top_left)?;
    bytes.extend_from_slice(&mip.pixels);
    if stride > 1 {
        for pixel in bytes[TGA_HEADER_SIZE..].chunks_exact_mut(stride) {
            pixel.swap(0, 2);
        }
    }
    Ok(bytes)
}

/// Write a top-origin TGA sheet with frame zero at the upper left.
/// Each tile has the same display orientation as a standalone frame export.
pub fn flipbook_sheet_to_tga(flipbook: &Flipbook, level: usize) -> Result<Vec<u8>, TpcError> {
    let grid = flipbook.grid()?;
    if flipbook.frames.len() != usize::from(grid.columns) * usize::from(grid.rows) {
        return Err(TpcError("flipbook frame count does not match sheet grid"));
    }
    tile_grid_to_tga(grid.columns, grid.rows, |frame| {
        flipbook.decode_frame_mip(frame, level)
    })
}

/// Export six native-order cubemap faces as a top-origin vertical TGA strip.
pub fn cubemap_strip_to_tga(cubemap: &Cubemap, level: usize) -> Result<Vec<u8>, TpcError> {
    tile_grid_to_tga(1, 6, |face| cubemap.decode_face_mip(face, level))
}

fn tile_grid_to_tga<'a>(
    columns: u16,
    rows: u16,
    mut read: impl FnMut(usize) -> Result<DecodedMip<'a>, TpcError>,
) -> Result<Vec<u8>, TpcError> {
    let initial = read(0)?;
    if initial.format != PixelFormat::Rgba {
        return Err(TpcError("texture sheet requires decoded RGBA tiles"));
    }
    let (tile_width, tile_height) = (initial.width, initial.height);
    let sheet_axis = |frame: u16, tiles: u16| {
        frame
            .checked_mul(tiles)
            .ok_or(TpcError("texture sheet dimensions exceed TGA range"))
    };
    let width = sheet_axis(tile_width, columns)?;
    let height = sheet_axis(tile_height, rows)?;
    let (mut bytes, _) = tga_header(width, height, PixelFormat::Rgba, true)?;
    let image_bytes = PixelFormat::Rgba.level_size(width, height)?;
    let total = TGA_HEADER_SIZE
        .checked_add(image_bytes)
        .ok_or(TpcError("texture sheet size exceeds addressable memory"))?;
    bytes
        .try_reserve_exact(image_bytes)
        .map_err(|_| TpcError("could not allocate texture sheet"))?;
    bytes.resize(total, 0);
    let tile_stride = usize::from(tile_width) * 4;
    let tile_height = usize::from(tile_height);
    let sheet_stride = usize::from(width) * 4;
    let columns = usize::from(columns);
    let tiles = std::iter::once(Ok(initial)).chain((1..columns * usize::from(rows)).map(read));
    for (frame, mip) in tiles.enumerate() {
        let mip = mip?;
        let column = frame % columns;
        let top = (frame / columns) * tile_height;
        for (row, source) in mip.pixels.chunks_exact(tile_stride).rev().enumerate() {
            let start = TGA_HEADER_SIZE + (top + row) * sheet_stride + column * tile_stride;
            let target = &mut bytes[start..start + tile_stride];
            for (src, dst) in source.chunks_exact(4).zip(target.chunks_exact_mut(4)) {
                dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
            }
        }
    }
    Ok(bytes)
}

fn tga_header(
    width: u16,
    height: u16,
    format: PixelFormat,
    top_left: bool,
) -> Result<(Vec<u8>, usize), TpcError> {
    let (data_type, stride, alpha) = match format {
        PixelFormat::Gray => (3, 1, 0),
        PixelFormat::Rgb => (2, 3, 0),
        PixelFormat::Rgba => (2, 4, 8),
        _ => return Err(TpcError("TPC mip did not decode to pixels")),
    };
    let mut bytes = vec![0; TGA_HEADER_SIZE];
    bytes[2] = data_type;
    bytes[12..14].copy_from_slice(&width.to_le_bytes());
    bytes[14..16].copy_from_slice(&height.to_le_bytes());
    bytes[16] = (stride * 8) as u8;
    bytes[17] = alpha | (u8::from(top_left) << 5);
    Ok((bytes, stride))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_tga_packets_use_the_same_origin_and_alpha_as_raw_pixels() {
        let (mut raw, _) = tga_header(3, 2, PixelFormat::Rgba, true).unwrap();
        raw[17] |= 0x10;
        let mut encoded = raw.clone();
        encoded[2] = 10;
        let blue = [255, 0, 0, 128];
        let red = [0, 0, 255, 255];
        let green = [0, 255, 0, 0];
        for pixel in [blue, blue, red, red, green, green] {
            raw.extend(pixel);
        }
        encoded.extend([0x81, 255, 0, 0, 128, 1, 0, 0, 255, 255, 0, 0, 255, 255]);
        encoded.extend([0x81, 0, 255, 0, 0]);
        assert_eq!(from_tga(&encoded).unwrap(), from_tga(&raw).unwrap());
    }

    #[test]
    fn rle_tga_rejects_incomplete_or_excess_pixels() {
        let (mut header, _) = tga_header(3, 2, PixelFormat::Gray, false).unwrap();
        header[2] = 11;
        for packet in [&[0x86, 42][..], &[0x85], &[5, 0, 1], &[0x84, 3]] {
            let mut encoded = header.clone();
            encoded.extend_from_slice(packet);
            assert!(from_tga(&encoded).is_err());
        }
    }
}
