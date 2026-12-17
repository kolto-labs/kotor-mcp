use std::path::PathBuf;

use anyhow::{bail, ensure, Result};
use kq_edit::{gui, write_to_file, Doc};
use serde_json::json;

use crate::{edit_target::load_doc, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// A GUI file path or indexed resource such as mainmenu.gui.
    target: String,
    /// Target panel width in pixels.
    #[arg(long)]
    width: i32,
    /// Target panel height in pixels.
    #[arg(long)]
    height: i32,
    /// Read from the specified archive or container.
    #[arg(long)]
    from: Option<String>,
    /// Destination .gui file.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Preview the resize without writing.
    #[arg(long)]
    dry_run: bool,
    /// Skip backing up an existing destination.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gui")),
        "GUI output must have a .gui extension"
    );
    let loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let Doc::Gff(input) = loaded.doc else {
        bail!("expected an Odyssey GUI resource");
    };
    let size = [args.width, args.height];
    let (output, source_size) = gui::resize(input, size)?;
    let bytes = output.to_bytes()?;
    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &bytes, args.no_backup)?.backup
    };
    if ctx.out.text {
        let action = if args.dry_run { "Would write" } else { "Wrote" };
        println!(
            "{action} {}×{} GUI to {}",
            size[0],
            size[1],
            args.output.display()
        );
        if let Some(backup) = &backup {
            println!("Backup at {}", backup.display());
        }
    } else {
        ctx.out.json_value(&json!({
            "source": loaded.label,
            "source_size": source_size,
            "size": size,
            "output": args.output,
            "dry_run": args.dry_run,
            "backup": backup,
        }))?;
    }
    Ok(exit::OK)
}
