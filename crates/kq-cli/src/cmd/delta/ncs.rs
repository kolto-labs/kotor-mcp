//! Supplement the decoded JSON delta with evidence from both raw NCS payloads.
use anyhow::{Context, Result};
use kq_ncs::compare::{Artifact, Location};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Serialize)]
pub(super) struct Details {
    pub exact: bool,
    pub left: Value,
    pub right: Value,
    pub first_difference: Option<Difference>,
    pub first_code_difference: Option<Difference>,
}

#[derive(Serialize)]
pub(super) struct Difference {
    pub offset: usize,
    left: Option<u8>,
    right: Option<u8>,
}

pub(super) fn compare(a: &[u8], b: &[u8]) -> Result<Details> {
    let left = Artifact::new(a).context("invalid NCS V1.0 header on left")?;
    let right = Artifact::new(b).context("invalid NCS V1.0 header on right")?;
    let diff = left.compare(&right);
    let at = |offset| Difference {
        offset,
        left: a.get(offset).copied(),
        right: b.get(offset).copied(),
    };
    Ok(Details {
        exact: diff.first_difference.is_none(),
        left: describe(a, &left, diff.first_code_difference),
        right: describe(b, &right, diff.first_code_difference),
        first_difference: diff.first_difference.map(at),
        first_code_difference: diff.first_code_difference.map(at),
    })
}

fn describe(bytes: &[u8], artifact: &Artifact<'_>, at: Option<usize>) -> Value {
    let location = at.map(|at| match artifact.locate(at) {
        Location::Eof => json!({"kind": "eof"}),
        Location::Trailer => json!({"kind": "trailer"}),
        Location::Undecodable { offset } => json!({"kind": "undecodable", "offset": offset}),
        Location::Instruction {
            offset,
            op,
            field,
            target,
        } => json!({
            "kind": "instruction", "offset": offset, "op": op, "field": field, "target": target
        }),
    });
    json!({
        "size": bytes.len(),
        "declared_size": artifact.declared_size,
        "sha256": format!("{:x}", Sha256::digest(bytes)),
        "code_location": location
    })
}
