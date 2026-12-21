//! `kq reconstruct`: deterministic, bytecode-verified NWScript source reconstruction.

use crate::exit;
use anyhow::ensure;
use kq_reconstruct::{CompilerBackend, ReconstructStatus};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args as ClapArgs;
use kotor_ncs::{ActionTable, Game};
use kq_reconstruct::{
    read_nss_lossless, reconstruct_ncs, reconstruct_nss, run_corpus, CompileConfig, IncludeDb,
    OdynsscompBackend, ReconstructOptions,
};

use crate::Ctx;

#[derive(ClapArgs, Debug)]
pub struct Args {
    /// Path to a single `.nss`/`.ncs` file or a corpus directory of `.nss` files.
    pub target: PathBuf,

    /// Target game (`1`/`k1` or `2`/`k2`).
    #[arg(long)]
    pub game: String,

    /// Include directory to index and pass to `odynsscomp` (repeatable).
    #[arg(long = "include-dir")]
    pub include_dirs: Vec<PathBuf>,

    /// Optional path to save/load the compiled `IncludeDb` JSON cache.
    #[arg(long = "db-cache")]
    pub db_cache: Option<PathBuf>,

    /// Explicit path to the `odynsscomp` binary (defaults to `KQ_ODYNSSCOMP` or `odynsscomp`).
    #[arg(long)]
    pub compiler: Option<PathBuf>,

    /// Optional authoritative vanilla `.ncs` binary to verify single-file reconstruction against.
    #[arg(long = "authoritative-ncs")]
    pub authoritative_ncs: Option<PathBuf>,

    /// Check an alternative NSS (including a corpus-derived candidate) against this input.
    #[arg(long)]
    pub candidate: Option<PathBuf>,

    /// Emit a unified source diff for one NSS input.
    #[arg(long)]
    pub diff: bool,

    /// Optional output directory for reconstructed `.nss` files (batch corpus mode).
    #[arg(long = "out-dir")]
    pub out_dir: Option<PathBuf>,

    /// Optional new JSON file for the full single-file or batch report.
    #[arg(long = "report-out")]
    pub report_out: Option<PathBuf>,

    /// Verify idempotency on the first N reconstructed scripts in batch mode.
    #[arg(long = "check-idempotency", default_value_t = 0)]
    pub check_idempotency: usize,

    /// Optional maximum number of scripts to process in batch mode.
    #[arg(long)]
    pub limit: Option<usize>,

    /// Disable `#include` / global / subroutine recovery pass.
    #[arg(long = "no-includes")]
    pub no_includes: bool,

    /// Disable symbolic constant recovery pass.
    #[arg(long = "no-constants")]
    pub no_constants: bool,

    /// Disable DeNCS syntax cleanup pass.
    #[arg(long = "no-syntax")]
    pub no_syntax: bool,

    /// Disable BioWare Hungarian-notation identifier inference pass.
    #[arg(long = "no-identifiers")]
    pub no_identifiers: bool,
}

fn parse_game(s: &str) -> Result<u8> {
    match s.to_ascii_lowercase().as_str() {
        "1" | "k1" | "kotor" | "kotor1" => Ok(1),
        "2" | "k2" | "tsl" | "kotor2" => Ok(2),
        other => bail!("unknown game `{other}` (expected 1/k1 or 2/k2)"),
    }
}

// Never overwrite inputs or a different previous report, including via symlinks.
fn save_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure!(!path.is_symlink(), "refusing symlink {}", path.display());
    if path.exists() {
        ensure!(
            std::fs::read(path)? == bytes,
            "different file already exists at {}",
            path.display()
        );
        return Ok(());
    }
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&bytes)?;
    tmp.persist_noclobber(path)?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Cache {
    key: String,
    database: IncludeDb,
}

