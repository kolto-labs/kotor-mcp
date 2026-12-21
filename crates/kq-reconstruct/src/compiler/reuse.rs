//! Opt-in compiler reuse. A session owns a compiler process, never source
//! state. Only complete successful NCS files may enter the persistent cache.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 128 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn cache_key(
    mut hash: Sha256,
    roots: &[PathBuf],
    input: &str,
    source: &[u8],
) -> Result<String> {
    hash.update(Sha256::digest(input.as_bytes()));
    hash.update(Sha256::digest(source));
    hash.update((roots.len() as u64).to_be_bytes());
    for root in roots {
        hash.update(Sha256::digest(root.as_os_str().as_encoded_bytes()));
    }
    if let Some(deps) = flat_dependencies(roots, source)? {
        hash.update([1]);
        for (path, digest) in deps {
            hash.update(Sha256::digest(path.as_os_str().as_encoded_bytes()));
            hash.update(digest);
        }
    } else {
        hash.update([2]);
        for root in roots {
            hash.update([0]);
            super::hash_headers(root, &mut hash)?;
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

// Straight ResRefs are by far the common case. Over-approximate their closure
// by hashing every same-named candidate in each ordered root, including hidden
// ones. Never try to guess a winner. For subpaths, unconventional names, or
// malformed directives, conservatively bind the complete NSS trees instead.
fn collect_names(source: &[u8], pending: &mut BTreeSet<String>) -> bool {
    for line in source.split(|b| *b == b'\n') {
        let Some(start) = line.iter().position(u8::is_ascii_graphic) else {
            continue;
        };
        // As in odynsscomp, this is a prefix test. Even directives in block
        // comments can only add dependencies to this conservative superset.
        let Some(tail) = line[start..].strip_prefix(b"#include") else {
            continue;
        };
        let mut pieces = tail.split(|b| *b == b'"');
        let Some(name) = pieces.nth(1) else {
            return false;
        };
        if pieces.next().is_none()
            || name.is_empty()
            || !name
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return false;
        }
        pending.insert(format!("{}.nss", String::from_utf8_lossy(name)));
    }
    true
}

type Dependencies = BTreeMap<PathBuf, [u8; 32]>;

fn flat_dependencies(roots: &[PathBuf], source: &[u8]) -> Result<Option<Dependencies>> {
    let mut pending = BTreeSet::new();
    if !collect_names(source, &mut pending) {
        return Ok(None);
    }
    let mut visited = BTreeSet::new();
    let mut files = Dependencies::new();
    let mut listings = BTreeMap::new();
    while let Some(name) = pending.pop_first() {
        if !visited.insert(name.clone()) {
            continue;
        }
        for root in roots {
            let exact = root.join(&name);
            let path = match fs::symlink_metadata(&exact) {
                Ok(meta) if meta.is_file() => exact,
                Ok(_) => return Ok(None),
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    // Case-insensitive fallback only after the exact lookup.
                    if !listings.contains_key(root) {
                        listings.insert(root, super::include_files(root)?);
                    }
                    let Some(path) = listings[root]
                        .iter()
                        .find(|p| p.file_name().is_some_and(|s| s.eq_ignore_ascii_case(&name)))
                    else {
                        continue;
                    };
                    if !path.is_file() {
                        continue;
                    }
                    path.clone()
                }
                Err(e) => return Err(e.into()),
            };
            if files.contains_key(&path) {
                continue;
            }
            let bytes = fs::read(&path)?;
            if !collect_names(&bytes, &mut pending) {
                return Ok(None);
            }
            files.insert(path, Sha256::digest(&bytes).into());
        }
    }
    Ok(Some(files))
}

pub(super) struct Entry {
    pub key: String,
    path: PathBuf,
}

impl Entry {
    pub fn new(dir: &Path, key: String) -> Result<Self> {
        let dir: PathBuf = std::path::absolute(dir)?.components().collect();
        for path in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
            match fs::symlink_metadata(path) {
                Ok(meta) => ensure!(meta.is_dir(), "unsafe cache directory {}", path.display()),
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    let mut builder = fs::DirBuilder::new();
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::DirBuilderExt;
                        builder.mode(0o700);
                    }
                    builder.recursive(true).create(path)?;
                    ensure!(
                        fs::symlink_metadata(path)?.is_dir(),
                        "unsafe cache directory"
                    );
                }
                Err(e) => return Err(e.into()),
            }
        }
        let path = dir.join(format!("{key}.bin"));
        Ok(Self { key, path })
    }

    // Bind the payload to its input digest. Catch both corrupt writes and
    // valid NCS files accidentally copied to the wrong entry.
    fn checksum(&self, bytes: &[u8]) -> [u8; 32] {
        Sha256::new()
            .chain_update(self.key.as_bytes())
            .chain_update(bytes)
            .finalize()
            .into()
    }

    pub fn load(&self) -> Result<Option<Vec<u8>>> {
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            meta.is_file() && (32..=MAX_BYTES + 32).contains(&meta.len()),
            "unsafe cache entry {}",
            self.path.display()
        );
        let mut file = fs::File::open(&self.path)?;
        let mut digest = [0; 32];
        file.read_exact(&mut digest)?;
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_BYTES && digest == self.checksum(&bytes),
            "corrupt cache entry {}",
            self.path.display()
        );
        Ok(Some(bytes))
    }

    pub fn store(&self, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() as u64 <= MAX_BYTES, "NCS too large for cache");
        let mut tmp =
            NamedTempFile::new_in(self.path.parent().context("missing cache directory")?)?;
        tmp.write_all(&self.checksum(bytes))?;
        tmp.write_all(bytes)?;
        if let Err(err) = tmp.persist_noclobber(&self.path) {
            if err.error.kind() != ErrorKind::AlreadyExists {
                return Err(err.error.into());
            }
            ensure!(
                self.load()?.as_deref() == Some(bytes),
                "inconsistent compiler results for {}",
                self.key
            );
        }
        Ok(())
    }
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

