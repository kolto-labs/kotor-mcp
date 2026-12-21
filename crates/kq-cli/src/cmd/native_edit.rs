use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::{resolve_module_mod_path, write_resource_to_install, write_to_file, Dest};
use serde::Serialize;

use crate::edit_target::{parse_dest, require_install_root, valid_resref_filename, TargetOrigin};
use crate::{exit, read::read_named, Ctx};

#[derive(Clone, Copy)]
pub(super) struct NativeKind {
    pub(super) extension: &'static str,
    pub(super) label: &'static str,
}

#[derive(clap::Args)]
pub(super) struct NativeEdit {
    /// Local resource path or indexed resource name.
    target: String,

    /// Source archive or module for an indexed resource.
    #[arg(long)]
    from: Option<String>,

    /// Destination resource path.
    #[arg(
        short = 'o',
        long,
        conflicts_with = "to",
        required_unless_present = "to"
    )]
    output: Option<PathBuf>,

    /// Install destination for the same resource name: override or module:<name>.
    #[arg(long, value_name = "DEST")]
    to: Option<String>,

    /// Validate the change without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up an existing destination.
    #[arg(long)]
    no_backup: bool,
}

impl NativeEdit {
    pub(super) fn read(&self, ctx: &Ctx, kind: NativeKind) -> Result<(String, Vec<u8>)> {
        read_named(ctx, &self.target, self.from.as_deref(), kind.extension)
    }

    pub(super) fn write(
        &self,
        ctx: &Ctx,
        kind: NativeKind,
        source: &str,
        bytes: &[u8],
        description: &str,
        changes: impl Serialize,
    ) -> Result<i32> {
        let (output, resource, report) = if let Some(output) = &self.output {
            ensure!(
                output
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(kind.extension)),
                "{} output must have an .{} extension",
                kind.label,
                kind.extension
            );
            let report = (!self.dry_run)
                .then(|| write_to_file(output, bytes, self.no_backup))
                .transpose()?;
            (output.clone(), None, report)
        } else {
            let dest = parse_dest(self.to.as_deref().context("specify --output or --to")?)?;
            let root = require_install_root(ctx, &TargetOrigin::Indexed { install_root: None })?;
            let install = kq_index::discover::open(&root)?;
            let target = Path::new(&self.target);
            let name = target
                .file_name()
                .and_then(|name| name.to_str())
                .with_context(|| format!("expected a {} resource name", kind.label))?;
            let name = if target.extension().is_some() {
                name.to_owned()
            } else {
                format!("{name}.{}", kind.extension)
            };
            let (filename, resource_type) = valid_resref_filename(&name)?;
            ensure!(
                resource_type.extension() == Some(kind.extension),
                "expected a {} resource name",
                kind.label
            );
            let output = match &dest {
                Dest::Module(module) => resolve_module_mod_path(&install, module)?,
                Dest::Override => match &install.override_dir {
                    Some(dir) => kq_index::discover::child(dir, &filename)
                        .unwrap_or_else(|| dir.join(&filename)),
                    None => root.join("Override").join(&filename),
                },
                Dest::File(_) => unreachable!("parse_dest returns install destinations"),
            };
            let report = (!self.dry_run)
                .then(|| {
                    write_resource_to_install(&root, &dest, &filename, bytes, self.no_backup, false)
                })
                .transpose()?;
            (output, Some(filename), report)
        };
        let backup = report.as_ref().and_then(|report| report.backup.as_deref());
        if let Some(warning) = report.as_ref().and_then(|report| report.warning.as_deref()) {
            crate::output::warn(warning);
        }
        if ctx.out.text {
            let verb = if self.dry_run { "Would write" } else { "Wrote" };
            println!("{verb} {description} to {}", output.display());
            if let Some(backup) = backup {
                println!("Backup at {}", backup.display());
            }
            if let Some(shadowed_by) = report
                .as_ref()
                .and_then(|report| report.shadowed_by.as_deref())
            {
                println!("Shadowed by {shadowed_by}");
            }
        } else {
            let install_report = resource.as_ref().and(report.as_ref());
            ctx.out.json_value(&NativeWriteReport {
                source,
                output: &output,
                dry_run: self.dry_run,
                backup,
                resource: resource.as_deref(),
                effective: install_report.map(|report| report.effective),
                shadowed_by: install_report.and_then(|report| report.shadowed_by.as_deref()),
                changes,
            })?;
        }
        Ok(exit::OK)
    }
}

#[derive(Serialize)]
struct NativeWriteReport<'a, T> {
    source: &'a str,
    output: &'a std::path::Path,
    dry_run: bool,
    backup: Option<&'a Path>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effective: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shadowed_by: Option<&'a str>,
    #[serde(flatten)]
    changes: T,
}
