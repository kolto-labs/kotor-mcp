//! Public core SDK facade for Odyssey (KotOR 1/2) projects.
//!
//! `odyssey-sdk` sits directly above the shared core crates (`kq-index`,
//! `kq-format`, `kq-ncs`, `kq-edit`) and format codecs (`aurora-formats`,
//! `odyssey-formats`), with zero dependency on `kq-cli` or the MCP server.
//! CLI, MCP, and desktop/editor applications can consume this crate as peer
//! surfaces for identical in-process behavior.

use std::path::Path;

use anyhow::{Context, Result};

pub use aurora_formats;
pub use kq_edit;
pub use kq_format;
pub use kq_index;
pub use kq_ncs;
pub use odyssey_formats;

pub use kq_edit::model_build::{MeshLightmap, MeshVertex, StaticMesh};
pub use kq_edit::module_build::{ModuleFiles, ModuleRoomSpec, ModuleSpec};
pub use kq_edit::scene::{EntityKind, SceneEntity, TransformSpec};
pub use kq_edit::template::{GameRootOptions, GameRootReport};
pub use kq_edit::walkmesh::{
    ObjectWalkmeshSource, ObjectWalkmeshTriangle, WalkmeshSource, WalkmeshTriangle,
};
pub use kq_format::ResType;
pub use kq_index::{Freshness, Game, Index, Install, Resource, RootKind};

/// High-level facade over an opened Odyssey (KotOR 1/2) project root.
#[derive(Clone, Debug)]
pub struct OdysseyProject {
    install: Install,
    index: Index,
}

