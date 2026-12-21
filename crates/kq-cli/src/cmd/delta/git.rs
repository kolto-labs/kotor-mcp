//! Git's xdiff renderer for advanced line options and explicit filesystem comparisons.
//! Never accept an arbitrary Git command, config, helper, output path or revision.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, ensure, Context, Result};

use super::exit;

#[derive(clap::Args, Default, PartialEq)]
#[group(skip)]
pub(super) struct Advanced {
    /// Compare two filesystem paths directly (including directory trees) with Git.
    #[arg(long, conflicts_with_all=["shadow","from","against","other","envelope","hex","disasm"])]
    pub no_index: bool,

    /// Spend more time finding a smaller edit script.
    #[arg(long, group = "algorithm")]
    minimal: bool,
    /// Use the histogram matching algorithm.
    #[arg(long, group = "algorithm")]
    histogram: bool,
    /// Use Git's patience matching algorithm.
    #[arg(long, group = "algorithm")]
    patience: bool,
    /// Highlight changed words in color.
    #[arg(long,conflicts_with_all=["word_diff","check"])]
    color_words: bool,
    /// How to compare whitespace when highlighting moved lines.
    #[arg(long,requires="color_moved",value_parser=["no","ignore-space-at-eol","ignore-space-change","ignore-all-space","allow-indentation-change"])]
    color_moved_ws: Option<String>,
    /// Select which lines receive colored whitespace warnings.
    #[arg(long,value_parser=["none","default","old","new","context","all"])]
    ws_error_highlight: Option<String>,
    /// Ignore all whitespace differences.
    #[arg(short = 'w', long)]
    ignore_all_space: bool,
    /// Ignore changes in the amount of whitespace.
    #[arg(short = 'b', long)]
    ignore_space_change: bool,
    /// Ignore trailing whitespace.
    #[arg(long)]
    ignore_space_at_eol: bool,
    /// Ignore carriage returns at end of line.
    #[arg(long)]
    ignore_cr_at_eol: bool,
    /// Skip changes consisting entirely of blank lines.
    #[arg(long)]
    ignore_blank_lines: bool,
    /// Skip changes where all changed lines match a POSIX regex. Repeatable.
    #[arg(short = 'I', long, value_name = "REGEX")]
    ignore_matching_lines: Vec<String>,
    /// Select pairs whose occurrence count of STRING changes.
    #[arg(
        short = 'S',
        long,
        value_name = "STRING",
        conflicts_with = "diff_regex"
    )]
    pickaxe: Option<String>,
    /// Treat -S as an extended POSIX regex.
    #[arg(long, requires = "pickaxe")]
    pickaxe_regex: bool,
    /// Select pairs with added or deleted lines matching a POSIX regex.
    #[arg(short = 'G', long, value_name = "REGEX")]
    diff_regex: Option<String>,
    /// Show changes within lines. Default mode is plain.
    #[arg(long,num_args=0..=1,require_equals=true,default_missing_value="plain",value_parser=["plain","porcelain","color"])]
    word_diff: Option<String>,
    /// POSIX regex defining words. Implies word diff.
    #[arg(long, value_name = "REGEX")]
    word_diff_regex: Option<String>,
    /// Show the whole surrounding function in each hunk.
    #[arg(short = 'W', long)]
    function_context: bool,
    /// Join hunks separated by at most N additional context lines.
    #[arg(long, value_name = "N")]
    inter_hunk_context: Option<u16>,
    /// Anchor hunks at unique lines starting with TEXT. Repeatable.
    #[arg(long, value_name = "TEXT", conflicts_with = "algorithm")]
    anchored: Vec<String>,
    /// Disable Git's indentation-based hunk boundary adjustment.
    #[arg(long)]
    no_indent_heuristic: bool,
    /// Highlight moved lines in colored patches.
    #[arg(long,num_args=0..=1,require_equals=true,default_missing_value="zebra",value_parser=["plain","blocks","zebra","dimmed-zebra"])]
    color_moved: Option<String>,
    /// Report only newly introduced whitespace errors and conflict markers.
    #[arg(long,conflicts_with_all=["stat","numstat","unified","context_lines","patch","word_diff","word_diff_regex","format","shortstat","name_only","name_status","quiet"])]
    check: bool,
    /// Break complete rewrites into deletion and creation pairs.
    #[arg(short = 'B', long, requires = "no_index")]
    break_rewrites: bool,
    /// Limit expensive rename/copy candidate comparisons.
    #[arg(short = 'l', long, requires = "no_index", value_name = "N")]
    rename_limit: Option<u32>,
    /// Do not treat empty blobs as rename sources.
    #[arg(long, requires = "no_index")]
    no_rename_empty: bool,
    /// Emit a filesystem patch and its raw status together.
    #[arg(long, requires = "no_index", conflicts_with = "check")]
    patch_with_raw: bool,
    /// Detect renames in filesystem tree comparisons.
    #[arg(short = 'M', long, requires = "no_index")]
    find_renames: bool,
    /// Detect copies in filesystem tree comparisons.
    #[arg(short = 'C', long, requires = "no_index")]
    find_copies: bool,
    /// Include unchanged files as potential copy sources.
    #[arg(long, requires = "find_copies")]
    find_copies_harder: bool,
    /// Disable rename detection in filesystem comparisons.
    #[arg(long,requires="no_index",conflicts_with_all=["find_renames","find_copies"])]
    no_renames: bool,
    /// Select change types in filesystem comparisons (e.g. AM, or d to exclude deletions).
    #[arg(long, requires = "no_index")]
    diff_filter: Option<String>,
    /// Emit a Git-applicable binary patch for filesystem inputs.
    #[arg(long, requires = "no_index", conflicts_with = "check")]
    binary: bool,
    /// Emit raw file modes, object IDs and change status for filesystem inputs.
    #[arg(long, requires = "no_index")]
    raw: bool,
    /// Summarize creations, renames and mode changes in filesystem inputs.
    #[arg(long, requires = "no_index")]
    summary: bool,
    /// Show the distribution of changes across directories.
    #[arg(long, requires = "no_index")]
    dirstat: bool,
    /// Show complete object IDs in filesystem patches.
    #[arg(long, requires = "no_index")]
    full_index: bool,
    /// Abbreviate object IDs to at least N digits.
    #[arg(long, requires = "no_index")]
    abbrev: Option<u8>,
    /// Include every changed path when a -S or -G search matches.
    #[arg(long, requires = "no_index")]
    pickaxe_all: bool,
}

