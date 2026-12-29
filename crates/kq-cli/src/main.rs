//! `kq` — query a KotOR installation like it was plain text.

mod container;
mod edit_target;
mod exit;
mod filter;
mod glob;
mod nwscript;
mod output;
mod read;
mod render;
mod resolve;
mod resource_json;
mod side;

mod live;
mod mcp;
mod mcp_http;

mod cmd {
    pub mod add;
    pub mod area_audio_set;
    pub mod area_build;
    pub mod area_lighting_set;
    pub mod area_map_set;
    pub mod cache;
    pub mod camera_add;
    pub mod cat;
    pub mod compile;
    pub mod creature_add;
    pub mod creature_build;
    pub mod delta;
    pub mod dialogue;
    pub mod door_add;
    pub mod door_build;
    pub mod encounter_add;
    pub mod encounter_build;
    pub mod export;
    pub mod faction;
    pub mod generate_patch;
    pub mod get;
    pub mod graph;
    pub mod grep;
    pub mod gui_resize;
    pub mod gui_resize_batch;
    pub mod import;
    pub mod info;
    pub mod init_game;
    pub mod install_diff;
    pub mod install_layout;
    pub mod item_build;
    pub mod journal;
    pub mod key_pack;
    pub mod kit_build;
    pub mod kit_export;
    mod kit_output;
    pub mod layout_build;
    pub mod layout_check;
    pub mod layout_edit;
    pub mod ls;
    pub mod ltr_edit;
    pub mod merge;
    pub mod mod_install;
    pub mod model_build;
    pub mod model_edit;
    pub mod module_build;
    pub mod module_check;
    pub mod module_diff;
    pub mod module_entry;
    mod native_edit;
    pub mod new;
    pub mod nss_families;
    pub mod pack;
    pub mod patch;
    pub mod path_build;
    pub mod placeable_add;
    pub mod placeable_build;
    pub mod reconstruct;
    pub mod recover_nss;
    pub mod rm;
    pub mod save;
    pub mod scene;
    mod script_audit;
    pub mod set;
    pub mod sound_add;
    pub mod sound_build;
    pub mod sound_convert;
    pub mod store_add;
    pub mod store_build;
    pub mod texture_build;
    pub mod texture_convert;
    pub mod trigger_add;
    pub mod trigger_build;
    pub mod txi;
    pub mod unpack;
    pub mod unset;
    pub mod walkmesh_build;
    pub mod waypoint_add;
    pub mod waypoint_build;
    pub mod which;
}

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use output::{ColorChoice, Out};

/// Shared context every subcommand gets: where the install is, how to print,
/// and whether the cache may be used.
pub struct Ctx {
    pub install: Option<PathBuf>,
    pub out: Out,
    pub use_cache: bool,
    pub refresh: bool,
    /// `--nwscript FILE`, when given.
    pub nwscript: Option<PathBuf>,
    /// Engine function signatures, loaded once on first use.
    pub actions: std::sync::OnceLock<Result<kq_ncs::ActionTable, String>>,
}

impl Ctx {
    /// Open the target — an installation, or a standalone capsule/folder/file
    /// — and get its index.
    pub fn index(&self) -> anyhow::Result<kq_index::Index> {
        let (index, freshness) = match resolve::resolve_target(self.install.as_ref())? {
            resolve::Target::Install(root) => {
                // --refresh skips the read but still writes, so the rebuilt
                // index replaces the stale cache instead of being discarded
                // after use.
                let read_cache = self.use_cache && !self.refresh;
                let write_cache = self.use_cache;
                let (_install, index, freshness) = kq_index::open(&root, read_cache, write_cache)?;
                (index, freshness)
            }
            resolve::Target::Standalone(path) => (
                kq_index::open_standalone(&path)?,
                kq_index::Freshness::Built,
            ),
        };
        if freshness == kq_index::Freshness::Built && self.refresh {
            // Nothing to say on a plain cold run; only confirm an explicit
            // --refresh actually rebuilt.
            output::warn(format!("rebuilt index for {}", index.root.display()));
        }
        for w in &index.warnings {
            output::warn(w);
        }
        Ok(index)
    }
}

