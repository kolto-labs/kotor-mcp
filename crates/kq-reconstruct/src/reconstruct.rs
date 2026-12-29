//! Deterministic, bytecode-verified NWScript source reconstruction pipeline.
//!
//! Each pass transforms the source deterministically and immediately compiles
//! the result via `CompilerBackend`, comparing complete NCS bytes. Hashes are
//! derived from those bytes for reporting. Any pass that alters
//! even a single byte of compiled NCS is automatically rolled back and logged.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use kotor_ncs::{fingerprint_ncs, ProgramFingerprint};
use kotor_ncs::{ActionTable, Arg, Game, Ncs};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::compiler::{
    ensure_ncs_valid, first_diff_offset, sha256_hex, summarize_error, CompilerBackend,
};
use crate::db::{IncludeDb, PreparedDb, SerGlobalSlot};
use crate::prefix::PrefixResult;
use crate::sequences::canonical_sequence;

/// Options controlling the reconstruction passes.
#[derive(Clone, Debug)]
pub struct ReconstructOptions {
    pub recover_includes: bool,
    pub recover_constants: bool,
    pub cleanup_syntax: bool,
    pub infer_identifiers: bool,
    pub normalize_formatting: bool,
    pub crlf: bool,
}

impl Default for ReconstructOptions {
    fn default() -> Self {
        Self {
            recover_includes: true,
            recover_constants: true,
            cleanup_syntax: true,
            infer_identifiers: true,
            normalize_formatting: true,
            crlf: true,
        }
    }
}

/// High-level outcome of reconstructing one script.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconstructStatus {
    /// Reconstructed with 100% exact byte-for-byte NCS equivalence.
    VerifiedExact,
    /// Unchanged source reproduced the comparison target. This does not establish authorship.
    UnchangedExact,
    /// Include library (no `main` or `StartingConditional` entry point).
    IncludeFile,
    /// Input script failed to compile with baseline compiler (e.g. broken vanilla script or missing include).
    BaselineCompileFailed,
    /// Invalid reference, or the returned source could not reproduce the target bytes.
    VerificationFailed,
}

/// Record of one matched inlined `subN` function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedSub {
    pub decompiled_name: String,
    pub recovered_name: String,
    pub include: String,
    pub match_kind: String,
}

/// Complete, auditable report for one reconstructed script.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReconstructReport {
    pub name: String,
    pub status: ReconstructStatus,
    pub baseline_sha256: Option<String>,
    pub reconstructed_sha256: Option<String>,
    pub exact_bytecode_match: bool,
    pub baseline_bytes: usize,
    pub original_lines: usize,
    pub reconstructed_lines: usize,
    pub includes_recovered: Vec<String>,
    pub globals_matched: usize,
    pub globals_total: usize,
    #[serde(skip)]
    pub layout: Vec<SerGlobalSlot>,
    pub subs_matched: Vec<MatchedSub>,
    pub subs_total: usize,
    pub identifiers_renamed: usize,
    pub passes_applied: Vec<String>,
    pub passes_rolled_back: Vec<String>,
    pub diagnostics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconstructed_source: Option<String>,
}

/// Reconstruct an `.nss` source file deterministically with byte-for-byte NCS
/// verification against its baseline compiled output (or an external authoritative
/// vanilla `.ncs` if `authoritative_ncs` is provided).
pub fn reconstruct_nss(
    name: &str,
    source: &str,
    db: &IncludeDb,
    compiler: &dyn CompilerBackend,
    opts: &ReconstructOptions,
    authoritative_ncs: Option<&[u8]>,
) -> ReconstructReport {
    reconstruct_prepared(
        name,
        source,
        &PreparedDb::new(db),
        compiler,
        opts,
        authoritative_ncs,
    )
}