enum Response {
    Ready,
    Compiled(Vec<u8>),
    Error(String),
}

struct Session {
    key: [u8; 32],
    child: Child,
    requests: SyncSender<String>,
    replies: Receiver<Result<Response>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn frame(reader: &mut impl BufRead) -> Result<Response> {
    let mut line = String::new();
    reader.take(64).read_line(&mut line)?;
    let (tag, len) = line
        .strip_suffix('\n')
        .and_then(|s| s.split_once(' '))
        .context("invalid compiler frame")?;
    let size: usize = len.parse()?;
    ensure!(
        matches!(tag, "OK" | "ERR") && size as u64 <= MAX_BYTES,
        "invalid compiler response"
    );
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    Ok(if tag == "OK" {
        Response::Compiled(bytes)
    } else {
        Response::Error(String::from_utf8(bytes)?)
    })
}

impl Session {
    fn start(key: [u8; 32], mut cmd: Command, _table: NamedTempFile) -> Result<Self> {
        let mut child = cmd
            .arg("--session")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("launch odynsscomp session")?;
        let mut writer = child.stdin.take().context("missing compiler stdin")?;
        let mut reader = BufReader::new(child.stdout.take().context("missing compiler stdout")?);
        let (requests, incoming) = mpsc::sync_channel::<String>(1);
        let (outgoing, replies) = mpsc::channel();
        let session = Self {
            key,
            child,
            requests,
            replies,
        };
        // Keep blocking pipe I/O off the calling worker so the same deadline
        // covers an unresponsive handshake, write, or incomplete payload.
        std::thread::Builder::new()
            .name("kq-compiler".into())
            .spawn(move || {
                let mut hello = String::new();
                if (&mut reader).take(64).read_line(&mut hello).is_err()
                    || hello != "ODYNSSCOMP_SESSION_1\n"
                {
                    return;
                }
                if outgoing.send(Ok(Response::Ready)).is_err() {
                    return;
                }
                for line in incoming {
                    let reply = writer
                        .write_all(line.as_bytes())
                        .map_err(Into::into)
                        .and_then(|_| frame(&mut reader));
                    if outgoing.send(reply).is_err() {
                        break;
                    }
                }
            })?;
        ensure!(
            matches!(
                session
                    .receive()
                    .context("expected odynsscomp --session protocol v1")?,
                Response::Ready
            ),
            "invalid compiler hello"
        );
        Ok(session)
    }