impl Advanced {
    pub fn active(&self) -> bool {
        self != &Self::default()
    }

    fn configure(&self, cmd: &mut Command) {
        for (enabled, flag) in [
            (self.minimal, "--minimal"),
            (self.histogram, "--histogram"),
            (self.patience, "--patience"),
            (self.color_words, "--color-words"),
            (self.break_rewrites, "-B"),
            (self.no_rename_empty, "--no-rename-empty"),
            (self.patch_with_raw, "--patch-with-raw"),
            (self.ignore_all_space, "-w"),
            (self.ignore_space_change, "-b"),
            (self.ignore_space_at_eol, "--ignore-space-at-eol"),
            (self.ignore_cr_at_eol, "--ignore-cr-at-eol"),
            (self.ignore_blank_lines, "--ignore-blank-lines"),
            (self.pickaxe_regex, "--pickaxe-regex"),
            (self.function_context, "-W"),
            (self.no_indent_heuristic, "--no-indent-heuristic"),
            (self.check, "--check"),
            (self.find_renames, "-M"),
            (self.find_copies, "-C"),
            (self.find_copies_harder, "--find-copies-harder"),
            (self.no_renames, "--no-renames"),
            (self.binary, "--binary"),
            (self.raw, "--raw"),
            (self.summary, "--summary"),
            (self.dirstat, "--dirstat"),
            (self.full_index, "--full-index"),
            (self.pickaxe_all, "--pickaxe-all"),
        ] {
            if enabled {
                cmd.arg(flag);
            }
        }
        if let Some(n) = self.rename_limit {
            cmd.arg(format!("-l{n}"));
        }
        if let Some(mode) = &self.color_moved_ws {
            cmd.arg(format!("--color-moved-ws={mode}"));
        }
        if let Some(mode) = &self.ws_error_highlight {
            cmd.arg(format!("--ws-error-highlight={mode}"));
        }
        for pattern in &self.ignore_matching_lines {
            cmd.arg(format!("-I{pattern}"));
        }
        for anchor in &self.anchored {
            cmd.arg(format!("--anchored={anchor}"));
        }
        if let Some(n) = self.inter_hunk_context {
            cmd.arg(format!("--inter-hunk-context={n}"));
        }
        if let Some(n) = self.abbrev {
            cmd.arg(format!("--abbrev={n}"));
        }
        if let Some(pattern) = &self.pickaxe {
            cmd.arg(format!("-S{pattern}"));
        }
        if let Some(pattern) = &self.diff_regex {
            cmd.arg(format!("-G{pattern}"));
        }
        if let Some(mode) = &self.word_diff {
            cmd.arg(format!("--word-diff={mode}"));
        }
        if let Some(re) = &self.word_diff_regex {
            cmd.arg(format!("--word-diff-regex={re}"));
        }
        if let Some(mode) = &self.color_moved {
            cmd.arg(format!("--color-moved={mode}"));
        }
        if let Some(filter) = &self.diff_filter {
            cmd.arg(format!("--diff-filter={filter}"));
        }
    }

