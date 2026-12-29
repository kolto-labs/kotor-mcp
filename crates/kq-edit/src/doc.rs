//! Mutable in-memory representation of supported KotOR formats.

use std::path::Path;
use std::str::FromStr;

use kq_format::ResType;
use odyssey_formats::erf::{ArchiveKind, ErfFile, Resource as ErfResource};
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions};
use odyssey_formats::lip::{self, LipFile};
use odyssey_formats::ssf::SsfFile;
use odyssey_formats::tlk::{TlkEntry, TlkFile};
use odyssey_formats::twoda::{self, TwoDaFile};

use crate::error::{EditError, Result};

/// GFF field type selector used when creating a missing field via `--type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GffType {
    Byte,
    Char,
    Word,
    Short,
    Dword,
    Int,
    Dword64,
    Int64,
    Float,
    Double,
    ExoString,
    ResRef,
    ExoLocString,
    Void,
    Struct,
    List,
    Orientation,
    Position,
    StrRef,
}

impl GffType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Byte => "Byte",
            Self::Char => "Char",
            Self::Word => "Word",
            Self::Short => "Short",
            Self::Dword => "Dword",
            Self::Int => "Int",
            Self::Dword64 => "Dword64",
            Self::Int64 => "Int64",
            Self::Float => "Float",
            Self::Double => "Double",
            Self::ExoString => "ExoString",
            Self::ResRef => "ResRef",
            Self::ExoLocString => "ExoLocString",
            Self::Void => "Void",
            Self::Struct => "Struct",
            Self::List => "List",
            Self::Orientation => "Orientation",
            Self::Position => "Position",
            Self::StrRef => "StrRef",
        }
    }

    pub fn from_field(val: &FieldValue) -> Self {
        match val {
            FieldValue::Byte(_) => Self::Byte,
            FieldValue::Char(_) => Self::Char,
            FieldValue::Word(_) => Self::Word,
            FieldValue::Short(_) => Self::Short,
            FieldValue::Dword(_) => Self::Dword,
            FieldValue::Int(_) => Self::Int,
            FieldValue::Dword64(_) => Self::Dword64,
            FieldValue::Int64(_) => Self::Int64,
            FieldValue::Float(_) => Self::Float,
            FieldValue::Double(_) => Self::Double,
            FieldValue::ExoString(_) => Self::ExoString,
            FieldValue::ResRef(_) => Self::ResRef,
            FieldValue::ExoLocString(_) => Self::ExoLocString,
            FieldValue::Void(_) => Self::Void,
            FieldValue::Struct(_) => Self::Struct,
            FieldValue::List(_) => Self::List,
            FieldValue::Orientation(_) => Self::Orientation,
            FieldValue::Position(_) => Self::Position,
            FieldValue::StrRef { .. } => Self::StrRef,
        }
    }
}

impl FromStr for GffType {
    type Err = EditError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "byte" | "u8" | "uint8" => Ok(Self::Byte),
            "char" | "i8" | "int8" => Ok(Self::Char),
            "word" | "u16" | "uint16" => Ok(Self::Word),
            "short" | "i16" | "int16" => Ok(Self::Short),
            "dword" | "u32" | "uint32" => Ok(Self::Dword),
            "int" | "i32" | "int32" => Ok(Self::Int),
            "dword64" | "u64" | "uint64" => Ok(Self::Dword64),
            "int64" | "i64" => Ok(Self::Int64),
            "float" | "f32" => Ok(Self::Float),
            "double" | "f64" => Ok(Self::Double),
            "exostring" | "cexostring" | "string" | "str" => Ok(Self::ExoString),
            "resref" | "cresref" => Ok(Self::ResRef),
            "exolocstring" | "cexolocstring" | "locstring" => Ok(Self::ExoLocString),
            "void" | "binary" | "bytes" => Ok(Self::Void),
            "struct" => Ok(Self::Struct),
            "list" => Ok(Self::List),
            "orientation" | "vec4" | "quat" => Ok(Self::Orientation),
            "position" | "vector" | "vec3" => Ok(Self::Position),
            "strref" => Ok(Self::StrRef),
            other => Err(EditError::TypeMismatch {
                path: String::new(),
                message: format!("unknown GFF field type `{other}`"),
            }),
        }
    }
}

