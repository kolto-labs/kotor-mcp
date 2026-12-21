use std::collections::HashMap;

use anyhow::{Context, Result};
use kq_format::ResType;
use kq_index::Index;
use odyssey_formats::dlg::DialogueGraph;
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions};
use serde::Serialize;

use crate::cmd::{dialogue, script_audit::ScriptAudit};
use crate::{container, read};

pub(super) struct Placement<'a> {
    pub(super) area: &'a str,
    pub(super) list: &'static str,
    pub(super) index: Option<usize>,
}

#[derive(Serialize)]
pub(super) struct ConversationCheck {
    area: String,
    list: &'static str,
    index: Option<usize>,
    owner: String,
    dialogue: Option<String>,
    #[serde(flatten)]
    target: DialogueTarget,
}

#[derive(Clone, Serialize)]
struct DialogueTarget {
    source: Option<String>,
    dangling_links: Vec<String>,
    problem: Option<String>,
}

pub(super) struct ConversationAudit<'a> {
    index: &'a Index,
    module: Option<&'a str>,
    targets: HashMap<String, DialogueTarget>,
    pub(super) checks: Vec<ConversationCheck>,
}

impl<'a> ConversationAudit<'a> {
    pub(super) fn new(index: &'a Index, module: Option<&'a str>) -> Self {
        Self {
            index,
            module,
            targets: HashMap::new(),
            checks: Vec::new(),
        }
    }

    pub(super) fn inspect(
        &mut self,
        placement: &Placement<'_>,
        owner: &str,
        field: &FieldValue,
        scripts: Option<&mut ScriptAudit<'_>>,
    ) -> Result<()> {
        let FieldValue::ResRef(name) = field else {
            self.unavailable(placement, owner, "Conversation must be a ResRef".into());
            return Ok(());
        };
        if !name.is_empty() {
            let target = self.target(name, scripts)?;
            self.record(placement, owner, Some(format!("{name}.dlg")), target);
        }
        Ok(())
    }

    pub(super) fn unavailable(&mut self, placement: &Placement<'_>, owner: &str, problem: String) {
        self.record(placement, owner, None, DialogueTarget::problem(problem));
    }

    fn record(
        &mut self,
        placement: &Placement<'_>,
        owner: &str,
        dialogue: Option<String>,
        target: DialogueTarget,
    ) {
        self.checks.push(ConversationCheck {
            area: placement.area.into(),
            list: placement.list,
            index: placement.index,
            owner: owner.into(),
            dialogue,
            target,
        });
    }

    fn target(
        &mut self,
        name: &str,
        scripts: Option<&mut ScriptAudit<'_>>,
    ) -> Result<DialogueTarget> {
        let name = name.to_ascii_lowercase();
        if let Some(target) = self.targets.get(&name) {
            return Ok(target.clone());
        }

        let kind = ResType::from_extension("dlg").expect("registered DLG type");
        let mut target = DialogueTarget::problem("missing dialogue".into());
        if let Some(resource) =
            container::find_module_dependency(self.index, self.module, &name, &[kind])
        {
            let source = self.index.virt_path(resource);
            let bytes =
                read::read(self.index, resource).with_context(|| format!("reading {source}"))?;
            match GffFile::parse_with(&bytes, &source, GffParseOptions::lenient()) {
                Ok(file) => match DialogueGraph::read(&file) {
                    Ok(graph) => {
                        target.problem = None;
                        target.dangling_links = graph
                            .dangling_links()
                            .map(|link| link.site.to_string())
                            .collect();
                        if let Some(audit) = scripts {
                            dialogue::scripts::scan(audit, &source, &file)?;
                        }
                    }
                    Err(error) => target.problem = Some(error.to_string()),
                },
                Err(error) => target.problem = Some(error.to_string()),
            }
            target.source = Some(source);
        }

        self.targets.insert(name, target.clone());
        Ok(target)
    }
}

impl DialogueTarget {
    fn problem(problem: String) -> Self {
        Self {
            source: None,
            dangling_links: Vec::new(),
            problem: Some(problem),
        }
    }
}

impl ConversationCheck {
    pub(super) fn valid(&self) -> bool {
        self.target.problem.is_none() && self.target.dangling_links.is_empty()
    }

    pub(super) fn print(&self) {
        let state = self.target.problem.as_deref().unwrap_or_else(|| {
            if self.target.dangling_links.is_empty() {
                "valid"
            } else {
                "dangling dialogue links"
            }
        });
        let position = self.index.map_or_else(
            || self.list.to_owned(),
            |index| format!("{}[{index}]", self.list),
        );
        println!(
            "{} {} {}: {}",
            self.area,
            position,
            self.dialogue.as_deref().unwrap_or("<unknown dialogue>"),
            state,
        );
    }
}
