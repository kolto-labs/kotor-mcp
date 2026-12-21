//! Parallel batch reconstruction against a local compilation of each input NSS.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::compiler::{encode_nss_lossless, read_nss_lossless, CompilerBackend};
use crate::db::{IncludeDb, PreparedDb};
use crate::reconstruct::{
    reconstruct_prepared, ReconstructOptions, ReconstructReport, ReconstructStatus,
};

/// Aggregate metrics across a batch corpus reconstruction run.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CorpusSummary {
    /// Files found before applying the requested limit.
    pub discovered_files: usize,
    /// Files processed, including headers.
    pub total_files: usize,
    pub verified_exact: usize,
    pub unchanged_exact: usize,
    pub include_files: usize,
    pub baseline_compile_failed: usize,
    pub verification_failed: usize,
    /// Exact local comparisons / all selected non-headers, including failures.
    /// Zero if no scripts were selected for compilation.
    pub exact_bytecode_rate_pct: f64,
    pub scripts_with_includes_recovered: usize,
    pub total_includes_recovered: usize,
    pub total_globals_matched: usize,
    pub total_subs_matched: usize,
    pub total_identifiers_renamed: usize,
    pub total_lines_before: usize,
    pub total_lines_after: usize,
    pub pass_applied_counts: BTreeMap<String, usize>,
    pub pass_rolled_back_counts: BTreeMap<String, usize>,
    pub idempotency_checked: usize,
    pub idempotency_passed: usize,
}

/// Complete serializable corpus report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CorpusReport {
    pub root: String,
    pub game: u8,
    pub verification_target: String,
    pub summary: CorpusSummary,
    pub scripts: Vec<ReconstructReport>,
}

/// Recursively collect regular NSS files in sorted order without following links.
pub fn collect_nss_files(root: &Path) -> Result<Vec<PathBuf>> {
    ensure!(
        fs::symlink_metadata(root.components().collect::<PathBuf>())?.is_dir(),
        "expected a real directory: {}",
        root.display()
    );
    let mut out = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let mut entries = fs::read_dir(&dir)
            .with_context(|| format!("read directory {}", dir.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let ty = entry.file_type()?;
            ensure!(!ty.is_symlink(), "refusing symlink {}", path.display());
            if ty.is_dir() {
                if !entry.file_name().eq_ignore_ascii_case(".git") {
                    pending.push(path);
                }
            } else if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("nss"))
            {
                ensure!(ty.is_file(), "expected regular NSS file {}", path.display());
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn script_name(root: &Path, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root)?;
    let mut parts = Vec::new();
    for part in relative.components() {
        let s = part.as_os_str().to_str().context("non-UTF8 NSS path")?;
        // Never turn a literal backslash in a Unix filename into a separator.
        ensure!(
            matches!(part, Component::Normal(_)) && !s.contains(['\\', ':']),
            "unsafe NSS path {}",
            path.display()
        );
        parts.push(s);
    }
    Ok(parts.join("/"))
}

// Resolve the existing directory prefix before comparing paths. Never create
// directories while checking for input/output overlap or symlink aliases.
fn output_root(input: &Path, output: &Path) -> Result<PathBuf> {
    ensure!(!output.as_os_str().is_empty(), "empty output directory");
    let path: PathBuf = std::path::absolute(output)?.components().collect();
    let mut root = PathBuf::new();
    for dir in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                ensure!(
                    meta.is_dir(),
                    "expected a real directory: {}",
                    dir.display()
                );
                root = dir.canonicalize()?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                root.push(dir.file_name().context("invalid output path component")?);
            }
            Err(e) => return Err(e).with_context(|| format!("inspect {}", dir.display())),
        }
    }
    let input = input.canonicalize()?;
    ensure!(
        !root.starts_with(&input) && !input.starts_with(&root),
        "output directory must be separate from the input corpus"
    );
    Ok(root)
}

