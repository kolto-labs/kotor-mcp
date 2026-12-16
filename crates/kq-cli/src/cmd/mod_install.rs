//! Run the installed OdyPatcher against a KotOR installation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use kq_index::{Index, RootKind};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{exit, mcp, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Install an OdyPatcher package.
    Install(InstallArgs),
}

#[derive(clap::Args)]
struct InstallArgs {
    /// The mod directory containing tslpatchdata, or tslpatchdata itself.
    package: PathBuf,
    /// Zero-based namespace index.
    #[arg(long)]
    namespace: Option<usize>,
    /// Report the changed files from an isolated copy of the install and mod.
    #[arg(long)]
    dry_run: bool,
    /// Ask OdyPatcher to skip backups.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let deadline = Instant::now() + Duration::from_secs(240);
    let Action::Install(args) = args.action;
    let index = ctx.index()?;
    ensure!(
        matches!(index.kind, RootKind::Install),
        "a KotOR installation is required"
    );
    let root = index.root.canonicalize()?;
    let package = package_root(&args.package)?;
    let before = snapshot(&root)?;
    let stage = args.dry_run.then(tempfile::tempdir).transpose()?;
    let (game_root, mod_root) = if let Some(stage) = &stage {
        let stage_root = stage.path().canonicalize()?;
        ensure!(
            !stage_root.starts_with(&root) && !stage_root.starts_with(&package),
            "temporary directory must be outside the installation and mod trees"
        );
        let staged_game = stage_root.join("game");
        let staged_mod = stage_root.join("mod");
        copy_tree(&root, &staged_game)?;
        copy_tree(&package, &staged_mod)?;
        (staged_game, staged_mod)
    } else {
        (root, package)
    };
    let backups_before = backup_dirs(&mod_root)?;
    let program = std::env::var_os("KQ_ODYPATCHER").unwrap_or_else(|| "odypatcher".into());
    let mut command = Command::new(program);
    command
        .arg("--tslpatchdata")
        .arg(&mod_root)
        .arg("--game-dir")
        .arg(&game_root)
        .arg("--install");
    if let Some(namespace) = args.namespace {
        command
            .arg("--namespace-option-index")
            .arg(namespace.to_string());
    }
    if args.no_backup {
        command.arg("--no-backup");
    }
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .context("timed out before starting OdyPatcher")?;
    let result = mcp::run_process(command, remaining)
        .context("cannot run OdyPatcher; install it or set KQ_ODYPATCHER")?;
    let after = snapshot(&game_root)?;
    let changed: BTreeSet<_> = before
        .keys()
        .chain(after.keys())
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    let (_, current, _) = kq_index::open(&game_root, false, false)?;
    let backups_after = backup_dirs(&mod_root)?;
    let backups: Vec<_> = backups_after.difference(&backups_before).collect();
    let precedence = precedence(&index, &current, &changed);
    if ctx.out.text {
        println!("{}", result.stdout.trim());
        if !result.stderr.trim().is_empty() {
            eprintln!("{}", result.stderr.trim());
        }
        for file in &changed {
            println!(
                "{} {}",
                if args.dry_run {
                    "Would change"
                } else {
                    "Changed"
                },
                file.display()
            );
        }
        if !args.dry_run {
            for backup in &backups {
                println!("Backup {}", backup.display());
            }
        }
        for resource in &precedence {
            println!("{resource}");
        }
    } else {
        if result.code != 0 {
            eprintln!(
                "OdyPatcher exited with code {} after changing {} file(s){}",
                result.code,
                changed.len(),
                if args.dry_run {
                    " in the preview copy"
                } else {
                    ""
                }
            );
            let diagnostics = if result.stderr.trim().is_empty() {
                &result.stdout
            } else {
                &result.stderr
            };
            eprintln!("{}", diagnostics.trim());
        }
        ctx.out.json_value(&json!({
            "dry_run": args.dry_run,
            "patcher_exit_code": result.code,
            "changed_files": changed,
            "backups": if args.dry_run { vec![] } else { backups },
            "resources_in_changed_files": precedence,
            "stdout": result.stdout,
            "stderr": result.stderr,
        }))?;
    }
    Ok(if result.code == 0 {
        exit::OK
    } else {
        exit::FAILURE
    })
}

fn package_root(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    ensure!(path.is_dir(), "OdyPatcher package must be a directory");
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("tslpatchdata"))
    {
        return Ok(path
            .parent()
            .context("tslpatchdata has no parent directory")?
            .to_path_buf());
    }
    Ok(path)
}

fn backup_dirs(package: &Path) -> Result<BTreeSet<PathBuf>> {
    let backup = package.join("backup");
    if !backup.exists() {
        return Ok(BTreeSet::new());
    }
    fs::read_dir(backup)?
        .map(|entry| Ok(entry?.path()))
        .collect()
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&from, &to)?;
        } else if kind.is_file() {
            fs::copy(&from, &to).with_context(|| format!("cannot stage {}", from.display()))?;
        } else {
            anyhow::bail!("cannot stage non-regular entry {}", from.display());
        }
    }
    Ok(())
}

fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, [u8; 32]>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let mut file = fs::File::open(&path)?;
                let mut digest = Sha256::new();
                let mut buf = [0; 32768];
                loop {
                    let count = file.read(&mut buf)?;
                    if count == 0 {
                        break;
                    }
                    digest.update(&buf[..count]);
                }
                files.insert(
                    path.strip_prefix(root)?.to_path_buf(),
                    digest.finalize().into(),
                );
            }
        }
    }
    Ok(files)
}

fn precedence(
    before: &Index,
    after: &Index,
    changed: &BTreeSet<PathBuf>,
) -> Vec<serde_json::Value> {
    let mut affected = BTreeMap::new();
    for index in [before, after] {
        for resource in &index.resources {
            if index
                .file(resource)
                .strip_prefix(&index.root)
                .is_ok_and(|p| changed.contains(p))
            {
                affected.insert(resource.filename(), (&resource.resref, resource.restype));
            }
        }
    }
    affected
        .into_iter()
        .map(|(name, (resref, restype))| {
            let winner = after.resolve(resref, Some(restype));
            let effective = winner.is_some_and(|resource| {
                after
                    .file(resource)
                    .strip_prefix(&after.root)
                    .is_ok_and(|p| changed.contains(p))
            });
            json!({
                "resource": name,
                "effective": effective,
                "resolved_to": winner.map(|resource| after.virt_path(resource)),
            })
        })
        .collect()
}
