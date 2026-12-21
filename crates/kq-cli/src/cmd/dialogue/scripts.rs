use anyhow::{bail, Result};
use kq_index::{Index, RootKind};
use odyssey_formats::gff::{FieldValue, GffFile, GffStruct};

use crate::cmd::script_audit::{ScriptAudit, ScriptCheck};

pub(super) fn check_scope(index: &Index, module: Option<&str>) -> Result<()> {
    match (index.kind, module) {
        (RootKind::Install, Some(module)) => {
            if !index
                .module_roots()
                .iter()
                .any(|name| name.eq_ignore_ascii_case(module))
            {
                bail!("no module root named {module}");
            }
        }
        (RootKind::Install, None) => {
            bail!("pass --script-module for a dialogue outside a module archive");
        }
        (_, Some(_)) => bail!("--script-module requires a game installation"),
        (_, None) => {}
    }
    Ok(())
}

// DialogueGraph::read verifies the shape of the node and link lists first.
fn list<'a>(parent: &'a GffStruct, name: &str) -> &'a [GffStruct] {
    match parent.field(name).map(|field| &field.value) {
        Some(FieldValue::List(items)) => items,
        _ => &[],
    }
}

pub(super) fn audit(
    index: &Index,
    module: Option<&str>,
    owner: &str,
    file: &GffFile,
) -> Result<Vec<ScriptCheck>> {
    let mut audit = ScriptAudit::new(index, module);
    audit.scan_fields(
        owner,
        "",
        &["EndConversation", "EndConverAbort"],
        &file.root,
    )?;
    let conditions = &["Active", "Active2"];
    for (position, link) in list(&file.root, "StartingList").iter().enumerate() {
        audit.scan_fields(
            owner,
            &format!("StartingList[{position}]."),
            conditions,
            link,
        )?;
    }
    for (nodes, links) in [("EntryList", "RepliesList"), ("ReplyList", "EntriesList")] {
        for (position, node) in list(&file.root, nodes).iter().enumerate() {
            let path = format!("{nodes}[{position}].");
            audit.scan_fields(owner, &path, &["Script", "Script2"], node)?;
            for (position, link) in list(node, links).iter().enumerate() {
                audit.scan_fields(
                    owner,
                    &format!("{path}{links}[{position}]."),
                    conditions,
                    link,
                )?;
            }
        }
    }
    Ok(audit.checks)
}
