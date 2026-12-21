//! Validate and edit texture-info sidecars or indexed TXI resources.

use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::{texture_convert, write_to_file};
use odyssey_formats::txi::{Coordinate, Corners, TxiFile};
use serde_json::json;

use crate::{exit, read::read_named, Ctx};

#[derive(clap::Args)]
pub struct CheckArgs {
    /// A path to a TXI file or its resource name in the install.
    target: String,
}

pub fn check(ctx: &Ctx, args: CheckArgs) -> Result<i32> {
    let (label, bytes) = read_named(ctx, &args.target, None, "txi")?;
    let result = TxiFile::parse(&bytes).and_then(|file| {
        file.validate()?;
        let upper_left = file
            .coordinates(Corners::UpperLeft)?
            .map(|points| points.len());
        let lower_right = file
            .coordinates(Corners::LowerRight)?
            .map(|points| points.len());
        Ok((upper_left, lower_right))
    });
    match result {
        Ok((upper_left, lower_right)) => {
            if ctx.out.text {
                println!("{label} passed TXI validation");
            } else {
                ctx.out.json_value(&json!({
                    "source": label,
                    "valid": true,
                    "upper_left_coordinates": upper_left,
                    "lower_right_coordinates": lower_right,
                }))?;
            }
            Ok(exit::OK)
        }
        Err(error) => {
            eprintln!("{label}: {error}");
            if !ctx.out.text {
                ctx.out.json_value(&json!({
                    "source": label,
                    "valid": false,
                    "line": error.line,
                    "message": error.message,
                }))?;
            }
            Ok(exit::FAILURE)
        }
    }
}

#[derive(clap::Args)]
pub struct SetArgs {
    /// A TXI sidecar path or resource name, or a native TPC with --embedded.
    target: String,

    /// A scalar directive or an upperleftcoords/lowerrightcoords block.
    directive: String,

    /// The new scalar value or JSON coordinate triples, e.g. [[0,0,0],[1,1,0]].
    #[arg(allow_hyphen_values = true)]
    value: String,

    /// Read the original TXI or TPC from this container.
    #[arg(long)]
    from: Option<String>,

    /// Edit the TXI inside a native TPC, keeping the texture bytes intact.
    #[arg(long)]
    embedded: bool,

    /// Write the edited .txi sidecar or .tpc texture here.
    #[arg(short = 'o', long)]
    output: PathBuf,

    /// Preview the edit without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up an existing output.
    #[arg(long)]
    no_backup: bool,
}

pub fn set(ctx: &Ctx, args: SetArgs) -> Result<i32> {
    let extension = if args.embedded { "tpc" } else { "txi" };
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension)),
        "output must have a .{extension} extension"
    );
    let (source, mut bytes) = read_named(ctx, &args.target, args.from.as_deref(), extension)?;
    let edited = if args.embedded {
        ensure!(
            !["cube", "proceduretype", "numx", "numy"]
                .iter()
                .any(|key| args.directive.eq_ignore_ascii_case(key)),
            "{} defines the native texture layout; use the texture builder to change it",
            args.directive
        );
        let (txi, _) = texture_convert::embedded_txi(&bytes)
            .with_context(|| format!("reading native TPC {source}"))?;
        let end = txi
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |last| last + 1);
        let texture_len = bytes.len() - txi.len();
        let replacement = edit_txi(&source, &txi[..end], &args.directive, &args.value)?;
        bytes.truncate(texture_len);
        bytes.extend_from_slice(&replacement);
        bytes.extend_from_slice(&txi[end..]);
        let (validated, _) = texture_convert::embedded_txi(&bytes)
            .with_context(|| format!("validating the edited native TPC {source}"))?;
        ensure!(
            validated == bytes[texture_len..],
            "the edit must preserve the native texture layout"
        );
        bytes
    } else {
        edit_txi(&source, &bytes, &args.directive, &args.value)?
    };
    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &edited, args.no_backup)?.backup
    };
    if ctx.out.text {
        let verb = if args.dry_run { "Would write" } else { "Wrote" };
        println!("{verb} {} bytes to {}", edited.len(), args.output.display());
        if let Some(backup) = &backup {
            println!("Backup at {}", backup.display());
        }
    } else {
        ctx.out.json_value(&json!({
            "source": source,
            "output": args.output,
            "directive": args.directive,
            "dry_run": args.dry_run,
            "backup": backup,
            "bytes": edited.len(),
        }))?;
    }
    Ok(exit::OK)
}

fn edit_txi(source: &str, bytes: &[u8], directive: &str, value: &str) -> Result<Vec<u8>> {
    let mut file = TxiFile::parse(bytes).with_context(|| format!("reading {source}"))?;
    let corners = match directive.to_ascii_lowercase().as_str() {
        "upperleftcoords" => Some(Corners::UpperLeft),
        "lowerrightcoords" => Some(Corners::LowerRight),
        _ => None,
    };
    if let Some(corners) = corners {
        let triples: Vec<[f32; 3]> = serde_json::from_str(value)
            .context("expected a JSON array of TXI coordinate triples")?;
        let points: Vec<_> = triples
            .into_iter()
            .map(|[u, v, z]| Coordinate { u, v, z })
            .collect();
        file.set_coordinates(corners, &points)?;
    } else {
        file.set_scalar(directive, value)?;
    }
    Ok(file.to_bytes())
}
