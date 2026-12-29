//! Create the original Sky Study starter project in a fresh game root.
mod camera_model;
mod encounter;
pub use encounter::FIXTURE_RESERVED_ACTION_PREFIX;
mod fixture_files;
mod font;
mod gui;
mod inventory;
pub use inventory::{
    capture_all_file_paths, capture_audio_shapes, capture_camera_model_shapes,
    capture_indexed_layout, capture_indexed_layout_with_table_shapes, capture_room_shapes,
    capture_talk_table_shape, IndexedLayout,
};
mod menu;
mod retail_layout;
pub use retail_layout::{
    GitInstances, RetailLayout, RetailLayoutReport, TableCell, TableShape, TalkTableShape,
    TalkTableText,
};
mod scene;

use std::fs;
use std::path::{Path, PathBuf};

pub use kq_index::Game;
use odyssey_formats::erf::ArchiveKind;
use odyssey_formats::keybif::{self, BifArchive, BifResource};
use odyssey_formats::tlk::{TlkEntry, TlkFile, FLAG_TEXT_PRESENT};
use odyssey_formats::twoda;
use serde::Serialize;

use crate::Result;

const STARTER_MODULE: &str = "modules/study.mod";
const STARTER_CURSOR_BIF: &str = "data/cursors.bif";
const STARTER_TALK_TEXT: [&str; 2] = ["Sky Study", "Reed"];

fn requests_directory_spelling(layout: Option<&RetailLayout>, spelling: &str) -> bool {
    let mut spellings = layout
        .into_iter()
        .flat_map(|layout| &layout.files)
        .filter_map(|path| path.split_once('/').map(|(parent, _)| parent))
        .filter(|parent| parent.eq_ignore_ascii_case(spelling));
    spellings.next() == Some(spelling) && spellings.all(|parent| parent == spelling)
}

// The ERF V1.0 writer stamps the current day. Original fixture archives
// use zero for both build-date fields to keep outputs reproducible.
fn clear_archive_build_date(bytes: &mut [u8], kind: ArchiveKind) {
    if !kind.is_rim() {
        bytes[32..40].fill(0);
    }
}

/// Paths relative to the new root and the module to open in an Odyssey editor.
#[derive(Debug, Serialize)]
pub struct GameRootReport {
    pub game: Game,
    pub output: PathBuf,
    pub entry_module: &'static str,
    pub directories: Vec<String>,
    pub files: Vec<&'static str>,
    pub dry_run: bool,
    pub capability: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retail_layout: Option<RetailLayoutReport>,
}

/// Optional parts of Sky Study and how to produce them.
#[derive(Debug, Default)]
pub struct GameRootOptions {
    pub menu: bool,
    pub dry_run: bool,
}

/// Plan or create an edition-specific root in an existing parent directory.
/// Creation publishes the complete directory only if its destination is still
/// unused. No game installation or index cache is opened.
pub fn init_game(game: Game, output: &Path, dry_run: bool) -> Result<GameRootReport> {
    init_game_with_options(
        game,
        output,
        &GameRootOptions {
            dry_run,
            ..GameRootOptions::default()
        },
    )
}

/// Plan or create Sky Study with optional original title-menu assets.
pub fn init_game_with_options(
    game: Game,
    output: &Path,
    options: &GameRootOptions,
) -> Result<GameRootReport> {
    init_game_with_layout(game, output, options, None)
}