#[derive(Parser)]
#[command(
    name = "kq",
    version,
    about = "Query and edit a KotOR installation like it was plain text.",
    long_about = "kq indexes a KotOR installation — its archives, modules and \
loose files — so you can query, decode, and edit GFF, 2DA, TLK, SSF, and \
ERF/MOD/RIM/SAV resources safely.\n\n\
Point it at an install with --install, set KQ_INSTALL, or run it from inside \
one. Install edits write to Override by default with automatic backups; \
preview changes with --dry-run. JSON is the default; pass `--text` for \
human-readable output.",
    disable_help_subcommand = true,
    propagate_version = true
)]
struct Cli {
    /// Path to the KotOR installation.
    #[arg(
        short = 'i',
        long,
        global = true,
        value_name = "PATH",
        env = "KQ_INSTALL"
    )]
    install: Option<PathBuf>,

    /// Optional path to the game's nwscript.nss. Supplies engine function
    /// names and signatures for NCS decompilation and disassembly.
    #[arg(long, global = true, value_name = "FILE")]
    nwscript: Option<PathBuf>,

    /// Emit structured JSON (default). Use `--text` for human-readable output.
    #[arg(long, global = true, default_value_t = true)]
    json: bool,

    /// Human-readable text instead of JSON.
    #[arg(long, global = true)]
    text: bool,

    /// When to colorize output.
    #[arg(long, global = true, value_name = "WHEN", default_value = "auto")]
    color: ColorChoice,

    /// Ignore any cached index and do not write one.
    #[arg(long, global = true)]
    no_cache: bool,

    /// Rebuild the index even if a valid cache exists.
    #[arg(long, global = true)]
    refresh: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print KQ’s MIT notice and the locked dependency license inventory.
    Licenses,
    /// Rank possible shared helpers in decompiled module scripts.
    NssFamilies(cmd::nss_families::Args),
    /// Print an NSS reconstruction only if it compiles to the supplied NCS.
    RecoverNss(cmd::recover_nss::Args),
    /// Create an original Sky Study game root in a new directory.
    InitGame(cmd::init_game::Args),
    /// Export indexed installation paths and archive member names for init-game.
    InstallLayout(cmd::install_layout::Args),
    /// Place a polygon trigger referencing an existing UTT in an area GIT.
    TriggerAdd(cmd::trigger_add::Args),
    /// Place a UTD door in an area GIT.
    DoorAdd(cmd::door_add::Args),
    /// Place a named waypoint in an area GIT.
    WaypointAdd(cmd::waypoint_add::Args),
    /// Append a native camera to an area GIT.
    CameraAdd(cmd::camera_add::Args),
    /// Build a reusable native waypoint template.
    WaypointBuild(cmd::waypoint_build::Args),
    /// Set an area's native lighting and fog.
    AreaLightingSet(cmd::area_lighting_set::Args),

    /// Set an area's native audio properties.
    AreaAudioSet(cmd::area_audio_set::Args),
    /// Calibrate the native automap for an area.
    AreaMapSet(cmd::area_map_set::Args),
    /// Inspect or edit directed faction reputations in a KotOR save.
    Faction(cmd::faction::Args),
    /// Inspect and edit module journal quests.
    Journal(cmd::journal::Args),
    /// List, transform, and remove placed entities in an area GIT.
    Scene(cmd::scene::Args),
    PlaceableAdd(cmd::placeable_add::Args),
    /// Build a native UTS sound emitter blueprint from JSON.
    SoundBuild(cmd::sound_build::Args),
    /// Place a UTS sound emitter in an area GIT.
    SoundAdd(cmd::sound_add::Args),
    /// Build a native UTD door blueprint from JSON.
    DoorBuild(cmd::door_build::Args),
    /// Build a reusable native placeable blueprint.
    PlaceableBuild(cmd::placeable_build::Args),
    /// Build a native UTI item blueprint.
    ItemBuild(cmd::item_build::Args),
    /// Build a native UTM merchant blueprint.
    StoreBuild(cmd::store_build::Args),
    /// Place a native store in an area GIT.
    StoreAdd(cmd::store_add::Args),
    /// Build a native NPC creature blueprint.
    CreatureBuild(cmd::creature_build::Args),
    /// Place a creature blueprint in an area's GIT.
    CreatureAdd(cmd::creature_add::Args),
    /// Build a native encounter blueprint.
    EncounterBuild(cmd::encounter_build::Args),
    /// Place an encounter in an area's GIT.
    EncounterAdd(cmd::encounter_add::Args),
    /// Build a reusable generic trigger blueprint.
    TriggerBuild(cmd::trigger_build::Args),
    /// Build a new chitin.key and data/*.bif from resource directories.
    KeyPack(cmd::key_pack::Args),
    /// Export Odyssey room assets as a Holocron kit or a native connected kit.
    KitExport(cmd::kit_export::Args),
    /// Build native scene resources from a connected room kit.
    KitBuild(cmd::kit_build::Args),
    /// Build native layout and directed visibility resources from JSON.
    LayoutBuild(cmd::layout_build::Args),
    /// Edit a position in an existing Odyssey LYT.
    LayoutPositionSet(cmd::layout_edit::Args),
    /// Edit KotOR LTR name-generation probabilities from JSON.
    LtrEdit(cmd::ltr_edit::Args),
    /// Build a standalone native K1 or K2 area (ARE) resource from JSON.
    AreaBuild(cmd::area_build::Args),
    /// Build native K1 or K2 module scaffolding (IFO, ARE, GIT, LYT, VIS) from JSON.
    ModuleBuild(cmd::module_build::Args),
    /// Change the area, position, or facing at a module's entry point.
    ModuleEntry(cmd::module_entry::Args),
    /// Build an Odyssey navigation path graph (.pth) from typed JSON.
    PathBuild(cmd::path_build::Args),
    /// Build a PC Odyssey MDL and MDX pair from JSON or ASCII.
    ModelBuild(cmd::model_build::Args),

    /// Edit fog or animation scale in an existing binary MDL.
    ModelHeaderSet(cmd::model_edit::HeaderArgs),

    /// Replace a diffuse texture or lightmap in an existing binary MDL.
    ModelMaterialSet(cmd::model_edit::MaterialArgs),
    /// Build an Odyssey area or object walkmesh from typed JSON.
    WalkmeshBuild(cmd::walkmesh_build::Args),
    /// Check visibility and door-hook references against room placements.
    LayoutCheck(cmd::layout_check::Args),
    /// Verify a module's entry IFO and its corresponding ARE and GIT resources.
    ModuleCheck(cmd::module_check::Args),
    /// Convert a loose or indexed Odyssey texture between TGA, TPC and DDS
    TextureConvert(cmd::texture_convert::Args),
    /// Build a native TPC flipbook from ordered compressed DDS frames.
    FlipbookBuild(cmd::texture_build::FlipbookArgs),
    /// Build a native TPC cubemap from six ordered DDS faces.
    CubemapBuild(cmd::texture_build::CubemapArgs),
    /// Resize an Odyssey GUI layout and its nested controls.
    GuiResize(cmd::gui_resize::Args),
    /// Resize multiple Odyssey GUI layouts to one or more resolutions.
    GuiResizeBatch(cmd::gui_resize_batch::Args),
    /// Summarize the installation.
    Info(cmd::info::Args),
    /// List resources.
    #[command(visible_aliases = ["list", "find"])]
    Ls(cmd::ls::Args),
    /// Show every copy of a resource; `*` is the copy the game loads.
    Which(cmd::which::Args),
    /// Print a resource.
    Cat(cmd::cat::Args),
    /// Check a texture metadata sidecar or indexed TXI resource.
    CheckTxi(cmd::txi::CheckArgs),
    /// Edit a scalar or coordinate block in TXI metadata.
    TxiSet(cmd::txi::SetArgs),
    /// Inspect or retarget links in a KotOR dialogue.
    Dialogue(cmd::dialogue::Args),
    /// Inspect or edit a KotOR save.
    Save(cmd::save::Args),
    /// Compile an NWScript resource with an installed odynsscomp.
    Compile(cmd::compile::Args),
    /// Reconstruct NWScript with exact compiled byte verification.
    Reconstruct(cmd::reconstruct::Args),
    /// Compare decoded resources and check full byte equality for NCS pairs.
    #[command(visible_aliases = ["compare", "diff"])]
    Delta(Box<cmd::delta::Args>),
    /// Compare resource payloads inside two module archives.
    ModuleDiff(cmd::module_diff::Args),
    /// Compare indexed resource copies across two KotOR installations.
    InstallDiff(cmd::install_diff::Args),
    /// Apply a `kq delta` document to a resource.
    Patch(cmd::patch::Args),
    /// Three-way merge of decoded resources.
    Merge(cmd::merge::Args),
    /// Read a field, 2DA cell, TLK entry, SSF slot, or full resource.
    Get(cmd::get::Args),
    /// Set a field, 2DA cell, TLK field, or SSF slot.
    Set(cmd::set::Args),
    /// Delete a GFF field/list item, clear a 2DA cell/SSF slot, or remove an archive member.
    #[command(visible_alias = "delete-field")]
    Unset(cmd::unset::Args),
    /// Append a GFF list struct, 2DA row, TLK entry, or archive member.
    #[command(visible_alias = "append")]
    Add(cmd::add::Args),
    /// Create a new blank resource or clone an existing template.
    New(cmd::new::Args),
    /// Export a resource as kq-typed-1 JSON, decoded JSON, 2DA CSV, or native binary.
    Export(cmd::export::Args),
    /// Convert WAVE, MP3, BMU or KotOR-wrapped audio.
    SoundConvert(cmd::sound_convert::Args),
    /// Generate a TSLPatcher package for selected installation changes.
    GeneratePatch(cmd::generate_patch::Args),
    /// Import kq-typed-1 JSON, 2DA CSV, or native bytes into native KotOR format.
    Import(cmd::import::Args),
    /// Pack a directory of resource files into a .mod/.erf/.rim/.sav archive.
    Pack(cmd::pack::Args),
    /// Extract all resources from an archive into a directory.
    Unpack(cmd::unpack::Args),
    /// Remove a resource from Override or an archive container.
    Rm(cmd::rm::Args),
    /// Search resource contents as text.
    #[command(visible_alias = "search")]
    Grep(cmd::grep::Args),
    /// Inspect or clear the index cache.
    Cache(cmd::cache::Args),
    /// Used, unused, and overshadowed copies the live graph can load.
    Graph(cmd::graph::Args),
    /// Install a mod with an installed OdyPatcher.
    Mod(cmd::mod_install::Args),
    /// Serve kq tools as a Model Context Protocol server over stdio or HTTP.
    Mcp(mcp::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Command::Mcp(args) = cli.command {
        let defaults = mcp::Defaults {
            install: cli.install,
            nwscript: cli.nwscript,
            no_cache: cli.no_cache,
            writes: true,
        };
        return match mcp::run(defaults, args) {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("kq mcp: {e:#}");
                ExitCode::from(exit::FAILURE as u8)
            }
        };
    }
    let ctx = Ctx {
        install: cli.install,
        out: Out::new(cli.json && !cli.text, cli.text, cli.color),
        use_cache: !cli.no_cache,
        refresh: cli.refresh,
        nwscript: cli.nwscript,
        actions: Default::default(),
    };

    let result = match cli.command {
        Command::Licenses => {
            use std::io::Write;
            std::io::stdout()
                .lock()
                .write_all(
                    concat!(
                        include_str!("../../../LICENSE"),
                        "\nDependency license inventory (Cargo-declared expressions)\n\n",
                        include_str!("../DEPENDENCY-LICENSES.txt"),
                        "\n",
                        include_str!("../THIRD-PARTY-NOTICES.txt"),
                    )
                    .as_bytes(),
                )
                .map(|()| exit::OK)
                .map_err(anyhow::Error::from)
        }
        Command::KeyPack(a) => cmd::key_pack::run(&ctx, a),
        Command::KitExport(a) => cmd::kit_export::run(&ctx, a),
        Command::KitBuild(a) => cmd::kit_build::run(&ctx, a),
        Command::LayoutBuild(a) => cmd::layout_build::run(&ctx, a),
        Command::LayoutPositionSet(a) => cmd::layout_edit::run(&ctx, a),
        Command::LtrEdit(a) => cmd::ltr_edit::run(&ctx, a),
        Command::AreaBuild(a) => cmd::area_build::run(&ctx, a),
        Command::ModuleBuild(a) => cmd::module_build::run(&ctx, a),
        Command::ModuleEntry(a) => cmd::module_entry::run(&ctx, a),
        Command::PathBuild(a) => cmd::path_build::run(&ctx, a),
        Command::ModelBuild(a) => cmd::model_build::run(&ctx, a),
        Command::ModelHeaderSet(a) => cmd::model_edit::header(&ctx, a),
        Command::ModelMaterialSet(a) => cmd::model_edit::material(&ctx, a),
        Command::InitGame(a) => cmd::init_game::run(&ctx, a),
        Command::InstallLayout(a) => cmd::install_layout::run(&ctx, a),
        Command::TriggerAdd(a) => cmd::trigger_add::run(&ctx, a),
        Command::CameraAdd(a) => cmd::camera_add::run(&ctx, a),
        Command::WaypointAdd(a) => cmd::waypoint_add::run(&ctx, a),
        Command::WaypointBuild(a) => cmd::waypoint_build::run(&ctx, a),
        Command::AreaLightingSet(a) => cmd::area_lighting_set::run(&ctx, a),
        Command::AreaAudioSet(a) => cmd::area_audio_set::run(&ctx, a),
        Command::AreaMapSet(a) => cmd::area_map_set::run(&ctx, a),
        Command::Faction(a) => cmd::faction::run(&ctx, a),
        Command::Journal(a) => cmd::journal::run(&ctx, a),
        Command::Scene(a) => cmd::scene::run(&ctx, a),
        Command::DoorAdd(a) => cmd::door_add::run(&ctx, a),
        Command::PlaceableAdd(a) => cmd::placeable_add::run(&ctx, a),
        Command::SoundBuild(a) => cmd::sound_build::run(&ctx, a),
        Command::SoundAdd(a) => cmd::sound_add::run(&ctx, a),
        Command::DoorBuild(a) => cmd::door_build::run(&ctx, a),
        Command::PlaceableBuild(a) => cmd::placeable_build::run(&ctx, a),
        Command::ItemBuild(a) => cmd::item_build::run(&ctx, a),
        Command::StoreBuild(a) => cmd::store_build::run(&ctx, a),
        Command::StoreAdd(a) => cmd::store_add::run(&ctx, a),
        Command::CreatureBuild(a) => cmd::creature_build::run(&ctx, a),
        Command::CreatureAdd(a) => cmd::creature_add::run(&ctx, a),
        Command::EncounterBuild(a) => cmd::encounter_build::run(&ctx, a),
        Command::EncounterAdd(a) => cmd::encounter_add::run(&ctx, a),
        Command::TriggerBuild(a) => cmd::trigger_build::run(&ctx, a),
        Command::WalkmeshBuild(a) => cmd::walkmesh_build::run(&ctx, a),
        Command::LayoutCheck(a) => cmd::layout_check::run(&ctx, a),
        Command::ModuleCheck(a) => cmd::module_check::run(&ctx, a),
        Command::TextureConvert(a) => cmd::texture_convert::run(&ctx, a),
        Command::FlipbookBuild(a) => cmd::texture_build::flipbook(&ctx, a),
        Command::CubemapBuild(a) => cmd::texture_build::cubemap(&ctx, a),
        Command::GuiResize(a) => cmd::gui_resize::run(&ctx, a),
        Command::GuiResizeBatch(a) => cmd::gui_resize_batch::run(&ctx, a),
        Command::Info(a) => cmd::info::run(&ctx, a),
        Command::Ls(a) => cmd::ls::run(&ctx, a),
        Command::Which(a) => cmd::which::run(&ctx, a),
        Command::Cat(a) => cmd::cat::run(&ctx, a),
        Command::CheckTxi(a) => cmd::txi::check(&ctx, a),
        Command::TxiSet(a) => cmd::txi::set(&ctx, a),
        Command::Dialogue(a) => cmd::dialogue::run(&ctx, a),
        Command::Save(a) => cmd::save::run(&ctx, a),
        Command::Compile(a) => cmd::compile::run(&ctx, a),
        Command::Reconstruct(a) => cmd::reconstruct::run(&ctx, a),
        Command::Delta(a) => cmd::delta::run(&ctx, *a),
        Command::RecoverNss(a) => cmd::recover_nss::run(&ctx, a),
        Command::NssFamilies(a) => cmd::nss_families::run(&ctx, a),
        Command::ModuleDiff(a) => cmd::module_diff::run(&ctx, a),
        Command::InstallDiff(a) => cmd::install_diff::run(&ctx, a),
        Command::Patch(a) => cmd::patch::run(&ctx, a),
        Command::Merge(a) => cmd::merge::run(&ctx, a),
        Command::Get(a) => cmd::get::run(&ctx, a),
        Command::Set(a) => cmd::set::run(&ctx, a),
        Command::Unset(a) => cmd::unset::run(&ctx, a),
        Command::Add(a) => cmd::add::run(&ctx, a),
        Command::New(a) => cmd::new::run(&ctx, a),
        Command::Export(a) => cmd::export::run(&ctx, a),
        Command::SoundConvert(a) => cmd::sound_convert::run(&ctx, a),
        Command::GeneratePatch(a) => cmd::generate_patch::run(&ctx, a),
        Command::Import(a) => cmd::import::run(&ctx, a),
        Command::Pack(a) => cmd::pack::run(&ctx, a),
        Command::Unpack(a) => cmd::unpack::run(&ctx, a),
        Command::Rm(a) => cmd::rm::run(&ctx, a),
        Command::Grep(a) => cmd::grep::run(&ctx, a),
        Command::Cache(a) => cmd::cache::run(&ctx, a),
        Command::Graph(a) => cmd::graph::run(&ctx, a),
        Command::Mod(a) => cmd::mod_install::run(&ctx, a),
        Command::Mcp(_) => unreachable!("handled above"),
    };

    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            // A broken pipe means the reader went away — `kq ls | head` is a
            // normal thing to do and should not print an error.
            if is_broken_pipe(&e) {
                return ExitCode::from(exit::OK as u8);
            }
            eprintln!("kq: {e:#}");
            let code = if e.downcast_ref::<resolve::NoInstall>().is_some() {
                exit::NO_INSTALL
            } else {
                exit::FAILURE
            };
            ExitCode::from(code as u8)
        }
    }
}