    pub fn compare(
        &self,
        labels: (&str, &str),
        views: Option<(&str, &str)>,
        flags: &[String],
        output: Option<&Path>,
        line_prefix: Option<&str>,
    ) -> Result<i32> {
        let dir = tempfile::tempdir()?;
        let mut cmd = Command::new("git");
        // Keep the caller's repository, diff drivers, textconv and global Git
        // settings out of resource comparisons, including MCP invocations.
        for (k, _) in std::env::vars_os() {
            if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
                cmd.env_remove(k);
            }
        }
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", dir.path().join("empty"))
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_DIR", dir.path().join("unused"))
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .args([
                "--no-pager",
                "diff",
                "--no-index",
                "--no-ext-diff",
                "--no-textconv",
            ]);
        self.configure(&mut cmd);
        cmd.args(flags);
        if let Some((a, b)) = views {
            std::fs::write(dir.path().join("left"), a)?;
            std::fs::write(dir.path().join("right"), b)?;
            cmd.current_dir(dir.path())
                .args(["--no-prefix", "--text", "--", "left", "right"]);
        } else {
            for path in [labels.0, labels.1] {
                ensure!(
                    path != "-" && Path::new(path).exists(),
                    "--no-index requires existing filesystem paths: {path}"
                );
            }
            cmd.args(["--", labels.0, labels.1]);
        }
        let result = cmd
            .output()
            .context("this diff mode requires Git on PATH")?;
        let changed = match result.status.code() {
            Some(0) => false,
            Some(1) if result.stderr.is_empty() => !self.check,
            Some(2 | 3) if self.check && !result.stdout.is_empty() => true,
            _ => bail!(
                "Git diff failed ({}): {}",
                result.status,
                String::from_utf8_lossy(&result.stderr).trim()
            ),
        };
        let mut data = result.stdout;
        if views.is_some() {
            data = relabel(&data, labels, self.check)?;
        }
        if let Some(prefix) = line_prefix {
            let mut prefixed = Vec::new();
            for line in data.split_inclusive(|&b| b == b'\n') {
                prefixed.extend_from_slice(prefix.as_bytes());
                prefixed.extend_from_slice(line);
            }
            data = prefixed;
        }
        if let Some(path) = output {
            std::fs::write(path, &data)?;
        } else {
            std::io::stdout().lock().write_all(&data)?;
        }
        Ok(if changed { exit::DIFFER } else { exit::OK })
    }
}

// Never substitute text inside hunks, even when a script contains header-like lines.
fn relabel(bytes: &[u8], (left, right): (&str, &str), check: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut body = false;
    for line in std::str::from_utf8(bytes)?.split_inclusive('\n') {
        let clean = line.strip_prefix("\x1b[1m").unwrap_or(line);
        if check {
            if let Some(rest) = clean.strip_prefix("right:") {
                write!(out, "{right}:{rest}")?;
            } else {
                out.extend_from_slice(line.as_bytes());
            }
        } else if body {
            out.extend_from_slice(line.as_bytes());
        } else if clean.starts_with("--- left") {
            writeln!(out, "--- {left}")?;
        } else if clean.starts_with("+++ right") {
            writeln!(out, "+++ {right}")?;
            body = true;
        } else if !clean.starts_with("diff --git ") && !clean.starts_with("index ") {
            match line {
                "right\n" | "right\0" => write!(out, "{right}{}", &line[5..])?,
                "M\tleft\n" => writeln!(out, "M\t{right}")?,
                "M\0left\0" => write!(out, "M\0{right}\0")?,
                _ if line.contains("\0left\0right\0") => out.extend_from_slice(
                    line.replace("\0left\0right\0", &format!("\0{left}\0{right}\0"))
                        .as_bytes(),
                ),
                _ => out.extend_from_slice(
                    line.replace("left => right", &format!("{left} => {right}"))
                        .as_bytes(),
                ),
            }
        }
    }
    Ok(out)
}
