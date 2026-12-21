use std::path::Path;

use kq_format::{twoda, ResType};
use kq_index::{Index, Resource, SourceKind};
use odyssey_formats::gff::{FieldValue, GffStruct};
use serde::Serialize;

use crate::{container::find_module_dependency, read};

#[derive(Serialize)]
pub(super) struct AudioCheck {
    pub area: String,
    pub field: &'static str,
    pub row: Option<i32>,
    pub table: Option<&'static str>,
    pub table_source: Option<String>,
    pub asset: Option<String>,
    pub asset_source: Option<String>,
    pub problem: Option<String>,
}

impl AudioCheck {
    fn new(area: &str, field: &'static str) -> Self {
        Self {
            area: area.into(),
            field,
            row: None,
            table: None,
            table_source: None,
            asset: None,
            asset_source: None,
            problem: None,
        }
    }

    pub fn print(&self) {
        println!(
            "{} {}{}{}: {}",
            self.area,
            self.field,
            self.row
                .map_or_else(String::new, |row| format!(" row {row}")),
            self.asset_source
                .as_deref()
                .map_or_else(String::new, |source| format!(" -> {source}")),
            self.problem.as_deref().unwrap_or("valid"),
        );
    }
}

#[derive(Clone, Copy)]
enum Bank {
    Music,
    Ambient,
}

impl Bank {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Music => &["MusicDay", "MusicNight", "MusicBattle"],
            Self::Ambient => &["AmbientSndDay", "AmbientSndNight"],
        }
    }

    fn table(self) -> &'static str {
        match self {
            Self::Music => "ambientmusic",
            Self::Ambient => "ambientsound",
        }
    }
}

pub(super) struct AudioAudit<'a> {
    index: &'a Index,
    module: Option<&'a str>,
    music: Option<Table>,
    ambient: Option<Table>,
    pub checks: Vec<AudioCheck>,
}

struct Table {
    source: String,
    data: Result<twoda::TwoDa, String>,
}

impl<'a> AudioAudit<'a> {
    pub fn new(index: &'a Index, module: Option<&'a str>) -> Self {
        Self {
            index,
            module,
            music: None,
            ambient: None,
            checks: Vec::new(),
        }
    }

    pub fn scan(&mut self, area: &str, git: &GffStruct) {
        let Some(field) = git.field("AreaProperties") else {
            return;
        };
        let FieldValue::Struct(properties) = &field.value else {
            let mut check = AudioCheck::new(area, "AreaProperties");
            check.problem = Some("expected a nested GIT AreaProperties structure".into());
            self.checks.push(check);
            return;
        };
        for bank in [Bank::Music, Bank::Ambient] {
            for &label in bank.fields() {
                if let Some(field) = properties.field(label) {
                    let check = self.inspect(area, label, &field.value, bank);
                    if let Some(check) = check {
                        self.checks.push(check);
                    }
                }
            }
        }
    }

    fn inspect(
        &mut self,
        area: &str,
        label: &'static str,
        value: &FieldValue,
        bank: Bank,
    ) -> Option<AudioCheck> {
        let mut check = AudioCheck::new(area, label);
        let FieldValue::Int(row) = *value else {
            check.problem = Some("expected a native signed 32-bit audio row".into());
            return Some(check);
        };
        if row == -1 {
            return None;
        }
        check.table = Some(bank.table());
        check.row = Some(row);
        let Ok(row_index) = usize::try_from(row) else {
            check.problem = Some("audio row must be -1 or a nonnegative index".into());
            return Some(check);
        };
        let table_kind = ResType::from_extension("2da").expect("registered 2DA type");
        let Some(table_entry) =
            find_module_dependency(self.index, self.module, bank.table(), &[table_kind])
        else {
            if row == 0 {
                // An empty scene can carry zero defaults without audio tables.
                return None;
            }
            check.problem = Some(format!("missing {}.2da", bank.table()));
            return Some(check);
        };
        let cache = match bank {
            Bank::Music => &mut self.music,
            Bank::Ambient => &mut self.ambient,
        };
        let table = cache.get_or_insert_with(|| {
            let source = self.index.virt_path(table_entry);
            let data = read::read(self.index, table_entry)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    twoda::read(&bytes, Path::new(&source)).map_err(|error| error.to_string())
                });
            Table { source, data }
        });
        check.table_source = Some(table.source.clone());
        let data = match &table.data {
            Ok(data) => data,
            Err(error) => {
                check.problem = Some(format!("cannot read audio table: {error}"));
                return Some(check);
            }
        };
        if data.column_index("resource").is_none() {
            check.problem = Some("audio table is missing its resource column".into());
            return Some(check);
        }
        let Some(asset) = data.get(row_index, "resource") else {
            check.problem = Some("audio row is outside the table".into());
            return Some(check);
        };
        let asset = asset.trim();
        if asset.is_empty() || asset == "****" {
            return Some(check);
        }
        check.asset = Some(asset.into());
        let resource = audio_resource(self.index, self.module, asset);
        if let Some(resource) = resource {
            check.asset_source = Some(self.index.virt_path(resource));
        } else {
            check.problem = Some("referenced audio resource was not found".into());
        }
        Some(check)
    }
}

fn audio_resource<'a>(index: &'a Index, module: Option<&str>, name: &str) -> Option<&'a Resource> {
    let kinds: Vec<_> = ["wav", "mp3", "bmu"]
        .iter()
        .filter_map(|extension| ResType::from_extension(extension))
        .collect();
    let streamed = index
        .lookup(name)
        .iter()
        .map(|&id| &index.resources[id as usize])
        .find(|resource| {
            let source = index.source(resource);
            kinds.contains(&resource.restype)
                && source.kind == SourceKind::Stream
                && source.label.eq_ignore_ascii_case("streammusic")
        });
    find_module_dependency(index, module, name, &kinds)
        .into_iter()
        .chain(streamed)
        .min_by_key(|resource| index.source(resource).precedence)
}
