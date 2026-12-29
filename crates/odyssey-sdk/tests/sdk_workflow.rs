use std::path::Path;

use odyssey_sdk::odyssey_formats::gff::GffFile;
use odyssey_sdk::{
    EntityKind, Game, ModuleRoomSpec, ModuleSpec, OdysseyProject, ResType, TransformSpec,
};
use serde_json::Value;

fn assert_valid_gltf(text: &str) {
    let doc: Value = serde_json::from_str(text).expect("glTF output must be valid JSON");
    assert_eq!(doc["asset"]["version"], "2.0");
    assert!(doc["meshes"].as_array().is_some_and(|m| !m.is_empty()));
    assert!(doc["nodes"].as_array().is_some_and(|n| !n.is_empty()));
}

fn assert_valid_glb(bytes: &[u8]) {
    assert!(bytes.len() >= 28, "GLB too short: {} bytes", bytes.len());
    assert_eq!(&bytes[0..4], b"glTF");
    assert_eq!(
        u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        2
    );
    let total_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    assert_eq!(total_len, bytes.len());
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    assert_eq!(&bytes[16..20], b"JSON");
    assert!(20 + json_len + 8 <= bytes.len());
    let doc: Value =
        serde_json::from_slice(&bytes[20..20 + json_len]).expect("GLB JSON chunk must parse");
    assert_eq!(doc["asset"]["version"], "2.0");
    let bin_hdr = 20 + json_len;
    assert_eq!(&bytes[bin_hdr + 4..bin_hdr + 8], b"BIN\0");
    let bin_len = u32::from_le_bytes([
        bytes[bin_hdr],
        bytes[bin_hdr + 1],
        bytes[bin_hdr + 2],
        bytes[bin_hdr + 3],
    ]) as usize;
    assert_eq!(bin_hdr + 8 + bin_len, bytes.len());
}

fn assert_valid_obj(text: &str) {
    assert!(
        text.lines().any(|line| line.starts_with("v ")),
        "missing OBJ vertices"
    );
    assert!(
        text.lines().any(|line| line.starts_with("f ")),
        "missing OBJ faces"
    );
}

