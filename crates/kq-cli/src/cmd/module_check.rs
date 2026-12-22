mod audio;
mod conversations;
mod sounds;

use super::layout_check::{check_indexed, IndexedReport, LayoutOptions};
use super::script_audit::{ScriptAudit, ScriptCheck};
use anyhow::{bail, Context, Result};
use audio::{AudioAudit, AudioCheck};
use conversations::{ConversationAudit, ConversationCheck, Placement};
use kq_format::{ifo, ResType};
use kq_index::{Resource, RootKind};
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions, GffStruct};
use serde::Serialize;
use sounds::{SoundAudit, SoundCheck};

use crate::{container, exit, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Module root in the installation. Omit for a standalone capsule.
    module: Option<String>,
    /// Check every declared area, including the entry area's membership in the IFO list.
    #[arg(long)]
    all_areas: bool,
    /// Audit linked destination modules and waypoint or door tags.
    #[arg(long)]
    links: bool,
    /// Check the native blueprints referenced by area placements.
    #[arg(long)]
    blueprints: bool,
    /// Check compiled scripts bound to module, area and placed-object events.
    #[arg(long)]
    scripts: bool,
    /// Check area music and ambient-sound table rows and audio assets.
    #[arg(long)]
    audio: bool,
    /// Check audio clips named by placed sound emitters and their UTS blueprints.
    #[arg(long)]
    sound_emitters: bool,
    /// Audit conversation links on placed creatures, doors and placeables.
    #[arg(long)]
    dialogues: bool,
    /// With dialogues enabled, check static camera references against each placement's area.
    #[arg(long, requires = "dialogues")]
    dialogue_cameras: bool,
    /// Audit room placement, visibility, and walkmesh transitions.
    #[arg(long)]
    layout: bool,
    /// With layout enabled, audit indexed model pairs and direct material dependencies.
    #[arg(long, requires = "layout")]
    layout_models: bool,
    /// Recover supported retail layout variants and include source diagnostics.
    #[arg(long, requires = "layout")]
    layout_compatible: bool,
}

#[derive(Serialize)]
struct ResourceCheck {
    resource: String,
    source: Option<String>,
    problem: Option<String>,
}

#[derive(Serialize)]
struct Report {
    module: String,
    entry_area: Option<String>,
    valid: bool,
    resources: Vec<ResourceCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<Vec<LinkCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blueprints: Option<Vec<BlueprintCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scripts: Option<Vec<ScriptCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dialogues: Option<Vec<ConversationCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layouts: Option<Vec<AreaLayoutCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<Vec<AudioCheck>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sound_emitters: Option<Vec<SoundCheck>>,
}

#[derive(Serialize)]
struct AreaLayoutCheck {
    area: String,
    valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    checked: Option<IndexedReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

impl AreaLayoutCheck {
    fn inspect(
        index: &kq_index::Index,
        area: &str,
        module: Option<&str>,
        compatible: bool,
        models: bool,
    ) -> Self {
        match check_indexed(
            index,
            area,
            module,
            LayoutOptions {
                walkmeshes: true,
                models,
                compatible,
            },
        ) {
            Ok(checked) => Self {
                area: area.into(),
                valid: checked.report.valid(),
                checked: Some(checked),
                problem: None,
            },
            Err(error) => Self {
                area: area.into(),
                valid: false,
                checked: None,
                problem: Some(format!("{error:#}")),
            },
        }
    }

