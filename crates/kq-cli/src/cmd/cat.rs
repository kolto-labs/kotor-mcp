//! `kq cat` — print a resource as text.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use kq_format::{gff, ResType};
use kq_index::{Index, Resource};

use crate::render::{self, DisasmMode, Format};
use crate::resource_json;
use crate::{container, exit, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// ResRef to print, or an explicit path to a loose resource file.
    #[arg(value_name = "RESREF_OR_PATH", required_unless_present = "tag")]
    resref: Option<String>,

    /// Read a placed GIT object by its Tag. Requires --module and --type.
    ///
    /// For example: `kq cat --module end_m01aa --tag end_door01 -t utd`.
    #[arg(long, value_name = "TAG", requires = "module", requires = "restype")]
    tag: Option<String>,

    /// Restrict to one resource type when the name is ambiguous.
    #[arg(short = 't', long = "type", value_name = "EXT")]
    restype: Option<String>,

    /// How to render the resource. Without it, `cat` prints the JSON
    /// envelope, or an outline under `--text`.
    #[arg(short = 'f', long, value_name = "FORMAT")]
    format: Option<Format>,

    /// Binary parent for exact mdl-ascii export of a linked model.
    #[arg(long, value_name = "FILE")]
    supermodel: Option<PathBuf>,

    /// Write the resource's exact bytes. Same as `--format raw`.
    #[arg(long)]
    raw: bool,

    /// Base64-encode binary output (for `--format glb` or `--raw`).
    #[arg(long)]
    base64: bool,

    /// Show NCS instruction disassembly instead of decompiled NSS.
    #[arg(long)]
    disasm: bool,

    /// Read from a container label or an existing resource/archive file path.
    /// A file path does not require an installation.
    #[arg(long, value_name = "NAME", conflicts_with = "module")]
    from: Option<String>,

    /// Read the highest-precedence copy from this module root.
    #[arg(short = 'm', long, value_name = "ROOT", conflicts_with = "from")]
    module: Option<String>,
}

impl Args {
    pub fn for_get(target: String, from: Option<String>) -> Self {
        let p = Path::new(&target);
        if p.is_file() && from.is_none() {
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("resource")
                .to_string();
            Self {
                resref: Some(name),
                tag: None,
                restype: None,
                format: None,
                supermodel: None,
                raw: false,
                base64: false,
                disasm: false,
                from: Some(target),
                module: None,
            }
        } else {
            Self {
                resref: Some(target),
                tag: None,
                restype: None,
                format: None,
                supermodel: None,
                raw: false,
                base64: false,
                disasm: false,
                from,
                module: None,
            }
        }
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let format = output_format(args.raw, args.format, ctx.out.text);
    let model_ascii = matches!(format, Format::MdlAscii | Format::MdlAsciiPykotor);
    if args.supermodel.is_some() && !model_ascii {
        bail!("--supermodel requires mdl-ascii or mdl-ascii-pykotor");
    }

    // Only path-qualified arguments opt into standalone lookup. A bare ResRef
    // must keep installation precedence even if a loose file shares its name.
    let positional_file = match (&args.resref, &args.from, &args.module, &args.tag) {
        (Some(target), None, None, None) => {
            let path = Path::new(target);
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty() && path.is_file())
                .map(|_| path)
        }
        _ => None,
    };
    let (name, want) = match (&args.resref, &args.tag) {
        (Some(resref), None) => {
            let name = positional_file
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .unwrap_or(resref);
            crate::parse_ref(name, args.restype.as_deref())?
        }
        (None, Some(tag)) => (
            tag.to_ascii_lowercase(),
            args.restype.as_deref().map(parse_type).transpose()?,
        ),
        _ => bail!("specify exactly one of RESREF or --tag"),
    };
    // An explicit file is a complete source, even outside an install or when
    // KQ_INSTALL points elsewhere. Bare container labels retain indexed lookup.
    let from_file = args
        .from
        .as_deref()
        .map(Path::new)
        .filter(|path| path.is_file())
        .or(positional_file);
    let index = match from_file {
        Some(path) => kq_index::open_standalone(path)?,
        None => ctx.index()?,
    };