#[test]
fn sdk_end_to_end_k1_workflow() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("k1_study");

    // Dry-run plans without creating the directory.
    let dry_report = OdysseyProject::init_clean_room(Game::K1, &root, true).expect("dry run");
    assert!(dry_report.dry_run);
    assert_eq!(dry_report.game, Game::K1);
    assert!(!root.exists());

    // Create and open the clean-room K1 project.
    let report = OdysseyProject::init_clean_room(Game::K1, &root, false).expect("init k1");
    assert!(!report.dry_run);
    assert!(root.exists());

    let project = OdysseyProject::open(&root).expect("open k1");
    assert_eq!(project.game(), Game::K1);
    assert_eq!(project.root(), root.canonicalize().expect("canonical root"));
    assert!(!project.index().resources.is_empty());

    let mdl_type = ResType::from_extension("mdl").expect("mdl restype");
    let mdx_type = ResType::from_extension("mdx").expect("mdx restype");
    let wok_type = ResType::from_extension("wok").expect("wok restype");
    let git_type = ResType::from_extension("git").expect("git restype");

    // Resolve and read model, walkmesh, and GIT directly from the indexed study.mod.
    let mdl_res = project
        .resolve("platform", mdl_type)
        .expect("resolve platform.mdl");
    let mdx_res = project
        .resolve("platform", mdx_type)
        .expect("resolve platform.mdx");
    let wok_res = project
        .resolve("platform", wok_type)
        .expect("resolve platform.wok");
    let git_res = project
        .resolve("atrium", git_type)
        .expect("resolve atrium.git");

    let mdl_bytes = project.read_resource(mdl_res).expect("read platform.mdl");
    let mdx_bytes = project.read_resource(mdx_res).expect("read platform.mdx");
    let wok_bytes = project.read_resource(wok_res).expect("read platform.wok");
    let git_bytes = project.read_resource(git_res).expect("read atrium.git");

    // Verify all 3D exports for the model (in-memory, no files written).
    let mdl_path = Path::new("platform.mdl");
    let model_obj = project
        .export_model_obj(&mdl_bytes, &mdx_bytes, mdl_path)
        .expect("export_model_obj");
    assert_valid_obj(&model_obj);

    let model_gltf = project
        .export_model_gltf(&mdl_bytes, &mdx_bytes, mdl_path)
        .expect("export_model_gltf");
    assert_valid_gltf(&model_gltf);

    let model_glb = project
        .export_model_glb(&mdl_bytes, &mdx_bytes, mdl_path)
        .expect("export_model_glb");
    assert_valid_glb(&model_glb);

    // Verify all 3D imports for the model (round-trip OBJ, glTF, GLB).
    let imported_model_obj = project
        .import_model_obj(&model_obj, "platform")
        .expect("import_model_obj");
    assert!(!imported_model_obj.vertices.is_empty());
    assert!(!imported_model_obj.triangles.is_empty());

    let imported_model_gltf = project
        .import_model_gltf(model_gltf.as_bytes(), "platform")
        .expect("import_model_gltf");
    assert!(!imported_model_gltf.vertices.is_empty());
    assert!(!imported_model_gltf.triangles.is_empty());

    let imported_model_glb = project
        .import_model_glb(&model_glb, "platform")
        .expect("import_model_glb");
    assert_eq!(
        imported_model_glb.vertices.len(),
        imported_model_gltf.vertices.len()
    );
    assert_eq!(imported_model_glb.triangles, imported_model_gltf.triangles);

    // Verify all 3D exports for the walkmesh.
    let wok_path = Path::new("platform.wok");
    let wok_obj = project
        .export_walkmesh_obj(&wok_bytes, wok_path)
        .expect("export_walkmesh_obj");
    assert_valid_obj(&wok_obj);
    assert!(wok_obj.contains("o platform\n"));

    let wok_gltf = project
        .export_walkmesh_gltf(&wok_bytes, wok_path)
        .expect("export_walkmesh_gltf");
    assert_valid_gltf(&wok_gltf);

    let wok_glb = project
        .export_walkmesh_glb(&wok_bytes, wok_path)
        .expect("export_walkmesh_glb");
    assert_valid_glb(&wok_glb);

    // Verify all 3D imports for the walkmesh (round-trip OBJ, glTF, GLB).
    let imported_wok_obj = project
        .import_walkmesh_obj(&wok_obj)
        .expect("import_walkmesh_obj");
    assert!(!imported_wok_obj
        .encode()
        .expect("encode obj wok")
        .is_empty());

    let imported_wok_gltf = project
        .import_walkmesh_gltf(wok_gltf.as_bytes())
        .expect("import_walkmesh_gltf");
    let encoded_gltf_wok = imported_wok_gltf.encode().expect("encode gltf wok");
    assert!(!encoded_gltf_wok.is_empty());

    let imported_wok_glb = project
        .import_walkmesh_glb(&wok_glb)
        .expect("import_walkmesh_glb");
    let encoded_glb_wok = imported_wok_glb.encode().expect("encode glb wok");
    assert_eq!(encoded_glb_wok, encoded_gltf_wok);
    assert_eq!(
        imported_wok_glb.vertices.len(),
        imported_wok_obj.vertices.len()
    );
    assert_eq!(
        imported_wok_glb.triangles.len(),
        imported_wok_obj.triangles.len()
    );

    // Empty walkmesh label falls back safely without panicking.
    let unnamed_obj = project
        .export_walkmesh_obj(&wok_bytes, Path::new(""))
        .expect("export_walkmesh_obj fallback name");
    assert!(unnamed_obj.contains("o walkmesh\n"));

    // Scene lifecycle: list, transform, remove.
    let mut git = GffFile::parse(&git_bytes, "atrium.git").expect("parse atrium.git");
    let all_entities = project.list_scene(&git, None).expect("list all scene");
    assert!(!all_entities.is_empty());

    let triggers = project
        .list_scene(&git, Some(EntityKind::Trigger))
        .expect("list triggers");
    assert_eq!(triggers.len(), 1);
    assert_eq!(triggers[0].tag.as_deref(), Some("study_gate"));

    let moved = project
        .transform_entity(
            &mut git,
            EntityKind::Trigger,
            0,
            &TransformSpec {
                position: Some([1.5, 2.5, 0.25]),
                ..TransformSpec::default()
            },
        )
        .expect("transform trigger");
    assert_eq!(moved.position, Some([1.5, 2.5, 0.25]));

    let removed = project
        .remove_entity(&mut git, EntityKind::Trigger, 0)
        .expect("remove trigger");
    assert_eq!(removed.tag.as_deref(), Some("study_gate"));
    assert!(project
        .list_scene(&git, Some(EntityKind::Trigger))
        .expect("list triggers after remove")
        .is_empty());

    // Build a new module scaffold in-process.
    let spec = ModuleSpec {
        game: Game::K1,
        area: "sdkbay01".into(),
        name: "SDK Bay".into(),
        tag: "sdk_bay".into(),
        entry_position: [0.0, 0.0, 0.0],
        entry_bearing_deg: 90.0,
        rooms: vec![
            ModuleRoomSpec {
                model: "room_a".into(),
                position: [0.0, 0.0, 0.0],
                visible: None,
            },
            ModuleRoomSpec {
                model: "room_b".into(),
                position: [12.0, 0.0, 0.0],
                visible: Some(vec!["room_a".into()]),
            },
        ],
        camera_style: 0,
        on_enter: Some("sdk_enter".into()),
        on_exit: None,
        on_heartbeat: None,
        on_user_defined: None,
        on_mod_load: None,
        on_client_enter: None,
        default_env_map: None,
    };
    let module = OdysseyProject::build_module(&spec).expect("build_module");
    assert_eq!(module.game, Game::K1);
    assert_eq!(module.area, "sdkbay01");
    assert_eq!(module.rooms, vec!["room_a", "room_b"]);
    let entries = module.entries();
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].0, "module.ifo");
    assert_eq!(entries[1].0, "sdkbay01.are");
    assert_eq!(entries[2].0, "sdkbay01.git");
    assert_eq!(entries[3].0, "sdkbay01.lyt");
    assert_eq!(entries[4].0, "sdkbay01.vis");
    for (_, data) in entries {
        assert!(!data.is_empty());
    }
    GffFile::parse(&module.ifo, "module.ifo").expect("valid IFO");
    GffFile::parse(&module.are, "sdkbay01.are").expect("valid ARE");
    GffFile::parse(&module.git, "sdkbay01.git").expect("valid GIT");

    // Error paths return Err rather than panicking.
    assert!(project
        .export_model_obj(b"not a model", b"", mdl_path)
        .is_err());
    assert!(project
        .export_model_gltf(b"not a model", b"", mdl_path)
        .is_err());
    assert!(project
        .export_model_glb(b"not a model", b"", mdl_path)
        .is_err());
    assert!(project
        .export_walkmesh_obj(b"not a walkmesh", wok_path)
        .is_err());
    assert!(project
        .export_walkmesh_gltf(b"not a walkmesh", wok_path)
        .is_err());
    assert!(project
        .export_walkmesh_glb(b"not a walkmesh", wok_path)
        .is_err());
    assert!(project.import_model_obj("v 0 0 0\n", "bad").is_err());
    assert!(project.import_model_gltf(b"not json", "bad").is_err());
    assert!(project.import_model_glb(b"glTF", "bad").is_err());
    assert!(project.import_walkmesh_obj("v 0 0 0\n").is_err());
    assert!(project.import_walkmesh_gltf(b"not json").is_err());
    assert!(project.import_walkmesh_glb(b"glTF").is_err());
    assert!(project
        .remove_entity(&mut git, EntityKind::Trigger, 0)
        .is_err());
    assert!(project
        .transform_entity(&mut git, EntityKind::Creature, 0, &TransformSpec::default())
        .is_err());
    assert!(OdysseyProject::open(tmp.path()).is_err());
    assert!(OdysseyProject::build_module(&ModuleSpec {
        rooms: Vec::new(),
        ..spec
    })
    .is_err());
}

