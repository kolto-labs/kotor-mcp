//! Original bitmap artwork and native control layout for the Sky Study menu.

use odyssey_formats::twoda;
use std::{fs, path::Path};

use super::{gui, scene, Game};
use crate::Result;

pub(super) const START_RECT: [i32; 4] = [296, 328, 208, 60];
pub(super) const EXIT_RECT: [i32; 4] = [296, 410, 208, 60];

type Texture = (&'static str, fn() -> Vec<u8>);

const TEXTURES: [Texture; 5] = [
    ("override/study_sky.tga", sky),
    ("override/study_start.tga", || button(b"START", true, false)),
    ("override/study_start_h.tga", || {
        button(b"START", true, true)
    }),
    ("override/study_exit.tga", || button(b"EXIT", false, false)),
    ("override/study_exit_h.tga", || button(b"EXIT", false, true)),
];

const SOUND_TABLE: &str = "override/guisounds.2da";
const HOVER_SOUND: &str = "streamsounds/study_hover.wav";
const CLICK_SOUND: &str = "streamsounds/study_click.wav";

pub(super) const SOUND_PATHS: [&str; 3] = [SOUND_TABLE, HOVER_SOUND, CLICK_SOUND];
pub(super) const WINDOWS_SOUND_PATHS: [&str; 3] = [
    SOUND_TABLE,
    "StreamSounds/study_hover.wav",
    "StreamSounds/study_click.wav",
];

pub(super) fn asset_paths() -> impl Iterator<Item = &'static str> {
    TEXTURES.into_iter().map(|(path, _)| path)
}

pub(super) fn layout_path(game: Game) -> &'static str {
    match game {
        Game::K1 => "override/mainmenu16x12.gui",
        Game::K2 => "override/mainmenu8x6_p.gui",
    }
}

pub(super) fn write(root: &Path, game: Game) -> Result<()> {
    fs::write(root.join(layout_path(game)), gui::menu()?)?;
    for (path, render) in TEXTURES {
        fs::write(root.join(path), render())?;
    }
    Ok(())
}

pub(super) fn write_sounds(root: &Path, [table, hover, click]: [&str; 3]) -> Result<()> {
    let sounds = twoda::build(
        &["label", "soundresref"],
        &[
            ("0", vec!["Entered_Default", "study_hover"]),
            ("1", vec!["Clicked_Default", "study_click"]),
            ("2", vec!["Level_Up_Notify", "study_click"]),
        ],
    );
    fs::write(root.join(table), sounds.to_bytes()?)?;
    fs::write(root.join(hover), tone(440, 65))?;
    fs::write(root.join(click), tone(660, 105))?;
    Ok(())
}

pub(super) const SAMPLE_RATE: u32 = 22_050;

pub(super) fn tone_frame_count(milliseconds: u32) -> u32 {
    SAMPLE_RATE * milliseconds / 1_000
}

pub(super) fn tone(frequency: u32, milliseconds: u32) -> Vec<u8> {
    let frames = tone_frame_count(milliseconds);
    let bytes = frames * 2;
    let mut wave = Vec::with_capacity(44 + bytes as usize);
    wave.extend(b"RIFF");
    wave.extend((36 + bytes).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend(1u16.to_le_bytes()); // PCM
    wave.extend(1u16.to_le_bytes()); // mono
    wave.extend(SAMPLE_RATE.to_le_bytes());
    wave.extend((SAMPLE_RATE * 2).to_le_bytes());
    wave.extend(2u16.to_le_bytes()); // bytes per frame
    wave.extend(16u16.to_le_bytes());
    wave.extend(b"data");
    wave.extend(bytes.to_le_bytes());
    for frame in 0..frames {
        if frequency == 0 {
            wave.extend([0, 0]);
            continue;
        }
        let phase = (frame * frequency) % SAMPLE_RATE;
        let triangle = (2 * phase.min(SAMPLE_RATE - phase)) as i32 - (SAMPLE_RATE / 2) as i32;
        let decay = ((frames - frame) * 3_000 / frames) as i32;
        let envelope = decay * frame.min(64) as i32 / 64;
        let sample = triangle * envelope / (SAMPLE_RATE / 2) as i32;
        wave.extend((sample as i16).to_le_bytes());
    }
    wave
}

fn sky() -> Vec<u8> {
    scene::tga(800, 600, |x, bottom_y| {
        let y = 599 - bottom_y;
        if caption(b"SKY STUDY", 9, 800, 176, x, y) {
            return [211, 237, 252];
        }
        let x_signed = i32::from(x);
        let horizon = 488 + (x_signed - 400).pow(2) / 2_400;
        if i32::from(y) == horizon {
            return [110, 128, 68];
        }
        if i32::from(y) > horizon {
            return [31, 29, 14];
        }
        if y < 330 && ((u32::from(x) * 1_081) ^ (u32::from(y) * 659)) % 3_571 == 0 {
            return [151, 158, 137];
        }
        let brightness = (y / 21) as u8;
        [40 + brightness, 28 + brightness, 15 + brightness / 2]
    })
}

fn button(label: &[u8], primary: bool, highlighted: bool) -> Vec<u8> {
    scene::tga(208, 60, |x, bottom_y| {
        let y = 59 - bottom_y;
        let (background, border) = match (primary, highlighted) {
            (true, true) => ([117, 196, 242], [195, 230, 252]),
            (true, false) => ([80, 152, 205], [140, 204, 242]),
            (false, true) => ([84, 71, 43], [180, 178, 108]),
            (false, false) => ([53, 44, 24], [121, 114, 74]),
        };
        if !(2..206).contains(&x) || !(2..58).contains(&y) {
            return border;
        }
        if caption(label, 4, 208, 16, x, y) {
            return if primary {
                [35, 30, 17]
            } else {
                [230, 231, 223]
            };
        }
        background
    })
}

fn caption(text: &[u8], scale: u16, width: u16, top: u16, x: u16, y: u16) -> bool {
    if y < top || y >= top + 7 * scale {
        return false;
    }
    let left = (width - (text.len() as u16 * 6 - 1) * scale) / 2;
    let Some(x) = x.checked_sub(left) else {
        return false;
    };
    let column = (x / scale) % 6;
    let letter = text
        .get(usize::from(x / (6 * scale)))
        .copied()
        .unwrap_or(b' ');
    column < 5 && glyph(letter)[usize::from((y - top) / scale)] & (16 >> column) != 0
}

fn glyph(letter: u8) -> [u8; 7] {
    match letter {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'D' => [30, 17, 17, 17, 17, 17, 30],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'I' => [31, 4, 4, 4, 4, 4, 31],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        _ => [0; 7],
    }
}
