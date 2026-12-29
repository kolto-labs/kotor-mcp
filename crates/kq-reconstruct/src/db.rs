//! Build structural candidates from compiled include probes. These fingerprints
//! narrow the search only. Verify each candidate against the entire NCS file.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use kotor_ncs::Arg;
use kotor_ncs::{fingerprint_ncs, GlobalInit, GlobalSlotSig, SubFingerprint};
use serde::{Deserialize, Serialize};

use crate::compiler::{ensure_ncs_valid, read_nss_lossless, CompilerBackend};
use crate::prefix::{PrefixMatcher, PrefixResult};

/// Serializable mirror of `kotor_ncs::GlobalInit`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SerGlobalInit {
    None,
    Int(i64),
    FloatBits(u32),
    Str(String),
    Object(i64),
    Complex,
}

impl From<&GlobalInit> for SerGlobalInit {
    fn from(g: &GlobalInit) -> Self {
        match g {
            GlobalInit::None => Self::None,
            GlobalInit::Int(v) => Self::Int(*v),
            GlobalInit::FloatBits(b) => Self::FloatBits(*b),
            GlobalInit::Str(s) => Self::Str(s.clone()),
            GlobalInit::Object(v) => Self::Object(*v),
            GlobalInit::Complex => Self::Complex,
        }
    }
}

/// Serializable mirror of `kotor_ncs::GlobalSlotSig`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SerGlobalSlot {
    pub rsadd_op: String,
    pub init: SerGlobalInit,
}

impl From<&GlobalSlotSig> for SerGlobalSlot {
    fn from(s: &GlobalSlotSig) -> Self {
        Self {
            rsadd_op: s.rsadd_op.to_string(),
            init: SerGlobalInit::from(&s.init),
        }
    }
}

/// One parsed parameter of an include function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncludeParam {
    pub ty: String,
    pub name: String,
    pub default: Option<String>,
}

/// Metadata + compiled bytecode fingerprint for one include function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncludeFnRecord {
    pub include: String,
    pub name: String,
    pub ret_ty: String,
    pub params: Vec<IncludeParam>,
    pub exact_hash: String,
    pub relocated_hash: String,
    pub ins_count: usize,
}

/// Source-ordered segment of an include header's global layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayoutSegment {
    Include { name: String },
    Globals { offset: usize, len: usize },
}

/// One indexed include library (e.g. `k_inc_utility`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IncludeEntry {
    pub name: String,
    pub direct_includes: Vec<String>,
    /// One expression per non-constant slot, including qualified struct and vector fields.
    pub own_global_names: Vec<String>,
    /// Full transitive expanded `#globals` slots when `#include "<name>"` is compiled alone.
    pub expanded_globals: Vec<SerGlobalSlot>,
    /// Own non-`const` global slots (after subtracting transitive includes).
    pub own_globals: Vec<SerGlobalSlot>,
    /// Source-ordered interleaving of `#include` directives and own-global ranges,
    /// populated only when own globals appear before an `#include`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layout: Vec<LayoutSegment>,
    /// Whether this include defines any `struct` (which forces `#globals` trampoline).
    pub has_structs: bool,
    /// Functions defined in this include file that were successfully fingerprinted.
    pub functions: Vec<IncludeFnRecord>,
}

/// Complete deterministic include fingerprint database for a game/include directory.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IncludeDb {
    pub game: u8,
    #[serde(default)]
    pub diagnostics: Vec<String>,
    pub includes: BTreeMap<String, IncludeEntry>,
    /// `exact_hash` (hex u128) -> matching functions.
    pub by_exact_hash: BTreeMap<String, Vec<IncludeFnRecord>>,
    /// `relocated_hash` (hex u128) -> matching functions.
    pub by_relocated_hash: BTreeMap<String, Vec<IncludeFnRecord>>,
}

/// Borrowing the index prevents mutation while a corpus batch is in progress.
/// Build the slot automaton lazily, and share it across Rayon workers and both
/// verification runs. Nothing derived is written to the persistent DB cache.
pub(crate) struct PreparedDb<'a> {
    pub db: &'a IncludeDb,
    prefixes: OnceLock<PrefixMatcher<'a>>,
}

