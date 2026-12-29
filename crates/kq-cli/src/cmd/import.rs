//! `kq import` — encode `kq-typed-1` JSON, 2DA CSV, or native bytes into native format and write.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use kq_edit::{from_typed_json, is_typed_json, Doc};
use serde_json::Value;

use crate::edit_target::{commit_doc_write, valid_resref_filename, TargetOrigin, WriteFlags};
use crate::{exit, resolve, Ctx};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ImportFormat {
    Auto,
    Typed,
    Csv,
    Native,
}

#[derive(clap::Args)]
pub struct Args {
    /// Input file (`kq-typed-1` JSON, 2DA `.csv`, or native binary; `-` = stdin).
    #[arg(value_name = "FILE")]
    file: String,

    /// Target `<resref>.<ext>` name when writing to the install or inferring format.
    #[arg(long = "as", value_name = "RESREF.EXT")]
    as_name: Option<String>,

    /// Input format (auto-detected by default).
    #[arg(short = 'f', long, value_enum, default_value = "auto")]
    format: ImportFormat,

    /// Check LIP duration and nondecreasing keyframe times before writing.
    #[arg(long)]
    validate_timeline: bool,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let raw_bytes = if args.file == "-" {
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut buf)
            .context("reading import input from stdin")?;
        buf
    } else {
        fs::read(&args.file).with_context(|| format!("cannot read {}", args.file))?
    };

    let mut doc = parse_import(&raw_bytes, &args.file, args.format, args.as_name.as_deref())?;

    if args.validate_timeline {
        match &doc {
            Doc::Lip(lip) => lip.validate_timeline()?,
            _ => bail!("--validate-timeline requires a LIP track"),
        }
    }

    let filename = if let Some(explicit) = &args.as_name {
        let (canonical, _) = valid_resref_filename(explicit)?;
        canonical
    } else if let Some(out) = &args.write.output {
        out.file_name()
            .and_then(|s| s.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("imported.{}", doc.default_extension()))
    } else if args.file != "-" {
        let stem = Path::new(&args.file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("imported");
        format!(
            "{}.{ext}",
            stem.to_ascii_lowercase(),
            ext = doc.default_extension()
        )
    } else {
        bail!("importing from stdin requires --as <RESREF.EXT> or -o <FILE>");
    };

    for (matches_doc, format, extension) in [
        (matches!(doc, Doc::Ncs(_)), "NCS", "ncs"),
        (matches!(doc, Doc::Ltr(_)), "LTR", "ltr"),
    ] {
        let has_extension = |name: &str| {
            name.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(extension))
        };
        if matches_doc != has_extension(&filename) {
            bail!("{format} content and .{extension} destination must match");
        }
        if args.write.in_place && args.file != "-" && matches_doc != has_extension(&args.file) {
            bail!("{format} content and the in-place file's .{extension} extension must match");
        }
        if let Some(output) = &args.write.output {
            let matches_output = output
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension));
            if matches_doc != matches_output {
                bail!("{format} content and .{extension} output must match");
            }
        }
    }

    let origin = if args.file == "-" {
        let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
            Ok(resolve::Target::Install(root)) => Some(root),
            _ => None,
        };
        TargetOrigin::Indexed { install_root }
    } else if args.write.in_place {
        TargetOrigin::File(PathBuf::from(&args.file))
    } else if let Ok(resolve::Target::Install(root)) = resolve::resolve_target(ctx.install.as_ref())
    {
        TargetOrigin::Indexed {
            install_root: Some(root),
        }
    } else {
        TargetOrigin::File(PathBuf::from(&args.file))
    };

    let before = serde_json::json!({});
    commit_doc_write(
        ctx,
        &mut doc,
        &before,
        &filename,
        &origin,
        &args.write,
        &filename,
    )?;
    Ok(exit::OK)
}

fn parse_import(
    bytes: &[u8],
    path_hint: &str,
    format: ImportFormat,
    as_name: Option<&str>,
) -> Result<Doc> {
    match format {
        ImportFormat::Typed => {
            let val: Value = serde_json::from_slice(bytes).context("parsing typed JSON")?;
            Ok(from_typed_json(&val)?)
        }
        ImportFormat::Csv => {
            let text = std::str::from_utf8(bytes).context("CSV input is not valid UTF-8")?;
            Ok(kq_edit::csv::from_csv(text)?)
        }
        ImportFormat::Native => {
            let ext = as_name
                .and_then(|n| n.rsplit_once('.').map(|(_, e)| e))
                .or_else(|| Path::new(path_hint).extension().and_then(|s| s.to_str()))
                .unwrap_or("");
            Ok(Doc::parse(bytes, ext, path_hint)?)
        }
        ImportFormat::Auto => {
            if bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{') {
                if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
                    if is_typed_json(&val) {
                        return Ok(from_typed_json(&val)?);
                    }
                }
            }
            if Path::new(path_hint)
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
            {
                let text = std::str::from_utf8(bytes).context("CSV input is not valid UTF-8")?;
                return Ok(kq_edit::csv::from_csv(text)?);
            }
            let ext = as_name
                .and_then(|n| n.rsplit_once('.').map(|(_, e)| e))
                .or_else(|| Path::new(path_hint).extension().and_then(|s| s.to_str()))
                .unwrap_or("");
            Ok(Doc::parse(bytes, ext, path_hint)?)
        }
    }
}
