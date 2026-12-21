//! Shared output modes for module and installation inventories.
//! Resource keys are identities. A changed ResRef remains a deletion and addition.
use anyhow::Result;
use std::io::Write;

#[derive(clap::Args)]
pub(crate) struct Inventory {
    /// Swap the resolved inventories before filtering and counting.
    #[arg(short = 'R', long)]
    pub reverse: bool,
    /// Include added, deleted or modified resources (ADM). Lowercase excludes a status.
    #[arg(long, value_parser=parse_filter)]
    diff_filter: Option<String>,
    /// List changed resource names.
    #[arg(long, groups=["inventory_view","inventory_names"])]
    name_only: bool,
    /// List change status and resource names.
    #[arg(long, groups=["inventory_view","inventory_names"])]
    name_status: bool,
    /// Show payload sizes in bytes before and after each change and summary totals.
    #[arg(long, group = "inventory_view")]
    stat: bool,
    /// Show summary totals only.
    #[arg(long, group = "inventory_view")]
    shortstat: bool,
    /// Terminate name records with NUL.
    #[arg(short = 'z', long, requires = "inventory_names")]
    null: bool,
    /// Suppress output and signal differences with exit code 5.
    #[arg(long, group = "inventory_view")]
    quiet: bool,
}

fn parse_filter(s: &str) -> Result<String, String> {
    if s.is_empty() || !s.chars().all(|c| "ADMadm".contains(c)) {
        return Err("expected A, D, M or lowercase exclusions".into());
    }
    Ok(s.to_owned())
}

fn status(before: Option<u64>, after: Option<u64>) -> char {
    match (before, after) {
        (None, _) => 'A',
        (_, None) => 'D',
        _ => 'M',
    }
}

impl Inventory {
    pub fn accepts(&self, before: Option<u64>, after: Option<u64>) -> bool {
        let Some(filter) = &self.diff_filter else {
            return true;
        };
        let code = status(before, after);
        (!filter.chars().any(|c| c.is_ascii_uppercase()) || filter.contains(code))
            && !filter.contains(code.to_ascii_lowercase())
    }

    /// Return true when a selected plain output mode replaces the existing report.
    pub fn render<'a>(
        &self,
        rows: impl Iterator<Item = (&'a str, Option<u64>, Option<u64>)>,
    ) -> Result<bool> {
        if self.quiet {
            return Ok(true);
        }
        if !(self.name_only || self.name_status || self.stat || self.shortstat) {
            return Ok(false);
        }
        let mut counts = [0usize; 3];
        let mut out = std::io::stdout().lock();
        for (path, before, after) in rows {
            let code = status(before, after);
            counts[match code {
                'A' => 0,
                'D' => 1,
                _ => 2,
            }] += 1;
            let name = if self.null {
                path.to_owned()
            } else {
                path.replace(['\t', '\n', '\r'], " ")
            };
            if self.stat {
                let size = |n: Option<u64>| n.map_or_else(|| "-".to_string(), |v| v.to_string());
                writeln!(
                    out,
                    "{code}\t{name} | {} -> {} bytes",
                    size(before),
                    size(after)
                )?;
            } else if !self.shortstat {
                if self.name_status {
                    write!(out, "{code}{}", if self.null { '\0' } else { '\t' })?;
                }
                write!(out, "{name}{}", if self.null { '\0' } else { '\n' })?;
            }
        }
        let [added, deleted, modified] = counts;
        if (self.stat || self.shortstat) && added + deleted + modified > 0 {
            writeln!(out, "{added} added, {deleted} deleted, {modified} modified")?;
        }
        Ok(true)
    }
}
