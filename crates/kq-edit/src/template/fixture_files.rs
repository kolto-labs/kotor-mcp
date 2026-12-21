//! Original loose files for installation fixtures.

use std::fmt::Write;

pub(super) const DEFAULT_BMP_SIZE: [u16; 2] = [8, 8];
pub(super) const MAX_BMP_DIMENSION: u16 = 4096;

pub(super) fn bmp([width, height]: [u16; 2]) -> Vec<u8> {
    const PIXEL_OFFSET: u32 = 54;
    let row_size = u32::from(width) * 3;
    let stride = row_size.next_multiple_of(4);
    let pixels_size = stride * u32::from(height);
    let size = PIXEL_OFFSET + pixels_size;
    let mut bytes = Vec::with_capacity(size as usize);
    bytes.extend_from_slice(b"BM");
    for value in [
        size,
        0, // Reserved words.
        PIXEL_OFFSET,
        40, // BITMAPINFOHEADER length.
        u32::from(width),
        u32::from(height),
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&1u16.to_le_bytes()); // Planes.
    bytes.extend_from_slice(&24u16.to_le_bytes());
    for value in [0, pixels_size, 0, 0, 0, 0] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for y in 0..height {
        for x in 0..width {
            let bgr = if (x / 8 + y / 8) % 2 == 0 {
                [52, 76, 100]
            } else {
                [96, 120, 144]
            };
            bytes.extend_from_slice(&bgr);
        }
        bytes.resize(bytes.len() + (stride - row_size) as usize, 0);
    }
    bytes
}

const NOTE: &str = "Sky Study fixture documentation. Created for installation testing.";

pub(super) fn rtf() -> Vec<u8> {
    format!(r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0\fswiss Arial;}}}}\f0\fs24 {NOTE}\par}}")
        .into_bytes()
}

pub(super) fn pdf() -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 72 720 Td ({NOTE}) Tj ET\n");
    let stream = format!(
        "<< /Length {} >>\nstream\n{}endstream",
        content.len(),
        content
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        &stream,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ];
    let mut document = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.into_iter().enumerate() {
        offsets.push(document.len());
        writeln!(document, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let xref = document.len();
    let size = offsets.len() + 1;
    write!(document, "xref\n0 {size}\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(document, "{offset:010} 00000 n ").unwrap();
    }
    write!(
        document,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
    .unwrap();
    document.into_bytes()
}
