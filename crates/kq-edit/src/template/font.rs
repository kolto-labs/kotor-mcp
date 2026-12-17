//! Original 5x7 bitmap font for selection labels. No game assets are used.
use std::fmt::Write;

fn glyph(c: u8) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        b' ' => [0; 7],
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'B' => [30, 17, 17, 30, 17, 17, 30],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [30, 17, 17, 17, 17, 17, 30],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'F' => [31, 16, 16, 30, 16, 16, 16],
        b'G' => [14, 17, 16, 23, 17, 17, 15],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'I' => [31, 4, 4, 4, 4, 4, 31],
        b'J' => [7, 2, 2, 2, 18, 18, 12],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'L' => [16, 16, 16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 21, 19, 17, 17, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'Q' => [14, 17, 17, 17, 21, 18, 13],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 21, 10],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 2, 4, 8, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'.' => [0, 0, 0, 0, 0, 12, 12],
        b'-' => [0, 0, 0, 31, 0, 0, 0],
        b'_' => [0, 0, 0, 0, 0, 0, 31],
        b':' => [0, 12, 12, 0, 12, 12, 0],
        _ => [31, 17, 1, 2, 4, 0, 4],
    }
}

/// BGRA, bottom-origin TGA and matching normalized texture coordinates.
pub fn assets() -> (Vec<u8>, String) {
    const SIDE: usize = 128;
    let mut tga = vec![0u8; 18 + SIDE * SIDE * 4];
    tga[2] = 2;
    tga[12..14].copy_from_slice(&(SIDE as u16).to_le_bytes());
    tga[14..16].copy_from_slice(&(SIDE as u16).to_le_bytes());
    tga[16] = 32;
    tga[17] = 8;
    let mut upper = String::new();
    let mut lower = String::new();
    for c in 0..256usize {
        let (col, row) = (c % 16, c / 16);
        for (y, bits) in glyph(c as u8).iter().enumerate() {
            for x in 0..5 {
                if bits & (1 << (4 - x)) != 0 {
                    let offset = 18 + ((SIDE - 1 - (row * 8 + y)) * SIDE + col * 8 + x + 1) * 4;
                    tga[offset..offset + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        writeln!(
            upper,
            "{:.6} {:.6} 0",
            col as f32 / 16.0,
            1.0 - row as f32 / 16.0
        )
        .unwrap();
        writeln!(
            lower,
            "{:.6} {:.6} 0",
            (col + 1) as f32 / 16.0,
            1.0 - (row + 1) as f32 / 16.0
        )
        .unwrap();
    }
    (tga, format!("numchars 256\nfontheight 0.16\nupperleftcoords 256\n{upper}lowerrightcoords 256\n{lower}"))
}
