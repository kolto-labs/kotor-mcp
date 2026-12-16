//! Create the original Sky Study starter project in a fresh game root.
mod encounter;
mod gui;
mod scene;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use kq_index::Game;
use odyssey_formats::keybif::{self, BifArchive, BifResource};
use odyssey_formats::tlk::{TlkEntry, TlkFile, FLAG_TEXT_PRESENT};
use odyssey_formats::twoda;
use serde::Serialize;

use crate::{EditError, Result};

/// Paths relative to the new root and the module to open in an Odyssey editor.
#[derive(Debug, Serialize)]
pub struct GameRootReport {
    pub game: Game,
    pub output: PathBuf,
    pub entry_module: &'static str,
    pub directories: Vec<&'static str>,
    pub files: Vec<&'static str>,
    pub dry_run: bool,
    pub capability: &'static str,
}

/// Plan or create an edition-specific root in an existing parent directory.
/// Creation publishes the complete directory only if its destination is still
/// unused. No game installation or index cache is opened.
pub fn init_game(game: Game, output: &Path, dry_run: bool) -> Result<GameRootReport> {
    let name = output.file_name().ok_or_else(|| EditError::InvalidPath {
        path: output.display().to_string(),
        message: "provide a new directory name".into(),
    })?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    if !parent.is_dir() {
        return Err(EditError::InvalidPath {
            path: parent.display().to_string(),
            message: "parent must be a directory".into(),
        });
    }
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
        Ok(_) => {
            return Err(EditError::InvalidPath {
                path: destination.display().to_string(),
                message: "destination already exists".into(),
            })
        }
    }
    let (voice_dir, ini_name) = match game {
        Game::K1 => ("streamwaves", "swkotor.ini"),
        Game::K2 => ("streamvoice", "swkotor2.ini"),
    };
    let (hud_path, bark_path) = match game {
        Game::K1 => ("override/mipc28x6.gui", "override/barkbubble.gui"),
        Game::K2 => ("override/mipc28x6_p.gui", "override/barkbubble_p.gui"),
    };
    let mut files = vec![
        "chitin.key",
        "data/cursors.bif",
        "dialog.tlk",
        "modules/study.mod",
        "override/appearance.2da",
        "override/camerastyle.2da",
        "override/globalcat.2da",
        "override/surfacemat.2da",
        "override/studylight.tga",
        "override/studytex.tga",
        ini_name,
        hud_path,
        bark_path,
    ];
    files.extend_from_slice(gui::RETICLES);
    let report = GameRootReport {
        game,
        output: destination,
        dry_run,
        entry_module: "study",
        capability: "Original editor-ready scene with a room, walkmesh, player model, camera and scripted threshold. A compatible runtime is required for play.",
        directories: vec![
            "data", "modules", "override", "lips", "rims", "texturepacks",
            "streammusic", "streamsounds", voice_dir, "saves",
        ],
        files,
    };
    if dry_run {
        return Ok(report);
    }

    // Both the resource scratchpad and the unpublished tree are private to
    // this operation. Dropping the guard removes only its staging directory.
    let staging = tempfile::Builder::new()
        .prefix(".kq-init-")
        .tempdir_in(parent)?;
    let root = staging.path().join("root");
    let scratch = staging.path().join("members");
    fs::create_dir(&root)?;
    fs::create_dir(&scratch)?;
    for name in &report.directories {
        fs::create_dir(root.join(name))?;
    }
    let ini = format!(
        "[Alias]\nHD0=.\n[Sky Study]\nGame={}\nEntryModule=study\n",
        game.as_str()
    );
    fs::write(root.join(ini_name), ini)?;
    let keybif = cursor_archive()?;
    fs::write(root.join("chitin.key"), keybif.key)?;
    fs::write(root.join("data/cursors.bif"), &keybif.bifs[0])?;
    let mut tlk = TlkFile::new_file();
    for text in ["Sky Study", "Reed"] {
        tlk.add_entry(TlkEntry {
            flags: FLAG_TEXT_PRESENT,
            text: text.into(),
            ..TlkEntry::default()
        })?;
    }
    fs::write(root.join("dialog.tlk"), tlk.to_bytes()?)?;
    let tables = [
        (
            "globalcat",
            twoda::build(&["Name", "Type"], &[("0", vec!["STUDY_GATE", "Boolean"])]),
        ),
        (
            "appearance",
            twoda::build(
                &[
                    "label",
                    "modeltype",
                    "race",
                    "walkdist",
                    "rundist",
                    "normalhead",
                ],
                &[("1", vec!["reed", "S", "explorer", "2", "4", "-1"])],
            ),
        ),
        (
            "camerastyle",
            twoda::build(
                &["name", "distance", "pitch", "height", "viewangle"],
                &[("1", vec!["Default", "5", "62", "0.8", "55"])],
            ),
        ),
        (
            "surfacemat",
            twoda::build(
                &["label", "walk", "walkcheck", "lineofsight"],
                &[
                    ("1", vec!["none", "0", "0", "0"]),
                    ("2", vec!["stone", "1", "1", "0"]),
                ],
            ),
        ),
    ];
    for (name, table) in tables {
        fs::write(
            root.join("override").join(format!("{name}.2da")),
            table.to_bytes()?,
        )?;
    }
    fs::write(
        root.join("modules/study.mod"),
        scene::module(game, &scratch)?,
    )?;
    fs::write(root.join(hud_path), gui::panel(gui::HUD)?)?;
    fs::write(root.join(bark_path), gui::panel(&[("LBL_BARKTEXT", 4)])?)?;
    let checker = scene::texture(8, |x, y| {
        [44, if (x + y) % 2 == 0 { 100 } else { 190 }, 222]
    });
    // reone resolves textures from Override or texture packs.
    fs::write(root.join("override/studytex.tga"), &checker)?;
    fs::write(
        root.join("override/studylight.tga"),
        scene::texture(2, |_, _| [196; 3]),
    )?;
    for path in gui::RETICLES {
        fs::write(root.join(path), &checker)?;
    }
    publish(&root, &report.output)?;
    Ok(report)
}