impl<'a> PreparedDb<'a> {
    pub fn new(db: &'a IncludeDb) -> Self {
        Self {
            db,
            prefixes: OnceLock::new(),
        }
    }

    pub fn solve(&self, target: &[SerGlobalSlot]) -> PrefixResult {
        if target.is_empty() {
            return PrefixResult::NoMatch;
        }
        self.prefixes
            .get_or_init(|| PrefixMatcher::new(self.db))
            .solve(target)
    }
}

/// Result of solving `#include` order from a script's `#globals` slot sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalIncludeMatch {
    /// Ordered top-level `#include` directives to emit.
    pub includes: Vec<String>,
    /// Number of leading global slots explained by these includes.
    pub matched_slots: usize,
    /// Ordered global variable names corresponding to slots `0..matched_slots`.
    pub global_names: Vec<String>,
}

impl IncludeDb {
    /// Build an `IncludeDb` by scanning `include_dir` and compiling each include
    /// library via `compiler`.
    pub fn build(game: u8, include_dir: &Path, compiler: &dyn CompilerBackend) -> Result<Self> {
        Self::build_dirs(game, &[include_dir.to_owned()], compiler)
    }

    /// Follow the same ordered, case-insensitive search as odynsscomp.
    pub fn build_dirs(game: u8, dirs: &[PathBuf], compiler: &dyn CompilerBackend) -> Result<Self> {
        let mut db = IncludeDb {
            game,
            ..Self::default()
        };
        let mut parsed = BTreeMap::new();
        let mut seen = HashSet::new();
        for dir in dirs {
            for path in crate::compiler::include_files(dir)? {
                if !path.is_file() {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .context("invalid include name")?
                    .to_ascii_lowercase();
                if !seen.insert(stem.clone()) || stem == "nwscript" {
                    continue;
                }
                if !stem
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                {
                    db.diagnostics
                        .push(format!("{stem}: unsupported include name"));
                    continue;
                }
                let clean = strip_comments(&read_nss_lossless(&path)?);
                let library = parse_include_source(&clean);
                if !clean.trim().is_empty()
                    && !library
                        .functions
                        .iter()
                        .any(|f| matches!(f.name.as_str(), "main" | "StartingConditional"))
                {
                    parsed.insert(stem, library);
                }
            }
        }
        let mut own_globals_map: HashMap<String, (Vec<SerGlobalSlot>, Vec<LayoutSegment>)> =
            HashMap::new();
        for stem in topo_sort_includes(&parsed) {
            let pi = &parsed[&stem];
            if let Some(dep) = pi
                .direct_includes
                .iter()
                .find(|d| !db.includes.contains_key(*d))
            {
                db.diagnostics
                    .push(format!("{stem}: missing or unindexed dependency {dep}"));
                continue;
            }
            let stub = format!("#include \"{stem}\"\nvoid main() {{}}\n");
            let probe = compiler
                .compile_source(&stub, "__glob.nss")
                .and_then(|out| ensure_ncs_valid(&out.bytes))
                .and_then(|ncs| {
                    fingerprint_ncs(&ncs).map_err(|e| anyhow::anyhow!("NCS split: {e:?}"))
                });
            let fp = match probe {
                Ok(fp) => fp,
                Err(e) => {
                    db.diagnostics
                        .push(format!("{stem}: {}", crate::compiler::summarize_error(&e)));
                    continue;
                }
            };
            let expanded = crate::sequences::canonical_sequence(&fp.globals);
            let mut expected: Vec<Option<SerGlobalSlot>> = vec![];
            let mut seen = HashSet::new();
            seen.insert(stem.to_ascii_lowercase());
            for seg in &pi.layout {
                match seg {
                    LayoutSegment::Include { name } => {
                        collect_transitive_slots(
                            name,
                            &parsed,
                            &own_globals_map,
                            &mut seen,
                            &mut expected,
                        );
                    }
                    LayoutSegment::Globals { len, .. } => {
                        expected.resize(expected.len() + len, None);
                    }
                }
            }
            let mut dep_slots = 0usize;
            let mut own = Vec::with_capacity(pi.own_global_names.len());
            let mut layout_ok = expected.len() == expanded.len();
            if layout_ok {
                for (i, slot) in expected.iter().enumerate() {
                    match slot {
                        Some(want) => {
                            dep_slots += 1;
                            if expanded[i] != *want {
                                layout_ok = false;
                                break;
                            }
                        }
                        None => own.push(expanded[i].clone()),
                    }
                }
            } else {
                dep_slots = expected.iter().filter(|s| s.is_some()).count();
            }
            if !layout_ok || own.len() != pi.own_global_names.len() {
                db.diagnostics.push(format!(
                    "{stem}: unsupported global layout ({} expanded slots, {} dependency slots, {} names)",
                    expanded.len(), dep_slots, pi.own_global_names.len()
                ));
                continue;
            }
            let layout = if is_interleaved_layout(&pi.layout) {
                pi.layout.clone()
            } else {
                Vec::new()
            };
            own_globals_map.insert(stem.clone(), (own.clone(), layout.clone()));
            let fns = fingerprint_include_functions(&stem, &pi.functions, compiler);
            if fns.len() != pi.functions.len() {
                db.diagnostics.push(format!(
                    "{stem}: indexed {} of {} function definitions",
                    fns.len(),
                    pi.functions.len()
                ));
            }
            for rec in &fns {
                db.by_exact_hash
                    .entry(rec.exact_hash.clone())
                    .or_default()
                    .push(rec.clone());
                db.by_relocated_hash
                    .entry(rec.relocated_hash.clone())
                    .or_default()
                    .push(rec.clone());
            }
            let entry = IncludeEntry {
                name: stem.clone(),
                direct_includes: pi.direct_includes.clone(),
                own_global_names: pi.own_global_names.clone(),
                expanded_globals: expanded,
                own_globals: own,
                layout,
                has_structs: pi.has_structs,
                functions: fns,
            };
            db.includes.insert(stem.clone(), entry);
        }

        Ok(db)
    }

    /// Serialize the bare index for inspection. CLI cache reuse also requires the compiler fingerprint.
    pub fn save_json(&self, path: &Path) -> Result<()> {
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(path, data).with_context(|| format!("write {}", path.display()))
    }

    /// Load a bare index for inspection. This does not authenticate or validate its inputs.
    pub fn load_json(path: &Path) -> Result<Self> {
        let data =
            std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        Ok(serde_json::from_str(&data)?)
    }

    /// Expand an ordered list of `#include` directives using `#pragma once` semantics,
    /// returning `(expanded_slots, expanded_global_names)`.
    pub fn expand_includes(&self, ordered: &[String]) -> (Vec<SerGlobalSlot>, Vec<String>) {
        let mut seen = HashSet::new();
        let mut slots = Vec::new();
        let mut names = Vec::new();
        for inc in ordered {
            self.expand_one(inc, &mut seen, &mut slots, &mut names);
        }
        (slots, names)
    }

    fn expand_one(
        &self,
        name: &str,
        seen: &mut HashSet<String>,
        slots: &mut Vec<SerGlobalSlot>,
        names: &mut Vec<String>,
    ) {
        let key = name.to_ascii_lowercase();
        if !seen.insert(key.clone()) {
            return;
        }
        let Some(entry) = self.includes.get(&key) else {
            return;
        };
        if entry.layout.is_empty() {
            for dep in &entry.direct_includes {
                self.expand_one(dep, seen, slots, names);
            }
            slots.extend(entry.own_globals.iter().cloned());
            names.extend(entry.own_global_names.iter().cloned());
        } else {
            for seg in &entry.layout {
                match seg {
                    LayoutSegment::Include { name } => self.expand_one(name, seen, slots, names),
                    LayoutSegment::Globals { offset, len } => {
                        let end = offset + len;
                        slots.extend(entry.own_globals[*offset..end].iter().cloned());
                        names.extend(entry.own_global_names[*offset..end].iter().cloned());
                    }
                }
            }
        }
    }

    /// Prefer longer global prefixes and fewer directives. If equally good
    /// explanations exist, abstain. The state budget also fails closed.
    pub fn solve_globals_prefix(&self, target: &[SerGlobalSlot]) -> Option<GlobalIncludeMatch> {
        match PreparedDb::new(self).solve(target) {
            PrefixResult::Unique(found) => Some(found),
            _ => None,
        }
    }

    /// Look up include function candidates by `exact_hash` first, then
    /// `relocated_hash`.
    pub fn match_sub(
        &self,
        exact_hash: u128,
        relocated_hash: u128,
        preferred_includes: &HashSet<String>,
        expected_arity: Option<usize>,
    ) -> Option<IncludeFnRecord> {
        let candidates = self.sub_candidates(
            exact_hash,
            relocated_hash,
            preferred_includes,
            expected_arity,
        );
        (candidates.len() == 1).then(|| candidates[0].clone())
    }

    pub(crate) fn sub_candidates(
        &self,
        exact_hash: u128,
        relocated_hash: u128,
        preferred_includes: &HashSet<String>,
        expected_arity: Option<usize>,
    ) -> Vec<&IncludeFnRecord> {
        let eh = format!("{exact_hash:032x}");
        let rh = format!("{relocated_hash:032x}");

        for list in [self.by_exact_hash.get(&eh), self.by_relocated_hash.get(&rh)]
            .into_iter()
            .flatten()
        {
            let candidates: Vec<_> = list
                .iter()
                .filter(|r| expected_arity.is_none_or(|n| r.params.len() == n))
                .collect();
            let preferred: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|r| preferred_includes.contains(&r.include))
                .collect();
            let pool = if preferred.is_empty() {
                candidates
            } else {
                preferred
            };
            if !pool.is_empty() {
                return pool;
            }
        }
        Vec::new()
    }
}