/// Add original format-valid stand-ins at paths from a names-only retail layout.
pub fn init_game_with_layout(
    game: Game,
    output: &Path,
    options: &GameRootOptions,
    layout: Option<&RetailLayout>,
) -> Result<GameRootReport> {
    let destination = crate::fresh_root::destination(output)?;
    let (voice_dir, ini_name) = match game {
        Game::K1 => ("streamwaves", "swkotor.ini"),
        Game::K2 => ("streamvoice", "swkotor2.ini"),
    };
    let (hud_path, bark_path, dialogue_path) = match game {
        Game::K1 => (
            "override/mipc28x6.gui",
            "override/barkbubble.gui",
            "override/dialog.gui",
        ),
        Game::K2 => (
            "override/mipc28x6_p.gui",
            "override/barkbubble_p.gui",
            "override/dialog_p.gui",
        ),
    };
    let (modules_dir, module_path) =
        if game == Game::K2 && requests_directory_spelling(layout, "Modules") {
            ("Modules", "Modules/study.mod")
        } else {
            ("modules", STARTER_MODULE)
        };
    let (sounds_dir, sound_paths) =
        if game == Game::K2 && requests_directory_spelling(layout, "StreamSounds") {
            ("StreamSounds", menu::WINDOWS_SOUND_PATHS)
        } else {
            ("streamsounds", menu::SOUND_PATHS)
        };
    let mut files = vec![
        "chitin.key",
        STARTER_CURSOR_BIF,
        "dialog.tlk",
        module_path,
        "override/appearance.2da",
        "override/camerastyle.2da",
        "override/blackfill.tga",
        "override/globalcat.2da",
        "override/dialogfont16x16.tga",
        "override/dialogfont16x16.txi",
        "override/surfacemat.2da",
        "override/studylight.tga",
        "override/studytex.tga",
        ini_name,
        hud_path,
        bark_path,
        dialogue_path,
    ];
    let loose_global_catalog = layout.is_none_or(|layout| {
        let indexed = layout
            .bif_members
            .values()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case("globalcat.2da"));
        let global_rim = layout.capsule_members.iter().any(|(path, members)| {
            retail_layout::is_k1_global_rim(path)
                && members
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case("globalcat.2da"))
        });
        !(indexed || global_rim)
            || layout
                .files
                .iter()
                .any(|path| path.eq_ignore_ascii_case("override/globalcat.2da"))
    });
    if !loose_global_catalog {
        files.retain(|path| *path != "override/globalcat.2da");
    }
    // A layout can put the interface in its original BIF. Otherwise give
    // the starter project a loose header for the compiler to resolve.
    let loose_script_interface = layout.is_none_or(|layout| {
        !layout
            .bif_members
            .values()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case("nwscript.nss"))
    });
    if loose_script_interface {
        files.push("override/nwscript.nss");
    }
    files.extend_from_slice(gui::RETICLES);
    files.extend(sound_paths);
    if options.menu {
        files.push(menu::layout_path(game));
        files.extend(menu::asset_paths());
    }
    let directories = [
        "data",
        modules_dir,
        "override",
        "lips",
        "rims",
        "texturepacks",
        "streammusic",
        sounds_dir,
        voice_dir,
        "saves",
    ]
    .into_iter()
    .map(|directory| {
        let has_starter_assets = files.iter().any(|file| {
            file.split_once('/')
                .is_some_and(|(parent, _)| parent == directory)
        });
        if has_starter_assets {
            return directory.to_owned();
        }
        let mut spellings = layout
            .into_iter()
            .flat_map(|layout| &layout.files)
            .filter_map(|path| path.split_once('/').map(|(parent, _)| parent))
            .filter(|parent| parent.eq_ignore_ascii_case(directory));
        let requested = spellings.next().unwrap_or(directory);
        if spellings.all(|parent| parent == requested) {
            requested.to_owned()
        } else {
            directory.to_owned()
        }
    })
    .collect::<Vec<_>>();
    let retail_layout = layout
        .map(|layout| retail_layout::plan(layout, game, &directories, &files))
        .transpose()?;
    let report = GameRootReport {
        game,
        output: destination,
        dry_run: options.dry_run,
        entry_module: "study",
        capability: "Original editor-ready scene with a room, walkmesh, player model, camera and scripted threshold. A compatible runtime is required for play.",
        directories,
        retail_layout,
        files,
    };
    if options.dry_run {
        return Ok(report);
    }

    // Both the resource scratchpad and the unpublished tree are private to
    // this operation. Dropping the guard removes only its staging directory.
    let staging = tempfile::Builder::new()
        .prefix(".kq-init-")
        .tempdir_in(report.output.parent().unwrap())?;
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
    if loose_script_interface {
        fs::write(
            root.join("override/nwscript.nss"),
            encounter::script_interface(),
        )?;
    }
    let extra_bifs: Vec<_> = report
        .retail_layout
        .iter()
        .flat_map(retail_layout::bif_paths)
        .collect();
    let mut contents = Vec::new();
    for path in &extra_bifs {
        let members = report
            .retail_layout
            .iter()
            .flat_map(|layout| {
                layout
                    .generated_members
                    .get(*path)
                    .into_iter()
                    .flatten()
                    .map(move |name| retail_layout::bif_member(game, path, name, layout))
            })
            .collect::<Result<Vec<_>>>()?;
        contents.push(members);
    }
    let indexed: Vec<Vec<_>> = contents
        .iter()
        .map(|members| {
            members
                .iter()
                .map(|(resref, resource_type, data)| BifResource {
                    resref,
                    resource_type: *resource_type,
                    data,
                })
                .collect()
        })
        .collect();
    let archives: Vec<_> = extra_bifs
        .iter()
        .zip(&indexed)
        .map(|(path, resources)| BifArchive { path, resources })
        .collect();
    let keybif = cursor_archive(&archives)?;
    fs::write(root.join("chitin.key"), keybif.key)?;
    fs::write(root.join(STARTER_CURSOR_BIF), &keybif.bifs[0])?;
    for (path, bytes) in extra_bifs.into_iter().zip(keybif.bifs.iter().skip(1)) {
        let dest = root.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(dest, bytes)?;
    }
    let mut tlk = TlkFile::new_file();
    for text in STARTER_TALK_TEXT {
        tlk.add_entry(TlkEntry {
            flags: FLAG_TEXT_PRESENT,
            text: text.into(),
            ..TlkEntry::default()
        })?;
    }
    if let Some(layout) = &report.retail_layout {
        if let Some(count) = layout.dialog_tlk_entry_count {
            for strref in (STARTER_TALK_TEXT.len() as u32)..count {
                tlk.add_entry(match layout.dialog_tlk_text.get(&strref) {
                    Some(text) => TlkEntry {
                        flags: FLAG_TEXT_PRESENT,
                        text: text.clone(),
                        ..TlkEntry::default()
                    },
                    None => TlkEntry::default(),
                })?;
            }
        }
    }
    fs::write(root.join("dialog.tlk"), tlk.to_bytes()?)?;
    if loose_global_catalog {
        fs::write(
            root.join("override/globalcat.2da"),
            retail_layout::global_catalog(report.retail_layout.as_ref())?,
        )?;
    }
    let (appearance, _) = retail_layout::starter_table(
        report.retail_layout.as_ref(),
        "appearance.2da",
        retail_layout::StarterRow::First {
            fallback_label: "1",
        },
        &[
            ("label", "reed"),
            ("modeltype", "S"),
            ("race", "explorer"),
            ("walkdist", "2"),
            ("rundist", "4"),
            ("normalhead", "-1"),
        ],
    )?;
    fs::write(root.join("override/appearance.2da"), appearance)?;
    let (camera, camera_row) = retail_layout::starter_table(
        report.retail_layout.as_ref(),
        "camerastyle.2da",
        retail_layout::StarterRow::Label("1"),
        &[
            ("name", "Default"),
            ("distance", "5"),
            ("pitch", "62"),
            ("height", "0.8"),
            ("viewangle", "55"),
        ],
    )?;
    fs::write(root.join("override/camerastyle.2da"), camera)?;
    let tables = [(
        "surfacemat",
        twoda::build(
            &["label", "walk", "walkcheck", "lineofsight"],
            &[
                ("1", vec!["none", "0", "0", "0"]),
                ("2", vec!["stone", "1", "1", "0"]),
            ],
        ),
    )];
    for (name, table) in tables {
        fs::write(
            root.join("override").join(format!("{name}.2da")),
            table.to_bytes()?,
        )?;
    }
    fs::write(
        root.join(module_path),
        scene::module(game, &scratch, camera_row)?,
    )?;
    fs::write(root.join(hud_path), gui::panel(gui::HUD)?)?;
    fs::write(root.join(bark_path), gui::panel(&[("LBL_BARKTEXT", 4)])?)?;
    fs::write(root.join(dialogue_path), gui::dialogue()?)?;
    fs::write(
        root.join("override/blackfill.tga"),
        scene::texture(2, |_, _| [0, 0, 0]),
    )?;
    let (font_tga, font_txi) = font::assets();
    fs::write(root.join("override/dialogfont16x16.tga"), font_tga)?;
    fs::write(root.join("override/dialogfont16x16.txi"), font_txi)?;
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
    menu::write_sounds(&root, sound_paths)?;
    if options.menu {
        menu::write(&root, game)?;
    }
    if let Some(layout) = &report.retail_layout {
        retail_layout::write(&root, layout, game)?;
    }
    crate::install::publish_new_directory(&root, &report.output)?;
    Ok(report)
}

fn cursor_archive(extra_bifs: &[BifArchive<'_>]) -> Result<keybif::KeyBif> {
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
    let mut archives = vec![BifArchive {
        path: STARTER_CURSOR_BIF,
        resources: &resources,
    }];
    archives.extend_from_slice(extra_bifs);
    Ok(keybif::encode(&archives)?)
}
