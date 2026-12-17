use std::{collections::BTreeSet, fs, io, path::PathBuf};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::{gui, install::publish_new_directory, Doc};
use serde_json::json;

use crate::{edit_target::load_doc, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// GUI files or indexed resources. Repeat to select more layouts.
    #[arg(long, required = true)]
    input: Vec<String>,
    /// Target WIDTHxHEIGHT. Repeat to select more resolutions.
    #[arg(long, required = true, value_parser = resolution)]
    resolution: Vec<[i32; 2]>,
    /// New directory receiving one subdirectory per resolution.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Validate and describe the complete batch without writing.
    #[arg(long)]
    dry_run: bool,
}

fn resolution(value: &str) -> Result<[i32; 2], String> {
    let invalid = || format!("expected a positive WIDTHxHEIGHT resolution, got {value}");
    let (width, height) = value.split_once('x').ok_or_else(invalid)?;
    let width: i32 = width.parse().map_err(|_| invalid())?;
    let height: i32 = height.parse().map_err(|_| invalid())?;
    if width < 1 || height < 1 {
        return Err(invalid());
    }
    Ok([width, height])
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match fs::symlink_metadata(&args.output) {
        Ok(_) => bail!("output already exists: {}", args.output.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("checking batch output path"),
    }

    let parent = args
        .output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    ensure!(parent.is_dir(), "output parent must be a directory");

    let resolutions: BTreeSet<_> = args.resolution.into_iter().collect();
    let staging = if args.dry_run {
        None
    } else {
        Some(tempfile::tempdir_in(parent)?)
    };
    let mut names = BTreeSet::new();
    let mut files = Vec::new();
    for target in &args.input {
        let loaded = load_doc(ctx, target, None)?;
        let Doc::Gff(input) = loaded.doc else {
            bail!("{target}: expected an Odyssey GUI resource");
        };
        let filename = loaded.filename;
        ensure!(
            filename.to_ascii_lowercase().ends_with(".gui")
                && !filename.starts_with('.')
                && filename
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
            "{target}: expected a portable .gui filename"
        );
        ensure!(
            names.insert(filename.to_ascii_lowercase()),
            "{target}: duplicate output filename {filename}"
        );
        for &[width, height] in &resolutions {
            let (resized, _) = gui::resize(input.clone(), [width, height])
                .with_context(|| format!("resizing {target} to {width}x{height}"))?;
            let bytes = resized.to_bytes()?;
            let folder = format!("{width}x{height}");
            if let Some(staging) = &staging {
                let directory = staging.path().join("batch").join(&folder);
                fs::create_dir_all(&directory)?;
                fs::write(directory.join(&filename), bytes)?;
            }
            files.push(format!("{folder}/{filename}"));
        }
    }
    files.sort_unstable();
    if let Some(staging) = &staging {
        publish_new_directory(&staging.path().join("batch"), &args.output)
            .with_context(|| format!("publishing batch to {}", args.output.display()))?;
    }
    if ctx.out.text {
        let action = if args.dry_run {
            "Would create"
        } else {
            "Created"
        };
        println!(
            "{action} {} GUI files in {}",
            files.len(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&json!({
            "output": args.output,
            "dry_run": args.dry_run,
            "files": files,
        }))?;
    }
    Ok(exit::OK)
}