fn database(args: &Args, backend: &OdynsscompBackend) -> Result<IncludeDb> {
    let cfg = &backend.config;
    if args.no_includes || args.include_dirs.is_empty() {
        ensure!(
            args.db_cache.is_none(),
            "--db-cache requires enabled includes and --include-dir"
        );
        return Ok(IncludeDb::default());
    }
    let build = || IncludeDb::build_dirs(cfg.game, &args.include_dirs, backend);
    let Some(path) = &args.db_cache else {
        return build();
    };
    let key = format!("3:{}", cfg.fingerprint()?);
    if path.exists() {
        let cache: Cache = serde_json::from_slice(&std::fs::read(path)?)?;
        ensure!(
            cache.key == key && cache.database.game == cfg.game,
            "stale include cache, use a fresh --db-cache path"
        );
        return Ok(cache.database);
    }
    let cache = Cache {
        key,
        database: build()?,
    };
    save_json(path, &cache)?;
    Ok(cache.database)
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let game_num = parse_game(&args.game)?;
    let ncs_game = if game_num == 2 { Game::K2 } else { Game::K1 };
    let nwscript = ctx
        .nwscript
        .clone()
        .context("--nwscript <FILE> is required for `kq reconstruct`")?;

    let config = CompileConfig {
        compiler_bin: CompileConfig::resolve_compiler(args.compiler.clone()),
        game: game_num,
        nwscript: nwscript.clone(),
        include_dirs: args.include_dirs.clone(),
    };
    let compiler = OdynsscompBackend::new(config);

    let batch = args.target.is_dir();
    let ext = if batch {
        ""
    } else {
        ensure!(
            args.target.is_file(),
            "expected an NSS, NCS or source directory"
        );
        let mut magic = [0; 4];
        let mut file = std::fs::File::open(&args.target)?;
        if file.read(&mut magic)? == magic.len() && kotor_ncs::sniff(&magic) {
            "ncs"
        } else {
            ensure!(
                args.target
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("nss")),
                "expected NSS source or NCS bytecode"
            );
            "nss"
        }
    };

    ensure!(
        nwscript.is_file(),
        "cannot read routine table {}",
        nwscript.display()
    );
    ensure!(
        args.authoritative_ncs.is_none() || (!batch && ext == "nss"),
        "--authoritative-ncs requires one NSS input"
    );
    ensure!(
        args.candidate.is_none() || !batch,
        "--candidate requires one input file"
    );
    ensure!(
        !args.diff || (!batch && ext == "nss"),
        "--diff requires one NSS input"
    );
    ensure!(
        batch || (args.limit.is_none() && args.out_dir.is_none() && args.check_idempotency == 0),
        "--limit, --out-dir and --check-idempotency require a directory"
    );
    ensure!(args.limit != Some(0), "--limit must be positive");
    for path in [&args.report_out, &args.db_cache].into_iter().flatten() {
        ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json")),
            "reports and caches require a .json destination"
        );
    }
    ensure!(
        args.report_out.is_none() || args.report_out != args.db_cache,
        "cache and report need separate files"
    );
    let db = database(&args, &compiler)?;
    let index = serde_json::json!({
        "headers": db.includes.len(),
        "functions": db.includes.values().map(|h| h.functions.len()).sum::<usize>(),
        "diagnostics": &db.diagnostics
    });
    let opts = ReconstructOptions {
        recover_includes: !args.no_includes,
        recover_constants: !args.no_constants,
        cleanup_syntax: !args.no_syntax,
        infer_identifiers: !args.no_identifiers,
        normalize_formatting: true,
        crlf: true,
    };

    if args.target.is_dir() {
        let report = run_corpus(
            &args.target,
            game_num,
            &db,
            &compiler,
            &opts,
            args.out_dir.as_deref(),
            args.check_idempotency,
            args.limit,
        )?;
        if let Some(report_path) = &args.report_out {
            let mut full = serde_json::to_value(&report)?;
            full["include_index"] = index.clone();
            full["global_sequences"] = kq_reconstruct::sequences::layout_evidence(
                report
                    .scripts
                    .iter()
                    .filter(|s| s.exact_bytecode_match)
                    .map(|s| (s.name.as_str(), s.layout.as_slice())),
            );
            save_json(report_path, &full)?;
        }
        let s = &report.summary;
        if ctx.out.json {
            let mut summary = serde_json::to_value(s)?;
            summary["include_index"] = index;
            summary["reference"] = "local_build".into();
            ctx.out.json_value(&summary)?;
        } else {
            println!("{} selected, {} changed and verified, {} unchanged and verified, {} headers, {} compilation errors, {} verification failures",
                     s.total_files, s.verified_exact, s.unchanged_exact, s.include_files, s.baseline_compile_failed, s.verification_failed);
        }
        return Ok(
            if s.verification_failed > 0 || s.idempotency_checked != s.idempotency_passed {
                exit::DIFFER
            } else if s.baseline_compile_failed > 0 {
                exit::FAILURE
            } else {
                exit::OK
            },
        );
    }

    let name = args
        .target
        .file_name()
        .and_then(|s| s.to_str())
        .context("invalid filename")?;
    let source_compiler = compiler.with_source_dir(
        args.target
            .canonicalize()?
            .parent()
            .context("missing parent")?,
    );
    let source = (ext == "nss")
        .then(|| read_nss_lossless(&args.target))
        .transpose()?;
    let auth = args
        .authoritative_ncs
        .as_ref()
        .map(std::fs::read)
        .transpose()?;
    let reference = if ext == "ncs" {
        "input_ncs"
    } else if auth.is_some() {
        "supplied_ncs"
    } else {
        "local_build"
    };
    let report = if let Some(path) = &args.candidate {
        ensure!(
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("nss")),
            "candidate must be an NSS file"
        );
        let target = match (&source, auth) {
            (_, Some(bytes)) => bytes,
            (Some(src), None) => source_compiler.compile_source(src, name)?.bytes,
            (None, None) => std::fs::read(&args.target)?,
        };
        let candidate = read_nss_lossless(path)?;
        let backend = compiler.with_source_dir(
            path.canonicalize()?
                .parent()
                .context("missing candidate parent")?,
        );
        let built = backend.compile_source(&candidate, name)?;
        if built.bytes != target {
            use kq_ncs::compare::Artifact;
            let offset = kq_reconstruct::first_diff_offset(&target, &built.bytes);
            let code = Artifact::new(&target)
                .zip(Artifact::new(&built.bytes))
                .and_then(|(a, b)| a.compare(&b).first_code_difference);
            let result = serde_json::json!({
                "name":name, "reference":reference, "status":"verification_failed",
                "exact_bytecode_match":false, "first_difference":offset,
                "first_code_difference":code, "baseline_bytes":target.len(),
                "candidate_bytes":built.bytes.len(), "baseline_sha256":kq_reconstruct::sha256_hex(&target),
                "reconstructed_sha256":kq_reconstruct::sha256_hex(&built.bytes),
                "diagnostics":["candidate compilation differs from reference"]
            });
            if let Some(path) = &args.report_out {
                save_json(path, &result)?;
            }
            if ctx.out.json {
                ctx.out.json_value(&result)?;
            } else {
                eprintln!(
                    "candidate differs at byte {} ({} reference bytes, {} candidate bytes)",
                    code.or(offset).unwrap_or_default(),
                    target.len(),
                    built.bytes.len()
                );
            }
            return Ok(exit::DIFFER);
        }
        let mut r = reconstruct_nss(name, &candidate, &db, &backend, &opts, Some(&target));
        if r.exact_bytecode_match {
            r.reconstructed_source.get_or_insert(candidate);
            if r.reconstructed_source.as_ref() != source.as_ref() {
                r.passes_applied.insert(0, "verified_candidate".into());
                r.status = ReconstructStatus::VerifiedExact;
            }
            if let Some(src) = &source {
                r.original_lines = src.lines().count();
            }
        }
        r
    } else if let Some(src) = &source {
        reconstruct_nss(name, src, &db, &source_compiler, &opts, auth.as_deref())
    } else {
        let bytes = std::fs::read(&args.target)?;
        let actions = ActionTable::from_nwscript(&read_nss_lossless(&nwscript)?);
        reconstruct_ncs(
            name,
            &bytes,
            ncs_game,
            &actions,
            &db,
            &source_compiler,
            &opts,
        )?
    };
    let mut json = serde_json::to_value(&report)?;
    json["reference"] = reference.into();
    json["include_index"] = index;
    if args.diff {
        let before = source.as_deref().context("missing source for diff")?;
        let after = report.reconstructed_source.as_deref().unwrap_or(before);
        json["diff"] = similar::TextDiff::from_lines(before, after)
            .unified_diff()
            .header(&format!("a/{name}"), &format!("b/{name}"))
            .to_string()
            .into();
    }
    if let Some(path) = &args.report_out {
        save_json(path, &json)?;
    }
    if ctx.out.json {
        ctx.out.json_value(&json)?;
    } else if report.exact_bytecode_match {
        if args.diff {
            print!("{}", json["diff"].as_str().unwrap_or_default());
        } else if let Some(src) = report.reconstructed_source.as_ref().or(source.as_ref()) {
            std::io::stdout().write_all(&kq_reconstruct::compiler::encode_nss_lossless(src)?)?;
        }
    } else {
        eprintln!(
            "{}: {:?} {}",
            name,
            report.status,
            report.diagnostics.join(", ")
        );
    }
    Ok(match report.status {
        ReconstructStatus::BaselineCompileFailed => exit::FAILURE,
        ReconstructStatus::VerificationFailed => exit::DIFFER,
        ReconstructStatus::IncludeFile => exit::NO_MATCH,
        _ if !report.exact_bytecode_match => exit::DIFFER,
        _ => exit::OK,
    })
}
