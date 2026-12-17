//! Compile NWScript using an installed odynsscomp and the effective resource index.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{ensure, Context, Result};
use kq_edit::install::{self, Dest};
use kq_edit::template::FIXTURE_RESERVED_ACTION_PREFIX;
use kq_format::{ncs, ResType};
use kq_index::{Game, Index, RootKind};
use kq_ncs::ActionTable;
use serde_json::json;

use crate::{edit_target, exit, mcp, read, resolve, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Indexed NSS resource name or path to a source file.
    target: String,
    /// Game profile for standalone compilation.
    #[arg(long, value_parser = ["k1", "k2"])]
    game: Option<String>,
    /// Write the compiled NCS to this path.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Compile privately and report the proposed output.
    #[arg(long)]
    dry_run: bool,
    /// Skip the backup of an overwritten NCS.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let source_path = Path::new(&args.target);
    let index = match ctx.index() {
        Ok(index) => index,
        Err(error)
            if error.downcast_ref::<resolve::NoInstall>().is_some() && source_path.is_file() =>
        {
            let path = source_path.canonicalize()?;
            let parent = path
                .parent()
                .context("source file has no parent directory")?;
            kq_index::open_standalone(parent)?
        }
        Err(error) => return Err(error),
    };
    let install_root = matches!(index.kind, RootKind::Install).then_some(index.root.as_path());
    let game = args
        .game
        .as_deref()
        .and_then(Game::parse)
        .or(install_root.map(|_| index.game))
        .context("provide --game k1 or k2 when compiling a standalone source")?;
    ensure!(
        args.output.is_some() || install_root.is_some(),
        "provide --output for standalone compilation"
    );

    let nss = ResType::from_extension("nss").expect("NSS resource type");
    let (name, source) = if source_path.is_file() {
        let filename = source_path
            .file_name()
            .and_then(|part| part.to_str())
            .context("invalid NSS filename")?;
        let (stem, ext) = kq_edit::doc::split_resref_ext(filename)?;
        ensure!(
            ext.eq_ignore_ascii_case("nss"),
            "expected an NSS source file"
        );
        (stem.to_ascii_lowercase(), fs::read(source_path)?)
    } else {
        let (name, restype) = crate::parse_ref(&args.target, None)?;
        ensure!(
            restype.is_none_or(|kind| kind == nss),
            "expected an NSS resource"
        );
        let resource = index
            .resolve(&name, Some(nss))
            .with_context(|| format!("NSS resource {name} was not found"))?;
        (name, read::read(&index, resource)?)
    };
    ensure!(is_resref(&name), "invalid NWScript resource name {name:?}");

    let stage = tempfile::tempdir()?;
    let includes = stage.path().join("includes");
    fs::create_dir(&includes)?;
    stage_includes(&index, nss, &includes)?;
    if source_path.is_file() {
        let source_file = source_path.canonicalize()?;
        let source_dir = source_file
            .parent()
            .context("source file has no parent directory")?;
        stage_sibling_includes(source_dir, stage.path())?;
    }

    let mut nwscript = includes.join("nwscript.nss");
    if let Some(path) = &ctx.nwscript {
        fs::copy(path, &nwscript).with_context(|| format!("cannot read {}", path.display()))?;
    } else if !nwscript.is_file() {
        nwscript = stage.path().join("nwscript.nss");
    }
    ensure!(
        nwscript.is_file(),
        "nwscript.nss was not found; provide --nwscript"
    );
    let main = stage.path().join(format!("{name}.nss"));
    let compiled = stage.path().join(format!("{name}.ncs"));
    fs::write(&main, &source)?;
    let program = std::env::var_os("KQ_ODYNSSCOMP").unwrap_or_else(|| "odynsscomp".into());
    let mut command = Command::new(&program);
    command
        .arg("--restrict-includes")
        .args(["--game", game.as_str(), "--nwscript"])
        .arg(&nwscript)
        .arg("--include")
        .arg(&includes)
        .arg("--output")
        .arg(&compiled)
        .arg(&main);
    let result = mcp::run_process(command, std::time::Duration::from_secs(120))
        .context("cannot run odynsscomp; install it or set KQ_ODYNSSCOMP")?;
    ensure!(
        result.code == 0,
        "odynsscomp exited with code {}: {}",
        result.code,
        result.stderr.trim()
    );
    let bytes = fs::read(&compiled).context("odynsscomp produced no output")?;
    let bytecode = ncs::read(&bytes, &compiled).context("odynsscomp produced invalid NCS")?;
    let header = fs::read(&nwscript).context("cannot read the staged nwscript.nss")?;
    check_fixture_actions(&header, &bytecode)?;
    let filename = format!("{name}.ncs");
    if args.dry_run {
        let destination = args
            .output
            .unwrap_or_else(|| Path::new("Override").join(&filename));
        if ctx.out.text {
            println!(
                "Would write {} bytes to {}",
                bytes.len(),
                destination.display()
            );
        } else {
            ctx.out.json_value(&json!({
                "dry_run": true,
                "target": destination,
                "bytes": bytes.len(),
                "game": game,
            }))?;
        }
        return Ok(exit::OK);
    }

    let report = match args.output {
        Some(path) => install::write_to_file(&path, &bytes, args.no_backup)?,
        None => install::write_resource_to_install(
            install_root.context("an installation or --output is required")?,
            &Dest::Override,
            &filename,
            &bytes,
            args.no_backup,
            false,
        )?,
    };
    edit_target::print_write_report(ctx, &report)?;
    Ok(exit::OK)
}