/// Split `name.ext` into a ResRef and an optional type.
///
/// A trailing component is only treated as an extension when it names a real
/// resource type, so a ResRef that legitimately contains a dot is not
/// truncated.
pub fn parse_ref(
    input: &str,
    explicit: Option<&str>,
) -> anyhow::Result<(String, Option<kq_format::ResType>)> {
    let (name, from_name) = match input.rsplit_once('.') {
        Some((base, ext)) if kq_format::ResType::from_extension(ext).is_some() => {
            (base.to_string(), Some(ext.to_string()))
        }
        _ => (input.to_string(), None),
    };
    let ext = explicit.map(str::to_string).or(from_name);
    let want = match ext.as_deref() {
        Some(e) => match kq_format::ResType::from_extension(e) {
            Some(t) => Some(t),
            None => anyhow::bail!("unknown resource type: {e}"),
        },
        None => None,
    };
    Ok((name.to_ascii_lowercase(), want))
}

fn is_broken_pipe(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
    })
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn output_flags_are_accepted_before_the_subcommand() {
        let cli = Cli::try_parse_from(["kq", "--text", "ls"]).unwrap();

        assert!(cli.text);
        assert!(matches!(cli.command, Command::Ls(_)));
    }

    #[test]
    fn output_flags_are_accepted_after_the_subcommand() {
        let cli = Cli::try_parse_from(["kq", "cat", "n_bastila.utc", "--text"]).unwrap();

        assert!(cli.text);
        assert!(matches!(cli.command, Command::Cat(_)));
    }

    #[test]
    fn output_flags_are_accepted_after_a_subcommand_alias() {
        let cli = Cli::try_parse_from(["kq", "list", "--json"]).unwrap();

        assert!(cli.json);
        assert!(matches!(cli.command, Command::Ls(_)));
    }

    #[test]
    fn find_alias_accepts_resource_filters_and_trailing_output_flags() {
        let cli =
            Cli::try_parse_from(["kq", "find", "end_locker01", "--type", "ncs", "--json"]).unwrap();

        assert!(cli.json);
        assert!(matches!(cli.command, Command::Ls(_)));
    }

    #[test]
    fn search_alias_accepts_grep_arguments() {
        let cli = Cli::try_parse_from([
            "kq",
            "search",
            "ActionUseSkill",
            "*.ncs",
            "--type",
            "ncs",
            "--loaded",
            "--text",
        ])
        .unwrap();

        assert!(cli.text);
        assert!(matches!(cli.command, Command::Grep(_)));
    }

    #[test]
    fn cat_accepts_module_selector_with_global_flags_after_subcommand() {
        let cli = Cli::try_parse_from([
            "kq",
            "cat",
            "--install",
            "/game",
            "--module",
            "end_m01aa",
            "k_pend_room5_02",
            "--type",
            "ncs",
            "--text",
        ])
        .unwrap();

        assert!(cli.text);
        assert!(matches!(cli.command, Command::Cat(_)));
    }

    #[test]
    fn cat_rejects_module_and_container_selectors_together() {
        let parsed = Cli::try_parse_from([
            "kq",
            "cat",
            "shared",
            "--module",
            "end_m01aa",
            "--from",
            "end_m01aa.mod",
        ]);
        let error = match parsed {
            Ok(_) => panic!("--module and --from should conflict"),
            Err(error) => error,
        };

        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn cat_accepts_explicit_module_tag_lookup() {
        let cli = Cli::try_parse_from([
            "kq",
            "cat",
            "--module",
            "end_m01aa",
            "--tag",
            "end_door01",
            "--type",
            "utd",
            "--text",
        ])
        .unwrap();
        assert!(cli.text);
        assert!(matches!(cli.command, Command::Cat(_)));
    }

    #[test]
    fn cat_keeps_short_type_filter_for_tag_template_lookup() {
        let cli = Cli::try_parse_from([
            "kq",
            "cat",
            "--install",
            "/game",
            "--module",
            "end_m01aa",
            "--tag",
            "end_locker01",
            "-t",
            "utp",
            "--text",
            "--no-cache",
        ])
        .unwrap();

        assert!(cli.text);
        assert!(matches!(cli.command, Command::Cat(_)));
    }
}
