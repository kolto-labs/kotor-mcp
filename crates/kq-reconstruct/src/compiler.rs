//! Subprocess boundary between reconstruction and the installed NWScript compiler.
//!
//! Optional acceleration is off by default. Set `KQ_COMPILER_SESSION=1` to
//! reuse one odynsscomp v1 session per worker. `KQ_RECONSTRUCT_CACHE` names
//! a trusted, private directory of successful local compilations. Unset it
//! to require fresh observations, including during independent verification.

mod reuse;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};

/// Options controlling NWScript compilation for verification.
#[derive(Clone, Debug)]
pub struct CompileConfig {
    pub compiler_bin: PathBuf,
    /// 1 for KotOR, 2 for TSL.
    pub game: u8,
    pub nwscript: PathBuf,
    /// Earlier roots have priority.
    pub include_dirs: Vec<PathBuf>,
}

impl CompileConfig {
    pub fn resolve_compiler(explicit: Option<PathBuf>) -> PathBuf {
        explicit
            .or_else(|| {
                std::env::var_os("KQ_ODYNSSCOMP")
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| PathBuf::from("odynsscomp"))
    }

    fn executable(&self) -> Result<PathBuf> {
        let bin = &self.compiler_bin;
        if bin.components().count() > 1 {
            return bin
                .canonicalize()
                .with_context(|| format!("resolve compiler {}", bin.display()));
        }
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            let mut path = dir.join(bin);
            if cfg!(windows) && path.extension().is_none() {
                path.set_extension("exe");
            }
            if path.is_file() {
                return Ok(path.canonicalize()?);
            }
        }
        bail!("compiler {} not found on PATH", bin.display())
    }

    /// Content-address the compiler inputs for the include index. Keep root
    /// boundaries and order, but omit machine-specific absolute paths.
    pub fn fingerprint(&self) -> Result<String> {
        ensure!(matches!(self.game, 1 | 2), "expected game 1 or 2");
        let mut hash = Sha256::new();
        hash.update(b"kq-include-db-v1:restricted");
        hash.update([self.game]);
        hash.update(Sha256::digest(std::fs::read(self.executable()?)?));
        hash.update(Sha256::digest(read_table(&self.nwscript)?));
        for root in &self.include_dirs {
            hash.update([0]);
            hash_headers(root, &mut hash)?;
        }
        Ok(format!("{:x}", hash.finalize()))
    }
}

// Case-insensitive fallback in odynsscomp consults filesystem order. Reject
// collisions rather than letting directory enumeration pick the header.
pub(crate) fn include_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut entries = BTreeMap::new();
    for entry in std::fs::read_dir(root).with_context(|| format!("read {}", root.display()))? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        ensure!(
            kind.is_file() || kind.is_dir(),
            "expected a regular file or directory: {}",
            path.display()
        );
        if !kind.is_dir()
            && !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("nss"))
        {
            continue;
        }
        let key = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("non-UTF8 filename in {}", root.display()))?
            .to_ascii_lowercase();
        ensure!(
            entries.insert(key.clone(), path).is_none(),
            "ambiguous include {key} in {}",
            root.display()
        );
    }
    Ok(entries.into_values().collect())
}

fn hash_headers(root: &Path, hash: &mut Sha256) -> Result<()> {
    for path in include_files(root)? {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("non-UTF8 header name")?;
        let directory = path.is_dir();
        hash.update([if directory { 1 } else { 2 }]);
        hash.update((name.len() as u64).to_be_bytes());
        hash.update(name.as_bytes());
        if directory {
            hash_headers(&path, hash)?;
            hash.update([3]);
        } else {
            hash.update(Sha256::digest(std::fs::read(&path)?));
        }
    }
    Ok(())
}

// Engine tables are loaded by a separate preprocessor which doesn't receive
// --restrict-includes. Only accept a self-contained stock table.
fn read_table(path: &Path) -> Result<Vec<u8>> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    ensure!(
        !bytes.split(|&b| b == b'\n').any(|line| {
            let start = line
                .iter()
                .position(|b| b.is_ascii_graphic())
                .unwrap_or(line.len());
            line[start..].starts_with(b"#include")
        }),
        "expected a self-contained nwscript.nss"
    );
    Ok(bytes)
}

