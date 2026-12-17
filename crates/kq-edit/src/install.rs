//! Atomic disk writes, automatic backups, cache invalidation, and
//! effective/shadowed precedence reporting.

use std::fs;
use std::hash::Hasher;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use kq_format::ResType;
use kq_index::{discover, Install};
use serde::Serialize;

use crate::doc::{split_resref_ext, Doc};
use crate::error::{EditError, Result};

/// Publish a staged directory atomically and fail if the destination exists.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "redox"
))]
pub fn publish_new_directory(source: &Path, destination: &Path) -> io::Result<()> {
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
pub fn publish_new_directory(source: &Path, destination: &Path) -> io::Result<()> {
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
pub fn publish_new_directory(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform has no supported no-replace directory rename",
    ))
}

/// Target destination for a write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dest {
    /// `<install_root>/Override/<filename>` (found case-insensitively).
    Override,
    /// Existing `<install_root>/modules/<name>.mod` (found case-insensitively).
    Module(String),
    /// Direct file path (atomic replace).
    File(PathBuf),
}

/// Optional ResRef/ResType identity checked after an install write so we can
/// report whether the written copy actually loads or is shadowed.
#[derive(Debug, Clone)]
pub struct ResRefIdentity {
    pub resref: String,
    pub restype: ResType,
}

/// Result report returned after writing a file or resource.
#[derive(Debug, Clone, Serialize)]
pub struct WriteReport {
    pub written: PathBuf,
    pub backup: Option<PathBuf>,
    pub effective: bool,
    pub shadowed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Write `bytes` atomically to a file path outside or inside an install,
/// backing up any existing file first unless `no_backup` is true.
pub fn write_to_file(path: &Path, bytes: &[u8], no_backup: bool) -> Result<WriteReport> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("resource.bin"));
    let backup = if !no_backup && path.exists() {
        Some(backup_existing(path, "standalone", &file_name)?)
    } else {
        None
    };

    atomic_write(path, bytes)?;
    Ok(WriteReport {
        written: path.to_path_buf(),
        backup,
        effective: true,
        shadowed_by: None,
        warning: None,
    })
}

/// Write a file into a KotOR installation (`Override` or a `.mod` path),
/// creating a timestamped backup, invalidating the index cache, and checking
/// load-order precedence (`effective` vs `shadowed_by`).
pub fn write_to_install(
    install_root: &Path,
    dest: &Dest,
    filename: &str,
    bytes: &[u8],
    no_backup: bool,
    identity: Option<&ResRefIdentity>,
) -> Result<WriteReport> {
    if let Dest::File(path) = dest {
        let install = discover::open(install_root)?;
        let report = write_file_within_install(&install, path, bytes, no_backup, identity, None)?;
        return Ok(report);
    }

    let install = discover::open(install_root)?;
    let target_path = match dest {
        Dest::Override => {
            let override_dir = match &install.override_dir {
                Some(dir) => dir.clone(),
                None => {
                    let created = install.root.join("Override");
                    fs::create_dir_all(&created)?;
                    created
                }
            };
            // Reuse existing case-insensitive child filename if one exists so
            // Linux/macOS installs never end up with both `Foo.utc` and `foo.utc`.
            discover::child(&override_dir, filename).unwrap_or_else(|| override_dir.join(filename))
        }
        Dest::Module(name) => resolve_module_mod_path(&install, name)?,
        Dest::File(_) => unreachable!(),
    };

    write_file_within_install(&install, &target_path, bytes, no_backup, identity, None)
}

/// Write an encoded resource into `dest`, inserting into `<name>.mod` when
/// `dest` is `Dest::Module` and `is_archive_container` is false.
pub fn write_resource_to_install(
    install_root: &Path,
    dest: &Dest,
    filename: &str,
    bytes: &[u8],
    no_backup: bool,
    is_archive_container: bool,
) -> Result<WriteReport> {
    let identity = split_resref_ext(filename).ok().and_then(|(stem, ext)| {
        ResType::from_extension(ext).map(|restype| ResRefIdentity {
            resref: stem.to_ascii_lowercase(),
            restype,
        })
    });

    if let Dest::Module(mod_name) = dest {
        if !is_archive_container {
            let install = discover::open(install_root)?;
            let mod_path = resolve_module_mod_path(&install, mod_name)?;
            let raw_mod = fs::read(&mod_path)?;
            let mut mod_doc = Doc::parse(&raw_mod, "mod", &mod_path.to_string_lossy())?;
            mod_doc.add_archive_member(filename, bytes, true)?;
            let updated_mod = mod_doc.encode()?;
            let scope = mod_path
                .file_name()
                .and_then(|name| name.to_str())
                .map(kq_index::index::module_root);
            return write_file_within_install(
                &install,
                &mod_path,
                &updated_mod,
                no_backup,
                identity.as_ref(),
                scope.as_deref(),
            );
        }
    }

    write_to_install(
        install_root,
        dest,
        filename,
        bytes,
        no_backup,
        identity.as_ref(),
    )
}

/// Remove a loose resource `<filename>` from an install's `Override` folder,
/// backing it up first unless `no_backup` is set, and invalidating the cache.
pub fn remove_from_override(
    install_root: &Path,
    filename: &str,
    no_backup: bool,
) -> Result<(PathBuf, Option<PathBuf>)> {
    let install = discover::open(install_root)?;
    let Some(override_dir) = &install.override_dir else {
        return Err(EditError::NotFound {
            path: format!("Override/{filename}"),
        });
    };
    let Some(target) = discover::child(override_dir, filename) else {
        return Err(EditError::NotFound {
            path: format!("{}/{filename}", override_dir.display()),
        });
    };

    let install_id = install_identity(&install.root);
    let rel_path = target
        .strip_prefix(&install.root)
        .unwrap_or_else(|_| target.file_name().map(Path::new).unwrap_or(&target));
    let backup = if !no_backup {
        Some(backup_existing(&target, &install_id, rel_path)?)
    } else {
        None
    };

    fs::remove_file(&target)?;
    let _ = kq_index::open(&install.root, false, true);
    Ok((target, backup))
}

