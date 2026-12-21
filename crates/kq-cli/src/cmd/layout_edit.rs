use anyhow::{Context, Result};
use odyssey_formats::lyt::{LytDocument, LytPositionKind};
use serde::Serialize;
use serde_json::json;

use super::native_edit::{NativeEdit, NativeKind};
use crate::Ctx;

const LAYOUT: NativeKind = NativeKind {
    extension: "lyt",
    label: "layout",
};

#[derive(Clone, Copy, clap::ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Section {
    Room,
    Track,
    Obstacle,
    DoorHook,
}

#[derive(clap::Args)]
pub struct Args {
    #[command(flatten)]
    target: NativeEdit,

    /// Counted section containing the placement.
    #[arg(long, value_enum)]
    section: Section,

    /// Zero-based row within the section.
    #[arg(long)]
    index: usize,

    /// New XYZ coordinates as a comma-separated triple.
    #[arg(long, value_name = "X,Y,Z", value_parser = parse_position, allow_hyphen_values = true)]
    position: [f32; 3],

    /// Accept stock LYT with trailing text after donelayout.
    #[arg(long)]
    compatible: bool,

    /// Change only the selected coordinate tokens.
    #[arg(long)]
    preserve_source: bool,
}

fn parse_position(value: &str) -> Result<[f32; 3], &'static str> {
    let mut parts = value.split(',');
    let mut position = [0.; 3];
    for coordinate in &mut position {
        *coordinate = parts
            .next()
            .and_then(|part| part.trim().parse::<f32>().ok())
            .filter(|part| part.is_finite())
            .ok_or("expected three finite coordinates separated by commas")?;
    }
    if parts.next().is_some() {
        return Err("expected three finite coordinates separated by commas");
    }
    Ok(position)
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (source, bytes) = args.target.read(ctx, LAYOUT)?;
    let mut layout = if args.compatible {
        LytDocument::parse_compatible(&bytes)
    } else {
        LytDocument::parse(&bytes)
    }
    .with_context(|| format!("reading {source}"))?;
    let kind = match args.section {
        Section::Room => LytPositionKind::Room,
        Section::Track => LytPositionKind::Track,
        Section::Obstacle => LytPositionKind::Obstacle,
        Section::DoorHook => LytPositionKind::DoorHook,
    };
    let position = args.position;
    layout
        .set_position(kind, args.index, position)
        .with_context(|| format!("editing {source}"))?;
    let output = if args.preserve_source {
        layout.to_bytes_preserving_source()
    } else {
        layout.to_bytes()?.into()
    };
    args.target.write(
        ctx,
        LAYOUT,
        &source,
        &output,
        "updated layout position",
        json!({
            "section":args.section,
            "index":args.index,
            "position":position,
            "preserve_source":args.preserve_source,
            "trailing_data_line":layout.trailing_data_line(),
        }),
    )
}
