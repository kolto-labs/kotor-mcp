//! Validate texture-info sidecars or indexed TXI resources.

use std::{fs, path::Path};

use anyhow::{ensure, Context, Result};
use kq_format::ResType;
use odyssey_formats::txi::{Corners, TxiFile};
use serde_json::json;

use crate::{exit, parse_ref, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// A path to a TXI file or its resource name in the install.
    target: String,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let path = Path::new(&args.target);
    let (label, bytes) = if path.is_file() {
        (args.target.clone(), fs::read(path)?)
    } else {
        let txi = ResType::from_extension("txi").expect("TXI resource type");
        let (name, restype) = parse_ref(&args.target, None)?;
        ensure!(
            restype.is_none_or(|kind| kind == txi),
            "expected a TXI resource"
        );
        let index = ctx.index()?;
        let resource = index
            .resolve(&name, Some(txi))
            .with_context(|| format!("TXI resource {name} was not found"))?;
        (index.virt_path(resource), read::read(&index, resource)?)
    };
    let result = TxiFile::parse(&bytes).and_then(|file| {
        file.validate()?;
        let upper_left = file
            .coordinates(Corners::UpperLeft)?
            .map(|points| points.len());
        let lower_right = file
            .coordinates(Corners::LowerRight)?
            .map(|points| points.len());
        Ok((upper_left, lower_right))
    });
    match result {
        Ok((upper_left, lower_right)) => {
            if ctx.out.text {
                println!("{label} passed TXI validation");
            } else {
                ctx.out.json_value(&json!({
                    "source": label,
                    "valid": true,
                    "upper_left_coordinates": upper_left,
                    "lower_right_coordinates": lower_right,
                }))?;
            }
            Ok(exit::OK)
        }
        Err(error) => {
            eprintln!("{label}: {error}");
            if !ctx.out.text {
                ctx.out.json_value(&json!({
                    "source": label,
                    "valid": false,
                    "line": error.line,
                    "message": error.message,
                }))?;
            }
            Ok(exit::FAILURE)
        }
    }
}
