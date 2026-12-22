use std::collections::HashMap;

use anyhow::{Context, Result};
use kq_edit::camera::{check_dialogue_cameras, DialogueCameraCheck};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    static_cameras: Option<StaticCameraCheck>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum StaticCameraCheck {
    Checked(DialogueCameraCheck),
    Unavailable { problem: String },
}

#[derive(Clone, Serialize)]
struct DialogueTarget {
    source: Option<String>,
    dangling_links: Vec<String>,
    problem: Option<String>,
}

struct CachedDialogue {
    target: DialogueTarget,
    file: Option<GffFile>,
}

pub(super) struct ConversationAudit<'a> {
    index: &'a Index,
    module: Option<&'a str>,
    cameras: bool,
    targets: HashMap<String, CachedDialogue>,
    pub(super) checks: Vec<ConversationCheck>,
}

impl<'a> ConversationAudit<'a> {
    pub(super) fn new(index: &'a Index, module: Option<&'a str>, cameras: bool) -> Self {
        Self {
            index,
            module,
            cameras,
            targets: HashMap::new(),
            checks: Vec::new(),
        }
    }

    pub(super) fn inspect(
        &mut self,
        placement: &Placement<'_>,
        owner: &str,
        field: &FieldValue,
        git: &GffFile,
        scripts: Option<&mut ScriptAudit<'_>>,
    ) -> Result<()> {
        let FieldValue::ResRef(name) = field else {
            self.unavailable(placement, owner, "Conversation must be a ResRef".into());
            return Ok(());
        };
        if !name.is_empty() {
            let cached = self.target(name, scripts)?;
            let static_cameras =
                cached
                    .file
                    .as_ref()
                    .map(|file| match check_dialogue_cameras(file, git) {
                        Ok(check) => StaticCameraCheck::Checked(check),
                        Err(error) => StaticCameraCheck::Unavailable {
                            problem: error.to_string(),
                        },
                    });
            let target = cached.target.clone();
            self.record(
                placement,
                owner,
                Some(format!("{name}.dlg")),
                target,
                static_cameras,
            );
        }
        Ok(())
    }

    pub(super) fn unavailable(&mut self, placement: &Placement<'_>, owner: &str, problem: String) {
        self.record(
            placement,
            owner,
            None,
            DialogueTarget::problem(problem),
            None,
        );
    }

    fn record(
        &mut self,
        placement: &Placement<'_>,
        owner: &str,
        dialogue: Option<String>,
        target: DialogueTarget,
        static_cameras: Option<StaticCameraCheck>,
    ) {
        self.checks.push(ConversationCheck {
            area: placement.area.into(),
            list: placement.list,
            index: placement.index,
            owner: owner.into(),
            dialogue,
            target,
            static_cameras,
        });
    }

    fn target(
        &mut self,
        name: &str,
        scripts: Option<&mut ScriptAudit<'_>>,
    ) -> Result<&CachedDialogue> {
        let name = name.to_ascii_lowercase();
        let entry = match self.targets.entry(name.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) => return Ok(entry.into_mut()),
            std::collections::hash_map::Entry::Vacant(entry) => entry,
        };

        let kind = ResType::from_extension("dlg").expect("registered DLG type");
        let mut target = DialogueTarget::problem("missing dialogue".into());
        let mut decoded = None;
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
                        decoded = self.cameras.then_some(file);
                    }
                    Err(error) => target.problem = Some(error.to_string()),
                },
                Err(error) => target.problem = Some(error.to_string()),
            }
            target.source = Some(source);
        }

        Ok(entry.insert(CachedDialogue {
            target,
            file: decoded,
        }))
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
        self.target.problem.is_none()
            && self.target.dangling_links.is_empty()
            && self
                .static_cameras
                .as_ref()
                .is_none_or(StaticCameraCheck::valid)
    }

    pub(super) fn print(&self) {
        let link_state = if !self.target.dangling_links.is_empty() {
            "dangling dialogue links"
        } else if !self
            .static_cameras
            .as_ref()
            .is_none_or(StaticCameraCheck::valid)
        {
            "invalid static cameras"
        } else {
            "valid"
        };
        let state = self.target.problem.as_deref().unwrap_or(link_state);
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
        if let Some(cameras) = &self.static_cameras {
            match cameras {
                StaticCameraCheck::Checked(check) => {
                    for reference in &check.references {
                        let id = reference.camera_id.map_or_else(
                            || "<missing or malformed>".to_owned(),
                            |id| id.to_string(),
                        );
                        println!(
                            "  EntryList[{}] CameraID {id}: {}",
                            reference.entry, reference.status,
                        );
                    }
                    if !check.invalid_camera_rows.is_empty() {
                        println!("  Invalid camera rows: {:?}", check.invalid_camera_rows);
                    }
                    if !check.duplicate_camera_ids.is_empty() {
                        println!("  Duplicate camera IDs: {:?}", check.duplicate_camera_ids);
                    }
                }
                StaticCameraCheck::Unavailable { problem } => println!("  {problem}"),
            }
        }
    }
}

impl StaticCameraCheck {
    fn valid(&self) -> bool {
        matches!(self, Self::Checked(check) if check.valid)
    }
}