/// Resolve `<root>/modules/<name>.mod` case-insensitively and check it exists.
pub fn resolve_module_mod_path(install: &Install, name: &str) -> Result<PathBuf> {
    let trimmed = name.trim();
    let mod_name = if trimmed.to_ascii_lowercase().ends_with(".mod") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.mod")
    };

    let Some(modules_dir) = &install.modules else {
        return Err(EditError::NotFound {
            path: format!("modules/{mod_name} (no modules directory found; create `{mod_name}` first with `kq pack`)"),
        });
    };

    discover::child(modules_dir, &mod_name).ok_or_else(|| EditError::NotFound {
        path: format!(
            "{} (missing; create it with `kq pack <dir> -o {}/{mod_name}`)",
            modules_dir.join(&mod_name).display(),
            modules_dir.display()
        ),
    })
}

fn write_file_within_install(
    install: &Install,
    target_path: &Path,
    bytes: &[u8],
    no_backup: bool,
    identity: Option<&ResRefIdentity>,
    module_scope: Option<&str>,
) -> Result<WriteReport> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let install_id = install_identity(&install.root);
    let rel_path = target_path.strip_prefix(&install.root).unwrap_or_else(|_| {
        target_path
            .file_name()
            .map(Path::new)
            .unwrap_or(target_path)
    });

    let backup = if !no_backup && target_path.exists() {
        Some(backup_existing(target_path, &install_id, rel_path)?)
    } else {
        None
    };

    atomic_write(target_path, bytes)?;

    // Fingerprint automatically invalidates stale cache entries; rebuild and
    // store the updated index so effective/shadowed reflects this write.
    let (_reopened, idx, _) = kq_index::open(&install.root, false, true)?;

    let canonical_written =
        fs::canonicalize(target_path).unwrap_or_else(|_| target_path.to_path_buf());
    let winner = identity.and_then(|id| {
        idx.lookup(&id.resref)
            .iter()
            .map(|&entry| &idx.resources[entry as usize])
            .find(|resource| {
                resource.restype == id.restype
                    && module_scope.is_none_or(|scope| {
                        idx.source(resource)
                            .module_root
                            .as_deref()
                            .is_none_or(|root| root == scope)
                    })
            })
    });
    let (effective, shadowed_by, warning) = match winner {
        Some(winner) => {
            let winner_file = fs::canonicalize(idx.file(winner))
                .unwrap_or_else(|_| idx.file(winner).to_path_buf());
            if paths_equal(&winner_file, &canonical_written) {
                (true, None, None)
            } else {
                let virt = idx.virt_path(winner);
                let warn = format!(
                    "written copy at {} is shadowed by {}",
                    target_path.display(),
                    virt
                );
                (false, Some(virt), Some(warn))
            }
        }
        None => (true, None, None),
    };

    Ok(WriteReport {
        written: target_path.to_path_buf(),
        backup,
        effective,
        shadowed_by,
        warning,
    })
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.flush()?;
    tmp.persist(target).map_err(|e| EditError::Io(e.error))?;
    Ok(())
}

fn backup_existing(source: &Path, install_id: &str, rel_path: &Path) -> Result<PathBuf> {
    let base = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("kq")
        .join("backups")
        .join(install_id)
        .join(utc_timestamp_compact());
    let dest = base.join(rel_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, &dest)?;
    Ok(dest)
}

/// Stable 16-hex-char identifier for an install root using `twox_hash::XxHash3_64`
/// (same hash family used by `kq-index::cache`).
pub fn install_identity(root: &Path) -> String {
    let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut hasher = twox_hash::XxHash3_64::with_seed(0);
    hasher.write(canon.as_os_str().as_encoded_bytes());
    format!("{:016x}", hasher.finish())
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    } else {
        a == b
    }
}

/// Compact UTC timestamp `YYYYMMDDTHHMMSSZ` computed purely from `SystemTime`.
fn utc_timestamp_compact() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}T{hour:02}{min:02}{sec:02}Z")
}

/// Howard Hinnant's civil-from-days algorithm (UTC proleptic Gregorian).
fn civil_from_days(days_since_unix_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_write_checks_its_own_module_and_override() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("game");
        crate::template::init_game(kq_index::Game::K1, &root, false).unwrap();
        let study = root.join("modules/study.mod");
        let annex = root.join("modules/annex.mod");
        let source = fs::read(study).unwrap();
        fs::write(&annex, &source).unwrap();
        let payload = odyssey_formats::gff::GffFile::new_file("GIT ", "atrium.git")
            .to_bytes()
            .unwrap();
        let target = Dest::Module("STUDY.MOD".into());
        let report =
            write_resource_to_install(&root, &target, "atrium.git", &payload, true, false).unwrap();
        assert!(report.effective, "{report:?}");
        assert_eq!(report.shadowed_by, None);
        assert_eq!(fs::read(&annex).unwrap(), source);

        write_resource_to_install(&root, &Dest::Override, "atrium.git", &payload, true, false)
            .unwrap();
        let report =
            write_resource_to_install(&root, &target, "atrium.git", &payload, true, false).unwrap();
        assert!(!report.effective, "{report:?}");
        assert!(report
            .shadowed_by
            .unwrap()
            .eq_ignore_ascii_case("Override/atrium.git"));
        assert_eq!(fs::read(&annex).unwrap(), source);
    }
}
