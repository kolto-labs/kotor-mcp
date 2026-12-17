//! Script source proposals are only printed after recompilation against an explicit reference.
use std::{fs, io::Write, path::PathBuf, process::Command};

use crate::{exit, Ctx};
use anyhow::{ensure, Context};

#[derive(clap::Args)]
pub struct Args {
    /// Decompiled Script source file.
    source: PathBuf,
    /// Game whose engine table and include files were supplied.
    #[arg(long, default_value = "1", value_parser = ["1","2"])]
    game: String,
    /// Original NCS from the same archive.
    #[arg(long)]
    reference: PathBuf,
    /// Directory containing the game’s k_inc_*.nss sources.
    #[arg(long)]
    includes: PathBuf,
    /// Game engine declaration file.
    #[arg(long)]
    nwscript: PathBuf,
    #[arg(long, default_value = "odynsscomp")]
    compiler: PathBuf,
}

pub fn run(_: &Ctx, a: Args) -> anyhow::Result<i32> {
    let reference = fs::read(&a.reference)?;
    ensure!(
        reference.starts_with(b"NCS V1.0") && reference.len() >= 13,
        "invalid NCS reference"
    );
    let proposal = Command::new("python3")
        .args([
            "-I",
            "-c",
            concat!(
                include_str!("nss_tokens.py"),
                "\n",
                include_str!("recover_nss.py")
            ),
        ])
        .arg(&a.source)
        .arg(&a.includes)
        .output()
        .context("running Python 3 for include recovery")?;
    ensure!(
        proposal.status.success(),
        "{}",
        String::from_utf8_lossy(&proposal.stderr)
    );
    if proposal.stdout.is_empty() {
        return Ok(exit::NO_MATCH);
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("candidate.nss");
    let compiled = dir.path().join("candidate.ncs");
    fs::write(&source, &proposal.stdout)?;
    let result = Command::new(a.compiler)
        .arg("-c")
        .arg(&source)
        .args(["-g", a.game.as_str(), "-n"])
        .arg(a.nwscript)
        .arg("-i")
        .arg(a.includes)
        .arg("-o")
        .arg(&compiled)
        .output()
        .context("running odynsscomp")?;
    ensure!(
        result.status.success(),
        "compiler rejected proposal: {}{}",
        String::from_utf8_lossy(&result.stderr),
        String::from_utf8_lossy(&result.stdout)
    );
    if fs::read(compiled)? != reference {
        eprintln!("kq: candidate differs from the supplied NCS");
        return Ok(exit::DIFFER);
    }
    std::io::stdout().lock().write_all(&proposal.stdout)?;
    Ok(exit::OK)
}