    fn receive(&self) -> Result<Response> {
        self.replies
            .recv_timeout(TIMEOUT)
            .context("compiler session timed out or closed")?
    }
}

fn field(path: &Path) -> Result<&str> {
    let s = path.to_str().context("non-UTF8 compiler session path")?;
    ensure!(
        path.is_absolute() && !s.contains(['\r', '\n', '\t']),
        "invalid compiler session path"
    );
    Ok(s)
}

pub(super) fn compile(
    mut hash: Sha256,
    exe: &Path,
    roots: &[PathBuf],
    path: &Path,
    command: impl FnOnce(&[PathBuf]) -> Result<(Command, NamedTempFile)>,
) -> Result<Vec<u8>> {
    let source = path.canonicalize()?;
    let mut request = field(&source)?.to_owned();
    // Move the first search directory into the per-request sibling field.
    // A worker can then process many modules with the same global libraries.
    let persistent = if let Some((local, rest)) = roots.split_first() {
        request.push('\t');
        request.push_str(field(local)?);
        rest
    } else {
        roots
    };
    request.push('\n');
    ensure!(request.len() <= 65536, "oversized compiler request");
    for p in std::iter::once(exe).chain(persistent.iter().map(PathBuf::as_path)) {
        hash.update(Sha256::digest(p.as_os_str().as_encoded_bytes()));
    }
    let key = hash.finalize().into();
    SESSION.with(|slot| {
        // Restore the session only after consuming a complete valid frame.
        let mut state = slot.borrow_mut();
        let session = match state.take().filter(|s| s.key == key) {
            Some(s) => s,
            None => {
                let (cmd, table) = command(persistent)?;
                Session::start(key, cmd, table)?
            }
        };
        session
            .requests
            .send(request)
            .context("compiler session closed")?;
        let reply = session.receive()?;
        *state = Some(session);
        match reply {
            Response::Compiled(bytes) => Ok(bytes),
            Response::Error(msg) => bail!(
                "odynsscomp: {}",
                msg.replace(
                    field(&source)?,
                    source.file_name().unwrap().to_string_lossy().as_ref()
                )
                .trim()
            ),
            Response::Ready => bail!("unexpected compiler handshake"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_tracks_transitive_shadowing_names_order_and_nested_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let local = tmp.path().join("sibling");
        let global = tmp.path().join("global");
        fs::create_dir(&local)?;
        fs::create_dir_all(global.join("lib"))?;
        let roots = [local.clone(), global.clone()];
        let key = |roots: &[PathBuf], name: &str, source: &[u8]| {
            cache_key(Sha256::new(), roots, name, source)
        };
        let source = b"#include \"Outer\"";
        fs::write(global.join("outer.NSS"), b"\xff#includes \"leaf\"")?;
        fs::write(global.join("leaf.nss"), b"int x;")?;
        let first = key(&roots, "script.nss", source)?;
        assert_ne!(first, key(&roots, "new.nss", source)?);
        assert_ne!(first, key(&roots, "script.nss", b"#include \"Outer\"\n")?);
        assert_ne!(
            first,
            key(&[global.clone(), local.clone()], "script.nss", source)?
        );
        fs::write(global.join("leaf.nss"), b"int y;")?;
        let second = key(&roots, "script.nss", source)?;
        assert_ne!(first, second);
        fs::write(local.join("Outer.nss"), b"int z;")?;
        assert_ne!(second, key(&roots, "script.nss", source)?);
        fs::write(local.join("Outer.nss"), b"#include \"lib\\decl.nss\"")?;
        let nested = key(&roots, "script.nss", source)?;
        fs::write(global.join("lib/decl.nss"), b"int z;")?;
        assert_ne!(nested, key(&roots, "script.nss", source)?);
        Ok(())
    }

    #[test]
    fn cache_rejects_corruption_relocation_and_divergent_writers() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let first = Entry::new(root.as_path(), "first".into())?;
        let other = Entry::new(root.as_path(), "second".into())?;
        assert!(first.load()?.is_none());
        first.store(b"abc")?;
        first.store(b"abc")?;
        assert!(first.store(b"def").is_err());
        assert_eq!(first.load()?.unwrap(), b"abc");
        fs::copy(&first.path, &other.path)?;
        assert!(other.load().is_err());
        fs::write(&first.path, b"truncated")?;
        assert!(first.load().is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn cache_rejects_symlink_aliases() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let entry = Entry::new(root.as_path(), "example".into())?;
        symlink(root.as_path(), &entry.path)?;
        assert!(entry.load().is_err());
        assert!(Entry::new(&entry.path.join("nested"), "second".into()).is_err());
        assert!(!root.join("nested").exists());
        Ok(())
    }

    #[test]
    fn frames_preserve_raw_payloads_and_fail_closed() -> Result<()> {
        let mut input = &b"OK 3\n\x00\xff\nERR 4\noops"[..];
        assert!(matches!(frame(&mut input)?,Response::Compiled(data) if data==b"\x00\xff\n"));
        assert!(matches!(frame(&mut input)?,Response::Error(msg) if msg=="oops"));
        for b in [
            &b"OK 2\nx"[..],
            b"OK 1000000000\n",
            b"BAD 1\nx",
            b"ERR 1\n\xff",
            b"OK 0",
        ] {
            assert!(frame(&mut &b[..]).is_err());
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn warm_session_and_cache_follow_game_table_and_binary_changes() -> Result<()> {
        use crate::compiler::{CompileConfig, OdynsscompBackend};
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let cache = root.join("cache");
        let exe = root.join("compiler");
        let table = root.join("nwscript.nss");
        let worker = r#"#!/bin/sh
printf x >> "$0.counter"
printf 'ODYNSSCOMP_SESSION_1\n'
while IFS= read -r request; do
    printf 'OK 15\nNCS V1.0B\000\000\000\017\040\000'
done
"#;
        fs::write(&exe, worker)?;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
        fs::write(&table, "// table")?;
        let mut backend = OdynsscompBackend::new(CompileConfig {
            compiler_bin: exe.clone(),
            nwscript: table.clone(),
            game: 1,
            include_dirs: vec![],
        });
        let run = |compiler: &OdynsscompBackend, src: &str| {
            compiler.compile(src, "probe", true, Some(&cache))
        };
        run(&backend, "abc")?;
        run(&backend, "xyz")?;
        run(&backend, "abc")?;
        assert_eq!(fs::read(root.join("compiler.counter"))?, b"x");
        assert_eq!(fs::read_dir(&cache)?.count(), 2);
        backend.config.game = 2;
        run(&backend, "abc")?;
        fs::write(table, "// other")?;
        run(&backend, "abc")?;
        fs::write(exe, format!("{worker}\n# revision 2\n"))?;
        run(&backend, "abc")?;
        assert_eq!(fs::read(root.join("compiler.counter"))?, b"xxxx");
        assert_eq!(fs::read_dir(&cache)?.count(), 5);
        Ok(())
    }

    #[test]
    #[ignore = "requires KQ_ODYNSSCOMP and KQ_TEST_NWSCRIPT"]
    fn smoke_real_compiler_reuse() -> Result<()> {
        use crate::compiler::{CompileConfig, OdynsscompBackend};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let cache = root.join("cache");
        let shared = root.join("shared");
        let sibling = root.join("sibling");
        fs::create_dir(&shared)?;
        fs::create_dir(&sibling)?;
        let backend = OdynsscompBackend::new(CompileConfig {
            compiler_bin: std::env::var("KQ_ODYNSSCOMP")?.into(),
            nwscript: std::env::var("KQ_TEST_NWSCRIPT")?.into(),
            include_dirs: vec![shared.clone()],
            game: 1,
        });
        let local = backend.with_source_dir(&sibling);
        fs::write(shared.join("decl.nss"), "const int VALUE = 1;")?;
        let source = "#include \"decl\"\nvoid main() {int n = VALUE;}";
        let expected = local.compile(source, "example", false, None)?.bytes;
        for (session, dir) in [(false, None), (true, None), (true, Some(cache.as_path()))] {
            let start = std::time::Instant::now();
            for _ in 0..100 {
                assert_eq!(
                    local.compile(source, "example", session, dir)?.bytes,
                    expected
                );
            }
            eprintln!(
                "100 requests, session={session} cache={} {:?}",
                dir.is_some(),
                start.elapsed()
            );
        }
        assert_eq!(fs::read_dir(&cache)?.count(), 1);
        let run = || local.compile(source, "example", true, Some(&cache));
        fs::write(sibling.join("decl.nss"), "const int VALUE = 2;")?;
        let changed = run()?.bytes;
        assert_ne!(changed, expected);
        assert_eq!(
            changed,
            local.compile(source, "example", false, None)?.bytes
        );
        fs::write(sibling.join("decl.nss"), "invalid")?;
        assert!(run().is_err());
        assert_eq!(fs::read_dir(&cache)?.count(), 2);
        fs::write(sibling.join("decl.nss"), "const int VALUE = 3;")?;
        assert_ne!(run()?.bytes, changed);
        assert_eq!(
            backend.compile(source, "example", true, None)?.bytes,
            expected
        );
        Ok(())
    }
}