    fn print(&self) {
        println!("{} room layout", self.area);
        if let Some(checked) = &self.checked {
            checked.report.print();
        } else if let Some(problem) = &self.problem {
            println!("{problem}");
        }
    }
}

#[derive(Serialize)]
struct LinkCheck {
    area: String,
    kind: String,
    index: usize,
    module: Option<String>,
    tag: Option<String>,
    problem: Option<String>,
}

#[derive(Serialize)]
struct BlueprintCheck {
    area: String,
    list: &'static str,
    index: Option<usize>,
    resource: Option<String>,
    source: Option<String>,
    problem: Option<String>,
}

fn string_field<'a>(s: &'a GffStruct, name: &str) -> Option<&'a str> {
    match &s.field(name)?.value {
        FieldValue::ExoString(v) | FieldValue::ResRef(v) => Some(v),
        _ => None,
    }
}
fn list_field<'a>(s: &'a GffStruct, name: &str) -> Option<&'a [GffStruct]> {
    match &s.field(name)?.value {
        FieldValue::List(v) => Some(v),
        _ => None,
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let index = ctx.index()?;
    let module = match (&index.kind, &args.module) {
        (RootKind::Install, Some(module)) => module.clone(),
        (RootKind::Capsule, None) => index.root.display().to_string(),
        (RootKind::Install, None) => bail!("specify a module root, such as study"),
        _ => bail!("select an installation and module, or pass a standalone module capsule"),
    };
    if args.links && (!matches!(index.kind, RootKind::Install) || args.module.is_none()) {
        bail!("--links requires a named module in an installation");
    }
    let find = |resref: &str, extension: &str| -> Result<Option<&Resource>> {
        let kind = ResType::from_extension(extension).expect("registered module resource type");
        if let Some(module) = &args.module {
            container::find_in_module(&index, resref, Some(kind), module)
        } else {
            Ok(index.resolve(resref, Some(kind)))
        }
    };
    let inspect = |resref: &str,
                   extension: &str,
                   expected: &str|
     -> Result<(ResourceCheck, Option<GffFile>)> {
        let resource = format!("{resref}.{extension}");
        let Some(entry) = find(resref, extension)? else {
            return Ok((
                ResourceCheck {
                    resource,
                    source: None,
                    problem: Some("missing resource".into()),
                },
                None,
            ));
        };
        let source = index.virt_path(entry);
        let bytes = read::read(&index, entry).with_context(|| format!("reading {source}"))?;
        let (file, problem) = match GffFile::parse_with(&bytes, &source, GffParseOptions::lenient())
        {
            Ok(file) if file.type_name().trim() == expected => (Some(file), None),
            Ok(file) => (
                None,
                Some(format!(
                    "expected {expected}, found {}",
                    file.type_name().trim()
                )),
            ),
            Err(error) => (None, Some(error.to_string())),
        };
        Ok((
            ResourceCheck {
                resource,
                source: Some(source),
                problem,
            },
            file,
        ))
    };
    let (mut module_check, ifo) = inspect("module", "ifo", "IFO")?;
    let entry_area = ifo.as_ref().and_then(ifo::entry_area);
    if ifo.is_some() && entry_area.is_none() {
        module_check.problem = Some("Mod_Entry_Area must be a nonempty ResRef".into());
    }
    let mut areas = entry_area.into_iter().collect::<Vec<_>>();
    if args.all_areas {
        if let Some(ifo) = ifo.as_ref() {
            match ifo::declared_areas(ifo) {
                Ok(declared) => {
                    let entry = entry_area.unwrap_or_default();
                    if entry_area.is_some()
                        && !declared.iter().any(|area| area.eq_ignore_ascii_case(entry))
                    {
                        module_check.problem =
                            Some(format!("entry area `{entry}` is absent from Mod_Area_list"));
                    }
                    areas.extend(
                        declared
                            .into_iter()
                            .filter(|area| !area.eq_ignore_ascii_case(entry)),
                    );
                }
                Err(problem) => {
                    module_check.problem.get_or_insert(problem);
                }
            }
        }
    }
    let mut scripts = args
        .scripts
        .then(|| ScriptAudit::new(&index, args.module.as_deref()));
    if let (Some(audit), Some(ifo), Some(source)) = (&mut scripts, &ifo, &module_check.source) {
        audit.scan(source, "", "ifo", &ifo.root)?;
    }
    let mut resources = vec![module_check];
    let mut links = Vec::new();
    let mut blueprints = Vec::new();
    let mut layouts = Vec::new();
    let mut audio = args
        .audio
        .then(|| AudioAudit::new(&index, args.module.as_deref()));
    let mut sounds = args
        .sound_emitters
        .then(|| SoundAudit::new(&index, args.module.as_deref()));
    let mut conversations = args
        .dialogues
        .then(|| ConversationAudit::new(&index, args.module.as_deref(), args.dialogue_cameras));
    for area in areas {
        let area = area.to_ascii_lowercase();
        if args.layout {
            layouts.push(AreaLayoutCheck::inspect(
                &index,
                &area,
                args.module.as_deref(),
                args.layout_compatible,
                args.layout_models,
            ));
        }
        let (check, area_file) = inspect(&area, "are", "ARE")?;
        if let (Some(audit), Some(file), Some(source)) = (&mut scripts, area_file, &check.source) {
            audit.scan(source, "", "are", &file.root)?;
        }
        resources.push(check);
        let (check, git) = inspect(&area, "git", "GIT")?;
        if let (Some(git), Some(source)) = (git, &check.source) {
            if let Some(audit) = &mut audio {
                audit.scan(&area, &git.root);
            }
            if let Some(audit) = &mut sounds {
                audit.scan(&area, source, &git.root);
            }
            if args.links {
                audit_links(&index, &area, &git, &mut links)?;
            }
            if args.blueprints || args.scripts || args.dialogues {
                audit_placements(
                    &index,
                    args.module.as_deref(),
                    &area,
                    source,
                    &git,
                    PlacementAudits {
                        blueprints: args.blueprints.then_some(&mut blueprints),
                        scripts: scripts.as_mut(),
                        conversations: conversations.as_mut(),
                    },
                )?;
            }
        }
        resources.push(check);
    }
    let valid = resources.iter().all(|resource| resource.problem.is_none())
        && links.iter().all(|link| link.problem.is_none())
        && blueprints.iter().all(|check| check.problem.is_none())
        && layouts.iter().all(|layout| layout.valid)
        && audio
            .as_ref()
            .is_none_or(|audit| audit.checks.iter().all(|check| check.problem.is_none()))
        && sounds
            .as_ref()
            .is_none_or(|audit| audit.checks.iter().all(|check| check.problem.is_none()))
        && scripts
            .as_ref()
            .is_none_or(|audit| audit.checks.iter().all(ScriptCheck::valid))
        && conversations
            .as_ref()
            .is_none_or(|audit| audit.checks.iter().all(ConversationCheck::valid));
    let report = Report {
        module,
        entry_area: entry_area.map(str::to_owned),
        valid,
        resources,
        links: args.links.then_some(links),
        blueprints: args.blueprints.then_some(blueprints),
        scripts: scripts.map(|audit| audit.checks),
        dialogues: conversations.map(|audit| audit.checks),
        layouts: args.layout.then_some(layouts),
        audio: audio.map(|audit| audit.checks),
        sound_emitters: sounds.map(|audit| audit.checks),
    };
    if ctx.out.text {
        println!("Module {}", report.module);
        if let Some(links) = &report.links {
            for link in links {
                println!(
                    "{} {} {} -> {} / {}: {}",
                    link.area,
                    link.kind,
                    link.index,
                    link.module.as_deref().unwrap_or("<missing module>"),
                    link.tag.as_deref().unwrap_or("<missing tag>"),
                    link.problem.as_deref().unwrap_or("valid")
                );
            }
        }
        if let Some(blueprints) = &report.blueprints {
            for check in blueprints {
                let position = check.index.map_or_else(
                    || check.list.to_owned(),
                    |index| format!("{}[{index}]", check.list),
                );
                println!(
                    "{} {} {}: {}",
                    check.area,
                    position,
                    check.resource.as_deref().unwrap_or("<invalid reference>"),
                    check.problem.as_deref().unwrap_or("valid"),
                );
            }
        }
        if let Some(scripts) = &report.scripts {
            for script in scripts {
                script.print();
            }
        }
        if let Some(dialogues) = &report.dialogues {
            for dialogue in dialogues {
                dialogue.print();
            }
        }
        if let Some(layouts) = &report.layouts {
            for layout in layouts {
                layout.print();
            }
        }
        if let Some(audio) = &report.audio {
            for check in audio {
                check.print();
            }
        }
        if let Some(sounds) = &report.sound_emitters {
            for check in sounds {
                check.print();
            }
        }
        for result in &report.resources {
            println!(
                "{}: {}",
                result.resource,
                result.problem.as_deref().unwrap_or("valid")
            );
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if valid { exit::OK } else { exit::DIFFER })
}

struct PlacementAudits<'a, 'index> {
    blueprints: Option<&'a mut Vec<BlueprintCheck>>,
    scripts: Option<&'a mut ScriptAudit<'index>>,
    conversations: Option<&'a mut ConversationAudit<'index>>,
}

fn audit_placements(
    index: &kq_index::Index,
    module: Option<&str>,
    area: &str,
    source: &str,
    git: &GffFile,
    mut audits: PlacementAudits<'_, '_>,
) -> Result<()> {
    for (list, extension, label) in [
        ("Creature List", "utc", "TemplateResRef"),
        ("Door List", "utd", "TemplateResRef"),
        ("Encounter List", "ute", "TemplateResRef"),
        ("Placeable List", "utp", "TemplateResRef"),
        ("SoundList", "uts", "TemplateResRef"),
        ("StoreList", "utm", "ResRef"),
        ("TriggerList", "utt", "TemplateResRef"),
        ("WaypointList", "utw", "TemplateResRef"),
    ] {
        let audit_conversation =
            audits.conversations.is_some() && matches!(extension, "utc" | "utd" | "utp");
        if audits.blueprints.is_none() && audits.scripts.is_none() && !audit_conversation {
            continue;
        }
        let Some(field) = git.root.field(list) else {
            continue;
        };
        let FieldValue::List(items) = &field.value else {
            if let Some(audit) = audits
                .conversations
                .as_deref_mut()
                .filter(|_| audit_conversation)
            {
                audit.unavailable(
                    &Placement {
                        area,
                        list,
                        index: None,
                    },
                    source,
                    "expected a placement list".into(),
                );
            }
            if let Some(out) = audits.blueprints.as_deref_mut() {
                out.push(BlueprintCheck {
                    area: area.into(),
                    list,
                    index: None,
                    resource: None,
                    source: None,
                    problem: Some("expected a placement list".into()),
                });
            }
            continue;
        };
        let kind = ResType::from_extension(extension).expect("registered blueprint type");
        for (position, item) in items.iter().enumerate() {
            if let Some(audit) = audits.scripts.as_deref_mut() {
                audit.scan(source, &format!("{list}[{position}]."), extension, item)?;
            }
            let placement = Placement {
                area,
                list,
                index: Some(position),
            };
            let mut conversations = if audit_conversation {
                audits.conversations.as_deref_mut()
            } else {
                None
            };
            if let (Some(audit), Some(field)) =
                (conversations.as_deref_mut(), item.field("Conversation"))
            {
                audit.inspect(
                    &placement,
                    source,
                    &field.value,
                    git,
                    audits.scripts.as_deref_mut(),
                )?;
                // The inline field replaces the blueprint value, even when blank.
                conversations = None;
            }
            if conversations.is_none() && audits.blueprints.is_none() && audits.scripts.is_none() {
                continue;
            }
            let mut check = BlueprintCheck {
                area: area.into(),
                list,
                index: Some(position),
                resource: None,
                source: None,
                problem: None,
            };
            match item.field(label).map(|field| &field.value) {
                // Waypoints can carry all placement data inline without a UTW.
                None if extension == "utw" => continue,
                Some(FieldValue::ResRef(name)) if extension == "utw" && name.is_empty() => continue,
                Some(FieldValue::ResRef(name)) if !name.is_empty() => {
                    check.resource = Some(format!("{name}.{extension}"));
                    let entry = container::find_module_dependency(index, module, name, &[kind]);
                    if let Some(entry) = entry {
                        let source = index.virt_path(entry);
                        let bytes = read::read(index, entry)
                            .with_context(|| format!("reading {source}"))?;
                        check.problem = match GffFile::parse_with(
                            &bytes,
                            &source,
                            GffParseOptions::lenient(),
                        ) {
                            Ok(file) if file.type_name().trim().eq_ignore_ascii_case(extension) => {
                                if let Some(audit) = audits.scripts.as_deref_mut() {
                                    audit.blueprint(&source, extension, &file.root)?;
                                }
                                if let (Some(audit), Some(field)) = (
                                    conversations.as_deref_mut(),
                                    file.root.field("Conversation"),
                                ) {
                                    audit.inspect(
                                        &placement,
                                        &source,
                                        &field.value,
                                        git,
                                        audits.scripts.as_deref_mut(),
                                    )?;
                                }
                                None
                            }
                            Ok(file) => Some(format!(
                                "expected {}, found {}",
                                extension.to_ascii_uppercase(),
                                file.type_name().trim()
                            )),
                            Err(error) => Some(error.to_string()),
                        };
                        check.source = Some(source);
                    } else {
                        check.problem = Some("missing blueprint".into());
                    }
                }
                _ => check.problem = Some(format!("{label} must be a nonempty ResRef")),
            }
            if let (Some(audit), Some(problem)) = (conversations, &check.problem) {
                let blueprint = check.resource.as_deref().unwrap_or(label);
                audit.unavailable(
                    &placement,
                    source,
                    format!("cannot inspect {blueprint}: {problem}"),
                );
            }
            if let Some(out) = audits.blueprints.as_deref_mut() {
                out.push(check);
            }
        }
    }
    Ok(())
}

fn native_link_destination(item: &GffStruct) -> Option<(&str, &str)> {
    let tag = match item.field("LinkedTo").map(|f| &f.value) {
        None => "",
        Some(FieldValue::ExoString(value)) => value,
        _ => return None,
    };
    let module = match item.field("LinkedToModule").map(|f| &f.value) {
        None => "",
        Some(FieldValue::ResRef(value)) => value,
        _ => return None,
    };
    Some((module, tag))
}

fn audit_links(
    index: &kq_index::Index,
    area: &str,
    git: &GffFile,
    out: &mut Vec<LinkCheck>,
) -> Result<()> {
    for (list, kind) in [("TriggerList", "trigger"), ("Door List", "door")] {
        let Some(items) = list_field(&git.root, list) else {
            if git.root.field(list).is_some() {
                out.push(LinkCheck {
                    area: area.into(),
                    kind: kind.into(),
                    index: 0,
                    module: None,
                    tag: None,
                    problem: Some(format!("malformed {list}")),
                });
            }
            continue;
        };
        for (i, item) in items.iter().enumerate() {
            let destination = native_link_destination(item);
            let flags = match item.field("LinkedToFlags").map(|f| &f.value) {
                None if item.field("LinkedTo").is_none()
                    && item.field("LinkedToModule").is_none() =>
                {
                    continue
                }
                Some(FieldValue::Byte(0)) if destination == Some(("", "")) => continue,
                None => 255,
                Some(FieldValue::Byte(v)) => *v,
                _ => 255,
            };
            let (module, tag) = destination.unwrap_or_default();
            let module = (!module.is_empty()).then_some(module);
            let tag = (!tag.is_empty()).then_some(tag);
            let mut finding = LinkCheck {
                area: area.into(),
                kind: kind.into(),
                index: i,
                module: module.map(str::to_owned),
                tag: tag.map(str::to_owned),
                problem: None,
            };
            finding.problem = match (flags, module, tag) {
                (1 | 2, Some(module), Some(tag)) => check_destination(index, module, tag, flags)?,
                _ => Some("malformed or unsupported link flags, module, or tag".into()),
            };
            out.push(finding);
        }
    }
    Ok(())
}

fn check_destination(
    index: &kq_index::Index,
    module: &str,
    tag: &str,
    flags: u8,
) -> Result<Option<String>> {
    let load = |resref: &str, ext: &str, expected: &str| -> Result<Option<GffFile>> {
        let kind = ResType::from_extension(ext).unwrap();
        let Some(resource) = container::find_in_module(index, resref, Some(kind), module)? else {
            return Ok(None);
        };
        let source = index.virt_path(resource);
        let bytes = read::read(index, resource)?;
        Ok(
            GffFile::parse_with(&bytes, &source, GffParseOptions::lenient())
                .ok()
                .filter(|g| g.type_name().trim() == expected),
        )
    };
    let Some(ifo) = load("module", "ifo", "IFO")? else {
        return Ok(Some("destination module IFO missing or malformed".into()));
    };
    let Some(area) = ifo::entry_area(&ifo) else {
        return Ok(Some("destination entry area missing or malformed".into()));
    };
    let Some(git) = load(area, "git", "GIT")? else {
        return Ok(Some("destination entry GIT missing or malformed".into()));
    };
    let list = if flags == 2 {
        "WaypointList"
    } else {
        "Door List"
    };
    let mut unresolved = false;
    for item in list_field(&git.root, list).unwrap_or_default() {
        let mut candidate = string_field(item, "Tag").map(str::to_owned);
        if flags == 1 && candidate.is_none() {
            candidate = if let Some(resref) = string_field(item, "TemplateResRef") {
                match load(resref, "utd", "UTD")? {
                    Some(utd) => string_field(&utd.root, "Tag").map(str::to_owned),
                    None => None,
                }
            } else {
                None
            };
            if candidate.is_none() {
                unresolved = true;
            }
        }
        if candidate
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(tag))
        {
            return Ok(None);
        }
    }
    Ok(Some(if unresolved {
        "destination tag not found; some door templates could not be resolved".into()
    } else {
        "destination tag not found in entry area".into()
    }))
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use odyssey_formats::gff::GffField;
    #[test]
    fn destination_rejects_wrong_native_types() {
        let mut item = GffStruct::new();
        assert_eq!(native_link_destination(&item), Some(("", "")));
        item.add_field(GffField::new(
            "LinkedTo",
            FieldValue::ResRef("arrival".into()),
        ));
        assert_eq!(native_link_destination(&item), None);
        let mut item = GffStruct::new();
        item.add_field(GffField::new(
            "LinkedToModule",
            FieldValue::ExoString(String::new()),
        ));
        assert_eq!(native_link_destination(&item), None);
        let mut item = GffStruct::new();
        item.add_field(GffField::new(
            "LinkedTo",
            FieldValue::ExoString("arrival".into()),
        ));
        item.add_field(GffField::new(
            "LinkedToModule",
            FieldValue::ResRef("annex".into()),
        ));
        assert_eq!(native_link_destination(&item), Some(("annex", "arrival")));
    }
}