/// Preflight the entire sparse output tree. Only identical existing files are
/// reusable. A failed write can be resumed without replacing any existing file.
fn publish(root: &Path, reports: &[ReconstructReport]) -> Result<()> {
    let mut pending = BTreeMap::new();
    for r in reports
        .iter()
        .filter(|r| r.status == ReconstructStatus::VerifiedExact)
    {
        ensure!(r.exact_bytecode_match, "unverified output for {}", r.name);
        let source = r
            .reconstructed_source
            .as_deref()
            .context("missing verified source")?;
        let bytes = encode_nss_lossless(source).with_context(|| format!("encode {}", r.name))?;
        pending.insert(root.join(&r.name), bytes);
    }
    if root.try_exists()? {
        for path in collect_nss_files(root)? {
            let bytes = pending
                .remove(&path)
                .with_context(|| format!("unexpected NSS output {}", path.display()))?;
            ensure!(
                fs::read(&path)? == bytes,
                "conflicting output {}",
                path.display()
            );
        }
    }
    // Check all directory conflicts before publishing the first file.
    fs::create_dir_all(root)?;
    for path in pending.keys() {
        ensure!(!path.try_exists()?, "conflicting output {}", path.display());
        fs::create_dir_all(path.parent().context("missing output parent")?)
            .with_context(|| format!("prepare output {}", path.display()))?;
    }
    for (path, bytes) in pending {
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().context("missing output parent")?)?;
        temp.write_all(&bytes)?;
        temp.persist_noclobber(&path)
            .with_context(|| format!("publish {}", path.display()))?;
    }
    Ok(())
}