/// An in-memory editable document backed by `kotor-formats`.
#[derive(Debug, Clone)]
pub enum Doc {
    Gff(GffFile),
    TwoDa(TwoDaFile),
    Tlk(TlkFile),
    Ssf(SsfFile),
    Lip(LipFile),
    Ncs(Vec<u8>),
    Ltr(Vec<u8>),
    Archive(ErfFile),
}

impl Doc {
    /// Parse native binary resource bytes into an editable [`Doc`].
    ///
    /// Uses `kq-format`'s resource-type table (and header sniffing fallback)
    /// rather than duplicating format lists.
    pub fn parse(bytes: &[u8], restype_or_ext: &str, path_label: &str) -> Result<Self> {
        let rt = resolve_restype(bytes, restype_or_ext);
        if rt.and_then(ResType::extension) == Some("ltr") {
            crate::ltr::parse(bytes)?;
            return Ok(Self::Ltr(bytes.to_vec()));
        }
        if kq_format::ncs::sniff(bytes) || restype_or_ext.eq_ignore_ascii_case("ncs") {
            if bytes.len() < 13 || u32::from_be_bytes(bytes[9..13].try_into().unwrap()) < 13 {
                return Err(EditError::Format(
                    "NCS declared size is smaller than its header".into(),
                ));
            }
            kq_format::ncs::read(bytes, Path::new(path_label))
                .map_err(|e| EditError::Format(e.to_string()))?;
            return Ok(Self::Ncs(bytes.to_vec()));
        }
        if lip::sniff(bytes) {
            return Ok(Self::Lip(LipFile::parse(bytes, path_label)?));
        }
        let ext_label = rt
            .and_then(|t| t.extension())
            .map(str::to_string)
            .unwrap_or_else(|| restype_or_ext.trim().trim_start_matches('.').to_string());

        if rt.is_some_and(ResType::is_gff) || looks_like_gff(bytes) {
            let gff = GffFile::parse_with(bytes, path_label, GffParseOptions::lenient())?;
            return Ok(Self::Gff(gff));
        }

        match rt.and_then(ResType::extension) {
            Some("2da") => {
                let table = match TwoDaFile::parse(bytes, path_label) {
                    Ok(t) => t,
                    Err(first_err) => match kq_format::twoda::nul_separators_as_tabs(bytes) {
                        Some(normalized) => TwoDaFile::parse(&normalized, path_label)?,
                        None => return Err(first_err.into()),
                    },
                };
                Ok(Self::TwoDa(table))
            }
            Some("tlk") => Ok(Self::Tlk(TlkFile::parse(bytes, path_label)?)),
            Some("ssf") => Ok(Self::Ssf(SsfFile::parse(bytes, path_label)?)),
            Some("lip") => Ok(Self::Lip(LipFile::parse(bytes, path_label)?)),
            Some("erf" | "mod" | "sav" | "hak" | "rim") => Ok(Self::Archive(
                ErfFile::parse_preserving_names(bytes, path_label)?,
            )),
            _ => Err(EditError::Unsupported {
                ext: if ext_label.is_empty() {
                    "unknown".into()
                } else {
                    ext_label
                },
            }),
        }
    }

    /// Encode this document back into native KotOR binary bytes.
    pub fn encode(&mut self) -> Result<Vec<u8>> {
        match self {
            Self::Gff(gff) => Ok(gff.to_bytes()?),
            Self::TwoDa(twoda) => Ok(twoda.to_bytes()?),
            Self::Tlk(tlk) => Ok(tlk.to_bytes()?),
            Self::Ssf(ssf) => Ok(ssf.to_bytes()?),
            Self::Lip(lip) => Ok(lip.to_bytes()?),
            Self::Ncs(bytes) | Self::Ltr(bytes) => Ok(bytes.clone()),
            Self::Archive(erf) => Ok(erf.to_bytes()?),
        }
    }

