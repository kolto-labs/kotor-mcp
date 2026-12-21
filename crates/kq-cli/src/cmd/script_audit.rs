use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use kq_format::{ncs, ResType};
use kq_index::Index;
use odyssey_formats::gff::{FieldValue, GffStruct};
use serde::Serialize;

use crate::{container, read};

#[derive(Serialize)]
pub(super) struct ScriptCheck {
    owner: String,
    field: String,
    script: Option<String>,
    source: Option<String>,
    problem: Option<String>,
}

#[derive(Clone)]
struct ScriptTarget {
    source: Option<String>,
    problem: Option<String>,
}

pub(super) struct ScriptAudit<'a> {
    index: &'a Index,
    module: Option<&'a str>,
    targets: HashMap<String, ScriptTarget>,
    blueprints: HashSet<String>,
    pub(super) checks: Vec<ScriptCheck>,
}

impl<'a> ScriptAudit<'a> {
    pub(super) fn new(index: &'a Index, module: Option<&'a str>) -> Self {
        Self {
            index,
            module,
            targets: HashMap::new(),
            blueprints: HashSet::new(),
            checks: Vec::new(),
        }
    }

    pub(super) fn blueprint(&mut self, owner: &str, kind: &str, fields: &GffStruct) -> Result<()> {
        if self.blueprints.insert(owner.to_owned()) {
            self.scan(owner, "", kind, fields)?;
        }
        Ok(())
    }

    pub(super) fn scan(
        &mut self,
        owner: &str,
        prefix: &str,
        kind: &str,
        fields: &GffStruct,
    ) -> Result<()> {
        self.scan_fields(owner, prefix, event_fields(kind), fields)
    }

    pub(super) fn scan_fields(
        &mut self,
        owner: &str,
        prefix: &str,
        labels: &[&str],
        fields: &GffStruct,
    ) -> Result<()> {
        for label in labels {
            let Some(field) = fields.field(label) else {
                continue;
            };
            let (script, target) = match &field.value {
                FieldValue::ResRef(name) if name.is_empty() => continue,
                FieldValue::ResRef(name) => (Some(format!("{name}.ncs")), self.target(name)?),
                _ => (
                    None,
                    ScriptTarget {
                        source: None,
                        problem: Some("event script must be a ResRef".into()),
                    },
                ),
            };
            self.checks.push(ScriptCheck {
                owner: owner.into(),
                field: format!("{prefix}{label}"),
                script,
                source: target.source,
                problem: target.problem,
            });
        }
        Ok(())
    }

    fn target(&mut self, name: &str) -> Result<ScriptTarget> {
        let name = name.to_ascii_lowercase();
        if let Some(target) = self.targets.get(&name) {
            return Ok(target.clone());
        }
        let kind = ResType::from_extension("ncs").expect("registered NCS type");
        let resource = if self.module.is_some() {
            container::find_module_dependency(self.index, self.module, &name, &[kind])
        } else {
            self.index.resolve(&name, Some(kind))
        };
        let target = if let Some(resource) = resource {
            let source = self.index.virt_path(resource);
            let bytes =
                read::read(self.index, resource).with_context(|| format!("reading {source}"))?;
            let problem = ncs::read(&bytes, Path::new(&source))
                .err()
                .map(|error| error.to_string());
            ScriptTarget {
                source: Some(source),
                problem,
            }
        } else {
            ScriptTarget {
                source: None,
                problem: Some("missing compiled script".into()),
            }
        };
        self.targets.insert(name, target.clone());
        Ok(target)
    }
}

impl ScriptCheck {
    pub(super) fn valid(&self) -> bool {
        self.problem.is_none()
    }

    pub(super) fn print(&self) {
        println!(
            "{} {} -> {}: {}",
            self.owner,
            self.field,
            self.script.as_deref().unwrap_or("<invalid reference>"),
            self.problem.as_deref().unwrap_or("valid")
        );
    }
}

fn event_fields(kind: &str) -> &'static [&'static str] {
    match kind {
        "ifo" => &[
            "Mod_OnAcquirItem",
            "Mod_OnActvtItem",
            "Mod_OnClientEntr",
            "Mod_OnClientLeav",
            "Mod_OnHeartbeat",
            "Mod_OnModLoad",
            "Mod_OnModStart",
            "Mod_OnPlrDeath",
            "Mod_OnPlrDying",
            "Mod_OnPlrLvlUp",
            "Mod_OnPlrRest",
            "Mod_OnSpawnBtnDn",
            "Mod_OnUnAqreItem",
            "Mod_OnUsrDefined",
        ],
        "are" => &["OnEnter", "OnExit", "OnHeartbeat", "OnUserDefined"],
        "utc" => &[
            "ScriptAttacked",
            "ScriptDamaged",
            "ScriptDeath",
            "ScriptDialogue",
            "ScriptDisturbed",
            "ScriptEndDialogu",
            "ScriptEndRound",
            "ScriptHeartbeat",
            "ScriptOnBlocked",
            "ScriptOnNotice",
            "ScriptRested",
            "ScriptSpawn",
            "ScriptSpellAt",
            "ScriptUserDefine",
        ],
        "utd" | "utp" => &[
            "OnClick",
            "OnClosed",
            "OnDamaged",
            "OnDeath",
            "OnDisarm",
            "OnEndDialogue",
            "OnFailToOpen",
            "OnHeartbeat",
            "OnInvDisturbed",
            "OnLock",
            "OnMeleeAttacked",
            "OnOpen",
            "OnSpellCastAt",
            "OnTrapTriggered",
            "OnUnlock",
            "OnUsed",
            "OnUserDefined",
        ],
        "ute" => &[
            "OnEntered",
            "OnExhausted",
            "OnExit",
            "OnHeartbeat",
            "OnUserDefined",
        ],
        "utm" => &["OnOpenStore"],
        "utt" => &[
            "OnClick",
            "OnDisarm",
            "OnTrapTriggered",
            "ScriptHeartbeat",
            "ScriptOnEnter",
            "ScriptOnExit",
            "ScriptUserDefine",
        ],
        _ => &[],
    }
}
