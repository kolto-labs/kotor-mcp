//! `kq delta` — structural compare of two decoded resources.

mod git;
pub(crate) mod inventory;
pub(crate) mod lines;
mod ncs;

use std::path::PathBuf;

use anyhow::{bail, Result};
use serde::Serialize;

use kq_format::delta::{self, Op};

use crate::side::{self, Loaded};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Left side: ResRef, resource file, or JSON (`-` = stdin).
    #[arg(value_name = "LEFT")]
    left: String,

    /// Right side. Omit with `--shadow`.
    #[arg(value_name = "RIGHT")]
    right: Option<String>,

    /// Left copy from this container label (`kq which` / `cat --from`).
    #[arg(long, value_name = "NAME")]
    from: Option<String>,

    /// Right copy from this container label.
    #[arg(long = "against", value_name = "NAME")]
    against: Option<String>,

    /// Compare the copy the game loads to the next overshadowed copy. `RIGHT` is omitted.
    #[arg(long)]
    shadow: bool,

    /// Look up `RIGHT` in this other install (or compare the same ResRef across installs).
    #[arg(long, value_name = "PATH")]
    other: Option<PathBuf>,

    /// Include the `cat` envelope (path, offset, size), not just `content`.
    #[arg(long)]
    envelope: bool,

    #[command(flatten)]
    lines: lines::Options,

    /// Write the delta document to this file instead of stdout.
    #[arg(short = 'o', long, value_name = "FILE", help_heading = "Options")]
    output: Option<PathBuf>,
}

#[derive(Serialize)]
struct Report<'a> {
    schema: &'static str,
    left: &'a str,
    right: &'a str,
    equal: bool,
    changes: usize,
    ops: &'a [Op],
    #[serde(skip_serializing_if = "Option::is_none")]
    ncs: Option<ncs::Details>,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let mut style = ctx.out;
    if args.output.is_some() {
        style.color = false;
    }
    if args.lines.advanced.no_index {
        let right = args
            .right
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("--no-index requires two paths"))?;
        let paths = if args.lines.reverse {
            (right, args.left.as_str())
        } else {
            (args.left.as_str(), right)
        };
        return args.lines.git(paths, None, args.output.as_deref(), style);
    }
    let (mut left, mut right) = load_pair(ctx, &args, !args.envelope)?;
    if args.lines.reverse {
        std::mem::swap(&mut left, &mut right);
    }
    let both_ncs = kq_format::ncs::sniff(&left.raw) && kq_format::ncs::sniff(&right.raw);
    if args.lines.enabled() {
        return args
            .lines
            .run(&left, &right, both_ncs, args.output.as_deref(), style);
    }
    let ops = delta::diff(&left.value, &right.value);
    let ncs = both_ncs
        .then(|| ncs::compare(&left.raw, &right.raw))
        .transpose()?;
    let report = Report {
        schema: "kq-delta-1",
        left: &left.label,
        right: &right.label,
        equal: ops.is_empty() && ncs.as_ref().is_none_or(|detail| detail.exact),
        changes: ops.len(),
        ops: &ops,
        ncs,
    };

    if args.lines.quiet {
        return Ok(if report.equal { exit::OK } else { exit::DIFFER });
    }
    if let Some(path) = &args.output {
        let file = std::fs::File::create(path)?;
        serde_json::to_writer_pretty(std::io::BufWriter::new(file), &report)?;
    } else if ctx.out.text {
        print_text(ctx, &report);
    } else {
        ctx.out.json_value(&report)?;
    }

    Ok(if report.equal { exit::OK } else { exit::DIFFER })
}

fn load_pair(ctx: &Ctx, args: &Args, content_only: bool) -> Result<(Loaded, Loaded)> {
    if args.shadow {
        if args.right.is_some() {
            bail!("--shadow takes only LEFT (the ResRef)");
        }
        return side::load_shadow_pair(ctx, &args.left, content_only);
    }
    let from = args.from.as_deref().map(|f| ("--from", f));
    let load = |spec: &str, from, root| {
        if args.lines.hex && (spec == "-" || std::path::Path::new(spec).is_file()) {
            let raw = if spec == "-" {
                let mut data = Vec::new();
                std::io::Read::read_to_end(&mut std::io::stdin(), &mut data)?;
                data
            } else {
                std::fs::read(spec)?
            };
            return Ok(Loaded {
                label: spec.into(),
                raw,
                value: serde_json::Value::Null,
                opaque: true,
            });
        }
        side::load(ctx, spec, from, content_only, root)
    };
    let left = load(&args.left, from, None)?;
    let right_spec = args.right.as_deref().unwrap_or(&args.left);
    if args.right.is_none() && args.other.is_none() && args.against.is_none() {
        bail!("RIGHT is required unless --shadow, --against, or --other is set");
    }
    let other = args
        .other
        .as_deref()
        .filter(|_| !looks_like_file(right_spec));
    let right = load(
        right_spec,
        args.against.as_deref().map(|f| ("--against", f)),
        other,
    )?;
    Ok((left, right))
}

fn looks_like_file(spec: &str) -> bool {
    spec.contains('/') || spec.contains('\\') || std::path::Path::new(spec).exists()
}

fn print_text(ctx: &Ctx, report: &Report<'_>) {
    println!("--- {}", report.left);
    println!("+++ {}", report.right);
    if let Some(detail) = &report.ncs {
        if let Some(first) = &detail.first_difference {
            println!("First NCS byte difference at file offset {}", first.offset);
        }
        if let Some(code) = &detail.first_code_difference {
            println!(
                "First post-header difference at {}: {} -> {}",
                code.offset, detail.left["code_location"], detail.right["code_location"]
            );
        }
    }
    if report.equal {
        println!("(no changes)");
        return;
    }
    for op in report.ops {
        let path = delta::pointer_to_gron(op.path());
        let path = if path.is_empty() {
            "<root>"
        } else {
            path.as_str()
        };
        match op {
            Op::Remove { old, .. } => {
                println!("{}", ctx.out.minus(&format!("- {path} = {}", fmt_old(old))));
            }
            Op::Add { value, .. } => {
                println!(
                    "{}",
                    ctx.out.plus(&format!("+ {path} = {}", compact(value)))
                );
            }
            Op::Replace { old, value, .. } => {
                println!("{}", ctx.out.minus(&format!("- {path} = {}", fmt_old(old))));
                println!(
                    "{}",
                    ctx.out.plus(&format!("+ {path} = {}", compact(value)))
                );
            }
        }
    }
}

fn fmt_old(old: &Option<serde_json::Value>) -> String {
    match old {
        Some(v) => compact(v),
        None => "…".into(),
    }
}

fn compact(v: &serde_json::Value) -> String {
    if v.is_object() || v.is_array() {
        let s = serde_json::to_string(v).unwrap_or_else(|_| v.to_string());
        if s.len() > 80 {
            return format!("{}… ({} bytes)", &s[..77], s.len());
        }
        return s;
    }
    match v {
        serde_json::Value::String(s) => serde_json::Value::String(s.clone()).to_string(),
        other => other.to_string(),
    }
}
