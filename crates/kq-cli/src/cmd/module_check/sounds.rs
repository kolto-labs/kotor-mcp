use kq_format::ResType;
use kq_index::{Game, Index, Resource, RootKind, SourceKind};
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions, GffStruct};
use serde::Serialize;

use crate::{container, read};

#[derive(Serialize)]
pub(super) struct SoundCheck {
    area: String,
    source: String,
    field: String,
    asset: Option<String>,
    asset_source: Option<String>,
    pub problem: Option<String>,
}

impl SoundCheck {
    pub fn print(&self) {
        println!(
            "{} {} {}{}: {}",
            self.area,
            self.source,
            self.field,
            self.asset_source
                .as_deref()
                .map_or_else(String::new, |source| format!(" -> {source}")),
            self.problem.as_deref().unwrap_or("valid"),
        );
    }
}

pub(super) struct SoundAudit<'a> {
    index: &'a Index,
    module: Option<&'a str>,
    pub checks: Vec<SoundCheck>,
}

impl<'a> SoundAudit<'a> {
    pub fn new(index: &'a Index, module: Option<&'a str>) -> Self {
        Self {
            index,
            module,
            checks: Vec::new(),
        }
    }

    pub fn scan(&mut self, area: &str, source: &str, git: &GffStruct) {
        let Some(list) = git.field("SoundList") else {
            return;
        };
        let FieldValue::List(sounds) = &list.value else {
            self.problem(
                area,
                source,
                "SoundList".into(),
                "expected a placement list",
            );
            return;
        };
        for (row, sound) in sounds.iter().enumerate() {
            let prefix = format!("SoundList[{row}].");
            match sound.field("TemplateResRef").map(|field| &field.value) {
                Some(FieldValue::ResRef(name)) if !name.is_empty() => {
                    let kind = ResType::from_extension("uts").expect("registered UTS type");
                    let template =
                        container::find_module_dependency(self.index, self.module, name, &[kind]);
                    if let Some(entry) = template {
                        let origin = self.index.virt_path(entry);
                        let parsed = read::read(self.index, entry)
                            .map_err(|error| error.to_string())
                            .and_then(|bytes| {
                                GffFile::parse_with(&bytes, &origin, GffParseOptions::lenient())
                                    .map_err(|error| error.to_string())
                            });
                        match parsed {
                            Ok(file) if file.type_name().trim() == "UTS" => {
                                self.clips(area, &origin, "", &file.root);
                            }
                            Ok(_) => self.problem(
                                area,
                                &origin,
                                format!("{prefix}TemplateResRef"),
                                "expected UTS data",
                            ),
                            Err(error) => self.problem(
                                area,
                                &origin,
                                format!("{prefix}TemplateResRef"),
                                &error,
                            ),
                        }
                    } else {
                        self.problem(
                            area,
                            source,
                            format!("{prefix}TemplateResRef"),
                            &format!("missing {name}.uts"),
                        );
                    }
                }
                Some(FieldValue::ResRef(_)) | None => {}
                Some(_) => self.problem(
                    area,
                    source,
                    format!("{prefix}TemplateResRef"),
                    "expected a ResRef",
                ),
            }
            // The runtime reads the blueprint and the inline list, in that order.
            self.clips(area, source, &prefix, sound);
        }
    }

    fn clips(&mut self, area: &str, source: &str, prefix: &str, sound: &GffStruct) {
        let Some(list) = sound.field("Sounds") else {
            return;
        };
        let FieldValue::List(clips) = &list.value else {
            self.problem(
                area,
                source,
                format!("{prefix}Sounds"),
                "expected a clip list",
            );
            return;
        };
        for (row, clip) in clips.iter().enumerate() {
            let field = format!("{prefix}Sounds[{row}].Sound");
            match clip.field("Sound").map(|field| &field.value) {
                Some(FieldValue::ResRef(name)) if name.trim().is_empty() || name == "****" => {}
                Some(FieldValue::ResRef(name)) => {
                    let asset_source = self
                        .clip_resource(name)
                        .map(|resource| self.index.virt_path(resource));
                    self.checks.push(SoundCheck {
                        area: area.into(),
                        source: source.into(),
                        field,
                        asset: Some(name.clone()),
                        problem: asset_source
                            .is_none()
                            .then(|| "referenced sound clip was not found".into()),
                        asset_source,
                    });
                }
                _ => self.problem(area, source, field, "expected a Sound ResRef"),
            }
        }
    }

    fn problem(&mut self, area: &str, source: &str, field: String, problem: &str) {
        self.checks.push(SoundCheck {
            area: area.into(),
            source: source.into(),
            field,
            asset: None,
            asset_source: None,
            problem: Some(problem.into()),
        });
    }

    fn clip_resource(&self, name: &str) -> Option<&Resource> {
        // The audio reader tries MP3 first, then WAV (including wrapped audio).
        ["mp3", "wav"].into_iter().find_map(|extension| {
            let kind = ResType::from_extension(extension).expect("registered audio type");
            self.index
                .lookup(name)
                .iter()
                .map(|&id| &self.index.resources[id as usize])
                .filter(|entry| entry.restype == kind)
                .filter_map(|entry| self.search_rank(entry).map(|rank| (rank, entry)))
                .min_by_key(|(rank, entry)| (*rank, self.index.source(entry).precedence))
                .map(|(_, entry)| entry)
        })
    }

    fn search_rank(&self, entry: &Resource) -> Option<u8> {
        if self.index.kind != RootKind::Install {
            return Some(0);
        }
        let source = self.index.source(entry);
        match source.kind {
            SourceKind::Override => Some(0),
            SourceKind::Stream => match source.label.to_ascii_lowercase().as_str() {
                "streammusic" => Some(2),
                "streamsounds" => Some(3),
                "streamwaves" if self.index.game == Game::K1 => Some(4),
                "streamvoice" if self.index.game == Game::K2 => Some(4),
                _ => None,
            },
            SourceKind::Chitin => Some(5),
            _ => self
                .module
                .zip(source.module_root.as_deref())
                .filter(|(module, root)| module.eq_ignore_ascii_case(root))
                .map(|_| 1),
        }
    }
}
