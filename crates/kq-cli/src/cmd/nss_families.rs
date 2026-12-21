//! Read-only, exploratory module enrichment. No inferred include is applied here.
use crate::{exit, Ctx};
use anyhow::{ensure, Context};
use std::{io::Write, path::PathBuf, process::Command};

#[derive(clap::Args)]
pub struct Args {
    /// One game's Modules directory containing module folders of NSS files.
    modules: PathBuf,
}

pub fn run(_: &Ctx, a: Args) -> anyhow::Result<i32> {
    let scan = Command::new("python3")
        .args([
            "-I",
            "-c",
            concat!(
                include_str!("nss_tokens.py"),
                "\n",
                include_str!("nss_families.py")
            ),
        ])
        .arg(a.modules)
        .output()
        .context("running Python 3 to compare module scripts")?;
    ensure!(
        scan.status.success(),
        "{}",
        String::from_utf8_lossy(&scan.stderr)
    );
    std::io::stdout().lock().write_all(&scan.stdout)?;
    Ok(exit::OK)
}
