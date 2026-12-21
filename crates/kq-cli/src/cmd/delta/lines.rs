//! Line-oriented views for the existing resource comparison command.
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use anyhow::{bail, Result};
use similar::{Algorithm, ChangeTag, TextDiff};

use super::{exit, git::Advanced, Loaded};
use crate::output::Out;

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum Format {
    #[value(alias = "udiff")]
    Unified,
    Stat,
    Numstat,
    Shortstat,
    NameOnly,
    NameStatus,
    Word,
}

#[derive(clap::Args)]
#[command(next_help_heading = "Resource diff output")]
pub(crate) struct Options {
    /// Swap the resolved resources, including in structural JSON.
    #[arg(short = 'R', long)]
    pub(super) reverse: bool,
    /// Suppress output. Exit 5 for differences, 0 for equality.
    #[arg(
        short = 's',
        long,
        visible_alias = "no-patch",
        conflicts_with = "output"
    )]
    pub(super) quiet: bool,
    /// Emit a unified patch. Can be combined with statistics.
    #[arg(short = 'p', long)]
    patch: bool,
    /// Show a diffstat followed by a unified patch.
    #[arg(long,conflicts_with_all=["numstat","shortstat","name_status","name_only","format","check"])]
    patch_with_stat: bool,
    /// Show the total file and line counts.
    #[arg(long, group = "summary_mode")]
    shortstat: bool,
    /// Show only the name of the changed destination.
    #[arg(long, group = "summary_mode")]
    name_only: bool,
    /// Show change status and name.
    #[arg(long, group = "summary_mode")]
    name_status: bool,
    /// Terminate names or numeric stat records with NUL.
    #[arg(short = 'z', long)]
    null: bool,
    /// Prefix the source label in patch headers.
    #[arg(long)]
    src_prefix: Option<String>,
    /// Prefix the destination label in patch headers.
    #[arg(long)]
    dst_prefix: Option<String>,
    /// Use a/ and b/ prefixes.
    #[arg(long,conflicts_with_all=["src_prefix","dst_prefix","no_prefix"])]
    default_prefix: bool,
    /// Omit a/ and b/ prefixes (already the default for decoded resources).
    #[arg(long,conflicts_with_all=["src_prefix","dst_prefix"])]
    no_prefix: bool,
    /// Prepend text to every output line.
    #[arg(long)]
    line_prefix: Option<String>,

    /// Emit unified hunks with three lines of context, or --unified=N.
    #[arg(short='u', long, visible_alias="udiff", num_args=0..=1, require_equals=true,
          default_missing_value="3", conflicts_with="context_lines")]
    unified: Option<u16>,

    /// Emit unified hunks with N lines of context.
    #[arg(short = 'U', long, value_name = "N")]
    context_lines: Option<u16>,

    /// Show a summary of line insertions and deletions.
    #[arg(long, group = "summary_mode")]
    stat: bool,

    /// Show tab-separated line counts and labels.
    #[arg(long, group = "summary_mode")]
    numstat: bool,

    /// Select a line-oriented report instead of the default structural delta.
    #[arg(long, value_enum, conflicts_with = "summary_mode")]
    format: Option<Format>,

    /// Compare NCS instruction listings instead of decompiled source.
    #[arg(long, conflicts_with_all=["hex","envelope"])]
    disasm: bool,

    /// Compare raw payloads in 16-byte hexadecimal rows.
    #[arg(long, conflicts_with = "envelope")]
    pub(super) hex: bool,

    /// Select the line matching algorithm (implies unified output).
    #[arg(long, group="algorithm", value_parser=["myers","patience","lcs","histogram","minimal"])]
    diff_algorithm: Option<String>,
    #[command(flatten, next_help_heading = "Advanced comparisons (requires Git)")]
    pub(super) advanced: Advanced,
}

impl Options {
    pub(super) fn enabled(&self) -> bool {
        self.patch_requested()
            || self.format.is_some()
            || self.stat
            || self.numstat
            || self.shortstat
            || self.name_only
            || self.name_status
            || self.disasm
            || self.hex
            || self.null
            || self.diff_algorithm.is_some()
            || self.advanced.active()
            || self.default_prefix
            || self.no_prefix
            || self.src_prefix.is_some()
            || self.dst_prefix.is_some()
            || self.line_prefix.is_some()
    }