    /// Short uppercase format name (`"GFF"`, `"2DA"`, `"TLK"`, `"SSF"`, `"LIP"`, `"ARCHIVE"`).
    pub fn format_name(&self) -> &'static str {
        match self {
            Self::Gff(_) => "GFF",
            Self::TwoDa(_) => "2DA",
            Self::Tlk(_) => "TLK",
            Self::Ssf(_) => "SSF",
            Self::Lip(_) => "LIP",
            Self::Ncs(_) => "NCS",
            Self::Ltr(_) => "LTR",
            Self::Archive(_) => "ARCHIVE",
        }
    }

    /// Default extension when saving or resolving this document type.
    pub fn default_extension(&self) -> String {
        match self {
            Self::Gff(g) => {
                let t = g.type_name().trim().to_ascii_lowercase();
                if t.is_empty() {
                    "gff".into()
                } else {
                    t
                }
            }
            Self::TwoDa(_) => "2da".into(),
            Self::Tlk(_) => "tlk".into(),
            Self::Ssf(_) => "ssf".into(),
            Self::Lip(_) => "lip".into(),
            Self::Ncs(_) => "ncs".into(),
            Self::Ltr(_) => "ltr".into(),
            Self::Archive(a) => match a.kind {
                ArchiveKind::Erf => "erf",
                ArchiveKind::Mod => "mod",
                ArchiveKind::Sav => "sav",
                ArchiveKind::Hak => "hak",
                ArchiveKind::Rim => "rim",
            }
            .into(),
        }
    }

    /// Add or replace an archive member using raw bytes, staging through a temp
    /// directory as required by `ErfFile::add_resource`, then flushing into the
    /// in-memory table immediately.
    pub fn add_archive_member(
        &mut self,
        resref_ext: &str,
        bytes: &[u8],
        replace: bool,
    ) -> Result<()> {
        let Self::Archive(erf) = self else {
            return Err(EditError::TypeMismatch {
                path: resref_ext.to_string(),
                message: "archive member addition requires an ERF/MOD/RIM/SAV document".into(),
            });
        };

        let file_name = Path::new(resref_ext)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && *s == resref_ext)
            .ok_or_else(|| EditError::InvalidPath {
                path: resref_ext.to_string(),
                message: "member name must be `<resref>.<ext>` without directories".into(),
            })?;

        let (name, ext) = split_resref_ext(file_name)?;
        let resource_type = odyssey_formats::erf::extension_to_res_type(&format!(".{ext}"));
        if replace {
            if erf.replace_resource_data(name, resource_type, bytes) {
                return Ok(());
            }
        } else if erf.resource_data(name, resource_type).is_ok() {
            return Err(EditError::InvalidPath {
                path: file_name.to_string(),
                message: "archive member already exists".into(),
            });
        }

        if erf.resource_exists(file_name, false)? {
            return Err(EditError::InvalidPath {
                path: file_name.to_string(),
                message: "archive member name normalizes to an existing member".into(),
            });
        }

        let tmp = tempfile::tempdir()?;
        let staged = tmp.path().join(file_name);
        std::fs::write(&staged, bytes)?;
        erf.add_resource(&staged.to_string_lossy(), replace, file_name)?;

        // `ErfFile::add_resource` defers file reads until `to_bytes()`. Flush now so
        // the temporary file can be dropped safely and `resources()` stays current.
        let label = erf.path().to_string();
        let rebuilt = erf.to_bytes()?;
        *erf = ErfFile::parse_preserving_names(&rebuilt, &label)?;
        Ok(())
    }

    /// Remove an archive member by `<resref>.<ext>` name.
    pub fn remove_archive_member(&mut self, resref_ext: &str) -> Result<()> {
        let Self::Archive(erf) = self else {
            return Err(EditError::TypeMismatch {
                path: resref_ext.to_string(),
                message: "archive member removal requires an ERF/MOD/RIM/SAV document".into(),
            });
        };
        let (stem, ext) = split_resref_ext(resref_ext)?;
        let res_type = odyssey_formats::erf::extension_to_res_type(&format!(".{ext}"));
        if res_type == 0xFFFF {
            return Err(EditError::Unsupported {
                ext: ext.to_string(),
            });
        }
        erf.delete_resource(stem, res_type)?;
        Ok(())
    }

    /// Borrow stored archive members if this document is an archive.
    pub fn archive_members(&self) -> Option<&[ErfResource]> {
        match self {
            Self::Archive(erf) => Some(erf.resources()),
            _ => None,
        }
    }
}