#[derive(Clone, Debug)]
pub struct CompiledNcs {
    pub bytes: Vec<u8>,
    pub sha256: String,
}

pub trait CompilerBackend: Send + Sync {
    fn compile_source(&self, source: &str, name_hint: &str) -> Result<CompiledNcs>;
    fn with_source_dir(&self, _dir: &Path) -> Option<Box<dyn CompilerBackend>> {
        None
    }
}

#[derive(Clone, Debug)]
pub struct OdynsscompBackend {
    pub config: CompileConfig,
}

impl OdynsscompBackend {
    pub fn new(config: CompileConfig) -> Self {
        Self { config }
    }

    pub fn with_source_dir(&self, dir: &Path) -> Self {
        let mut local = self.clone();
        local.config.include_dirs.insert(0, dir.to_owned());
        local
    }
}

impl CompilerBackend for OdynsscompBackend {
    fn with_source_dir(&self, dir: &Path) -> Option<Box<dyn CompilerBackend>> {
        Some(Box::new(OdynsscompBackend::with_source_dir(self, dir)))
    }

    fn compile_source(&self, source: &str, name_hint: &str) -> Result<CompiledNcs> {
        let cache = std::env::var_os("KQ_RECONSTRUCT_CACHE")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let session = match std::env::var("KQ_COMPILER_SESSION").as_deref() {
            Ok("1" | "true") => true,
            Ok("0" | "false" | "") | Err(std::env::VarError::NotPresent) => false,
            _ => bail!("expected KQ_COMPILER_SESSION=1 or 0"),
        };
        self.compile(source, name_hint, session, cache.as_deref())
    }
}

impl OdynsscompBackend {
    fn compile(
        &self,
        source: &str,
        name_hint: &str,
        session: bool,
        cache: Option<&Path>,
    ) -> Result<CompiledNcs> {
        let config = &self.config;
        ensure!(matches!(config.game, 1 | 2), "expected game 1 or 2");
        let name = Path::new(name_hint)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            })
            .unwrap_or("script");
        let input = format!("{name}.nss");
        let source = encode_nss_lossless(source)?;
        let exe = config.executable()?;
        let table = read_table(&config.nwscript)?;
        let roots = config
            .include_dirs
            .iter()
            .map(|path| {
                if path.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    path
                }
                .canonicalize()
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        let mut identity = Sha256::new();
        if session || cache.is_some() {
            identity.update(b"kq-reconstruct-v1:restricted");
            identity.update([config.game, u8::from(session)]);
            identity.update(Sha256::digest(std::fs::read(&exe)?));
            identity.update(Sha256::digest(&table));
        }
        let key = || reuse::cache_key(identity.clone(), &roots, &input, &source);
        let entry = cache
            .map(|dir| reuse::Entry::new(dir, key()?))
            .transpose()?;
        if let Some(entry) = &entry {
            if let Some(bytes) = entry.load()? {
                return validated(bytes);
            }
        }
        let dir = tempfile::tempdir().context("create temp dir for odynsscomp")?;
        let path = dir.path().join(&input);
        std::fs::write(&path, &source)?;
        // Keep the staged table alive until the child confirms it has loaded it.
        let command = |paths: &[PathBuf]| -> Result<_> {
            let mut table_file = tempfile::NamedTempFile::new()?;
            std::io::Write::write_all(&mut table_file, &table)?;
            let mut cmd = Command::new(&exe);
            cmd.arg("--restrict-includes")
                .arg("--game")
                .arg(config.game.to_string())
                .arg("--nwscript")
                .arg(table_file.path().canonicalize()?);
            for inc in paths {
                cmd.arg("--include").arg(inc);
            }
            Ok((cmd, table_file))
        };
        let bytes = if session {
            reuse::compile(identity.clone(), &exe, &roots, &path, command)?
        } else {
            let (mut cmd, table_file) = command(&roots)?;
            cmd.current_dir(dir.path());
            compile_once(cmd, &input, &dir, &table_file)?
        };
        let built = validated(bytes)?;
        if let Some(entry) = entry {
            ensure!(
                entry.key == key()?,
                "include inputs changed while compiling {input}"
            );
            entry.store(&built.bytes)?;
        }
        Ok(built)
    }
}