fn cursor_archive() -> Result<keybif::KeyBif> {
    // RT_CURSOR payload: two hotspot words, a BITMAPINFOHEADER, a 256-entry
    // BGRA palette, and the XOR and AND bitmaps of a 16-pixel arrow.
    let mut cursor = vec![0u8; 4];
    cursor.extend(40u32.to_le_bytes());
    cursor.extend(16i32.to_le_bytes());
    cursor.extend(32i32.to_le_bytes());
    cursor.extend(1u16.to_le_bytes());
    cursor.extend(8u16.to_le_bytes());
    cursor.extend([0; 16]);
    cursor.extend(256u32.to_le_bytes());
    cursor.extend(0u32.to_le_bytes());
    cursor.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    cursor.extend([0; 254 * 4]);
    for y in 0..16 {
        for x in 0..16 {
            cursor.push(u8::from(x <= y / 2 && y < 12));
        }
    }
    cursor.extend([0; 32]);
    let mut group = Vec::new();
    for value in [0u16, 2, 1, 16, 32, 1, 8] {
        group.extend(value.to_le_bytes());
    }
    group.extend((cursor.len() as u32).to_le_bytes());
    group.extend(1u16.to_le_bytes());
    let mut resources = vec![BifResource {
        resref: "1",
        resource_type: 0x2000,
        data: &cursor,
    }];
    for resref in [
        "1", "2", "11", "12", "23", "24", "25", "26", "33", "34", "37", "38", "51", "52",
    ] {
        resources.push(BifResource {
            resref,
            resource_type: 0x2001,
            data: &group,
        });
    }
    Ok(keybif::encode(&[BifArchive {
        path: "data/cursors.bif",
        resources: &resources,
    }])?)
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "redox"
))]
fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(
        CWD,
        source,
        CWD,
        destination,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(windows)]
fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let source = wide(source);
    let destination = wide(destination);
    // SAFETY: both UTF-16 paths are NUL-terminated and live for this call.
    // MoveFileW fails if any entry already occupies the destination.
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "redox"
)))]
fn publish(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform has no supported no-replace directory rename",
    ))
}