/// Construct a brand-new blank document of the requested type (`utc`, `2da`, `tlk`, `ssf`, `mod`, ...).
pub fn new_doc(
    kind: &str,
    resref: &str,
    file_type_override: Option<&str>,
    twoda_columns: &[String],
) -> Result<Doc> {
    let lower = kind.trim().trim_start_matches('.').to_ascii_lowercase();
    let label = format!("{resref}.{lower}");

    if let Some(rt) = ResType::from_extension(&lower) {
        if rt.is_gff() {
            let tag = file_type_override
                .map(normalize_gff_type_tag)
                .unwrap_or_else(|| normalize_gff_type_tag(&lower));
            return Ok(Doc::Gff(GffFile::new_file(&tag, &label)));
        }
    }

    match lower.as_str() {
        "2da" => {
            let cols: Vec<&str> = if twoda_columns.is_empty() {
                vec!["label"]
            } else {
                twoda_columns.iter().map(String::as_str).collect()
            };
            let blanks = vec![twoda::default_cell(); cols.len()];
            Ok(Doc::TwoDa(twoda::build(&cols, &[("0", blanks)])))
        }
        "tlk" => {
            // `TlkFile::to_bytes` rejects empty tables; seed strref 0 cleanly.
            let mut tlk = TlkFile::new_file();
            tlk.add_entry(TlkEntry::default())?;
            Ok(Doc::Tlk(tlk))
        }
        "ssf" => Ok(Doc::Ssf(new_empty_ssf(&label)?)),
        "erf" => Ok(Doc::Archive(ErfFile::create(&label, ArchiveKind::Erf))),
        "mod" => Ok(Doc::Archive(ErfFile::create(&label, ArchiveKind::Mod))),
        "sav" => Ok(Doc::Archive(ErfFile::create(&label, ArchiveKind::Sav))),
        "hak" => Ok(Doc::Archive(ErfFile::create(&label, ArchiveKind::Hak))),
        "rim" => Ok(Doc::Archive(ErfFile::create(&label, ArchiveKind::Rim))),
        _ => Err(EditError::Unsupported { ext: lower }),
    }
}

fn new_empty_ssf(path_label: &str) -> Result<SsfFile> {
    let mut bytes = Vec::with_capacity(12 + 40 * 4);
    bytes.extend_from_slice(b"SSF V1.1");
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for _ in 0..40 {
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    }
    Ok(SsfFile::parse(&bytes, path_label)?)
}

/// Map a lowercase format name to its archive header kind.
pub fn archive_kind(name: &str) -> Option<ArchiveKind> {
    match name {
        "erf" => Some(ArchiveKind::Erf),
        "mod" => Some(ArchiveKind::Mod),
        "sav" => Some(ArchiveKind::Sav),
        "hak" => Some(ArchiveKind::Hak),
        "rim" => Some(ArchiveKind::Rim),
        _ => None,
    }
}

/// Pack a directory using the archive kind inferred from the output extension.
pub fn pack_directory(dir: &Path, archive_path: &Path) -> Result<(Vec<u8>, usize, Vec<String>)> {
    pack_directory_with_names(dir, archive_path, None, false)
}

/// Pack regular files using an explicit archive header kind.
pub fn pack_directory_as(
    dir: &Path,
    archive_path: &Path,
    kind: ArchiveKind,
) -> Result<(Vec<u8>, usize, Vec<String>)> {
    pack_directory_with_names(dir, archive_path, Some(kind), false)
}