    let resource = match (&args.tag, &args.from, &args.module) {
        (Some(tag), None, Some(module)) => select_tag_from_module(&index, tag, want, module)?,
        (Some(_), _, _) => bail!("--tag requires --module and cannot be used with --from"),
        (None, _, None) if from_file.is_some() => index.resolve(&name, want),
        (None, Some(label), None) => match container::find(&index, &name, want, "--from", label) {
            Ok(resource) => Some(resource),
            Err(message) => {
                eprintln!("kq: {message}");
                return Ok(exit::NO_MATCH);
            }
        },
        (None, None, Some(module)) => {
            if !index
                .module_roots()
                .iter()
                .any(|root| root.eq_ignore_ascii_case(module))
            {
                eprintln!("kq: no module root named {module}");
                return Ok(exit::NO_MATCH);
            }
            container::find_in_module(&index, &name, want, module)?
                // `cat --module end_m01aa end_m01aa -t git` is the natural
                // way to ask for a module's placement graph, but retail GIT
                // resrefs are often the area suffix (`m01aa.git`). Resolve
                // that spelling only when the module contains one GIT.
                .or_else(|| module_git_alias(&index, &name, want, module))
                // Module data commonly refers to stock scripts stored in a
                // shared BIF. A compiled script has one unambiguous type, so
                // after a module miss it is safe to use that global copy.
                .or_else(|| module_script_fallback(&index, &name, want))
        }
        (None, None, None) => index.resolve(&name, want),
        // clap rejects this combination before `run`, but retain a clear
        // invariant for direct callers and future argument refactors.
        (None, Some(_), Some(_)) => bail!("--from and --module cannot be used together"),
    };
    let Some(resource) = resource else {
        match (&args.tag, &args.module) {
            (Some(tag), Some(module)) => eprintln!(
                "kq: no placed object tagged {tag} with type {} in module {module}",
                want.unwrap()
            ),
            (_, Some(module)) => eprintln!("kq: no resource named {name} in module {module}"),
            _ => eprintln!("kq: no resource named {name}"),
        }
        return Ok(exit::NO_MATCH);
    };

    let bytes = read::read(&index, resource)?;
    let stdout = std::io::stdout();
    let mut w = stdout.lock();

    if args.base64 && !matches!(format, Format::Raw | Format::Glb) {
        bail!("--base64 requires --raw or --format glb");
    }