#[test]
fn sdk_opens_k2_clean_room_and_resolves_assets() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("k2_study");
    OdysseyProject::init_clean_room(Game::K2, &root, false).expect("init k2");

    let project = OdysseyProject::open(&root).expect("open k2");
    assert_eq!(project.game(), Game::K2);
    let mdl_type = ResType::from_extension("mdl").expect("mdl restype");
    let mdx_type = ResType::from_extension("mdx").expect("mdx restype");
    let mdl = project
        .read_resource(project.resolve("platform", mdl_type).expect("k2 mdl"))
        .expect("read k2 mdl");
    let mdx = project
        .read_resource(project.resolve("platform", mdx_type).expect("k2 mdx"))
        .expect("read k2 mdx");
    let glb = project
        .export_model_glb(&mdl, &mdx, Path::new("platform.mdl"))
        .expect("k2 glb");
    assert_valid_glb(&glb);
}

#[test]
fn sdk_edge_cases_and_reexports() {
    // Confirm all required crate and type re-exports are reachable at the root.
    let _: fn() = || {
        let _ = std::any::TypeId::of::<odyssey_sdk::Freshness>();
        let _ = std::any::TypeId::of::<odyssey_sdk::Install>();
        let _ = std::any::TypeId::of::<odyssey_sdk::RootKind>();
        let _ = std::any::TypeId::of::<odyssey_sdk::SceneEntity>();
        let _ = std::any::TypeId::of::<odyssey_sdk::GameRootOptions>();
        let _ = std::any::TypeId::of::<odyssey_sdk::GameRootReport>();
        let _ = std::any::TypeId::of::<odyssey_sdk::kq_ncs::Decompiled>();
        let _ = std::any::TypeId::of::<odyssey_sdk::kq_format::ResType>();
        let _ = std::any::TypeId::of::<odyssey_sdk::kq_index::Game>();
        let _ = std::any::TypeId::of::<odyssey_sdk::kq_edit::EditError>();
        let _ = std::any::TypeId::of::<odyssey_sdk::StaticMesh>();
        let _ = std::any::TypeId::of::<odyssey_sdk::MeshVertex>();
        let _ = std::any::TypeId::of::<odyssey_sdk::MeshLightmap>();
        let _ = std::any::TypeId::of::<odyssey_sdk::WalkmeshSource>();
        let _ = std::any::TypeId::of::<odyssey_sdk::WalkmeshTriangle>();
        let _ = std::any::TypeId::of::<odyssey_sdk::ObjectWalkmeshSource>();
        let _ = std::any::TypeId::of::<odyssey_sdk::ObjectWalkmeshTriangle>();
        let _ = std::any::TypeId::of::<odyssey_sdk::aurora_formats::tlk::TlkFile>();
        let _ = std::any::TypeId::of::<odyssey_sdk::odyssey_formats::gff::GffFile>();
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("k1_edges");
    OdysseyProject::init_clean_room(Game::K1, &root, false).expect("init k1");

    // Re-initializing an existing destination directory must fail cleanly.
    assert!(OdysseyProject::init_clean_room(Game::K1, &root, false).is_err());

    let project = OdysseyProject::open(&root).expect("open k1");
    let mdl_type = ResType::from_extension("mdl").expect("mdl restype");
    let wok_type = ResType::from_extension("wok").expect("wok restype");
    let git_type = ResType::from_extension("git").expect("git restype");

    // Case-insensitive ResRef resolution.
    assert!(project.resolve("PLATFORM", mdl_type).is_some());

    // Out-of-bounds Resource::file must return Err rather than panic.
    let bad_resource = odyssey_sdk::Resource {
        resref: "ghost".into(),
        restype: mdl_type,
        file: u32::MAX,
        offset: 0,
        size: 16,
        source: 0,
    };
    let err = project
        .read_resource(&bad_resource)
        .expect_err("out-of-bounds resource file must error");
    assert!(
        err.to_string().contains("out-of-bounds"),
        "unexpected error: {err}"
    );

    // ASCII MDL export works with empty companion MDX bytes.
    let ascii_mdl = br#"
newmodel ascii_tri
setsupermodel ascii_tri NULL
classification effect
beginmodelgeom ascii_tri
  node dummy ascii_tri
  {
    parent NULL
    position 0 0 0
    orientation 0 0 0 1
  }
  node trimesh tri
  {
    parent ascii_tri
    position 0 0 0
    orientation 0 0 0 1
    bitmap studytex
    render 1
    verts 3
      0 0 0
      1 0 0
      0 1 0
    faces 1
      0 1 2 1 0 0 0 0
  }
endmodelgeom ascii_tri
donemodel ascii_tri
"#;
    let ascii_path = Path::new("ascii_tri.mdl");
    assert_valid_obj(
        &project
            .export_model_obj(ascii_mdl, b"", ascii_path)
            .expect("ascii obj"),
    );
    assert_valid_gltf(
        &project
            .export_model_gltf(ascii_mdl, b"", ascii_path)
            .expect("ascii gltf"),
    );
    assert_valid_glb(
        &project
            .export_model_glb(ascii_mdl, b"", ascii_path)
            .expect("ascii glb"),
    );

    // Walkmesh naming edge cases: nested path, whitespace stem, newline injection, non-UTF-8 stem.
    let wok_bytes = project
        .read_resource(project.resolve("platform", wok_type).expect("wok"))
        .expect("read wok");
    let nested = project
        .export_walkmesh_obj(&wok_bytes, Path::new("rooms/custom_room.wok"))
        .expect("nested walkmesh obj");
    assert!(nested.contains("o custom_room\n"));

    let blank = project
        .export_walkmesh_obj(&wok_bytes, Path::new("   .wok"))
        .expect("blank stem walkmesh obj");
    assert!(blank.contains("o walkmesh\n"));

    let injected = project
        .export_walkmesh_obj(&wok_bytes, Path::new("room\nv 999 999 999.wok"))
        .expect("newline sanitized walkmesh obj");
    assert!(
        !injected.lines().any(|line| line == "v 999 999 999"),
        "newline in walkmesh path must not inject OBJ directives:\n{injected}"
    );
    assert!(injected.contains("o room_v_999_999_999\n"));

    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let non_utf8 = Path::new(OsStr::from_bytes(b"\xff\xfe.wok"));
        let fallback = project
            .export_walkmesh_obj(&wok_bytes, non_utf8)
            .expect("non-utf8 walkmesh obj");
        assert!(fallback.contains("o walkmesh\n"));
    }

    // Scene translate + mutual-exclusivity validation + non-GIT rejection.
    let git_bytes = project
        .read_resource(project.resolve("atrium", git_type).expect("git"))
        .expect("read git");
    let mut git = GffFile::parse(&git_bytes, "atrium.git").expect("parse git");
    let before = project
        .list_scene(&git, Some(EntityKind::Trigger))
        .expect("list trigger")[0]
        .position
        .expect("trigger position");
    let shifted = project
        .transform_entity(
            &mut git,
            EntityKind::Trigger,
            0,
            &TransformSpec {
                translate: Some([1.0, -2.0, 0.5]),
                ..TransformSpec::default()
            },
        )
        .expect("translate trigger");
    assert_eq!(
        shifted.position,
        Some([before[0] + 1.0, before[1] - 2.0, before[2] + 0.5])
    );
    assert!(project
        .transform_entity(
            &mut git,
            EntityKind::Trigger,
            0,
            &TransformSpec {
                position: Some([0.0, 0.0, 0.0]),
                translate: Some([1.0, 0.0, 0.0]),
                ..TransformSpec::default()
            },
        )
        .is_err());

    let k2_spec = ModuleSpec {
        game: Game::K2,
        area: "sdkk2_01".into(),
        name: "SDK K2 Bay".into(),
        tag: "sdk_k2_bay".into(),
        entry_position: [0.0, 0.0, 0.0],
        entry_bearing_deg: 0.0,
        rooms: vec![ModuleRoomSpec {
            model: "room_a".into(),
            position: [0.0, 0.0, 0.0],
            visible: None,
        }],
        camera_style: 0,
        on_enter: None,
        on_exit: None,
        on_heartbeat: None,
        on_user_defined: None,
        on_mod_load: None,
        on_client_enter: None,
        default_env_map: None,
    };
    let k2_module = OdysseyProject::build_module(&k2_spec).expect("build k2 module");
    assert_eq!(k2_module.game, Game::K2);
    let mut non_git = GffFile::parse(&k2_module.are, "sdkk2_01.are").expect("parse are");
    assert!(project.list_scene(&non_git, None).is_err());
    assert!(project
        .transform_entity(
            &mut non_git,
            EntityKind::Trigger,
            0,
            &TransformSpec {
                position: Some([0.0, 0.0, 0.0]),
                ..TransformSpec::default()
            },
        )
        .is_err());
    assert!(project
        .remove_entity(&mut non_git, EntityKind::Trigger, 0)
        .is_err());
}
