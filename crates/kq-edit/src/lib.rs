//! Lossless editing, typed JSON (`kq-typed-1`), and safe install writes for
//! KotOR resources.

pub mod area_audio;
pub mod area_build;
pub mod area_lighting;
pub mod area_map;
pub mod camera;
pub mod creature;
pub mod csv;
pub mod dialogue;
pub mod doc;
pub mod door;
pub mod encounter;
pub mod error;
pub mod faction;
mod fresh_root;
pub mod gltf_import;
pub mod gui;
pub mod install;
pub mod item;
pub mod key_pack;
pub mod layout_build;
pub mod ltr;
pub mod model_build;
pub mod module_build;
pub mod module_entry;
pub mod obj_import;
pub mod ops;
pub mod path;
pub mod path_graph;
pub mod placeable;
pub mod save_journal;
pub mod scene;
pub mod sound_emitter;
pub mod store;
pub mod template;
pub mod texture_convert;
pub mod trigger;
pub mod typed_json;
pub mod walkmesh;
pub mod waypoint;

pub use doc::{
    archive_kind, new_doc, pack_directory, pack_directory_as, pack_directory_with_names, Doc,
    GffType,
};
pub use error::{EditError, Result};
pub use install::{
    remove_from_override, resolve_module_mod_path, write_resource_to_install, write_to_file,
    write_to_install, Dest, ResRefIdentity, WriteReport,
};
pub use odyssey_formats::erf::ArchiveKind;
pub use typed_json::{from_typed_json, is_typed_json, to_typed_json, SCHEMA_VERSION};
