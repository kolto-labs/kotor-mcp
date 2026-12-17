//! Validate and edit texture-info sidecars or indexed TXI resources.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{ensure, Context, Result};
use kq_edit::write_to_file;
use kq_format::ResType;
use odyssey_formats::txi::{Coordinate, Corners, TxiFile};
use serde_json::json;

use crate::{container, exit, parse_ref, read, Ctx};

#[derive(clap::Args)]
pub struct CheckArgs {
    /// A path to a TXI file or its resource name in the install.
    target: String,
}

pub fn check(ctx: &Ctx, args: CheckArgs) -> Result<i32> {
    let (label, bytes) = load(ctx, &args.target, None)?;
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
    /// A TXI sidecar path or resource name in the install.
    target: String,

    /// A scalar directive or an upperleftcoords/lowerrightcoords block.
    directive: String,

    /// The new scalar value or JSON coordinate triples, e.g. [[0,0,0],[1,1,0]].
    #[arg(allow_hyphen_values = true)]
    value: String,

    /// Read the original TXI from this container.
    #[arg(long)]
    from: Option<String>,

    /// Write the edited TXI to this path.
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
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txi")),
        "TXI output must have a .txi extension"
    );
    let (source, bytes) = load(ctx, &args.target, args.from.as_deref())?;
    let mut file = TxiFile::parse(&bytes).with_context(|| format!("reading {source}"))?;
    let corners = match args.directive.to_ascii_lowercase().as_str() {
        "upperleftcoords" => Some(Corners::UpperLeft),
        "lowerrightcoords" => Some(Corners::LowerRight),
        _ => None,
    };
    if let Some(corners) = corners {
        let triples: Vec<[f32; 3]> = serde_json::from_str(&args.value)
            .context("expected a JSON array of TXI coordinate triples")?;
        let points: Vec<_> = triples
            .into_iter()
            .map(|[u, v, z]| Coordinate { u, v, z })
            .collect();
        file.set_coordinates(corners, &points)?;
    } else {
        file.set_scalar(&args.directive, &args.value)?;
    }
    let edited = file.to_bytes();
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

fn load(ctx: &Ctx, target: &str, from: Option<&str>) -> Result<(String, Vec<u8>)> {
    let path = Path::new(target);
    if from.is_none() && path.is_file() {
        return Ok((
            target.to_owned(),
            fs::read(path).with_context(|| format!("cannot read {target}"))?,
        ));
    }

    let txi = ResType::from_extension("txi").expect("TXI resource type");
    let (name, restype) = parse_ref(target, None)?;
    ensure!(
        restype.is_none_or(|kind| kind == txi),
        "expected a TXI resource"
    );
    let index = ctx.index()?;
    let resource = match from {
        Some(label) => container::find(&index, &name, Some(txi), "--from", label)
            .map_err(anyhow::Error::msg)?,
        None => index
            .resolve(&name, Some(txi))
            .with_context(|| format!("TXI resource {name} was not found"))?,
    };
    Ok((index.virt_path(resource), read::read(&index, resource)?))
}
