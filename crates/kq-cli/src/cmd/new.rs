//! `kq new` — create a new blank resource or clone an existing template.

use anyhow::{bail, Result};
use kq_edit::{new_doc, Doc};

use crate::edit_target::{commit_doc_write, load_doc, TargetOrigin, WriteFlags};
use crate::{exit, resolve, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource type extension (utc, uti, dlg, 2da, tlk, ssf, mod, erf, ...).
    #[arg(value_name = "TYPE")]
    kind: String,

    /// ResRef name without extension (e.g. `c_companion`).
    #[arg(value_name = "RESREF")]
    resref: String,

    /// Clone an existing resource (ResRef or file) instead of starting blank.
    #[arg(long, value_name = "TARGET")]
    from: Option<String>,

    /// Explicit 4-char GFF `file_type` header override (defaults to uppercase TYPE).
    #[arg(long, value_name = "XXXX")]
    file_type: Option<String>,

    /// Comma-separated column names when creating a new `2da`.
    #[arg(long, value_name = "COLS")]
    columns: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let ext = args
        .kind
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let stem = args.resref.trim().trim_end_matches(&format!(".{ext}"));
    let filename = format!("{}.{ext}", stem.to_ascii_lowercase());

    let mut doc = if let Some(template) = &args.from {
        let mut cloned = load_doc(ctx, template, None)?.doc;
        if let (Doc::Gff(gff), Some(ft)) = (&mut cloned, &args.file_type) {
            let mut s = ft.trim().to_ascii_uppercase();
            s.truncate(4);
            while s.len() < 4 {
                s.push(' ');
            }
            let bytes = s.as_bytes();
            gff.file_type = [bytes[0], bytes[1], bytes[2], bytes[3]];
        }
        cloned
    } else {
        let cols: Vec<String> = args
            .columns
            .as_deref()
            .map(|c| {
                c.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        new_doc(&ext, stem, args.file_type.as_deref(), &cols)?
    };

    // Treat `new` as indexed when an install resolves so defaulting to Override
    // works smoothly; without an install, require `-o`.
    let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
        Ok(resolve::Target::Install(root)) => Some(root),
        _ => None,
    };
    if install_root.is_none() && args.write.output.is_none() && !args.write.dry_run {
        bail!("no install resolved for `new {filename}`; pass -o <FILE> or --install <ROOT>");
    }

    let before = serde_json::json!({});
    let origin = TargetOrigin::Indexed { install_root };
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