pub(crate) fn reconstruct_prepared(
    name: &str,
    source: &str,
    prepared: &PreparedDb<'_>,
    compiler: &dyn CompilerBackend,
    opts: &ReconstructOptions,
    authoritative_ncs: Option<&[u8]>,
) -> ReconstructReport {
    let db = prepared.db;
    let original_lines = source.lines().count();

    let mut report = ReconstructReport {
        name: name.to_string(),
        status: ReconstructStatus::VerificationFailed,
        baseline_sha256: None,
        reconstructed_sha256: None,
        exact_bytecode_match: false,
        baseline_bytes: 0,
        original_lines,
        reconstructed_lines: original_lines,
        includes_recovered: Vec::new(),
        globals_matched: 0,
        globals_total: 0,
        layout: Vec::new(),
        subs_matched: Vec::new(),
        subs_total: 0,
        identifiers_renamed: 0,
        passes_applied: Vec::new(),
        passes_rolled_back: Vec::new(),
        diagnostics: Vec::new(),
        reconstructed_source: None,
    };
    let entry_re =
        Regex::new(r"\b(void\s+main|int\s+StartingConditional)\s*\([^)]*\)\s*\{").unwrap();
    if authoritative_ncs.is_none() && !entry_re.is_match(&code_view(source)) {
        report.status = ReconstructStatus::IncludeFile;
        return report;
    }

    let baseline_bytes = if let Some(auth) = authoritative_ncs {
        report
            .diagnostics
            .push("comparison target: supplied NCS".into());
        auth.to_vec()
    } else {
        report
            .diagnostics
            .push("comparison target: local compilation of input NSS".into());
        match compiler.compile_source(source, name) {
            Ok(compiled) => compiled.bytes,
            Err(err) => {
                report.status = ReconstructStatus::BaselineCompileFailed;
                report.diagnostics.push(summarize_error(&err));
                return report;
            }
        }
    };
    report.baseline_sha256 = Some(sha256_hex(&baseline_bytes));
    report.baseline_bytes = baseline_bytes.len();
    let ncs = match ensure_ncs_valid(&baseline_bytes) {
        Ok(ncs) => ncs,
        Err(err) => {
            report.diagnostics.push(err.to_string());
            return report;
        }
    };

    let prog_fp = match fingerprint_ncs(&ncs) {
        Ok(fp) => Some(fp),
        Err(err) => {
            report
                .diagnostics
                .push(format!("structural fingerprint unavailable: {err:?}"));
            None
        }
    };
    let globals_total = prog_fp.as_ref().map(|p| p.globals.len()).unwrap_or(0);
    let subs_total = prog_fp.as_ref().map(|p| p.subs.len()).unwrap_or(0);

    let mut current = source.to_owned();
    let mut includes_recovered = Vec::new();
    let mut globals_matched = 0usize;
    let mut subs_matched = Vec::new();
    let mut identifiers_renamed = 0usize;
    let mut passes_applied = Vec::new();
    let mut passes_rolled_back = Vec::new();
    let mut diagnostics = std::mem::take(&mut report.diagnostics);

    // Only touch scripts that look decompiled (never mangle authentic BioWare scripts
    // that already have `//::` headers or existing `#include` without DeNCS artifacts).
    let has_dencs_markers = is_decompiled_candidate(&current);

    // Helper: verify candidate source against exact baseline NCS bytes.
    let verify = |cand: &str| -> std::result::Result<(), String> {
        match compiler.compile_source(cand, name) {
            Ok(compiled) => {
                if compiled.bytes == baseline_bytes {
                    Ok(())
                } else {
                    let off = first_diff_offset(&baseline_bytes, &compiled.bytes).unwrap_or(0);
                    Err(format!(
                        "bytecode mismatch at offset 0x{off:x} (baseline {}B vs candidate {}B)",
                        baseline_bytes.len(),
                        compiled.bytes.len()
                    ))
                }
            }
            Err(err) => Err(format!("compile error: {}", summarize_error(&err))),
        }
    };

    // Every successful round adds the initial imports or removes at least
    // one generated helper. Iterate so a second invocation has no easy edits.
    if opts.recover_includes && has_dencs_markers && !db.includes.is_empty() {
        if let Some(fp) = &prog_fp {
            loop {
                let helpers = if fp.subs.is_empty() {
                    BTreeMap::new()
                } else {
                    identify_helpers(&current, name, compiler, &ncs, &baseline_bytes)
                        .unwrap_or_else(|| {
                            diagnostics
                                .push("helper alignment not proven; keeping inline bodies".into());
                            BTreeMap::new()
                        })
                };
                let mut accepted = false;
                for (pass, index) in [
                    ("recover_includes", Some(&helpers)),
                    ("recover_globals", None),
                ] {
                    if index.is_none() && (fp.globals.is_empty() || helpers.is_empty()) {
                        break;
                    }
                    let Some(p1) =
                        pass_recover_includes(&current, fp, prepared, index, &mut diagnostics)
                    else {
                        continue;
                    };
                    if p1.source == current {
                        break;
                    }
                    match verify(&p1.source) {
                        Ok(()) => {
                            current = p1.source;
                            includes_recovered.extend(p1.includes);
                            globals_matched += p1.globals_matched;
                            subs_matched.extend(p1.subs_matched);
                            passes_applied.push(pass.into());
                            accepted = true;
                            break;
                        }
                        Err(reason) => {
                            passes_rolled_back.push(pass.into());
                            diagnostics.push(format!("{pass} rolled back: {reason}"));
                            if p1.subs_matched.is_empty() {
                                break;
                            }
                        }
                    }
                }
                if !accepted {
                    break;
                }
            }
        }
    }

    // Pass 2: Restore boolean constants
    if opts.recover_constants && has_dencs_markers {
        if let Some(cand) = pass_recover_constants(&current) {
            match verify(&cand) {
                Ok(()) => {
                    current = cand;
                    passes_applied.push("recover_constants".into());
                }
                Err(reason) => {
                    passes_rolled_back.push("recover_constants".into());
                    diagnostics.push(format!("recover_constants rolled back: {reason}"));
                }
            }
        }
    }

    // Pass 3: DeNCS Syntax Artifact Cleanup
    if opts.cleanup_syntax && has_dencs_markers {
        if let Some(cand) = pass_cleanup_syntax(&current) {
            match verify(&cand) {
                Ok(()) => {
                    current = cand;
                    passes_applied.push("cleanup_syntax".into());
                }
                Err(reason) => {
                    passes_rolled_back.push("cleanup_syntax".into());
                    diagnostics.push(format!("cleanup_syntax rolled back: {reason}"));
                }
            }
        }
    }

    // Pass 4: BioWare Hungarian-Notation Identifier Inference
    if opts.infer_identifiers && has_dencs_markers {
        if let Some((cand, count)) = pass_infer_identifiers(&current) {
            match verify(&cand) {
                Ok(()) => {
                    current = cand;
                    identifiers_renamed = count;
                    passes_applied.push("infer_identifiers".into());
                }
                Err(reason) => {
                    passes_rolled_back.push("infer_identifiers".into());
                    diagnostics.push(format!("infer_identifiers rolled back: {reason}"));
                }
            }
        }
    }

    if opts.normalize_formatting && !passes_applied.is_empty() {
        let formatted = normalize_line_endings(&current, opts.crlf);
        if formatted != current {
            match verify(&formatted) {
                Ok(()) => current = formatted,
                Err(reason) => {
                    passes_rolled_back.push("normalize_formatting".into());
                    diagnostics.push(format!("normalize_formatting rolled back: {reason}"));
                }
            }
        }
    }

    report.globals_total = globals_total;
    if let Some(fp) = prog_fp {
        report.layout = crate::sequences::canonical_sequence(&fp.globals);
    }
    report.subs_total = subs_total;
    report.passes_rolled_back = passes_rolled_back;
    report.diagnostics = diagnostics;
    // A failed/no-op pass proves nothing about the input, especially when
    // the target came from an external NCS. Recompile the exact final text.
    let final_bytes = match compiler.compile_source(&current, name) {
        Ok(output) => output.bytes,
        Err(err) => {
            report.diagnostics.push(format!(
                "final compilation failed: {}",
                summarize_error(&err)
            ));
            return report;
        }
    };
    report.reconstructed_sha256 = Some(sha256_hex(&final_bytes));
    if let Some(off) = first_diff_offset(&baseline_bytes, &final_bytes) {
        report.diagnostics.push(format!(
            "final bytecode mismatch at offset 0x{off:x} (target {}B vs compiled {}B)",
            baseline_bytes.len(),
            final_bytes.len()
        ));
        return report;
    }

    report.exact_bytecode_match = true;
    report.status = if current != source {
        report.reconstructed_lines = current.lines().count();
        report.reconstructed_source = Some(current);
        report.includes_recovered = includes_recovered;
        report.globals_matched = globals_matched;
        report.subs_matched = subs_matched;
        report.identifiers_renamed = identifiers_renamed;
        report.passes_applied = passes_applied;
        ReconstructStatus::VerifiedExact
    } else {
        ReconstructStatus::UnchangedExact
    };
    report
}

/// Decompile a raw `.ncs` binary via `kotor-ncs`, then reconstruct and verify
/// byte-for-byte against the original `.ncs` bytes.
pub fn reconstruct_ncs(
    name: &str,
    ncs_bytes: &[u8],
    game: Game,
    actions: &ActionTable,
    db: &IncludeDb,
    compiler: &dyn CompilerBackend,
    opts: &ReconstructOptions,
) -> Result<ReconstructReport> {
    let ncs = ensure_ncs_valid(ncs_bytes)?;
    let decompiled = kotor_ncs::decompile(&ncs, game, actions);
    let mut report = reconstruct_nss(
        name,
        &decompiled.source,
        db,
        compiler,
        opts,
        Some(ncs_bytes),
    );
    if report.exact_bytecode_match && report.reconstructed_source.is_none() {
        report.reconstructed_source = Some(decompiled.source);
    }
    Ok(report)
}

// NWScript's lexer treats the next quote as the end even following a
// backslash. Mask literals and comments without changing byte offsets, so
// matches in this view can safely be spliced into the original source.
static PROTECTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)/\*.*?(?:\*/|\z)|//[^\r\n]*|"[^"\r\n]*"?"#).unwrap());