    fn patch_requested(&self) -> bool {
        self.patch || self.patch_with_stat || self.unified.is_some() || self.context_lines.is_some()
    }

    fn mode(&self) -> Result<Format> {
        let mode = self.format.unwrap_or(if self.stat || self.patch_with_stat {
            Format::Stat
        } else if self.numstat {
            Format::Numstat
        } else if self.shortstat {
            Format::Shortstat
        } else if self.name_only {
            Format::NameOnly
        } else if self.name_status {
            Format::NameStatus
        } else {
            Format::Unified
        });
        if matches!(mode, Format::NameOnly | Format::NameStatus) && self.patch_requested() {
            bail!("name reports cannot include a patch");
        }
        if self.null
            && !matches!(
                mode,
                Format::NameOnly | Format::NameStatus | Format::Numstat
            )
            && !self.advanced.no_index
        {
            bail!("-z requires a name or numeric stat report");
        }
        for prefix in [&self.src_prefix, &self.dst_prefix, &self.line_prefix]
            .into_iter()
            .flatten()
        {
            if prefix.contains(['\r', '\n']) {
                bail!("prefixes must be single-line");
            }
        }
        Ok(mode)
    }

    pub(super) fn git(
        &self,
        labels: (&str, &str),
        views: Option<(&str, &str)>,
        output: Option<&Path>,
        style: Out,
    ) -> Result<i32> {
        let mode = self.mode()?;
        let mut flags = Vec::new();
        if let Some(algo) = &self.diff_algorithm {
            if algo == "lcs" {
                bail!("lcs is available for native line reports only");
            }
            flags.push(format!("--diff-algorithm={algo}"));
        }
        if let Some(n) = self.unified.or(self.context_lines) {
            flags.push(format!("-U{n}"));
        }
        if self.patch_requested() {
            flags.push("--patch".into());
        }
        if self.null {
            flags.push("-z".into());
        }
        if self.quiet {
            flags.push("--quiet".into());
        }
        match mode {
            Format::Stat => flags.push("--stat".into()),
            Format::Numstat => flags.push("--numstat".into()),
            Format::Shortstat => flags.push("--shortstat".into()),
            Format::NameOnly => flags.push("--name-only".into()),
            Format::NameStatus => flags.push("--name-status".into()),
            Format::Word => flags.push("--word-diff=plain".into()),
            Format::Unified => {}
        }
        if views.is_none() {
            if self.no_prefix {
                flags.push("--no-prefix".into());
            }
            if let Some(v) = &self.src_prefix {
                flags.push(format!("--src-prefix={v}"));
            }
            if let Some(v) = &self.dst_prefix {
                flags.push(format!("--dst-prefix={v}"));
            }
        }
        if style.color {
            flags.push("--color=always".into());
        }
        self.advanced
            .compare(labels, views, &flags, output, self.line_prefix.as_deref())
    }

