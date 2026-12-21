//! Shared loading, destination resolution, dry-run delta output, and atomic
//! write helpers for `kq` write verbs.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use kq_edit::{
    from_typed_json, is_typed_json, to_typed_json, write_resource_to_install, write_to_file, Dest,
    Doc, WriteReport,
};
use kq_format::delta;
use kq_format::ResType;
use serde::Serialize;
use serde_json::Value;

use crate::{container, parse_ref, read, resolve, Ctx};

/// Shared destination and safety flags flattened onto every writing verb.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct WriteFlags {
    /// Write the encoded resource to this file path.
    #[arg(
        short = 'o',
        long,
        value_name = "FILE",
        conflicts_with_all = ["to", "in_place"]
    )]
    pub output: Option<PathBuf>,

    /// Install destination: `override` or `module:<name>`.
    #[arg(long, value_name = "DEST", conflicts_with_all = ["output", "in_place"])]
    pub to: Option<String>,

    /// Overwrite the input file directly (required for file targets unless `-o` is given).
    #[arg(long, conflicts_with_all = ["output", "to"])]
    pub in_place: bool,

    /// Preview changes as a `kq-delta-1` diff without writing anything.
    #[arg(long)]
    pub dry_run: bool,

    /// Do not create a backup copy before overwriting an existing file.
    #[arg(long)]
    pub no_backup: bool,
}

#[derive(Debug, Clone)]
pub enum TargetOrigin {
    /// Loaded from an indexed ResRef (in an install or standalone capsule).
    Indexed { install_root: Option<PathBuf> },
    /// Loaded directly from a path on disk.
    File(PathBuf),
}

pub struct LoadedDoc {
    pub label: String,
    pub filename: String,
    pub doc: Doc,
    pub origin: TargetOrigin,
    pub module_root: Option<String>,
}

/// Publish a new native blueprint using the normal write destinations.
pub fn write_blueprint(ctx: &Ctx, write: &WriteFlags, filename: &str, mut doc: Doc) -> Result<i32> {
    let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
        Ok(resolve::Target::Install(root)) => Some(root),
        _ => None,
    };
    if install_root.is_none() && write.output.is_none() && !write.dry_run {
        bail!("no install resolved for `{filename}`; pass -o <FILE> or --install <ROOT>");
    }
    commit_doc_write(
        ctx,
        &mut doc,
        &serde_json::json!({}),
        filename,
        &TargetOrigin::Indexed { install_root },
        write,
        filename,
    )?;
    Ok(crate::exit::OK)
}

/// Load an editable [`Doc`] from a file path, `kq-typed-1` JSON, or indexed ResRef.
pub fn load_doc(ctx: &Ctx, target: &str, from: Option<&str>) -> Result<LoadedDoc> {
    let as_path = Path::new(target);
    if from.is_none() && (as_path.exists() || target.contains('/') || target.contains('\\')) {
        if !as_path.is_file() {
            bail!("cannot read `{}`: not a file", as_path.display());
        }
        let bytes =
            fs::read(as_path).with_context(|| format!("cannot read {}", as_path.display()))?;
        let name = as_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("resource")
            .to_string();
        let ext = as_path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let doc = parse_file_bytes(&bytes, ext, &as_path.to_string_lossy())?;
        return Ok(LoadedDoc {
            label: as_path.display().to_string(),
            filename: name,
            doc,
            origin: TargetOrigin::File(as_path.to_path_buf()),
            module_root: None,
        });
    }

    let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
        Ok(resolve::Target::Install(root)) => Some(root),
        _ => None,
    };
    let index = ctx.index()?;
    let (name, want) = parse_ref(target, None)?;
    let resource = match from {
        Some(label) => {
            container::find(&index, &name, want, "--from", label).map_err(anyhow::Error::msg)?
        }
        None => index
            .resolve(&name, want)
            .ok_or_else(|| anyhow::anyhow!("no resource named {target}"))?,
    };
    let bytes = read::read(&index, resource)?;
    let ext = resource
        .restype
        .extension()
        .map(str::to_string)
        .unwrap_or_else(|| resource.restype.0.to_string());
    let virt = index.virt_path(resource);
    let doc = Doc::parse(&bytes, &ext, &virt)?;
    Ok(LoadedDoc {
        label: virt,
        filename: resource.filename(),
        doc,
        origin: TargetOrigin::Indexed { install_root },
        module_root: index.source(resource).module_root.clone(),
    })
}

pub fn parse_file_bytes(bytes: &[u8], ext: &str, label: &str) -> Result<Doc> {
    if bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{') {
        if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
            if is_typed_json(&val) {
                return Ok(from_typed_json(&val)?);
            }
        }
    }
    Ok(Doc::parse(bytes, ext, label)?)
}

pub fn parse_dest(raw: &str) -> Result<Dest> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("override") {
        return Ok(Dest::Override);
    }
    if let Some(mod_name) = trimmed
        .strip_prefix("module:")
        .or_else(|| trimmed.strip_prefix("MODULE:"))
    {
        let name = mod_name.trim();
        if name.is_empty() {
            bail!("--to module:<name> requires a non-empty module name");
        }
        return Ok(Dest::Module(name.to_string()));
    }
    bail!("invalid --to destination `{raw}`; expected `override` or `module:<name>`");
}

