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

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "redox"
))]
pub(crate) fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(
        CWD,
        source,
        CWD,
        destination,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(windows)]
pub(crate) fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let source = wide(source);
    let destination = wide(destination);
    // SAFETY: both UTF-16 paths are NUL-terminated and live for this call.
    // MoveFileW fails if any entry already occupies the destination.
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "redox"
)))]
pub(crate) fn publish(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform has no supported no-replace directory rename",
    ))
}