#[derive(Clone, Debug)]
struct ParsedFn {
    name: String,
    ret_ty: String,
    params: Vec<IncludeParam>,
}

#[derive(Clone, Debug)]
struct ParsedInclude {
    direct_includes: Vec<String>,
    own_global_names: Vec<String>,
    layout: Vec<LayoutSegment>,
    has_structs: bool,
    functions: Vec<ParsedFn>,
}

fn is_interleaved_layout(layout: &[LayoutSegment]) -> bool {
    let mut saw_globals = false;
    for seg in layout {
        match seg {
            LayoutSegment::Globals { len, .. } if *len > 0 => saw_globals = true,
            LayoutSegment::Include { .. } if saw_globals => return true,
            _ => {}
        }
    }
    false
}

pub fn strip_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        if in_str {
            let c = src[i..].chars().next().unwrap();
            out.push(c);
            if c == '"' {
                in_str = false;
            }
            i += c.len_utf8();
        } else if bytes[i] == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
        } else if bytes[i..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i..].starts_with(b"/*") {
            i += 2;
            while i < bytes.len() && !bytes[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
        } else {
            let c = src[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

// Isolate top-level declarations and function signatures. Ignore braces and
// terminators in string literals, and never count function-local declarations.
fn parse_include_source(clean: &str) -> ParsedInclude {
    let mut direct_includes = vec![];
    let mut include_offsets = vec![];
    let mut text = String::new();
    for line in clean.lines() {
        if let Some(directive) = line.trim_start().strip_prefix('#') {
            if let Some(raw) = directive
                .strip_prefix("include")
                .and_then(|tail| tail.split('"').nth(1))
            {
                let name = raw.to_ascii_lowercase();
                let stem = name.strip_suffix(".nss").unwrap_or(&name).to_string();
                include_offsets.push((text.len(), stem.clone()));
                direct_includes.push(stem);
            }
        } else {
            text.push_str(line);
            text.push('\n');
        }
    }

    let mut functions = Vec::new();
    let mut own_global_names = Vec::new();
    let mut layout = Vec::new();
    let mut inc_cursor = 0usize;
    let mut flush_includes = |up_to: usize, layout: &mut Vec<LayoutSegment>| {
        while inc_cursor < include_offsets.len() && include_offsets[inc_cursor].0 <= up_to {
            layout.push(LayoutSegment::Include {
                name: include_offsets[inc_cursor].1.clone(),
            });
            inc_cursor += 1;
        }
    };
    let mut layouts = HashMap::<String, Vec<String>>::new();
    let mut start = 0;
    let mut body = 0;
    let mut depth = 0usize;
    let mut quoted = false;
    for (i, ch) in text.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        match ch {
            '{' => {
                if depth == 0 {
                    body = i;
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth != 0 {
                    continue;
                }
                flush_includes(i, &mut layout);
                let head = text[start..body].trim();
                let content = &text[body + 1..i];
                start = i + 1;
                if let Some((decl, tail)) = head.split_once('(') {
                    let Some(params) = tail.strip_suffix(')') else {
                        continue;
                    };
                    let Some((ty, name)) = decl.trim().rsplit_once(char::is_whitespace) else {
                        continue;
                    };
                    functions.push(ParsedFn {
                        name: name.to_string(),
                        ret_ty: ty.trim().to_owned(),
                        params: parse_params(params),
                    });
                } else if let Some(name) = head.strip_prefix("struct") {
                    let fields = content
                        .split(';')
                        .flat_map(|decl| global_names(decl, &layouts))
                        .collect();
                    layouts.insert(name.trim().to_string(), fields);
                }
            }
            ';' if depth == 0 => {
                flush_includes(i, &mut layout);
                let names = global_names(&text[start..i], &layouts);
                if !names.is_empty() {
                    let offset = own_global_names.len();
                    let len = names.len();
                    own_global_names.extend(names);
                    if let Some(LayoutSegment::Globals { len: prev_len, .. }) = layout.last_mut() {
                        *prev_len += len;
                    } else {
                        layout.push(LayoutSegment::Globals { offset, len });
                    }
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    flush_includes(text.len(), &mut layout);
    ParsedInclude {
        direct_includes,
        own_global_names,
        layout,
        has_structs: !layouts.is_empty(),
        functions,
    }
}

// Each emitted RSADD slot needs a usable source expression. Unknown layouts
// yield no slots, causing the compiled count check to reject that header.
fn global_names(decl: &str, layouts: &HashMap<String, Vec<String>>) -> Vec<String> {
    let Some((ty, rest)) = decl.trim().split_once(char::is_whitespace) else {
        return vec![];
    };
    let (fields, rest) = match ty {
        "const" => return vec![],
        "struct" => {
            let Some((name, rest)) = rest.trim().split_once(char::is_whitespace) else {
                return vec![];
            };
            let Some(fields) = layouts.get(name) else {
                return vec![];
            };
            (Some(fields), rest)
        }
        _ => (None, rest),
    };
    let mut names = vec![];
    for part in split_args(rest) {
        let name = part.split('=').next().unwrap_or_default().trim();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        if let Some(fields) = fields {
            names.extend(fields.iter().map(|field| format!("{name}.{field}")));
        } else if ty == "vector" {
            names.extend(["x", "y", "z"].map(|field| format!("{name}.{field}")));
        } else {
            names.push(name.to_string());
        }
    }
    names
}

fn split_args(raw: &str) -> Vec<&str> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in raw.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '[' | '(' if !in_str => depth += 1,
            ']' | ')' if !in_str => depth -= 1,
            ',' if !in_str && depth == 0 => {
                parts.push(&raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);

    parts
}

fn parse_params(raw: &str) -> Vec<IncludeParam> {
    let mut out = vec![];
    for p in split_args(raw) {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        let (decl, default) = match p.split_once('=') {
            Some((d, v)) => (d.trim(), Some(v.trim().to_string())),
            None => (p, None),
        };
        let mut words: Vec<&str> = decl.split_whitespace().collect();
        if words.len() >= 2 {
            let name = words.pop().unwrap().to_string();
            let ty = words.join(" ");
            out.push(IncludeParam { ty, name, default });
        }
    }
    out
}

fn topo_sort_includes(parsed: &BTreeMap<String, ParsedInclude>) -> Vec<String> {
    let mut visited = HashSet::new();
    let mut order = Vec::new();
    fn visit(
        name: &str,
        parsed: &BTreeMap<String, ParsedInclude>,
        visited: &mut HashSet<String>,
        order: &mut Vec<String>,
    ) {
        if !visited.insert(name.to_string()) {
            return;
        }
        if let Some(pi) = parsed.get(name) {
            for dep in &pi.direct_includes {
                if parsed.contains_key(dep) {
                    visit(dep, parsed, visited, order);
                }
            }
        }
        order.push(name.to_string());
    }
    for k in parsed.keys() {
        visit(k, parsed, &mut visited, &mut order);
    }
    order
}

fn collect_transitive_slots(
    name: &str,
    parsed: &BTreeMap<String, ParsedInclude>,
    own_map: &HashMap<String, (Vec<SerGlobalSlot>, Vec<LayoutSegment>)>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Option<SerGlobalSlot>>,
) {
    let key = name.to_ascii_lowercase();
    if !seen.insert(key.clone()) {
        return;
    }
    let Some((own, layout)) = own_map.get(&key) else {
        return;
    };
    if layout.is_empty() {
        if let Some(pi) = parsed.get(&key) {
            for dep in &pi.direct_includes {
                collect_transitive_slots(dep, parsed, own_map, seen, out);
            }
        }
        out.extend(own.iter().cloned().map(Some));
    } else {
        for seg in layout {
            match seg {
                LayoutSegment::Include { name } => {
                    collect_transitive_slots(name, parsed, own_map, seen, out);
                }
                LayoutSegment::Globals { offset, len } => {
                    out.extend(own[*offset..offset + len].iter().cloned().map(Some));
                }
            }
        }
    }
}

fn dummy_arg_for_ty(ty: &str) -> Option<&'static str> {
    match ty.trim() {
        "int" | "INT" => Some("0"),
        "float" => Some("0.0"),
        "string" => Some("\"\""),
        "object" | "OBJECT_ID" => Some("OBJECT_SELF"),
        "vector" => Some("[0.0, 0.0, 0.0]"),
        "effect" => Some("_e0"),
        "event" => Some("_ev0"),
        "location" => Some("_l0"),
        "talent" => Some("_t0"),
        "itemproperty" => Some("_ip0"),
        _ => None,
    }
}

/// Compile a single batched wrapper calling every directly-callable function in `stem`,
/// then map `main`'s `JSR` targets in exact order back to function names and fingerprints.
fn fingerprint_include_functions(
    stem: &str,
    fns: &[ParsedFn],
    compiler: &dyn CompilerBackend,
) -> Vec<IncludeFnRecord> {
    let mut callable = vec![];
    let mut stub = format!("#include \"{stem}\"\nvoid main() {{\n");
    let mut declared = HashSet::new();
    for f in fns {
        let mut args = vec![];
        for p in &f.params {
            let Some(a) = dummy_arg_for_ty(&p.ty) else {
                break;
            };
            if a.starts_with('_') && declared.insert(a) {
                stub.push_str(&format!("{} {a};\n", p.ty));
            }
            args.push(a);
        }
        if args.len() == f.params.len() {
            callable.push(f);
            stub.push_str(&format!("{}({});\n", f.name, args.join(", ")));
        }
    }
    if callable.is_empty() {
        return vec![];
    }
    stub.push_str("}\n");
    let Ok(compiled) = compiler.compile_source(&stub, "__fp.nss") else {
        // A single bad definition shouldn't hide other usable functions.
        if fns.len() <= 1 {
            return vec![];
        }
        let (left, right) = fns.split_at(fns.len() / 2);
        let mut records = fingerprint_include_functions(stem, left, compiler);
        records.extend(fingerprint_include_functions(stem, right, compiler));
        return records;
    };
    let Ok(ncs) = ensure_ncs_valid(&compiled.bytes) else {
        return Vec::new();
    };
    let Ok(split_prog) = kotor_ncs::split(&ncs.instructions) else {
        return Vec::new();
    };
    let Ok(prog_fp) = fingerprint_ncs(&ncs) else {
        return Vec::new();
    };

    // Map subroutine start_pos -> &SubFingerprint
    let fp_by_pos: HashMap<u32, &SubFingerprint> =
        prog_fp.subs.iter().map(|s| (s.start_pos, s)).collect();

    // Extract JSR targets in main in exact order — 1-to-1 with `callable`!
    let main_jsrs: Vec<u32> = ncs.instructions[split_prog.main.range.clone()]
        .iter()
        .filter(|inst| inst.op == "JSR")
        .filter_map(|inst| match inst.args.first() {
            Some(Arg::Jump(pos)) => Some(*pos),
            _ => None,
        })
        .collect();

    if main_jsrs.len() != callable.len() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(callable.len());
    for (f, target_pos) in callable.iter().zip(main_jsrs) {
        if let Some(sfp) = fp_by_pos.get(&target_pos) {
            out.push(IncludeFnRecord {
                include: stem.to_string(),
                name: f.name.clone(),
                ret_ty: f.ret_ty.clone(),
                params: f.params.clone(),
                exact_hash: format!("{:032x}", sfp.exact_hash),
                relocated_hash: format!("{:032x}", sfp.relocated_hash),
                ins_count: sfp.ins_count,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_and_vector_slots_follow_declaration_order() {
        let src = r#"
            #include "BaSe.NsS"
            struct Pos { int code, id; vector position; };
            struct State {
                struct Pos old;
                string label;
            };
            struct State current;
            int a = 1, b;
            vector loc = [0.0, 1.0, 2.0];
            const int ignored = 1;
            int helper(
              int x, string message = "};,"
            ) { string local = "{;"; return x; }
            float tail;
        "#;
        let parsed = parse_include_source(src);
        assert_eq!(parsed.direct_includes, ["base"]);
        assert_eq!(
            parsed.own_global_names,
            [
                "current.old.code",
                "current.old.id",
                "current.old.position.x",
                "current.old.position.y",
                "current.old.position.z",
                "current.label",
                "a",
                "b",
                "loc.x",
                "loc.y",
                "loc.z",
                "tail"
            ]
        );
        assert_eq!(parsed.functions.len(), 1);
        assert_eq!(parsed.functions[0].params.len(), 2);
        assert!(!is_interleaved_layout(&parsed.layout));

        let interleaved = r#"
            int PRE_0 = 1;
            int PRE_1 = 2;
            #include "k_inc_drop"
            int POST_0 = 3;
        "#;
        let pi = parse_include_source(interleaved);
        assert!(is_interleaved_layout(&pi.layout));
        assert_eq!(
            pi.layout,
            [
                LayoutSegment::Globals { offset: 0, len: 2 },
                LayoutSegment::Include {
                    name: "k_inc_drop".into()
                },
                LayoutSegment::Globals { offset: 2, len: 1 },
            ]
        );
    }

    #[test]
    fn competing_layouts_or_functions_do_not_identify_an_include() {
        let slot = SerGlobalSlot {
            rsadd_op: "RSADDI".into(),
            init: SerGlobalInit::Int(1),
        };
        let mut db = IncludeDb::default();
        for name in ["a", "b"] {
            let f = IncludeFnRecord {
                include: name.into(),
                name: format!("f{name}"),
                ret_ty: "void".into(),
                params: vec![],
                exact_hash: format!("{:032x}", 1),
                relocated_hash: format!("{:032x}", 2),
                ins_count: 1,
            };
            db.by_exact_hash
                .entry(f.exact_hash.clone())
                .or_default()
                .push(f.clone());
            db.includes.insert(
                name.into(),
                IncludeEntry {
                    name: name.into(),
                    direct_includes: vec![],
                    own_global_names: vec![format!("g{name}")],
                    expanded_globals: vec![slot.clone()],
                    own_globals: vec![slot.clone()],
                    layout: vec![],
                    has_structs: false,
                    functions: vec![f],
                },
            );
        }
        let prepared = PreparedDb::new(&db);
        assert_eq!(prepared.solve(&[]), PrefixResult::NoMatch);
        assert!(prepared.prefixes.get().is_none());
        let solve = || prepared.solve(std::slice::from_ref(&slot));
        assert_eq!(
            rayon::join(solve, solve),
            (PrefixResult::Ambiguous, PrefixResult::Ambiguous)
        );
        assert!(prepared.prefixes.get().is_some());
        assert_eq!(db.solve_globals_prefix(&[slot]), None);
        assert_eq!(db.match_sub(1, 2, &HashSet::new(), Some(0)), None);
        assert_eq!(db.sub_candidates(1, 2, &HashSet::new(), Some(0)).len(), 2);
        assert_eq!(
            db.match_sub(1, 2, &HashSet::from(["a".into()]), Some(0))
                .unwrap()
                .name,
            "fa"
        );
    }
}