    if format == Format::Raw {
        if args.base64 {
            use base64::Engine;
            writeln!(
                w,
                "{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            )?;
        } else {
            w.write_all(&bytes)?;
        }
        return Ok(exit::OK);
    }

    if model_ascii {
        let ascii =
            static_model_ascii(&index, resource, &bytes, format, args.supermodel.as_deref())?;
        w.write_all(ascii.as_bytes())?;
        return Ok(exit::OK);
    }

    if format == Format::WalkmeshAscii {
        let ascii = kq_edit::walkmesh::ascii_from_binary(&bytes, Path::new(&resource.filename()))?;
        w.write_all(ascii.as_bytes())?;
        return Ok(exit::OK);
    }

    if format == Format::WalkmeshSource {
        let source = kq_edit::walkmesh::WalkmeshBuildSource::from_binary(
            &bytes,
            Path::new(&resource.filename()),
        )?;
        ctx.out.json_value(&source)?;
        return Ok(exit::OK);
    }

    if format == Format::Obj {
        let obj = export_obj(&index, resource, &bytes)?;
        w.write_all(obj.as_bytes())?;
        return Ok(exit::OK);
    }

    if format == Format::Gltf {
        let gltf = export_gltf(&index, resource, &bytes)?;
        w.write_all(gltf.as_bytes())?;
        return Ok(exit::OK);
    }

    if format == Format::Glb {
        let glb = export_glb(&index, resource, &bytes)?;
        if args.base64 {
            use base64::Engine;
            writeln!(
                w,
                "{}",
                base64::engine::general_purpose::STANDARD.encode(&glb)
            )?;
        } else {
            w.write_all(&glb)?;
        }
        return Ok(exit::OK);
    }

    let disasm = if args.disasm || format == Format::Json {
        DisasmMode::On
    } else {
        DisasmMode::Off
    };
    let decoded = render::decode_resource_mode(ctx, &index, resource, &bytes, disasm)?;

    if format == Format::Json {
        let report = resource_json::build_resource_json(&index, resource, &decoded);
        ctx.out.json_value(&report)?;
        return Ok(exit::OK);
    }

    w.write_all(render::render(&decoded, format, &resource.filename())?.as_bytes())?;
    Ok(exit::OK)
}

fn export_obj(index: &Index, resource: &Resource, bytes: &[u8]) -> Result<String> {
    let filename = resource.filename();
    let path = Path::new(&filename);
    if kq_format::bwm::sniff(bytes) {
        let bwm = kq_format::bwm::read(bytes, path)?;
        return Ok(kq_format::obj::from_bwm(&bwm, &resource.resref)?);
    }
    if kq_format::mdl::sniff_binary(bytes) {
        let mdx = resolve_companion_mdx(index, resource)?;
        let model = kq_format::mdl::read_with_mdx(bytes, &mdx, path)?;
        return Ok(kq_format::obj::from_model(&model)?);
    }
    if kq_format::mdl::sniff_ascii(bytes) {
        let model = kq_format::mdl::read_ascii(bytes, path)?;
        return Ok(kq_format::obj::from_model(&model)?);
    }
    bail!("--format obj requires an Odyssey MDL or walkmesh (WOK/DWK/PWK)")
}

fn export_gltf(index: &Index, resource: &Resource, bytes: &[u8]) -> Result<String> {
    let filename = resource.filename();
    let path = Path::new(&filename);
    if kq_format::bwm::sniff(bytes) {
        let bwm = kq_format::bwm::read(bytes, path)?;
        return Ok(kq_format::gltf::from_bwm_gltf(&bwm, &resource.resref)?);
    }
    if kq_format::mdl::sniff_binary(bytes) {
        let mdx = resolve_companion_mdx(index, resource)?;
        let model = kq_format::mdl::read_with_mdx(bytes, &mdx, path)?;
        return Ok(kq_format::gltf::from_model_gltf(&model)?);
    }
    if kq_format::mdl::sniff_ascii(bytes) {
        let model = kq_format::mdl::read_ascii(bytes, path)?;
        return Ok(kq_format::gltf::from_model_gltf(&model)?);
    }
    bail!("--format gltf requires an Odyssey MDL or walkmesh (WOK/DWK/PWK)")
}

fn export_glb(index: &Index, resource: &Resource, bytes: &[u8]) -> Result<Vec<u8>> {
    let filename = resource.filename();
    let path = Path::new(&filename);
    if kq_format::bwm::sniff(bytes) {
        let bwm = kq_format::bwm::read(bytes, path)?;
        return Ok(kq_format::gltf::from_bwm_glb(&bwm, &resource.resref)?);
    }
    if kq_format::mdl::sniff_binary(bytes) {
        let mdx = resolve_companion_mdx(index, resource)?;
        let model = kq_format::mdl::read_with_mdx(bytes, &mdx, path)?;
        return Ok(kq_format::gltf::from_model_glb(&model)?);
    }
    if kq_format::mdl::sniff_ascii(bytes) {
        let model = kq_format::mdl::read_ascii(bytes, path)?;
        return Ok(kq_format::gltf::from_model_glb(&model)?);
    }
    bail!("--format glb requires an Odyssey MDL or walkmesh (WOK/DWK/PWK)")
}

fn resolve_companion_mdx(index: &Index, mdl: &Resource) -> Result<Vec<u8>> {
    use kq_index::SourceKind;
    // Pair the selected model with its own companion, even if a different
    // container provides the highest-precedence MDX for this ResRef.
    let source_kind = index.source(mdl).kind;
    let loose = matches!(source_kind, SourceKind::Loose | SourceKind::Override) && mdl.offset == 0;
    if index.kind == kq_index::RootKind::File {
        return read::loose_mdx(index.file(mdl))?.context("the selected model has no matching MDX");
    }
    let companions = index
        .lookup(&mdl.resref)
        .iter()
        .map(|&i| &index.resources[i as usize])
        .filter(|r| r.restype.extension() == Some("mdx"));
    let local = companions.clone().find(|r| {
        if loose {
            r.source == mdl.source
                && r.offset == 0
                && index.file(r).parent() == index.file(mdl).parent()
        } else {
            r.file == mdl.file
        }
    });
    let companion = if local.is_none() && source_kind == SourceKind::Chitin {
        // Chitin keys can place the model and its companion in different BIFs.
        let mut keyed = companions.filter(|r| index.source(r).kind == SourceKind::Chitin);
        let companion = keyed.next();
        if keyed.next().is_some() {
            bail!("the selected model has multiple MDX companions in chitin.key");
        }
        companion
    } else {
        local
    }
    .context("the selected model has no matching MDX in its source")?;
    read::read(index, companion)
}

fn static_model_ascii(
    index: &Index,
    mdl: &Resource,
    bytes: &[u8],
    format: Format,
    supermodel: Option<&Path>,
) -> Result<String> {
    if mdl.restype.extension() != Some("mdl") {
        bail!("mdl-ascii requires a binary MDL");
    }
    let mdx = resolve_companion_mdx(index, mdl)?;
    let path = mdl.filename();
    let path = Path::new(&path);
    if let Some(supermodel) = supermodel {
        let parent = std::fs::read(supermodel)
            .with_context(|| format!("opening {}", supermodel.display()))?;
        return Ok(kq_edit::model_build::ascii_from_pair_with_supermodel(
            bytes,
            &mdx,
            path,
            &parent,
            format == Format::MdlAsciiPykotor,
        )?);
    }
    let export = if format == Format::MdlAsciiPykotor {
        kq_edit::model_build::pykotor_ascii_from_pair
    } else {
        kq_edit::model_build::ascii_from_pair
    };
    Ok(export(bytes, &mdx, path)?)
}

/// Pick the output format. `--raw` wins, then an explicit `-f`, so
/// `kq cat x.2da -f gron` prints gron without also needing `--text`. With
/// neither, `--text` means an outline and the default is the JSON envelope.
fn output_format(raw: bool, explicit: Option<Format>, text: bool) -> Format {
    match (raw, explicit) {
        (true, _) => Format::Raw,
        (false, Some(format)) => format,
        (false, None) if text => Format::Outline,
        (false, None) => Format::Json,
    }
}

fn parse_type(ext: &str) -> Result<ResType> {
    ResType::from_extension(ext).ok_or_else(|| anyhow::anyhow!("unknown resource type: {ext}"))
}

/// Resolve an object's Tag through its placed GIT instance and template. GIT
/// instances often omit Tag, in which case the template supplies it.
fn select_tag_from_module<'a>(
    index: &'a Index,
    tag: &str,
    want: Option<ResType>,
    module: &str,
) -> Result<Option<&'a Resource>> {
    let want = want.expect("clap requires --type with --tag");
    let git = ResType::from_extension("git").expect("GIT is a known resource type");
    let mut module_gits = BTreeSet::new();
    for resource in &index.resources {
        if resource.restype == git
            && index
                .source(resource)
                .module_root
                .as_deref()
                .is_some_and(|root| root.eq_ignore_ascii_case(module))
        {
            module_gits.insert(resource.resref.to_ascii_lowercase());
        }
    }

    // A logical module may contain multiple area GITs. Resolve each resref
    // at module precedence, then look for the requested tag across them.
    let mut graphs = Vec::new();
    for name in module_gits {
        let Some(resource) = index
            .lookup(&name)
            .iter()
            .map(|&i| &index.resources[i as usize])
            .find(|r| {
                r.restype == git
                    && index
                        .source(r)
                        .module_root
                        .as_deref()
                        .is_some_and(|root| root.eq_ignore_ascii_case(module))
            })
        else {
            continue;
        };
        let bytes = read::read(index, resource)?;
        graphs.push(gff::read(&bytes, Path::new(&resource.filename()))?);
    }
    let mut matching_templates = BTreeSet::new();
    for graph in &graphs {
        for (instance_tag, template) in git_template_candidates(graph, want) {
            let Some(resource) = resolve_module_template(index, &template, want, module)? else {
                continue;
            };
            let matches = if let Some(instance_tag) = instance_tag {
                instance_tag.eq_ignore_ascii_case(tag)
            } else {
                let bytes = read::read(index, resource)?;
                let template_gff = gff::read(&bytes, Path::new(&resource.filename()))?;
                template_tag_matches(&template_gff, tag)
            };
            if matches {
                matching_templates.insert(resource.resref.to_ascii_lowercase());
            }
        }
    }

    match matching_templates.len() {
        0 => Ok(None),
        1 => {
            let template = matching_templates.first().expect("one matched template");
            resolve_module_template(index, template, want, module)
        }
        _ => bail!(
            "placed tag {tag} has multiple {want} templates: {}",
            matching_templates
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// GIT placement lists and the resource type of their templates.
/// Types are explicit because GFF does not record a schema for a list entry.
const GIT_TEMPLATE_LISTS: &[(&str, &str)] = &[
    ("Creature List", "utc"),
    ("Door List", "utd"),
    ("Encounter List", "ute"),
    ("Placeable List", "utp"),
    ("SoundList", "uts"),
    ("StoreList", "uts"),
    ("TriggerList", "utt"),
    ("WaypointList", "utw"),
];

fn git_template_candidates(git: &gff::Gff, want: ResType) -> Vec<(Option<String>, String)> {
    let mut templates = BTreeSet::new();
    for &(list_name, ext) in GIT_TEMPLATE_LISTS {
        if ResType::from_extension(ext) != Some(want) {
            continue;
        }
        let Some(gff::Value::List(entries)) = git.root.get(list_name) else {
            continue;
        };
        for entry in entries {
            let Some(gff::Value::Str(template)) = entry.get("TemplateResRef") else {
                continue;
            };
            if template.is_empty() {
                continue;
            }
            let instance_tag = match entry.get("Tag") {
                Some(gff::Value::Str(tag)) if !tag.is_empty() => Some(tag.to_ascii_lowercase()),
                _ => None,
            };
            templates.insert((instance_tag, template.to_ascii_lowercase()));
        }
    }
    templates.into_iter().collect()
}

fn template_tag_matches(template: &gff::Gff, tag: &str) -> bool {
    matches!(
        template.root.get("Tag"),
        Some(gff::Value::Str(template_tag)) if template_tag.eq_ignore_ascii_case(tag)
    )
}

fn resolve_module_template<'a>(
    index: &'a Index,
    name: &str,
    want: ResType,
    module: &str,
) -> Result<Option<&'a Resource>> {
    Ok(
        container::find_in_module(index, name, Some(want), module)?.or_else(|| {
            index
                .lookup(name)
                .iter()
                .map(|&i| &index.resources[i as usize])
                .find(|r| r.restype == want && index.source(r).module_root.is_none())
        }),
    )
}