/// Reconstruct selected NSS files and compare against each input's locally
/// compiled NCS. This establishes no equivalence to retail game resources.
///
/// When requested, recheck the first N changed scripts in sorted path order,
/// using the original sibling include path on both runs. If any check fails,
/// report it and publish no scripts. A successful run emits only changed,
/// verified scripts and never updates the input corpus.
#[allow(clippy::too_many_arguments)]
pub fn run_corpus(
    corpus_root: &Path,
    game: u8,
    db: &IncludeDb,
    compiler: &dyn CompilerBackend,
    opts: &ReconstructOptions,
    out_dir: Option<&Path>,
    check_idempotency_limit: usize,
    limit_files: Option<usize>,
) -> Result<CorpusReport> {
    ensure!(matches!(game, 1 | 2), "expected game 1 or 2");
    ensure!(
        db.game == game || (db.game == 0 && db.includes.is_empty()),
        "include database game mismatch"
    );
    ensure!(limit_files != Some(0), "file limit must be positive");
    let root = corpus_root.to_str().context("non-UTF8 corpus root")?;
    let output = out_dir.map(|p| output_root(corpus_root, p)).transpose()?;
    let mut files = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for path in collect_nss_files(corpus_root)? {
        let name = script_name(corpus_root, &path)?;
        ensure!(seen.insert(name.to_lowercase()), "case collision at {name}");
        files.insert(name, path);
    }
    let discovered_files = files.len();
    ensure!(discovered_files > 0, "no NSS files found under {root}");
    let files: Vec<_> = files
        .into_iter()
        .take(limit_files.unwrap_or(discovered_files))
        .collect();
    let prepared = PreparedDb::new(db);
    let reconstruct = |name: &str, path: &Path, source: &str| {
        let local = path.parent().and_then(|dir| compiler.with_source_dir(dir));
        reconstruct_prepared(
            name,
            source,
            &prepared,
            local.as_deref().unwrap_or(compiler),
            opts,
            None,
        )
    };

    // Indexed parallel collection preserves input order. Resolve I/O errors
    // serially to always report the first failing path, regardless of scheduling.
    let results: Vec<Result<_>> = files
        .par_iter()
        .map(|(name, path)| {
            let source = read_nss_lossless(path)?;
            Ok(reconstruct(name, path, &source))
        })
        .collect();
    let mut scripts = results.into_iter().collect::<Result<Vec<_>>>()?;
    let mut summary = CorpusSummary {
        discovered_files,
        total_files: scripts.len(),
        ..Default::default()
    };
    // Select before parallelizing so the checked sample is independent of scheduling.
    let sample: Vec<_> = scripts
        .iter_mut()
        .zip(&files)
        .filter(|(r, _)| r.status == ReconstructStatus::VerifiedExact)
        .take(check_idempotency_limit)
        .collect();
    summary.idempotency_checked = sample.len();
    let checks: Vec<Result<bool>> = sample
        .into_par_iter()
        .map(|(r, (_, path))| {
            let source = r
                .reconstructed_source
                .as_deref()
                .context("missing verified source")?;
            let second = reconstruct(&r.name, path, source);
            if second.status == ReconstructStatus::UnchangedExact
                && second.reconstructed_source.is_none()
                && second.exact_bytecode_match
                && second.baseline_sha256 == r.reconstructed_sha256
            {
                Ok(true)
            } else {
                r.diagnostics.push(format!(
                    "idempotency failed ({:?}, second baseline {:?}): {}",
                    second.status,
                    second.baseline_sha256,
                    second.diagnostics.join(" | ")
                ));
                Ok(false)
            }
        })
        .collect();
    for result in checks {
        summary.idempotency_passed += usize::from(result?);
    }
    if let Some(dir) = output {
        if summary.idempotency_checked == summary.idempotency_passed {
            publish(&dir, &scripts)?;
        }
    }
    for r in &mut scripts {
        r.reconstructed_source = None;
        summary.total_lines_before += r.original_lines;
        summary.total_lines_after += r.reconstructed_lines;
        match r.status {
            ReconstructStatus::VerifiedExact => summary.verified_exact += 1,
            ReconstructStatus::UnchangedExact => summary.unchanged_exact += 1,
            ReconstructStatus::IncludeFile => summary.include_files += 1,
            ReconstructStatus::BaselineCompileFailed => summary.baseline_compile_failed += 1,
            ReconstructStatus::VerificationFailed => summary.verification_failed += 1,
        }
        if !r.includes_recovered.is_empty() {
            summary.scripts_with_includes_recovered += 1;
            summary.total_includes_recovered += r.includes_recovered.len();
        }
        summary.total_globals_matched += r.globals_matched;
        summary.total_subs_matched += r.subs_matched.len();
        summary.total_identifiers_renamed += r.identifiers_renamed;
        for p in &r.passes_applied {
            *summary.pass_applied_counts.entry(p.clone()).or_insert(0) += 1;
        }
        for p in &r.passes_rolled_back {
            *summary
                .pass_rolled_back_counts
                .entry(p.clone())
                .or_insert(0) += 1;
        }
    }
    let attempted = summary.total_files - summary.include_files;
    if attempted > 0 {
        let exact = summary.verified_exact + summary.unchanged_exact;
        summary.exact_bytecode_rate_pct = 100.0 * exact as f64 / attempted as f64;
    }
    Ok(CorpusReport {
        root: root.into(),
        game,
        verification_target: "compiled_input_nss".into(),
        summary,
        scripts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::{sha256_hex, CompiledNcs};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Deliberately mix raw non-UTF8 and valid UTF-8 sequences. Re-encoding
    // either into different bytes would publish a source we hadn't verified.
    const CHANGED: &[u8] =
        b"// \xe9 \xc3\xa9\nvoid main() { int int1 = GetIsPC(OBJECT_SELF) == 1; }\n";

    #[derive(Default)]
    struct Mock {
        parent: Option<PathBuf>,
        fail_second: bool,
        runs: AtomicUsize,
    }

    impl CompilerBackend for Mock {
        fn with_source_dir(&self, dir: &Path) -> Option<Box<dyn CompilerBackend>> {
            let second = self.runs.fetch_add(1, Ordering::Relaxed) > 0;
            Some(Box::new(Self {
                parent: Some(dir.into()),
                fail_second: self.fail_second && second,
                ..Self::default()
            }))
        }

        fn compile_source(&self, _source: &str, name: &str) -> Result<CompiledNcs> {
            let parent = self.parent.as_ref().expect("missing sibling lookup");
            assert!(parent.join(Path::new(name).file_name().unwrap()).is_file());
            ensure!(!self.fail_second, "second pass unavailable");
            ensure!(name != "broken.nss", "missing dependency");
            // JSR to empty main, RETN, RETN
            let mut bytes = b"NCS V1.0B\0\0\0\x17\x1e\0\0\0\0\x08\x20\0\x20\0".to_vec();
            if name == "invalid.nss" {
                bytes.truncate(4);
            }
            Ok(CompiledNcs {
                sha256: sha256_hex(&bytes),
                bytes,
            })
        }
    }

    fn batch(
        input: &Path,
        output: Option<&Path>,
        backend: &Mock,
        limit: Option<usize>,
    ) -> Result<CorpusReport> {
        let options = ReconstructOptions {
            recover_includes: false,
            infer_identifiers: false,
            cleanup_syntax: false,
            ..Default::default()
        };
        run_corpus(
            input,
            1,
            &IncludeDb::default(),
            backend,
            &options,
            output,
            1,
            limit,
        )
    }

    #[test]
    fn stable_sorted_sparse_output_and_failure_accounting() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let input = root.join("corpus");
        let output = root.join("nested/output");
        fs::create_dir_all(input.join("area"))?;
        fs::create_dir_all(input.join(".git"))?;
        fs::write(input.join("area/sub.NSS"), CHANGED)?;
        fs::write(input.join("area/lib.nss"), "void func() {}")?;
        for file in ["good.nss", "broken.nss", "invalid.nss", ".git/ignore.nss"] {
            fs::write(input.join(file), "void main() {}")?;
        }
        let backend = Mock::default();
        let first = batch(&input, Some(&output), &backend, None)?;
        let s = &first.summary;
        assert_eq!(first.verification_target, "compiled_input_nss");
        assert_eq!((s.discovered_files, s.total_files), (5, 5));
        assert_eq!(
            (s.verified_exact, s.unchanged_exact, s.include_files),
            (1, 1, 1)
        );
        assert_eq!((s.baseline_compile_failed, s.verification_failed), (1, 1));
        assert_eq!(s.exact_bytecode_rate_pct, 50.0);
        assert_eq!((s.idempotency_checked, s.idempotency_passed), (1, 1));
        assert_eq!(first.scripts[1].name, "area/sub.NSS");
        assert!(first
            .scripts
            .iter()
            .all(|r| r.reconstructed_source.is_none()));
        let path = output.join("area/sub.NSS");
        assert_eq!(collect_nss_files(&output)?, vec![path.clone()]);
        assert!(fs::read(&path)?.starts_with(b"// \xe9 \xc3\xa9"));
        assert!(read_nss_lossless(&path)?.contains("== TRUE"));
        assert_eq!(fs::read(input.join("area/sub.NSS"))?, CHANGED);
        let repeat = batch(&input, Some(&output), &backend, None)?;
        assert_eq!(serde_json::to_vec(&first)?, serde_json::to_vec(&repeat)?);
        let limited = batch(&input, None, &backend, Some(1))?;
        assert_eq!(
            (
                limited.summary.discovered_files,
                limited.summary.total_files
            ),
            (5, 1)
        );
        assert_eq!(limited.scripts[0].name, "area/lib.nss");
        assert_eq!(limited.summary.exact_bytecode_rate_pct, 0.0);
        Ok(())
    }

    #[test]
    fn idempotency_failure_has_evidence_and_prevents_writes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let input = root.join("input");
        let output = root.join("output");
        fs::create_dir(&input)?;
        fs::write(input.join("test.nss"), CHANGED)?;
        let compiler = Mock {
            fail_second: true,
            ..Default::default()
        };
        let report = batch(&input, Some(&output), &compiler, None)?;
        assert_eq!(report.summary.idempotency_checked, 1);
        assert_eq!(report.summary.idempotency_passed, 0);
        assert!(report.scripts[0]
            .diagnostics
            .iter()
            .any(|d| d.contains("idempotency failed") && d.contains("second pass unavailable")));
        assert!(!output.exists());
        Ok(())
    }

    #[test]
    fn no_overlapping_output_or_stale_overwrites() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let input = root.join("input");
        let output = root.join("output");
        fs::create_dir(&input)?;
        fs::create_dir(&output)?;
        let backend = Mock::default();
        fs::write(input.join("a.nss"), CHANGED)?;
        fs::write(input.join("z.nss"), CHANGED)?;
        for path in [&input, &input.join("out"), root.as_path()] {
            assert!(batch(&input, Some(path), &backend, None).is_err());
        }
        assert!(!input.join("out").exists());
        for file in ["stale.nss", "z.nss"] {
            let path = output.join(file);
            fs::write(&path, "keep")?;
            assert!(batch(&input, Some(&output), &backend, None).is_err());
            assert!(!output.join("a.nss").exists());
            assert_eq!(fs::read(&path)?, b"keep");
            fs::remove_file(path)?;
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_and_nonportable_names() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let input = root.join("input");
        let output = root.join("output");
        fs::create_dir_all(input.join("area"))?;
        fs::create_dir(&output)?;
        fs::write(input.join("area/a.nss"), CHANGED)?;
        let backend = Mock::default();
        symlink(&input, input.join("cycle"))?;
        assert!(collect_nss_files(&input).is_err());
        fs::remove_file(input.join("cycle"))?;
        symlink(&input, output.join("area"))?;
        assert!(collect_nss_files(&output.join("area/")).is_err());
        assert!(output_root(&input, &output.join("area/")).is_err());
        assert!(batch(&input, Some(&output), &backend, None).is_err());
        assert!(batch(&input, Some(&output.join("area/out")), &backend, None).is_err());
        assert!(!input.join("a.nss").exists());
        fs::write(input.join("area/A.nss"), CHANGED)?;
        if fs::read_dir(input.join("area"))?.count() == 2 {
            assert!(batch(&input, None, &backend, Some(1)).is_err());
            fs::remove_file(input.join("area/A.nss"))?;
        }
        fs::write(input.join(r"..\escape.nss"), CHANGED)?;
        assert!(batch(&input, None, &backend, None).is_err());
        Ok(())
    }
}