    pub(super) fn run(
        &self,
        left: &Loaded,
        right: &Loaded,
        both_ncs: bool,
        output: Option<&Path>,
        style: Out,
    ) -> Result<i32> {
        if self.disasm && !both_ncs {
            bail!("--disasm requires two NCS resources");
        }
        let format = self.mode()?;
        let (mut a, mut b) = if self.hex {
            (hex(&left.raw), hex(&right.raw))
        } else if self.disasm {
            (instructions(left)?, instructions(right)?)
        } else if let (Some(a), Some(b)) = (left.value.as_str(), right.value.as_str()) {
            (a.to_owned(), b.to_owned())
        } else {
            (
                serde_json::to_string_pretty(&left.value)? + "\n",
                serde_json::to_string_pretty(&right.value)? + "\n",
            )
        };
        // A trailer or header change can disappear during decompilation.
        let fallback = (both_ncs || left.opaque || right.opaque) && a == b && left.raw != right.raw;
        if fallback {
            a = hex(&left.raw);
            b = hex(&right.raw);
        }
        let label = |side: &Loaded| {
            let name = if self.null {
                side.label.clone()
            } else {
                side.label.replace(['\r', '\n', '\t'], " ")
            };
            if self.hex || fallback {
                format!("{name} (hex)")
            } else {
                name
            }
        };
        let old = self
            .src_prefix
            .as_deref()
            .unwrap_or(if self.default_prefix { "a/" } else { "" })
            .to_owned()
            + &label(left);
        let new = self
            .dst_prefix
            .as_deref()
            .unwrap_or(if self.default_prefix { "b/" } else { "" })
            .to_owned()
            + &label(right);
        if self.advanced.active()
            || format == Format::Word
            || matches!(
                self.diff_algorithm.as_deref(),
                Some("histogram" | "minimal")
            )
        {
            return self.git((&old, &new), Some((&a, &b)), output, style);
        }
        if self.quiet {
            return Ok(if a == b { exit::OK } else { exit::DIFFER });
        }
        let mut out: Box<dyn Write> = match output {
            Some(path) => Box::new(std::io::BufWriter::new(std::fs::File::create(path)?)),
            None => Box::new(std::io::stdout().lock()),
        };
        if a == b {
            return Ok(exit::OK);
        }
        let prefix = self.line_prefix.as_deref().unwrap_or("");
        let end = if self.null { '\0' } else { '\n' };
        if matches!(format, Format::NameOnly | Format::NameStatus) {
            let status = if format == Format::NameOnly {
                ""
            } else if self.null {
                "M\0"
            } else {
                "M\t"
            };
            write!(out, "{prefix}{status}{new}{end}")?;
        } else {
            let algorithm = match self.diff_algorithm.as_deref() {
                Some("patience") => Algorithm::Patience,
                Some("lcs") => Algorithm::Lcs,
                _ => Algorithm::Myers,
            };
            let diff = TextDiff::configure()
                .algorithm(algorithm)
                .diff_lines(&a, &b);
            if format != Format::Unified {
                let (mut added, mut removed) = (0usize, 0usize);
                for change in diff.iter_all_changes() {
                    match change.tag() {
                        ChangeTag::Insert => added += 1,
                        ChangeTag::Delete => removed += 1,
                        ChangeTag::Equal => {}
                    }
                }
                match format {
                    Format::Numstat if self.null => {
                        write!(out, "{prefix}{added}\t{removed}\t\0{old}\0{new}\0")?
                    }
                    Format::Numstat => writeln!(out, "{prefix}{added}\t{removed}\t{old} => {new}")?,
                    Format::Shortstat => writeln!(
                        out,
                        "{prefix}1 file changed, {added} insertion(s), {removed} deletion(s)"
                    )?,
                    _ => writeln!(out, "{prefix}{old} => {new} | +{added} -{removed}")?,
                }
            }
            if format == Format::Unified || self.patch_requested() {
                let mut patch = diff.unified_diff();
                patch
                    .context_radius(self.unified.or(self.context_lines).unwrap_or(3).into())
                    .header(&old, &new);
                if !style.color && prefix.is_empty() {
                    patch.to_writer(&mut out)?;
                } else {
                    for (i, line) in patch.to_string().split_inclusive('\n').enumerate() {
                        let painted = if i < 2 {
                            style.bold(line)
                        } else {
                            match line.as_bytes()[0] {
                                b'+' => style.plus(line),
                                b'-' => style.minus(line),
                                b'@' => style.accent(line),
                                _ => line.into(),
                            }
                        };
                        write!(out, "{prefix}{painted}")?;
                    }
                }
            }
        }
        out.flush()?;
        Ok(exit::DIFFER)
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, row) in bytes.chunks(16).enumerate() {
        write!(out, "{:08x}:", i * 16).unwrap();
        for byte in row {
            write!(out, " {byte:02x}").unwrap();
        }
        out.push('\n');
    }
    out
}

fn instructions(side: &Loaded) -> Result<String> {
    let ncs = kq_format::ncs::read(&side.raw, Path::new(&side.label))?;
    let value = kq_format::text::ncs_to_json(&ncs);
    let mut out = String::new();
    for instruction in value["instructions"].as_array().expect("instruction list") {
        writeln!(out, "{instruction}")?;
    }
    Ok(out)
}
