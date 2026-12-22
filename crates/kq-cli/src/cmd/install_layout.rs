//! Export an indexed names-only layout that init-game can consume directly.
use std::path::PathBuf;

use anyhow::Result;
use kq_edit::install;
use kq_edit::template::{
    capture_all_file_paths, capture_audio_shapes, capture_camera_model_shapes,
    capture_indexed_layout, capture_indexed_layout_with_table_shapes, capture_room_shapes,
    capture_talk_table_shape,
};
use serde_json::json;

use crate::{edit_target, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Include all regular file paths under the installation, including unindexed files.
    #[arg(long)]
    all_files: bool,
    /// Identify loose MP3 paths that use a RIFF/WAVE container.
    #[arg(long)]
    audio_shapes: bool,
    /// Include clip names from standalone Override camera MDLs.
    #[arg(long)]
    camera_model_shapes: bool,
    /// Include archived and loose Override LYT/VIS names and archived ARE room order.
    #[arg(long)]
    room_shapes: bool,
    /// Include BIF 2DA column names and row labels.
    #[arg(long)]
    table_shapes: bool,
    /// Preserve the master talk table entry count without exporting strings.
    #[arg(long)]
    talk_table_shape: bool,
    /// Layout JSON destination. Omit to print the layout on stdout.
    #[arg(short, long, value_name = "JSON")]
    output: Option<PathBuf>,
    /// Report the destination and counts without writing the layout.
    #[arg(long, requires = "output")]
    dry_run: bool,
    /// Skip the backup when the destination already exists.
    #[arg(long, requires = "output")]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let index = ctx.index()?;
    let mut layout = if args.table_shapes {
        capture_indexed_layout_with_table_shapes(&index)?
    } else {
        capture_indexed_layout(&index)?
    };
    if args.all_files {
        capture_all_file_paths(&index, &mut layout)?;
    }
    if args.audio_shapes {
        capture_audio_shapes(&index, &mut layout)?;
    }
    if args.camera_model_shapes {
        capture_camera_model_shapes(&index, &mut layout)?;
    }
    if args.room_shapes {
        capture_room_shapes(&index, &mut layout)?;
    }
    if args.talk_table_shape {
        capture_talk_table_shape(&index, &mut layout)?;
    }
    if args.dry_run {
        ctx.out.json_value(&json!({
            "dry_run": true,
            "game": layout.game,
            "output": args.output,
            "files": layout.files.len(),
            "capsules": layout.capsule_members.len(),
            "camera_model_shapes": layout.loose_camera_models.len(),
            "bifs": layout.bif_members.len(),
            "room_shapes": layout.bif_room_layouts.len() + layout.bif_visibility_rooms.len()
                + layout.loose_room_shapes.len()
                + layout.capsule_area_rooms.values().chain(layout.capsule_room_layouts.values())
                    .chain(layout.capsule_visibility_rooms.values()).map(|areas| areas.len()).sum::<usize>(),
            "table_shapes": layout.bif_table_shapes.len(),
            "riff_mp3_files": layout.riff_mp3_files.len(),
            "talk_table_entries": layout.dialog_tlk.as_ref().map(|table| table.entry_count),
            "members": layout.capsule_members.values().chain(layout.bif_members.values())
                .map(|members| members.len()).sum::<usize>(),
        }))?;
    } else if let Some(path) = args.output {
        let mut bytes = serde_json::to_vec_pretty(&layout)?;
        bytes.push(b'\n');
        let report = install::write_to_file(&path, &bytes, args.no_backup)?;
        edit_target::print_write_report(ctx, &report)?;
    } else {
        ctx.out.json_value(&layout)?;
    }
    Ok(exit::OK)
}