fn validated(bytes: Vec<u8>) -> Result<CompiledNcs> {
    ensure_ncs_valid(&bytes)?;
    let sha256 = sha256_hex(&bytes);
    Ok(CompiledNcs { bytes, sha256 })
}

fn compile_once(
    mut cmd: Command,
    input: &str,
    dir: &tempfile::TempDir,
    table_file: &tempfile::NamedTempFile,
) -> Result<Vec<u8>> {
    let diagnostics = tempfile::tempfile()?;
    let mut child = cmd
        .args(["-c", input, "-o", "output.ncs"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(diagnostics.try_clone()?)
        .spawn()
        .context("launch odynsscomp")?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("compiler timed out after 120 seconds");
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    if !status.success() {
        use std::io::{Read, Seek};
        let mut diagnostics = diagnostics;
        diagnostics.rewind()?;
        let mut buf = Vec::new();
        diagnostics.take(8192).read_to_end(&mut buf)?;
        let msg = String::from_utf8_lossy(&buf)
            .replace(table_file.path().to_string_lossy().as_ref(), "nwscript.nss")
            .replace(dir.path().to_string_lossy().as_ref(), "<job>");
        bail!("odynsscomp {status}: {}", msg.trim());
    }
    std::fs::read(dir.path().join("output.ncs")).context("compiler did not produce NCS")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn first_diff_offset(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())))
}

/// Match odynsscomp's byte-to-character mapping even for valid UTF-8 sequences.
pub fn read_nss_lossless(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    Ok(bytes.into_iter().map(char::from).collect())
}

pub fn encode_nss_lossless(source: &str) -> Result<Vec<u8>> {
    source
        .chars()
        .map(|c| u8::try_from(c).context("character outside NWScript byte range"))
        .collect()
}

pub fn summarize_error(err: &anyhow::Error) -> String {
    err.to_string()
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("compilation failed")
        .trim()
        .to_string()
}

pub fn ensure_ncs_valid(bytes: &[u8]) -> Result<kotor_ncs::Ncs> {
    let ncs = kotor_ncs::read(bytes).context("invalid NCS output")?;
    ensure!(
        ncs.declared_size as usize == bytes.len() && !ncs.instructions.is_empty(),
        "invalid NCS size or empty instruction stream"
    );
    Ok(ncs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nss_round_trip_preserves_valid_and_invalid_utf8_bytes() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for raw in [vec![0xc3, 0xa9], (0u8..=255).collect()] {
            std::fs::write(file.path(), &raw).unwrap();
            let s = read_nss_lossless(file.path()).unwrap();
            assert_eq!(s.chars().count(), raw.len());
            assert_eq!(encode_nss_lossless(&s).unwrap(), raw);
        }
        assert!(encode_nss_lossless("λ").is_err());
    }

    #[test]
    fn cache_identity_binds_game_table_compiler_search_order_and_nested_headers() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("one");
        let second = tmp.path().join("two");
        std::fs::create_dir_all(first.join("lib")).unwrap();
        std::fs::create_dir(&second).unwrap();
        let header = first.join("lib/common.NSS");
        std::fs::write(&header, "int x;").unwrap();
        let mut config = CompileConfig {
            game: 1,
            compiler_bin: tmp.path().join("compiler"),
            nwscript: tmp.path().join("table"),
            include_dirs: vec![first, second],
        };
        std::fs::write(&config.nwscript, "").unwrap();
        std::fs::write(&config.compiler_bin, "").unwrap();
        let key = config.fingerprint().unwrap();
        assert_eq!(key, config.fingerprint().unwrap());
        config.game = 2;
        assert_ne!(key, config.fingerprint().unwrap());
        config.game = 1;
        config.include_dirs.reverse();
        assert_ne!(key, config.fingerprint().unwrap());
        config.include_dirs.reverse();
        for path in [&config.compiler_bin, &config.nwscript, &header] {
            let orig = std::fs::read(path).unwrap();
            std::fs::write(path, "modified").unwrap();
            assert_ne!(key, config.fingerprint().unwrap());
            std::fs::write(path, orig).unwrap();
        }
        std::fs::write(&config.nwscript, " #include \"other\"").unwrap();
        assert!(config.fingerprint().is_err());
    }
}