fn code_view(src: &str) -> String {
    let mut bytes = src.as_bytes().to_vec();
    for m in PROTECTED.find_iter(src) {
        let fill = if m.as_str().starts_with('"') {
            b'~'
        } else {
            b' '
        };
        for b in &mut bytes[m.range()] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = fill;
            }
        }
    }
    String::from_utf8(bytes).expect("complete literal and comment spans are valid UTF-8")
}

fn is_decompiled_candidate(src: &str) -> bool {
    // Authentic BioWare/Obsidian scripts carry `//::` headers.
    if src.lines().any(|l| l.trim_start().starts_with("//::")) {
        return false;
    }
    let marker_re = Regex::new(
        r"\b(int|object|string|float|location|effect|talent|struct)GLOB_\d+|\bsub\d+\s*\(|\b(int|object|string|float|location|effect|talent|struct)\d+\b|\b(int|object|string|float)Param\d+\b",
    )
    .unwrap();
    marker_re.is_match(&code_view(src))
}

struct Pass1Result {
    source: String,
    includes: Vec<String>,
    globals_matched: usize,
    subs_matched: Vec<MatchedSub>,
}

fn pass_recover_includes(
    src: &str,
    fp: &ProgramFingerprint,
    prepared: &PreparedDb<'_>,
    helpers: Option<&HelperIndex>,
    diagnostics: &mut Vec<String>,
) -> Option<Pass1Result> {
    let db = prepared.db;
    let code = code_view(src);
    let mut existing = Vec::new();
    let directive = Regex::new(r"#\s*include\b").unwrap();
    let quoted = Regex::new(r#"^[ \t]*"(\w+)(?:\.nss)?""#).unwrap();
    for m in directive.find_iter(&code) {
        let name = quoted.captures(&src[m.end()..])?[1].to_ascii_lowercase();
        existing.push(name);
    }
    let already_imports = !existing.is_empty();
    // Existing import order and storage must be preserved. Recover functions
    // only from the positively identified transitive include closure.
    let glob_match = if already_imports {
        None
    } else {
        match prepared.solve(&canonical_sequence(&fp.globals)) {
            PrefixResult::Unique(found) => Some(found),
            PrefixResult::NoMatch => None,
            failure => {
                let reason = if failure == PrefixResult::Ambiguous {
                    "multiple optimal include lists"
                } else {
                    "include search budget exceeded"
                };
                let message = format!("kept global declarations: {reason}");
                if !diagnostics.contains(&message) {
                    diagnostics.push(message);
                }
                None
            }
        }
    };

    let mut includes: Vec<String> = glob_match
        .as_ref()
        .map(|m| m.includes.clone())
        .unwrap_or_default();
    let globals_matched = glob_match.as_ref().map(|m| m.matched_slots).unwrap_or(0);
    let glob_names: Vec<String> = glob_match
        .as_ref()
        .map(|m| m.global_names.clone())
        .unwrap_or_default();

    // Build set of all transitively covered includes from `includes`.
    let mut covered_includes: HashSet<String> = HashSet::new();
    for inc in includes.iter().chain(&existing) {
        collect_covered(inc, db, &mut covered_includes);
    }
    if covered_includes
        .iter()
        .any(|inc| !db.includes.contains_key(inc))
    {
        return None;
    }

    let mut sub_renames: BTreeMap<String, MatchedSub> = BTreeMap::new();
    let mut extra_includes: Vec<String> = Vec::new();

    if let Some(helpers) = helpers {
        for (index, (sub_name, expected_arity)) in helpers {
            let sub_fp = fp.subs.get(*index)?;
            let candidates = db.sub_candidates(
                sub_fp.exact_hash,
                sub_fp.relocated_hash,
                &covered_includes,
                Some(*expected_arity),
            );
            if candidates.len() > 1 {
                let mut labels: Vec<_> = candidates
                    .iter()
                    .map(|r| format!("{}::{}", r.include, r.name))
                    .collect();
                labels.sort();
                let message = format!("ambiguous {sub_name}, kept inline: {}", labels.join(", "));
                if !diagnostics.contains(&message) {
                    diagnostics.push(message);
                }
            }
            if let [rec] = candidates.as_slice() {
                let eh = format!("{:032x}", sub_fp.exact_hash);
                let match_kind = if rec.exact_hash == eh {
                    "structural".to_string()
                } else {
                    "relocated_structural".to_string()
                };
                if !covered_includes.contains(&rec.include) {
                    if already_imports {
                        continue;
                    }
                    // Pull in an extra include if it adds 0 new global slots
                    // (either 0 expanded globals, or 0 own globals with all direct deps already covered).
                    let adds_zero_globals = db
                        .includes
                        .get(&rec.include)
                        .map(|e| {
                            e.expanded_globals.is_empty()
                                || (e.own_globals.is_empty()
                                    && e.direct_includes
                                        .iter()
                                        .all(|d| covered_includes.contains(d)))
                        })
                        .unwrap_or(false);
                    if adds_zero_globals {
                        extra_includes.push(rec.include.clone());
                        collect_covered(&rec.include, db, &mut covered_includes);
                    } else {
                        // Don't strip this sub if its include would introduce unrequested globals.
                        continue;
                    }
                }
                sub_renames.insert(
                    sub_name.clone(),
                    MatchedSub {
                        decompiled_name: sub_name.clone(),
                        recovered_name: rec.name.clone(),
                        include: rec.include.clone(),
                        match_kind,
                    },
                );
            }
        }
    }

    for inc in extra_includes {
        if !includes.contains(&inc) {
            includes.push(inc);
        }
    }

    if (includes.is_empty() && sub_renames.is_empty())
        || includes.iter().any(|name| {
            name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return None;
    }

    // Mapping two distinct definitions to one symbol loses boundaries even
    // if the compiler can discard one of them.
    let mut mapped = HashSet::new();
    if !sub_renames
        .values()
        .all(|m| mapped.insert(&m.recovered_name))
    {
        return None;
    }
    // 3. Transform source:
    //    a) Remove matched global declarations from `// Globals` and record GLOB_k -> real_name map.
    //    b) Remove matched `subN` prototypes and function bodies.
    //    c) Replace all remaining references to matched GLOB_k and `subN(` with recovered names.
    //    d) Prepend `#include "..."` directives in exact recovered order.
    let (after_globals, glob_rename_map) =
        strip_matched_globals(src, globals_matched, &glob_names)?;

    let matched_sub_names: HashSet<String> = sub_renames.keys().cloned().collect();
    let after_subs = strip_matched_subs(&after_globals, &matched_sub_names);

    if !matched_sub_names.is_empty() && after_subs == after_globals {
        return None;
    }
    let mut names = glob_rename_map;
    for (old, record) in &sub_renames {
        names.insert(old.clone(), record.recovered_name.clone());
    }
    let rewritten = rename_symbols(&after_subs, &names)?;

    // Prepend `#include` block (after any leading top-of-file comments).
    let mut inc_block = String::new();
    for inc in &includes {
        inc_block.push_str(&format!("#include \"{inc}\"\n"));
    }
    inc_block.push('\n');

    let final_src = if already_imports {
        rewritten
    } else {
        insert_includes_after_header_comments(&rewritten, &inc_block)
    };

    Some(Pass1Result {
        source: final_src,
        includes,
        globals_matched,
        subs_matched: sub_renames.into_values().collect(),
    })
}

fn collect_covered(inc: &str, db: &IncludeDb, out: &mut HashSet<String>) {
    if !out.insert(inc.to_string()) {
        return;
    }
    if let Some(entry) = db.includes.get(inc) {
        for dep in &entry.direct_includes {
            collect_covered(dep, db, out);
        }
    }
}

type HelperIndex = BTreeMap<usize, (String, usize)>;

/// Compile an ephemeral probe with a unique, stack-neutral engine call at
/// the start of each local helper. Nested argument order, named imports and
/// unused definitions make numeric or lexical DFS alignment unreliable.
/// Only the original, uninstrumented source can be published.
fn identify_helpers(
    src: &str,
    name: &str,
    compiler: &dyn CompilerBackend,
    target: &Ncs,
    original: &[u8],
) -> Option<HelperIndex> {
    let code = code_view(src);
    let def = Regex::new(
        r"(?m)^[ \t]*(?:void|int|float|string|object|vector|effect|event|location|talent|itemproperty|struct\s+\w+)\s+(sub\d+)\s*\(([^)]*)\)\s*\{"
    ).unwrap();
    let mut tags = HashMap::new();
    let mut probe = String::new();
    let mut cursor = 0;
    for cap in def.captures_iter(&code) {
        let tag = format!("__kq_probe_{}", &cap[1]);
        let params = cap[2].trim();
        let arity = if params.is_empty() {
            0
        } else {
            params.split(',').count()
        };
        if src.contains(&tag)
            || tags
                .insert(tag.clone(), (cap[1].to_string(), arity))
                .is_some()
        {
            return None;
        }
        let pos = cap.get(0)?.end();
        probe.push_str(&src[cursor..pos]);
        probe.push_str(&format!("PrintString(\"{tag}\");"));
        cursor = pos;
    }
    if tags.is_empty() {
        return Some(BTreeMap::new());
    }
    probe.push_str(&src[cursor..]);
    let compiled = compiler.compile_source(&probe, name).ok()?;
    align_tags(target, original, &compiled.bytes, tags)
}

fn align_tags(
    target: &Ncs,
    original: &[u8],
    probe: &[u8],
    mut tags: HashMap<String, (String, usize)>,
) -> Option<HelperIndex> {
    let tagged = ensure_ncs_valid(probe).ok()?;
    let before = &target.instructions;
    let after = &tagged.instructions;
    let layout = kotor_ncs::split(after).ok()?;
    let mut labels = HelperIndex::new();
    let mut skip = HashSet::new();
    for (index, sub) in layout.users.iter().enumerate() {
        let i = sub.range.start;
        if let [Arg::Str(value)] = after[i].args.as_slice() {
            if let Some(label) = tags.remove(value) {
                let call = after.get(i + 1)?;
                if after[i].op != "CONSTS" || call.op != "ACTION" || call.argc != Some(1) {
                    return None;
                }
                labels.insert(index, label);
                skip.insert(i);
            }
        }
    }
    if labels.is_empty() || after.len() != before.len() + 2 * labels.len() {
        return None;
    }
    // Restore the offset correspondence of every uninstrumented instruction.
    // A call to a tagged function lands on its literal; an internal back-edge
    // may land on its first real instruction. Both map to the original entry.
    let mut offsets = HashMap::new();
    let mut jumps = Vec::new();
    let mut j = 0;
    for (i, a) in before.iter().enumerate() {
        if skip.contains(&j) {
            offsets.insert(after[j].offset, a.offset);
            j += 2;
        }
        let b = after.get(j)?;
        offsets.insert(b.offset, a.offset);
        let x = before
            .get(i + 1)
            .map_or(original.len(), |n| n.offset as usize);
        let y = after.get(j + 1).map_or(probe.len(), |n| n.offset as usize);
        let left = original.get(a.offset as usize..x)?;
        let right = probe.get(b.offset as usize..y)?;
        match (a.args.as_slice(), b.args.as_slice()) {
            ([Arg::Jump(dst)], [Arg::Jump(new)]) if left.get(..2) == right.get(..2) => {
                jumps.push((*dst, *new));
            }
            _ if left == right => {}
            _ => return None,
        }
        j += 1;
    }
    offsets.insert(tagged.declared_size, target.declared_size);
    if j != after.len() || jumps.iter().any(|(dst, new)| offsets.get(new) != Some(dst)) {
        return None;
    }
    Some(labels)
}

/// Operate on a byte-aligned code view with strings and comments masked.
fn matching(code: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0;
    for (i, byte) in code.bytes().enumerate().skip(start) {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn find_matching_brace(code: &str, start: usize) -> Option<usize> {
    matching(code, start, b'{', b'}')
}

type Symbols = BTreeMap<String, String>;

fn slots(ty: &str, name: &str) -> Vec<String> {
    if ty == "vector" {
        ["x", "y", "z"]
            .map(|axis| format!("{name}.{axis}"))
            .to_vec()
    } else {
        vec![name.to_owned()]
    }
}

/// Accept only a *complete* prefix of generated declarations. One compiled
/// slot can correspond to a scalar or a component of a struct/vector.
fn strip_matched_globals(src: &str, count: usize, names: &[String]) -> Option<(String, Symbols)> {
    if count == 0 {
        return Some((src.to_owned(), Symbols::new()));
    }
    if names.len() != count
        || names.iter().any(|s| s.starts_with("__inc_"))
        || names.iter().collect::<HashSet<_>>().len() != count
    {
        return None;
    }
    let code = code_view(src);
    let struct_re = Regex::new(r"(?s)\bstruct\s+(structtype\d+)\s*\{([^{}]*)\}\s*;").unwrap();
    let field = Regex::new(r"^\s*(\w+)\s+(\w+)\s*;").unwrap();
    let mut structs = HashMap::new();
    for cap in struct_re.captures_iter(&code) {
        let mut fields = Vec::new();
        let mut body = &cap[2];
        while !body.trim().is_empty() {
            let f = field.captures(body)?;
            fields.extend(slots(&f[1], &f[2]));
            body = &body[f.get(0)?.end()..];
        }
        if fields.is_empty()
            || structs
                .insert(cap[1].to_owned(), (fields, cap.get(0)?.range()))
                .is_some()
        {
            return None;
        }
    }
    let banner = PROTECTED
        .find_iter(src)
        .find(|m| m.as_str().trim() == "// Globals")?;
    let declaration =
        Regex::new(r"^\s*((?:struct\s+)?\w+)\s+(\w+GLOB_\d+)\s*(?:=[^;{}]*)?;").unwrap();
    let mut cursor = banner.end();
    let mut map = Symbols::new();
    let mut absorbed = HashSet::new();
    let mut removed = Vec::new();
    while map.len() < count {
        let cap = declaration.captures(&code[cursor..])?;
        let ty = &cap[1];
        let name = &cap[2];
        let old = if let Some(sname) = ty.strip_prefix("struct") {
            let sname = sname.trim();
            let (fields, _) = structs.get(sname)?;
            absorbed.insert(sname.to_owned());
            fields
                .iter()
                .map(|field| format!("{name}.{field}"))
                .collect::<Vec<_>>()
        } else {
            slots(ty, name)
        };
        let target = names.get(map.len()..map.len() + old.len())?;
        if old.len() > 1 {
            let (base, _) = target[0].split_once('.')?;
            if !target
                .iter()
                .all(|n| n.split_once('.').is_some_and(|(b, _)| b == base))
            {
                return None;
            }
        }
        for (old_name, new_name) in old.into_iter().zip(target) {
            if map.insert(old_name, new_name.clone()).is_some() {
                return None;
            }
        }
        let start = cursor + cap.get(1)?.start();
        cursor += cap.get(0)?.end();
        removed.push(start..cursor);
    }
    for ty in absorbed {
        let (_, range) = structs.get(&ty)?;
        let uses = Regex::new(&format!(r"\b{ty}\b")).ok()?;
        if uses
            .find_iter(&code)
            .all(|m| range.contains(&m.start()) || removed.iter().any(|r| r.contains(&m.start())))
        {
            removed.push(range.clone());
        }
    }
    removed.sort_by_key(|r| r.start);
    let mut result = src.to_owned();
    let mut prev_start = result.len();
    for range in removed.into_iter().rev() {
        let mut expanded = range.clone();
        let line_start = result[..range.start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = result[range.end..]
            .find('\n')
            .map_or(result.len(), |i| range.end + i + 1);
        if line_end <= prev_start
            && result[line_start..range.start]
                .chars()
                .all(|c| c == ' ' || c == '\t')
            && result[range.end..line_end]
                .chars()
                .all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
        {
            expanded = line_start..line_end;
        }
        if contains_comment(&src[expanded.clone()]) {
            if contains_comment(&src[range.clone()]) {
                return None;
            }
            expanded = range;
        }
        prev_start = expanded.start;
        result.replace_range(expanded, "");
    }
    Some((result, map))
}

fn contains_comment(s: &str) -> bool {
    PROTECTED.find_iter(s).any(|m| m.as_str().starts_with('/'))
}

/// Single-pass replacement avoids cascading aliases. For generated structs
/// a field is qualified by its instance, never replaced as a bare local.
fn rename_symbols(src: &str, names: &Symbols) -> Option<String> {
    let code = code_view(src);
    let word = Regex::new(r"\b[A-Za-z_]\w*\b").unwrap();
    let used: HashSet<_> = word.find_iter(&code).map(|m| m.as_str()).collect();
    if names
        .values()
        .any(|n| used.contains(n.split('.').next().unwrap()))
    {
        return None;
    }
    let path = Regex::new(r"\b[A-Za-z_]\w*(?:[ \t]*\.[ \t]*[A-Za-z_]\w*)*").unwrap();
    let mut out = String::new();
    let mut cursor = 0;
    let roots: HashSet<_> = names.keys().map(|k| k.split('.').next().unwrap()).collect();
    let decl = Regex::new(r"\b(?:void|int|object|vector|string|float|location|effect|talent|event|itemproperty|struct\s+\w+)\s+(\w+)").unwrap();
    if decl.captures_iter(&code).any(|cap| roots.contains(&cap[1])) {
        return None;
    }
    for m in path.find_iter(&code) {
        let key = m.as_str().replace([' ', '\t'], "");
        let base = key.split('.').next()?;
        if !roots.contains(base) {
            continue;
        }
        // A remaining helper name must denote a call. In particular, a
        // comma-separated local declaration can shadow a function without
        // an immediately preceding type token.
        if base.starts_with("sub") && !code[m.end()..].trim_start().starts_with('(') {
            return None;
        }
        let replacement = names.get(&key)?;
        if contains_comment(&src[m.range()]) {
            return None;
        }
        out.push_str(&src[cursor..m.start()]);
        out.push_str(replacement);
        cursor = m.end();
    }
    out.push_str(&src[cursor..]);
    Some(out)
}

fn strip_matched_subs(src: &str, matched: &HashSet<String>) -> String {
    if matched.is_empty() {
        return src.to_string();
    }
    // 1. Remove function definitions for matched `subN`
    let fn_re = Regex::new(
        r"(?m)^[ \t]*(?:void|int|float|string|object|vector|effect|event|location|talent|itemproperty|struct\s+\w+)\s+(sub\d+)\s*\([^)]*\)\s*\{",
    )
    .unwrap();
    let mut spans_to_remove: Vec<(usize, usize)> = Vec::new();
    let code = code_view(src);
    for cap in fn_re.captures_iter(&code) {
        let name = &cap[1];
        if matched.contains(name) {
            let m = cap.get(0).unwrap();
            let brace_pos = m.end() - 1;
            if let Some(end_pos) = find_matching_brace(&code, brace_pos) {
                if contains_comment(&src[m.start()..=end_pos]) {
                    return src.to_owned();
                }
                let mut end = end_pos + 1;
                while end < src.len()
                    && (src.as_bytes()[end] == b'\r' || src.as_bytes()[end] == b'\n')
                {
                    end += 1;
                }
                spans_to_remove.push((m.start(), end));
            }
        }
    }
    let mut without_defs = String::with_capacity(src.len());
    let mut cursor = 0;
    for (s, e) in spans_to_remove {
        if s >= cursor {
            without_defs.push_str(&src[cursor..s]);
            cursor = e;
        }
    }
    without_defs.push_str(&src[cursor..]);

    // 2. Remove prototype lines for matched `subN`
    let proto_re = Regex::new(
        r"^[ \t]*(?:void|int|float|string|object|vector|effect|event|location|talent|itemproperty|struct\s+\w+)\s+(sub\d+)\s*\([^)]*\)\s*;\s*$",
    )
    .unwrap();
    let mut out_lines = Vec::new();
    let code = code_view(&without_defs);
    for (line, masked) in without_defs.lines().zip(code.lines()) {
        if let Some(cap) = proto_re.captures(masked) {
            if matched.contains(&cap[1]) && !contains_comment(line) {
                continue;
            }
        }
        out_lines.push(line);
    }
    out_lines.join("\n") + "\n"
}

fn insert_includes_after_header_comments(src: &str, inc_block: &str) -> String {
    let lines: Vec<&str> = src.lines().collect();
    let mut insert_at = 0;
    while insert_at < lines.len() {
        let t = lines[insert_at].trim();
        if (t.starts_with("//") && t != "// Globals" && t != "// Prototypes")
            || (t.is_empty() && insert_at > 0)
        {
            insert_at += 1;
        } else {
            break;
        }
    }
    let mut out = String::with_capacity(src.len() + inc_block.len());
    for l in &lines[..insert_at] {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str(inc_block);
    for l in &lines[insert_at..] {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Pass 2: Recover boolean comparisons. 0xFFFFFFFF can be an integer sentinel.
///
/// Uses balanced-parenthesis matching on known boolean-returning calls so
/// comparisons never span across `&&`/`||` into unrelated integer checks
/// (e.g. `GetGlobalBoolean(...) == TRUE && GetGlobalNumber(...) == 0`).
pub(crate) fn pass_recover_constants(src: &str) -> Option<String> {
    let code = code_view(src);
    let bool_fns = [
        "GetGlobalBoolean",
        "GetLocalBoolean",
        "GetIsObjectValid",
        "GetIsPC",
        "GetIsDead",
        "GetIsInCombat",
        "GetIsEnemy",
        "GetIsFriend",
        "GetIsNeutral",
        "GetIsConversationActive",
        "GetLocked",
        "GetIsOpen",
        "GetPlotFlag",
        "GetSoloMode",
        "IsAvailableCreature",
        "IsNPCPartyMember",
        "UT_GetPlotBooleanFlag",
        "UT_GetTalkedToBooleanFlag",
    ];
    let call_start_re = Regex::new(&format!(r"\b(?:{})\s*\(", bool_fns.join("|"))).unwrap();
    let cmp_re = Regex::new(r"^([ \t]*(?:==|!=)[ \t]*)([01])\b").unwrap();

    // A comparison to an arithmetic expression such as 1 + n does not
    // identify the literal as a boolean.
    let end_of_operand = Regex::new(r"^\s*(?:$|[);,?:]|&&|\|\|)").unwrap();
    let mut literals = BTreeMap::new();
    for m in call_start_re.find_iter(&code) {
        let Some(end) = matching(&code, m.end() - 1, b'(', b')') else {
            continue;
        };
        let Some(cap) = cmp_re.captures(&code[end + 1..]) else {
            continue;
        };
        let lit = cap.get(2)?;
        let start = end + 1 + lit.start();
        if end_of_operand.is_match(&code[start + 1..]) {
            literals.insert(start, if lit.as_str() == "1" { "TRUE" } else { "FALSE" });
        }
    }
    // Outer calls are discovered first, but their literals come last.
    let mut result = String::new();
    let mut cursor = 0;
    for (start, new_value) in literals {
        result.push_str(&src[cursor..start]);
        result.push_str(new_value);
        cursor = start + 1;
    }
    result.push_str(&src[cursor..]);
    (result != src).then_some(result)
}

/// Pass 3: Remove empty `// Globals` / `// Prototypes` banners and redundant
/// double parentheses `if ((expr))` -> `if (expr)`.
fn pass_cleanup_syntax(src: &str) -> Option<String> {
    let mut out = src.to_owned();
    let code = code_view(src);
    let inc_re = Regex::new(r"^#include\b").unwrap();
    let fn_header = Regex::new(
        r"^(?:void|int|float|string|object|location|effect|vector|talent|event|itemproperty|struct\s+\w+)\s+[A-Za-z_]\w*\s*\(",
    )
    .unwrap();
    for m in PROTECTED
        .find_iter(src)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let banner = m.as_str().trim();
        let is_empty = match banner {
            "// Globals" => {
                let tail = code[m.end()..].trim_start();
                tail.is_empty() || inc_re.is_match(tail) || fn_header.is_match(tail)
            }
            "// Prototypes" => {
                let tail = code[m.end()..].trim_start();
                if tail.is_empty() || inc_re.is_match(tail) {
                    true
                } else {
                    let first_semi = tail.find(';');
                    let first_brace = tail.find('{');
                    first_brace.is_some()
                        && first_semi.is_none_or(|semi| first_brace.unwrap() < semi)
                }
            }
            _ => false,
        };
        if is_empty {
            // Excision can leave hundreds of whitespace-only lines. Only
            // trim the vacated section, never spacing inside protected text.
            let start = src[..m.start()].rfind('\n').map_or(0, |i| i + 1);
            if src[start..m.start()].trim().is_empty() {
                let tail = &out[m.end()..];
                let mut end = m.end();
                for line in tail.split_inclusive('\n') {
                    if !line.trim().is_empty() {
                        break;
                    }
                    end += line.len();
                }
                out.replace_range(start..end, "");
            }
        }
    }
    let kw = Regex::new(r"\b(?:if|while)\s*\(\(").unwrap();
    loop {
        let code = code_view(&out);
        let mut remove = Vec::new();
        for m in kw.find_iter(&code) {
            let inner = m.end() - 1;
            if let Some(close) = matching(&code, inner, b'(', b')') {
                if code.as_bytes().get(close + 1) == Some(&b')') {
                    remove.extend([inner, close]);
                }
            }
        }
        if remove.is_empty() {
            break;
        }
        remove.sort_unstable();
        remove.dedup();
        for i in remove.into_iter().rev() {
            out.remove(i);
        }
    }
    (out != src).then_some(out)
}

/// Pass 4: Deterministic BioWare Hungarian-notation identifier inference for
/// DeNCS-generated local variables (`int1`, `object1`, `string1`, `float1`, etc.).
fn pass_infer_identifiers(src: &str) -> Option<(String, usize)> {
    let decl_re = Regex::new(
        r"\b(int|object|string|float|location|effect|talent)\s+((?:int|object|string|float|location|effect|talent)\d+)\s*=\s*([^;\n]+);",
    )
    .unwrap();

    // Collect all existing identifiers to guarantee zero collisions.
    let ident_re = Regex::new(r"\b[A-Za-z_][A-Za-z0-9_]*\b").unwrap();
    let mut used: HashSet<String> = ident_re
        .find_iter(src)
        .map(|m| m.as_str().to_string())
        .collect();

    let mut renames: Vec<(String, String)> = Vec::new();
    let code = code_view(src);
    let all_decl =
        Regex::new(r"\b(?:int|object|string|float|location|effect|talent|vector|event)\s+(\w+)")
            .unwrap();
    let mut counts = HashMap::new();
    for c in all_decl.captures_iter(&code) {
        *counts.entry(c[1].to_string()).or_insert(0) += 1;
    }
    for cap in decl_re.captures_iter(&code) {
        let ty = &cap[1];
        let old = cap[2].to_string();
        let rhs = cap[3].trim();
        if counts.get(&old) != Some(&1) {
            continue;
        }
        let start = cap.get(0)?.start();
        let Some(open) = code[..start].rfind('{') else {
            continue;
        };
        let Some(close) = matching(&code, open, b'{', b'}') else {
            continue;
        };
        let references = Regex::new(&format!(r"\b{old}\b")).ok()?;
        if references.find_iter(&code).any(|m| {
            m.start() < start || m.start() >= close || code[..m.start()].trim_end().ends_with('.')
        }) {
            continue;
        }
        if let Some(base) = infer_hungarian_name(ty, rhs) {
            let mut candidate = base.clone();
            let mut suffix = 2usize;
            while used.contains(&candidate) {
                candidate = format!("{base}{suffix}");
                suffix += 1;
            }
            used.insert(candidate.clone());
            renames.push((old, candidate));
        }
    }

    if renames.is_empty() {
        return None;
    }

    let mut out = src.to_string();
    for (old, new_name) in &renames {
        out = replace_ident(&out, old, new_name);
    }
    Some((out, renames.len()))
}

fn infer_hungarian_name(ty: &str, rhs: &str) -> Option<String> {
    let r = rhs.trim();
    match ty {
        "object" => {
            if r.starts_with("GetFirstPC(") {
                return Some("oPC".into());
            }
            if r.starts_with("GetEnteringObject(") {
                return Some("oEntering".into());
            }
            if r.starts_with("GetExitingObject(") {
                return Some("oExiting".into());
            }
            if r.starts_with("GetPCSpeaker(") {
                return Some("oSpeaker".into());
            }
            if r.starts_with("GetLastUsedBy(") {
                return Some("oUser".into());
            }
            if r.starts_with("GetLastPerceived(") {
                return Some("oPerceived".into());
            }
            if r.starts_with("GetLastAttacker(") {
                return Some("oAttacker".into());
            }
            if r.starts_with("GetArea(") {
                return Some("oArea".into());
            }
            if r.starts_with("GetWaypointByTag(") {
                return Some("oWP".into());
            }
            if r.starts_with("GetObjectByTag(") {
                return Some("oTarget".into());
            }
            if r.starts_with("GetPartyMemberByIndex(") {
                return Some("oMember".into());
            }
            if r.starts_with("GetNearestCreature(") {
                return Some("oNearest".into());
            }
            None
        }
        "int" => {
            if r.starts_with("GetGlobalNumber(") {
                return Some("nGlobal".into());
            }
            if r.starts_with("GetGlobalBoolean(") {
                return Some("nBool".into());
            }
            if r.starts_with("GetLocalBoolean(") {
                return Some("nLocal".into());
            }
            if r.starts_with("GetLocalNumber(") {
                return Some("nLocal".into());
            }
            if r.starts_with("GetIsPC(") {
                return Some("bIsPC".into());
            }
            if r.starts_with("GetIsObjectValid(") {
                return Some("bValid".into());
            }
            if r.starts_with("Random(") {
                return Some("nRand".into());
            }
            None
        }
        "location" => {
            if r.starts_with("GetLocation(") {
                return Some("lLoc".into());
            }
            None
        }
        "string" => {
            if r.starts_with("GetTag(") {
                return Some("sTag".into());
            }
            if r.starts_with("GetName(") {
                return Some("sName".into());
            }
            None
        }
        "float" => {
            if r.starts_with("GetDistanceBetween(") || r.starts_with("GetDistanceToObject(") {
                return Some("fDist".into());
            }
            if r.starts_with("GetFacing(") {
                return Some("fFacing".into());
            }
            None
        }
        _ => None,
    }
}

/// Replace a single identifier outside string literals and comments.
pub fn replace_ident(src: &str, old: &str, new_name: &str) -> String {
    if old.is_empty() || !old.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return src.to_owned();
    }
    let code = code_view(src);
    let re = Regex::new(&format!(r"\b{old}\b")).unwrap();
    let mut out = String::with_capacity(src.len());
    let mut end = 0;
    for m in re.find_iter(&code) {
        out.push_str(&src[end..m.start()]);
        out.push_str(new_name);
        end = m.end();
    }
    out.push_str(&src[end..]);
    out
}

fn normalize_line_endings(src: &str, crlf: bool) -> String {
    let lf = src.replace("\r\n", "\n");
    if crlf {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::CompiledNcs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // JSR main; RETN; main: RETN.
    const NCS: &[u8] = b"NCS V1.0\x42\0\0\0\x17\x1e\0\0\0\0\x08\x20\0\x20\0";
    struct Mock {
        calls: AtomicUsize,
        mismatch_after: usize,
    }
    impl CompilerBackend for Mock {
        fn compile_source(&self, _: &str, _: &str) -> Result<CompiledNcs> {
            let mut bytes = NCS.to_owned();
            if self.calls.fetch_add(1, Ordering::Relaxed) >= self.mismatch_after {
                bytes.push(0);
            }
            // A compiler-reported digest cannot establish equivalence.
            Ok(CompiledNcs {
                bytes,
                sha256: "untrusted".to_owned(),
            })
        }
    }

    fn run(src: &str, reference: Option<&[u8]>, mismatch_after: usize) -> ReconstructReport {
        reconstruct_nss(
            "sample",
            src,
            &IncludeDb::default(),
            &Mock {
                calls: AtomicUsize::new(0),
                mismatch_after,
            },
            &ReconstructOptions::default(),
            reference,
        )
    }

    #[test]
    fn external_reference_requires_actual_compilation_even_without_edits() {
        let src = "void main() {}";
        let same = run(src, Some(NCS), 1);
        assert_eq!(same.status, ReconstructStatus::UnchangedExact);
        assert_eq!(same.reconstructed_sha256, Some(sha256_hex(NCS)));
        let other = run(src, Some(NCS), 0);
        assert_eq!(other.status, ReconstructStatus::VerificationFailed);
        assert!(!other.exact_bytecode_match);
        assert_ne!(other.baseline_sha256, other.reconstructed_sha256);
        assert!(other.diagnostics.last().unwrap().contains("0x17"));
        assert!(other.reconstructed_source.is_none());
    }

    #[test]
    fn final_build_must_repeat_the_pass_result() {
        let src = "void main() { object object1 = GetFirstPC(); }";
        let report = run(src, Some(NCS), 1);
        assert_eq!(report.status, ReconstructStatus::VerificationFailed);
        assert!(report.reconstructed_source.is_none());
        assert!(report.passes_applied.is_empty());
        let good = run(src, None, usize::MAX);
        assert_eq!(good.status, ReconstructStatus::VerifiedExact);
        assert_eq!(good.baseline_sha256, Some(sha256_hex(NCS)));
        let edited = good.reconstructed_source.unwrap();
        assert!(edited.contains("oPC"));
        assert_eq!(
            run(&edited, None, usize::MAX).status,
            ReconstructStatus::UnchangedExact
        );
    }

    #[test]
    fn entrypoints_require_code_and_definition() {
        let src =
            "/* void main() {} */\nint StartingConditional();\nstring x = \"void main() {}\";";
        assert_eq!(run(src, None, 0).status, ReconstructStatus::IncludeFile);
    }

    #[test]
    fn protected_spans_and_integer_sentinels_are_unchanged() {
        let prefix = "/* é object1 GetIsPC(a) == 0 if ((0)) */\n// if ((a))\n";
        let src = format!("{prefix}void main() {{ string s = \"if ((GetIsPC(a) == 0)) object1\"; int i = 0xFFFFFFFF; if ((i == 0xFFFFFFFF)) {{}} }}");
        assert_eq!(pass_recover_constants(&src), None);
        assert_eq!(replace_ident(&src, "object1", "oPC"), src);
        assert_eq!(replace_ident(&src, "", "x"), src);
        assert_eq!(
            pass_cleanup_syntax(&src).unwrap(),
            src.replace("((i == 0xFFFFFFFF))", "(i == 0xFFFFFFFF)")
        );
        assert!(pass_infer_identifiers("void sub1(){object object1 = GetFirstPC();} void main(){object object1=GetEnteringObject();}").is_none());
    }

    #[test]
    fn excision_does_not_leave_a_page_of_blank_lines() {
        let src = "#include \"x\"\r\n\r\n// Globals\r\n\t\r\n\t\r\n// Prototypes\r\n\r\nvoid main() { // Globals\r\n}\r\n";
        let out = pass_cleanup_syntax(src).unwrap();
        assert_eq!(
            out,
            "#include \"x\"\r\n\r\nvoid main() { // Globals\r\n}\r\n"
        );
        assert!(pass_cleanup_syntax(&out).is_none());
    }

    #[test]
    fn strip_matched_globals_leaves_no_whitespace_only_lines() {
        let crlf =
            "// Globals\r\n\tint intGLOB_1 = 0;\r\n\tint intGLOB_2 = 1;\r\n\r\nvoid main() {}\r\n";
        let (after_all, _) =
            strip_matched_globals(crlf, 2, &["G_ONE".into(), "G_TWO".into()]).unwrap();
        assert_eq!(after_all, "// Globals\r\n\r\nvoid main() {}\r\n");
        assert!(!after_all.contains("\t\r\n"));

        let (after_one, _) = strip_matched_globals(crlf, 1, &["G_ONE".into()]).unwrap();
        assert_eq!(
            after_one,
            "// Globals\r\n\tint intGLOB_2 = 1;\r\n\r\nvoid main() {}\r\n"
        );

        let lf = "// Globals\n\tint intGLOB_1 = 0;\n\tint intGLOB_2 = 1;\n\nvoid main() {}\n";
        let (after_lf, _) =
            strip_matched_globals(lf, 2, &["G_ONE".into(), "G_TWO".into()]).unwrap();
        assert_eq!(after_lf, "// Globals\n\nvoid main() {}\n");
    }

    #[test]
    fn cleanup_syntax_drops_empty_globals_before_non_void_prototypes_and_helpers() {
        let with_proto = "// Globals\r\n\r\n// Prototypes\r\nint sub1();\r\n";
        assert_eq!(
            pass_cleanup_syntax(with_proto).unwrap(),
            "// Prototypes\r\nint sub1();\r\n"
        );

        let with_helper =
            "// Globals\r\n\r\n// Prototypes\r\n\r\nstring sub1() { return \"\"; }\r\n";
        assert_eq!(
            pass_cleanup_syntax(with_helper).unwrap(),
            "string sub1() { return \"\"; }\r\n"
        );

        let with_remaining_global = "// Globals\r\n\tint gKeep = 1;\r\n\r\nvoid main() {}\r\n";
        assert!(pass_cleanup_syntax(with_remaining_global).is_none());
    }

    #[test]
    fn nested_boolean_pass_is_idempotent_and_skips_arithmetic() {
        let src = "if (GetIsPC(GetPartyMemberByIndex(GetIsPC(o) == 1)) == 0) {}";
        let out = pass_recover_constants(src).unwrap();
        assert_eq!(out, src.replace("1", "TRUE").replace("0", "FALSE"));
        assert_eq!(pass_recover_constants(&out), None);
        assert_eq!(pass_recover_constants("if (GetIsPC(o) == 1 + n) {}"), None);
    }

    #[test]
    fn rename_rejects_shadowed_helper_aliases() {
        let map = Symbols::from([("sub4".into(), "DoThing".into())]);
        assert!(rename_symbols("void main(){ int x, sub4; sub4 = 1; }", &map).is_none());
    }

    #[test]
    fn map_qualified_fields_without_renaming_locals_or_guessing_partial_layouts() {
        let src = "struct structtype1 { int int1; object object1; };\n// Globals\nstruct structtype1 structGLOB_1;\nvoid main(){ int int1 = 1; structGLOB_1.int1 = int1; PrintObject(structGLOB_1.object1); }";
        let names = ["history.action".into(), "history.target".into()];
        assert!(strip_matched_globals(src, 1, &names[..1]).is_none());
        let (after, map) = strip_matched_globals(src, 2, &names).unwrap();
        let result = rename_symbols(&after, &map).unwrap();
        assert!(!result.contains("structtype1"));
        assert!(result.contains("history.action = int1; PrintObject(history.target)"));
        assert!(rename_symbols(&after.replace("object1", "unknown"), &map).is_none());
        assert!(rename_symbols(&after.replace("main", "history"), &map).is_none());
    }

    // Loader, main calling two distinct helpers, one untagged and one tagged.
    fn calls(probe: bool) -> Vec<u8> {
        let mut bytes = b"NCS V1.0\x42\0\0\0\0\x1e\0\0\0\0\x08\x20\0\x1e\0\0\0\0\x0e\x1e\0\0\0\0\x0a\x20\0\x20\0".to_vec();
        if probe {
            bytes.extend_from_slice(b"\x04\x05\0\x03tag\x05\0\0\x01\x01");
        }
        bytes.extend_from_slice(b"\x20\0");
        let size = (bytes.len() as u32).to_be_bytes();
        bytes[9..13].copy_from_slice(&size);
        bytes
    }

    #[test]
    fn helper_labels_require_the_same_call_graph() {
        let original = calls(false);
        let target = ensure_ncs_valid(&original).unwrap();
        let mut probe = calls(true);
        let tags = HashMap::from([("tag".into(), ("sub4".into(), 0))]);
        assert_eq!(
            align_tags(&target, &original, &probe, tags.clone()),
            Some(HelperIndex::from([(1, ("sub4".into(), 0))]))
        );
        // Identical instruction bodies don't justify redirecting a call.
        probe[32] = 8;
        assert!(align_tags(&target, &original, &probe, tags).is_none());
    }

    #[test]
    fn existing_directives_limit_matches_to_their_known_transitive_closure() {
        use crate::db::{IncludeEntry, IncludeFnRecord};
        let fp = fingerprint_ncs(&ensure_ncs_valid(&calls(false)).unwrap()).unwrap();
        let helpers = HelperIndex::from([(1, ("sub4".into(), 0))]);
        let mut db = IncludeDb::default();
        for name in ["root", "child", "other"] {
            db.includes.insert(
                name.into(),
                IncludeEntry {
                    name: name.into(),
                    direct_includes: if name == "root" {
                        vec!["child".into()]
                    } else {
                        vec![]
                    },
                    own_global_names: vec![],
                    expanded_globals: vec![],
                    own_globals: vec![],
                    has_structs: false,
                    functions: vec![],
                },
            );
        }
        let exact_hash = format!("{:032x}", fp.subs[1].exact_hash);
        db.by_exact_hash.insert(
            exact_hash.clone(),
            vec![IncludeFnRecord {
                include: "child".into(),
                name: "DoThing".into(),
                ret_ty: "void".into(),
                params: vec![],
                exact_hash,
                relocated_hash: format!("{:032x}", fp.subs[1].relocated_hash),
                ins_count: 1,
            }],
        );
        let src =
            "#include \"root\"\nvoid sub4();\nvoid sub4() {}\nvoid main() { Named(); sub4(); }\n";
        let prepared = PreparedDb::new(&db);
        let pass = pass_recover_includes(src, &fp, &prepared, Some(&helpers), &mut vec![]).unwrap();
        assert!(pass.includes.is_empty());
        assert!(pass.source.starts_with("#include \"root\""));
        assert!(pass.source.contains("Named(); DoThing();"));
        for excluded in ["unknown", "other"] {
            assert!(pass_recover_includes(
                &src.replace("root", excluded),
                &fp,
                &prepared,
                Some(&helpers),
                &mut vec![]
            )
            .is_none());
        }
    }
}
