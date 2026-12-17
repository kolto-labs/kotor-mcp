use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::install::publish_new_directory;
use serde::{Deserialize, Serialize};

pub(super) const DOORS: &str = "door-placements.git";

pub(super) const FORMAT: &str = "kq-connected-room-kit-1";

#[derive(Deserialize, Serialize)]
pub(super) struct Manifest {
    pub format: String,
    pub area: String,
    pub assets: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub door_placements: bool,
}

pub(super) struct Output {
    output: PathBuf,
    staging: Option<tempfile::TempDir>,
    files: Vec<PathBuf>,
}

impl Output {
    pub fn new(output: PathBuf, dry_run: bool) -> Result<Self> {
        match fs::symlink_metadata(&output) {
            Ok(_) => bail!("output already exists: {}", output.display()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("checking kit output path"),
        }
        let parent = output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        ensure!(parent.is_dir(), "kit output parent must be a directory");
        let staging = if dry_run {
            None
        } else {
            Some(tempfile::tempdir_in(parent)?)
        };
        Ok(Self {
            output,
            staging,
            files: Vec::new(),
        })
    }

    pub fn add(&mut self, path: PathBuf, bytes: &[u8]) -> Result<()> {
        if let Some(staging) = &self.staging {
            let target = staging.path().join("kit").join(&path);
            fs::create_dir_all(target.parent().expect("path inside staging directory"))?;
            fs::write(target, bytes)?;
        }
        self.files.push(path);
        Ok(())
    }

    pub fn publish(mut self) -> Result<Vec<PathBuf>> {
        if let Some(staging) = &self.staging {
            publish_new_directory(&staging.path().join("kit"), &self.output)
                .with_context(|| format!("publishing kit to {}", self.output.display()))?;
        }
        self.files.sort_unstable();
        Ok(self.files)
    }
}

pub(super) fn resref(value: &str) -> Result<String> {
    ensure!(
        (1..=16).contains(&value.len())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')),
        "invalid kit resource name {value:?}"
    );
    Ok(value.to_ascii_lowercase())
}