/// Resolve a resource inside one logical module.
///
/// A module can be composed from `<root>.mod`, `<root>.rim`,
/// `<root>_s.rim`, and `<root>_dlg.erf`. `Index::lookup` is already ordered
/// by engine precedence, so the first same-type match is the copy that module
/// resolution would use. Different resource types still require `--type`;
/// choosing one by archive order would make an ambiguous ResRef look stable.
fn module_git_alias<'a>(
    index: &'a Index,
    name: &str,
    want: Option<ResType>,
    module: &str,
) -> Option<&'a Resource> {
    let git = ResType::from_extension("git")?;
    if want != Some(git) || !name.eq_ignore_ascii_case(module) {
        return None;
    }
    let mut matches = index.resources.iter().filter(|r| {
        r.restype == git
            && index
                .source(r)
                .module_root
                .as_deref()
                .is_some_and(|root| root.eq_ignore_ascii_case(module))
    });
    let only = matches.next()?;
    matches.next().is_none().then_some(only)
}

/// Return the highest-precedence shared compiled script after a module miss.
///
/// Do not widen module lookup for data resources: their resrefs can be reused
/// across modules. The engine executes `.ncs` scripts, and `--type ncs`
/// removes the type ambiguity that `cat --module` otherwise reports.
fn module_script_fallback<'a>(
    index: &'a Index,
    name: &str,
    want: Option<ResType>,
) -> Option<&'a Resource> {
    let ncs = ResType::from_extension("ncs")?;
    (want == Some(ncs)).then(|| {
        index
            .lookup(name)
            .iter()
            .map(|&i| &index.resources[i as usize])
            .find(|r| r.restype == ncs && index.source(r).module_root.is_none())
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_index() -> Index {
        let ncs = ResType::from_extension("ncs").unwrap().0;
        let dlg = ResType::from_extension("dlg").unwrap().0;
        let git = ResType::from_extension("git").unwrap().0;
        let mut index: Index = serde_json::from_value(json!({
            "schema": 3,
            "root": "/game",
            "kind": "install",
            "game": "k1",
            "fingerprint": 0,
            "files": [
                "/game/Override/test.ncs",
                "/game/modules/end_m01aa.mod",
                "/game/modules/end_m01aa_s.rim",
                "/game/modules/end_m01ab.mod",
                "/game/data/scripts.bif"
            ],
            "sources": [
                {"kind":"override","label":"Override","precedence":0,"module_root":null},
                {"kind":"module-mod","label":"end_m01aa.mod","precedence":100,"module_root":"end_m01aa"},
                {"kind":"module-rim","label":"end_m01aa_s.rim","precedence":200,"module_root":"end_m01aa"},
                {"kind":"module-mod","label":"end_m01ab.mod","precedence":101,"module_root":"end_m01ab"},
                {"kind":"chitin","label":"scripts.bif","precedence":700,"module_root":null}
            ],
            "resources": [
                {"resref":"shared","restype":ncs,"file":0,"offset":0,"size":1,"source":0},
                {"resref":"shared","restype":ncs,"file":1,"offset":0,"size":1,"source":1},
                {"resref":"shared","restype":ncs,"file":2,"offset":0,"size":1,"source":2},
                {"resref":"shared","restype":ncs,"file":3,"offset":0,"size":1,"source":3},
                {"resref":"ambiguous","restype":ncs,"file":1,"offset":0,"size":1,"source":1},
                {"resref":"ambiguous","restype":dlg,"file":2,"offset":0,"size":1,"source":2}
                ,{"resref":"m01aa","restype":git,"file":1,"offset":0,"size":1,"source":1},
                {"resref":"global_script","restype":ncs,"file":4,"offset":0,"size":1,"source":4},
                {"resref":"global_text","restype":2019,"file":4,"offset":0,"size":1,"source":4}
            ],
            "warnings": []
        }))
        .unwrap();
        index.reindex();
        index
    }

    #[test]
    fn module_selector_ignores_override_and_other_modules() {
        let index = test_index();
        let ncs = ResType::from_extension("ncs").unwrap();

        let selected = container::find_in_module(&index, "shared", Some(ncs), "END_M01AA")
            .unwrap()
            .unwrap();

        assert_eq!(index.source(selected).label, "end_m01aa.mod");
    }

    #[test]
    fn module_selector_uses_composite_module_precedence() {
        let index = test_index();
        let ncs = ResType::from_extension("ncs").unwrap();

        let selected = container::find_in_module(&index, "shared", Some(ncs), "end_m01aa")
            .unwrap()
            .unwrap();

        assert_eq!(index.source(selected).label, "end_m01aa.mod");
    }

    #[test]
    fn module_selector_reports_missing_resource() {
        let index = test_index();
        let ncs = ResType::from_extension("ncs").unwrap();

        assert!(
            container::find_in_module(&index, "missing", Some(ncs), "end_m01aa")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn module_selector_requires_type_for_ambiguous_resref() {
        let index = test_index();

        let error = container::find_in_module(&index, "ambiguous", None, "end_m01aa")
            .unwrap_err()
            .to_string();

        assert!(error.contains("multiple types in module end_m01aa"));
        assert!(error.contains("specify --type"));
    }

    #[test]
    fn module_root_is_an_alias_for_its_unique_git() {
        let index = test_index();
        let git = ResType::from_extension("git").unwrap();

        let selected = module_git_alias(&index, "end_m01aa", Some(git), "end_m01aa").unwrap();

        assert_eq!(selected.resref, "m01aa");
    }

    #[test]
    fn module_selector_falls_back_to_shared_compiled_script() {
        let index = test_index();
        let ncs = ResType::from_extension("ncs").unwrap();

        assert!(
            container::find_in_module(&index, "global_script", Some(ncs), "end_m01aa")
                .unwrap()
                .is_none()
        );
        let selected = module_script_fallback(&index, "global_script", Some(ncs)).unwrap();

        assert_eq!(index.source(selected).label, "scripts.bif");
    }

    #[test]
    fn module_selector_does_not_fall_back_for_other_resource_types() {
        let index = test_index();
        let txt = ResType::from_extension("txt").unwrap();

        assert!(module_script_fallback(&index, "global_text", Some(txt)).is_none());
        assert!(module_script_fallback(&index, "global_script", None).is_none());
    }

    #[test]
    fn tag_lookup_follows_typed_instance_to_template_tag() {
        let git = gff::Gff {
            file_type: "GIT".into(),
            version: "V3.2".into(),
            root: gff::Struct {
                id: 0,
                fields: vec![
                    (
                        "Door List".into(),
                        gff::Value::List(vec![gff::Struct {
                            id: 8,
                            fields: vec![(
                                "TemplateResRef".into(),
                                gff::Value::Str("sw_door_test001".into()),
                            )],
                        }]),
                    ),
                    (
                        "Placeable List".into(),
                        gff::Value::List(vec![gff::Struct {
                            id: 9,
                            fields: vec![(
                                "TemplateResRef".into(),
                                gff::Value::Str("footlker001".into()),
                            )],
                        }]),
                    ),
                ],
            },
        };
        let utd = ResType::from_extension("utd").unwrap();
        let utp = ResType::from_extension("utp").unwrap();

        let utp_candidates = git_template_candidates(&git, utp);
        assert_eq!(utp_candidates, vec![(None, "footlker001".into())]);
        assert_eq!(
            git_template_candidates(&git, utd),
            vec![(None, "sw_door_test001".into())]
        );

        let placeable = gff::Gff {
            file_type: "GIT".into(),
            version: "V3.2".into(),
            root: gff::Struct {
                id: 0,
                fields: vec![(
                    "Placeable List".into(),
                    gff::Value::List(vec![gff::Struct {
                        id: 9,
                        fields: vec![(
                            "TemplateResRef".into(),
                            gff::Value::Str("footlker001".into()),
                        )],
                    }]),
                )],
            },
        };
        let template = gff::Gff {
            file_type: "UTP".into(),
            version: "V3.2".into(),
            root: gff::Struct {
                id: 0,
                fields: vec![("Tag".into(), gff::Value::Str("end_locker01".into()))],
            },
        };

        assert_eq!(git_template_candidates(&placeable, utp), utp_candidates);
        assert!(template_tag_matches(&template, "END_LOCKER01"));
        assert!(!template_tag_matches(&template, "end_door01"));
    }
}