#[derive(Serialize)]
pub struct DryRunReport<'a> {
    pub schema: &'static str,
    pub dry_run: bool,
    pub left: &'a str,
    pub right: &'a str,
    pub equal: bool,
    pub changes: usize,
    pub ops: Vec<delta::Op>,
}

/// Print a `kq-delta-1` diff between `before` and `after` without writing to disk.
pub fn emit_dry_run(ctx: &Ctx, label: &str, before: &Value, after: &Value) -> Result<()> {
    let ops = delta::diff(before, after);
    let report = DryRunReport {
        schema: "kq-delta-1",
        dry_run: true,
        left: label,
        right: label,
        equal: ops.is_empty(),
        changes: ops.len(),
        ops,
    };
    if ctx.out.text {
        println!(
            "dry-run: {} change(s) on {} (nothing written)",
            report.changes, label
        );
        for op in &report.ops {
            println!("  {}", serde_json::to_string(op)?);
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(())
}

/// Execute the actual write (or dry-run diff) for a modified or newly constructed [`Doc`].
pub fn commit_doc_write(
    ctx: &Ctx,
    doc: &mut Doc,
    before_typed: &Value,
    filename: &str,
    origin: &TargetOrigin,
    flags: &WriteFlags,
    label: &str,
) -> Result<()> {
    let after_typed = to_typed_json(doc);
    if flags.dry_run {
        return emit_dry_run(ctx, label, before_typed, &after_typed);
    }

    let report = match (&flags.output, &flags.to, flags.in_place, origin) {
        (Some(out_path), _, _, _) => {
            let encoded = doc.encode()?;
            write_to_file(out_path, &encoded, flags.no_backup)?
        }
        (None, Some(to_raw), _, _) => {
            let dest = parse_dest(to_raw)?;
            let root = require_install_root(ctx, origin)?;
            let encoded = doc.encode()?;
            write_resource_to_install(
                &root,
                &dest,
                filename,
                &encoded,
                flags.no_backup,
                matches!(doc, Doc::Archive(_)),
            )?
        }
        (None, None, true, TargetOrigin::File(path)) => {
            let encoded = doc.encode()?;
            write_to_file(path, &encoded, flags.no_backup)?
        }
        (None, None, true, TargetOrigin::Indexed { .. }) => {
            bail!(
                "cannot overwrite indexed container copy `{label}` in-place; omit --in-place to write to Override, or pass -o <FILE>"
            );
        }
        (
            None,
            None,
            false,
            TargetOrigin::Indexed {
                install_root: Some(root),
            },
        ) => {
            let encoded = doc.encode()?;
            write_resource_to_install(
                root,
                &Dest::Override,
                filename,
                &encoded,
                flags.no_backup,
                matches!(doc, Doc::Archive(_)),
            )?
        }
        (None, None, false, TargetOrigin::Indexed { install_root: None }) => {
            bail!(
                "standalone target `{label}` has no install Override; pass -o <FILE> or point --install at a KotOR root"
            );
        }
        (None, None, false, TargetOrigin::File(path)) => {
            bail!(
                "refusing to write binary output for file target `{}` without a destination: pass --in-place or -o <FILE>",
                path.display()
            );
        }
    };

    print_write_report(ctx, &report)
}

pub fn require_install_root(ctx: &Ctx, origin: &TargetOrigin) -> Result<PathBuf> {
    if let TargetOrigin::Indexed {
        install_root: Some(root),
    } = origin
    {
        return Ok(root.clone());
    }
    match resolve::resolve_target(ctx.install.as_ref())? {
        resolve::Target::Install(root) => Ok(root),
        resolve::Target::Standalone(p) => {
            bail!(
                "{} is not a KotOR installation root (pass --install <ROOT>)",
                p.display()
            );
        }
    }
}

pub fn print_write_report(ctx: &Ctx, report: &WriteReport) -> Result<()> {
    if let Some(w) = &report.warning {
        crate::output::warn(w);
    }
    if ctx.out.text {
        println!(
            "wrote {} (effective={}{}{})",
            report.written.display(),
            report.effective,
            report
                .backup
                .as_ref()
                .map(|b| format!(", backup={}", b.display()))
                .unwrap_or_default(),
            report
                .shadowed_by
                .as_ref()
                .map(|s| format!(", shadowed_by={s}"))
                .unwrap_or_default()
        );
    } else {
        ctx.out.json_value(report)?;
    }
    Ok(())
}

/// Optional ResType check helper used by `export`/`new`.
pub fn valid_resref_filename(name: &str) -> Result<(String, ResType)> {
    let (stem, ext) = kq_edit::doc::split_resref_ext(name)?;
    let rt = ResType::from_extension(ext)
        .ok_or_else(|| anyhow::anyhow!("unknown resource extension `{ext}`"))?;
    Ok((format!("{}.{ext}", stem.to_ascii_lowercase()), rt))
}
