use crate::{EditError, Result};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn destination(output: &Path) -> Result<PathBuf> {
    let name = output.file_name().ok_or_else(|| EditError::InvalidPath {
        path: output.display().to_string(),
        message: "provide a new directory name".into(),
    })?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    if !parent.is_dir() {
        return Err(EditError::InvalidPath {
            path: parent.display().to_string(),
            message: "parent must be a directory".into(),
        });
    }
    let destination = parent.join(name);
    match fs::symlink_metadata(&destination) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
        Ok(_) => {
            return Err(EditError::InvalidPath {
                path: destination.display().to_string(),
                message: "destination already exists".into(),
            })
        }
    }
    Ok(destination)
}
