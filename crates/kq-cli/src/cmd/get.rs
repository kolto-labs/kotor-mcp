//! `kq get` — read one resource field/cell/entry or full resource.

use anyhow::Result;

use crate::cmd::cat;
use crate::edit_target::load_doc;
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource to read: ResRef, resource file, or `kq-typed-1` JSON.
    #[arg(value_name = "TARGET")]
    target: String,

    /// Field/cell/entry path (GFF `A.B[3].C`, 2DA `row.col` or `@label.col`,
    /// TLK `strref.field`, SSF `LABEL`). Without PATH, behaves like `kq cat`.
    #[arg(value_name = "PATH")]
    path: Option<String>,

    /// Read from this container label or archive path.
    #[arg(long, value_name = "NAME")]
    from: Option<String>,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let Some(path) = args.path.as_deref() else {
        return cat::run(ctx, cat::Args::for_get(args.target, args.from));
    };

    let loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let val = kq_edit::ops::get(&loaded.doc, path)?;

    if ctx.out.text {
        match val {
            serde_json::Value::String(s) => println!("{s}"),
            serde_json::Value::Number(n) => println!("{n}"),
            serde_json::Value::Bool(b) => println!("{b}"),
            other => println!("{}", serde_json::to_string_pretty(&other)?),
        }
    } else {
        ctx.out.json_value(&serde_json::json!({
            "target": loaded.label,
            "path": path,
            "value": val,
        }))?;
    }
    Ok(exit::OK)
}