/// Pack regular files with canonical or exact resource names.
/// Returns warnings for skipped subdirectories and unrecognized extensions.
pub fn pack_directory_with_names(
    dir: &Path,
    archive_path: &Path,
    kind: Option<ArchiveKind>,
    preserve_names: bool,
) -> Result<(Vec<u8>, usize, Vec<String>)> {
    let kind = match kind {
        Some(kind) => kind,
        None => {
            let ext = archive_path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            archive_kind(&ext).ok_or_else(|| EditError::InvalidPath {
                path: archive_path.display().to_string(),
                message: format!(
                    "archive output `{ext}` must end in .mod, .erf, .rim, .sav, or .hak"
                ),
            })?
        }
    };
    if !dir.is_dir() {
        return Err(EditError::InvalidPath {
            path: dir.display().to_string(),
            message: "pack source must be a directory".into(),
        });
    }

    let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    let mut erf = ErfFile::create(&archive_path.to_string_lossy(), kind);
    let mut warnings = Vec::new();
    let mut packed = 0usize;

    for path in entries {
        if path.is_dir() {
            warnings.push(format!("skipped subdirectory {}", path.display()));
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let file_ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let res_type = if preserve_names {
            ResType::from_archive_extension(file_ext)
        } else {
            ResType::from_extension(file_ext)
        };
        let Some(res_type) = res_type else {
            warnings.push(format!("skipped unrecognized file `{file_name}`"));
            continue;
        };
        let resref = if preserve_names {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
        } else {
            split_resref_ext(file_name)?.0
        };
        let resource = ErfResource {
            resref: resref.to_string(),
            res_type: res_type.0,
            reserved_erf: 0,
            reserved_rim: 0,
            data: std::fs::read(&path)?,
        };
        if preserve_names {
            erf.upsert_exact_resource(resource)?;
        } else {
            erf.upsert_resource(resource)?;
        }
        if erf.resources().len() == packed {
            return Err(EditError::InvalidPath {
                path: path.display().to_string(),
                message: if preserve_names {
                    "archive already has a resource with this name and type (ignoring ASCII case)"
                        .into()
                } else {
                    "canonical resource name collides with another input; use --preserve-names to retain distinct archive names"
                        .into()
                },
            });
        }
        packed += 1;
    }

    let bytes = erf.to_bytes()?;
    Ok((bytes, packed, warnings))
}

pub(crate) fn normalize_gff_type_tag(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_uppercase();
    s.truncate(4);
    while s.len() < 4 {
        s.push(' ');
    }
    s
}

pub fn split_resref_ext(name: &str) -> Result<(&str, &str)> {
    let trimmed = name.trim();
    let Some((stem, ext)) = trimmed.rsplit_once('.') else {
        return Err(EditError::InvalidPath {
            path: name.to_string(),
            message: "expected `<resref>.<ext>`".into(),
        });
    };
    if stem.is_empty() || ext.is_empty() {
        return Err(EditError::InvalidPath {
            path: name.to_string(),
            message: "expected `<resref>.<ext>`".into(),
        });
    }
    Ok((stem, ext))
}

fn resolve_restype(bytes: &[u8], restype_or_ext: &str) -> Option<ResType> {
    let trimmed = restype_or_ext.trim();
    if let Ok(id) = trimmed.parse::<u16>() {
        return Some(ResType(id));
    }
    if !trimmed.is_empty() {
        if let Some(rt) = ResType::from_extension(trimmed) {
            return Some(rt);
        }
    }
    sniff_restype(bytes)
}

fn looks_like_gff(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && (&bytes[4..8] == b"V3.2" || &bytes[4..8] == b"V3.3")
}

fn sniff_restype(bytes: &[u8]) -> Option<ResType> {
    if bytes.len() < 8 {
        return None;
    }
    if bytes.starts_with(b"2DA V2.b") {
        return ResType::from_extension("2da");
    }
    if bytes.starts_with(b"TLK V3.0") {
        return ResType::from_extension("tlk");
    }
    if bytes.starts_with(b"SSF V1.1") {
        return ResType::from_extension("ssf");
    }
    if &bytes[4..8] == b"V1.0" {
        return match &bytes[0..4] {
            b"ERF " => ResType::from_extension("erf"),
            b"MOD " => ResType::from_extension("mod"),
            b"SAV " => ResType::from_extension("sav"),
            b"HAK " => ResType::from_extension("hak"),
            b"RIM " => ResType::from_extension("rim"),
            b"LTR " => ResType::from_extension("ltr"),
            _ => None,
        };
    }
    if looks_like_gff(bytes) {
        let tag = std::str::from_utf8(&bytes[0..4])
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        return ResType::from_extension(&tag).or_else(|| ResType::from_extension("gff"));
    }
    None
}