impl OdysseyProject {
    /// Open an Odyssey installation root and build its resource index without reading or writing cache files.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let (install, index, _freshness) = kq_index::open(root, false, false)
            .with_context(|| format!("failed to open Odyssey project at {}", root.display()))?;
        Ok(Self { install, index })
    }

    /// Plan or create an edition-specific clean-room Sky Study project root.
    ///
    /// Delegates to [`kq_edit::template::init_game`]. When `dry_run` is `true`,
    /// no files are created on disk.
    pub fn init_clean_room(
        game: Game,
        output: impl AsRef<Path>,
        dry_run: bool,
    ) -> Result<GameRootReport> {
        let output = output.as_ref();
        kq_edit::template::init_game(game, output, dry_run).with_context(|| {
            format!(
                "failed to initialize clean-room {:?} project at {}",
                game,
                output.display()
            )
        })
    }

    /// Canonical filesystem path of the opened project root.
    pub fn root(&self) -> &Path {
        &self.install.root
    }

    /// Detected Odyssey edition (`Game::K1` or `Game::K2`).
    pub fn game(&self) -> Game {
        self.install.game
    }

    /// Borrow the underlying resource index.
    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Resolve the highest-precedence resource matching `resref` and `restype`.
    pub fn resolve(&self, resref: &str, restype: ResType) -> Option<&Resource> {
        self.index.resolve(resref, Some(restype))
    }

    /// Read the raw bytes of an indexed resource.
    ///
    /// Returns an error if `resource` refers to a file slot outside this
    /// project's index instead of panicking.
    pub fn read_resource(&self, resource: &Resource) -> Result<Vec<u8>> {
        if self.index.files.get(resource.file as usize).is_none() {
            anyhow::bail!(
                "resource {} references out-of-bounds file index {} (index has {} files)",
                resource.filename(),
                resource.file,
                self.index.files.len()
            );
        }
        kq_index::read_resource(&self.index, resource)
            .with_context(|| format!("failed to read resource {}", resource.filename()))
    }

    /// Decode an ASCII or binary `MDL` (with companion `MDX`) and encode it as Wavefront OBJ.
    ///
    /// `path` is the logical source path used in diagnostics; no file is written to disk.
    pub fn export_model_obj(&self, mdl: &[u8], mdx: &[u8], path: &Path) -> Result<String> {
        let model = kq_format::mdl::read_with_mdx(mdl, mdx, path)
            .with_context(|| format!("failed to parse model {}", path.display()))?;
        kq_format::obj::from_model(&model)
            .with_context(|| format!("failed to export model {} to OBJ", path.display()))
    }

    /// Decode an ASCII or binary `MDL` (with companion `MDX`) and encode it as self-contained glTF 2.0 JSON.
    ///
    /// `path` is the logical source path used in diagnostics; no file is written to disk.
    pub fn export_model_gltf(&self, mdl: &[u8], mdx: &[u8], path: &Path) -> Result<String> {
        let model = kq_format::mdl::read_with_mdx(mdl, mdx, path)
            .with_context(|| format!("failed to parse model {}", path.display()))?;
        kq_format::gltf::from_model_gltf(&model)
            .with_context(|| format!("failed to export model {} to glTF", path.display()))
    }

    /// Decode an ASCII or binary `MDL` (with companion `MDX`) and encode it as binary GLB v2.
    ///
    /// `path` is the logical source path used in diagnostics; no file is written to disk.
    pub fn export_model_glb(&self, mdl: &[u8], mdx: &[u8], path: &Path) -> Result<Vec<u8>> {
        let model = kq_format::mdl::read_with_mdx(mdl, mdx, path)
            .with_context(|| format!("failed to parse model {}", path.display()))?;
        kq_format::gltf::from_model_glb(&model)
            .with_context(|| format!("failed to export model {} to GLB", path.display()))
    }

    /// Decode a `WOK`/`DWK`/`PWK` walkmesh and encode it as Wavefront OBJ grouped by surface material.
    ///
    /// `path` is the logical source path used for diagnostics and object naming; no file is written to disk.
    pub fn export_walkmesh_obj(&self, wok: &[u8], path: &Path) -> Result<String> {
        let bwm = kq_format::bwm::read(wok, path)
            .with_context(|| format!("failed to parse walkmesh {}", path.display()))?;
        let name = walkmesh_name(path);
        kq_format::obj::from_bwm(&bwm, &name)
            .with_context(|| format!("failed to export walkmesh {} to OBJ", path.display()))
    }

    /// Decode a `WOK`/`DWK`/`PWK` walkmesh and encode it as self-contained glTF 2.0 JSON.
    ///
    /// `path` is the logical source path used for diagnostics and object naming; no file is written to disk.
    pub fn export_walkmesh_gltf(&self, wok: &[u8], path: &Path) -> Result<String> {
        let bwm = kq_format::bwm::read(wok, path)
            .with_context(|| format!("failed to parse walkmesh {}", path.display()))?;
        let name = walkmesh_name(path);
        kq_format::gltf::from_bwm_gltf(&bwm, &name)
            .with_context(|| format!("failed to export walkmesh {} to glTF", path.display()))
    }

    /// Decode a `WOK`/`DWK`/`PWK` walkmesh and encode it as binary GLB v2.
    ///
    /// `path` is the logical source path used for diagnostics and object naming; no file is written to disk.
    pub fn export_walkmesh_glb(&self, wok: &[u8], path: &Path) -> Result<Vec<u8>> {
        let bwm = kq_format::bwm::read(wok, path)
            .with_context(|| format!("failed to parse walkmesh {}", path.display()))?;
        let name = walkmesh_name(path);
        kq_format::gltf::from_bwm_glb(&bwm, &name)
            .with_context(|| format!("failed to export walkmesh {} to GLB", path.display()))
    }

    /// Parse Wavefront OBJ text into a static Odyssey [`StaticMesh`].
    pub fn import_model_obj(&self, obj: &str, default_name: &str) -> Result<StaticMesh> {
        kq_edit::obj_import::static_mesh_from_obj(obj, default_name)
            .with_context(|| format!("failed to import model OBJ `{default_name}`"))
    }

    /// Parse self-contained glTF 2.0 JSON bytes into a static Odyssey [`StaticMesh`].
    pub fn import_model_gltf(&self, gltf: &[u8], default_name: &str) -> Result<StaticMesh> {
        kq_edit::gltf_import::parse_gltf_to_static_mesh(gltf, default_name)
            .with_context(|| format!("failed to import model glTF `{default_name}`"))
    }

    /// Parse binary GLB v2 bytes into a static Odyssey [`StaticMesh`].
    pub fn import_model_glb(&self, glb: &[u8], default_name: &str) -> Result<StaticMesh> {
        kq_edit::gltf_import::parse_glb_to_static_mesh(glb, default_name)
            .with_context(|| format!("failed to import model GLB `{default_name}`"))
    }

    /// Parse Wavefront OBJ text into an area [`WalkmeshSource`].
    pub fn import_walkmesh_obj(&self, obj: &str) -> Result<WalkmeshSource> {
        kq_edit::obj_import::walkmesh_from_obj(obj).context("failed to import walkmesh OBJ")
    }

    /// Parse self-contained glTF 2.0 JSON bytes into an area [`WalkmeshSource`].
    pub fn import_walkmesh_gltf(&self, gltf: &[u8]) -> Result<WalkmeshSource> {
        kq_edit::gltf_import::parse_gltf_to_walkmesh(gltf).context("failed to import walkmesh glTF")
    }

    /// Parse binary GLB v2 bytes into an area [`WalkmeshSource`].
    pub fn import_walkmesh_glb(&self, glb: &[u8]) -> Result<WalkmeshSource> {
        kq_edit::gltf_import::parse_glb_to_walkmesh(glb).context("failed to import walkmesh GLB")
    }

    /// List placed entities in an area `GIT`, optionally filtered to one [`EntityKind`].
    pub fn list_scene(
        &self,
        git: &odyssey_formats::gff::GffFile,
        kind: Option<EntityKind>,
    ) -> Result<Vec<SceneEntity>> {
        kq_edit::scene::list_entities(git, kind).context("failed to list scene entities")
    }

    /// Transform a placed entity inside an area `GIT` in place.
    pub fn transform_entity(
        &self,
        git: &mut odyssey_formats::gff::GffFile,
        kind: EntityKind,
        index: usize,
        spec: &TransformSpec,
    ) -> Result<SceneEntity> {
        kq_edit::scene::transform_entity(git, kind, index, spec)
            .with_context(|| format!("failed to transform {kind:?} entity at index {index}"))
    }

    /// Remove a placed entity from an area `GIT` by kind and zero-based list index.
    pub fn remove_entity(
        &self,
        git: &mut odyssey_formats::gff::GffFile,
        kind: EntityKind,
        index: usize,
    ) -> Result<SceneEntity> {
        kq_edit::scene::remove_entity(git, kind, index)
            .with_context(|| format!("failed to remove {kind:?} entity at index {index}"))
    }

    /// Validate a [`ModuleSpec`] and encode native `IFO`, `ARE`, `GIT`, `LYT`, and `VIS` module bytes.
    pub fn build_module(spec: &ModuleSpec) -> Result<ModuleFiles> {
        kq_edit::module_build::build_module_files(spec)
            .with_context(|| format!("failed to build module {:?}", spec.area))
    }
}

fn walkmesh_name(path: &Path) -> String {
    let raw = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or("walkmesh");
    raw.chars()
        .map(|ch| if matches!(ch, '\r' | '\n') { '_' } else { ch })
        .collect()
}