fn check_fixture_actions(header: &[u8], bytecode: &ncs::Ncs) -> Result<()> {
    let source = String::from_utf8_lossy(header);
    if !source.contains(FIXTURE_RESERVED_ACTION_PREFIX) {
        return Ok(());
    }
    let actions = ActionTable::from_nwscript(&source);
    let reserved = bytecode
        .instructions
        .iter()
        .filter_map(|instruction| actions.get(instruction.routine?))
        .find(|action| action.name.starts_with(FIXTURE_RESERVED_ACTION_PREFIX));
    if let Some(action) = reserved {
        anyhow::bail!(
            "{} is a reserved Sky Study action slot; use a matching nwscript.nss for this script",
            action.name
        );
    }
    Ok(())
}

fn stage_includes(index: &Index, nss: ResType, includes: &Path) -> Result<()> {
    let names: BTreeSet<_> = index
        .resources
        .iter()
        .filter(|resource| resource.restype == nss && is_resref(&resource.resref))
        .map(|resource| resource.resref.as_str())
        .collect();
    for name in names {
        let resource = index
            .resolve(name, Some(nss))
            .context("indexed NSS disappeared")?;
        fs::write(
            includes.join(format!("{name}.nss")),
            read::read(index, resource)?,
        )?;
    }
    Ok(())
}

fn stage_sibling_includes(source: &Path, destination: &Path) -> Result<()> {
    let mut staged = BTreeSet::new();
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let Some(stem) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| is_resref(stem))
        else {
            continue;
        };
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("nss"))
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let filename = format!("{}.nss", stem.to_ascii_lowercase());
        ensure!(
            staged.insert(filename.clone()),
            "ambiguous sibling NWScript header {filename}"
        );
        fs::copy(&path, destination.join(filename))
            .with_context(|| format!("cannot stage NWScript header {}", path.display()))?;
    }
    Ok(())
}

fn is_resref(name: &str) -> bool {
    (1..=16).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_loose_headers_with_canonical_names() {
        let source = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir().unwrap();
        fs::write(source.path().join("Helper.NSS"), "int helper();").unwrap();
        fs::write(source.path().join("notes.txt"), "unrelated file").unwrap();
        stage_sibling_includes(source.path(), stage.path()).unwrap();
        assert_eq!(
            fs::read_to_string(stage.path().join("helper.nss")).unwrap(),
            "int helper();"
        );
        assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
    }
}
