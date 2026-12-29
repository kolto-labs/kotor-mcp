//! End-to-end: drive `kq mcp` over stdio the way an MCP client does.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn session(install: &std::path::Path, requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["mcp", "--no-cache", "-i"])
        .arg(install)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn kq mcp");
    let mut stdin = child.stdin.take().unwrap();
    for r in requests {
        writeln!(stdin, "{r}").unwrap();
    }
    drop(stdin); // EOF ends the session
    let out = BufReader::new(child.stdout.take().unwrap());
    let replies: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).expect("every stdout line is JSON-RPC"))
        .collect();
    assert!(child.wait().unwrap().success());
    replies
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

#[test]
fn typed_json_and_mcp_preserve_gff_double_bits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let blank = root.join("blank.uti");
    let source = root.join("precision.uti");
    let decimal = "0.18103699386119843";
    let kq = env!("CARGO_BIN_EXE_kq");
    let created = Command::new(kq)
        .args(["new", "uti", "blank", "--output"])
        .arg(&blank)
        .output()
        .unwrap();
    assert!(created.status.success(), "{created:?}");
    let edited = Command::new(kq)
        .arg("set")
        .arg(&blank)
        .args(["Precision", decimal, "--type", "Double", "--output"])
        .arg(&source)
        .output()
        .unwrap();
    assert!(edited.status.success(), "{edited:?}");

    let replies = session(&root, &[call(1, "kq_cat", json!({"resref": &source}))]);
    assert_eq!(replies[0]["result"]["isError"], false);
    let value = replies[0]["result"]["structuredContent"]["content"]["Precision"]
        .as_f64()
        .unwrap();
    assert_eq!(value.to_bits(), 0x3fc7_2c38_6000_0000);

    let typed = root.join("precision.json");
    let rebuilt = root.join("rebuilt.uti");
    let exported = Command::new(kq)
        .arg("export")
        .arg(&source)
        .arg("--output")
        .arg(&typed)
        .output()
        .unwrap();
    assert!(exported.status.success(), "{exported:?}");
    let imported = Command::new(kq)
        .arg("import")
        .arg(&typed)
        .arg("--output")
        .arg(&rebuilt)
        .output()
        .unwrap();
    assert!(imported.status.success(), "{imported:?}");
    assert_eq!(
        std::fs::read(source).unwrap(),
        std::fs::read(rebuilt).unwrap()
    );
}

#[test]
fn unpack_filter_previews_and_extracts_only_matching_members() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input");
    let archive = dir.path().join("demo.mod");
    let output = dir.path().join("output");
    let missing = dir.path().join("missing");
    std::fs::create_dir(&input).unwrap();
    std::fs::write(input.join("hello.nss"), b"void main() {}").unwrap();
    std::fs::write(input.join("notes.txt"), b"archive notes").unwrap();

    let replies = session(
        dir.path(),
        &[
            call(1, "kq_pack", json!({"dir": input, "output": archive})),
            call(
                2,
                "kq_unpack",
                json!({"archive": archive, "output": output, "filter": "*.NSS", "dry_run": true}),
            ),
            call(
                3,
                "kq_unpack",
                json!({"archive": archive, "output": missing, "filter": "*.utc"}),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert_eq!(
        replies[1]["result"]["structuredContent"]["files"],
        json!(["hello.nss"])
    );
    assert_eq!(replies[2]["result"]["content"][0]["text"], "No matches.");
    assert!(!missing.exists());
    assert!(!output.exists());

    let replies = session(
        dir.path(),
        &[call(
            4,
            "kq_unpack",
            json!({"archive": archive, "output": output, "filter": "hell?"}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        std::fs::read(output.join("hello.nss")).unwrap(),
        b"void main() {}"
    );
    assert!(!output.join("notes.txt").exists());

    let all = dir.path().join("all");
    let replies = session(
        dir.path(),
        &[call(
            5,
            "kq_unpack",
            json!({"archive": archive, "output": all}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        std::fs::read(all.join("notes.txt")).unwrap(),
        b"archive notes"
    );
    assert!(all.join("hello.nss").is_file());
}

#[test]
fn unpack_key_resolves_named_members_across_bifs() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().canonicalize().unwrap();
    let input = scratch.join("source");
    let root = scratch.join("game");
    let output = scratch.join("output");
    std::fs::create_dir_all(input.join("scripts")).unwrap();
    std::fs::create_dir_all(input.join("notes")).unwrap();
    std::fs::write(input.join("scripts/example.nss"), b"void main() {}").unwrap();
    std::fs::write(input.join("notes/example.txt"), b"notes").unwrap();
    let key = root.join("chitin.key");
    let replies = session(
        &scratch,
        &[
            call(1, "kq_key_pack", json!({"input": input, "output": root})),
            call(
                2,
                "kq_unpack",
                json!({"archive": key, "output": output, "filter": "exampl?", "dry_run": true}),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(!output.exists());
    assert_eq!(replies[1]["result"]["structuredContent"]["count"], 2);

    let replies = session(
        &scratch,
        &[call(
            3,
            "kq_unpack",
            json!({"archive": key, "output": output, "filter": "exampl?"}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        std::fs::read(output.join("example.nss")).unwrap(),
        b"void main() {}"
    );
    assert_eq!(std::fs::read(output.join("example.txt")).unwrap(), b"notes");

    let named = scratch.join("named");
    let archive = root.join("data/scripts.bif");
    let unrelated = scratch.join("other.bif");
    std::fs::copy(&archive, &unrelated).unwrap();
    let rejected = scratch.join("rejected");
    let bare = scratch.join("bare");
    let replies = session(
        &scratch,
        &[
            call(
                4,
                "kq_unpack",
                json!({"archive": archive, "output": named, "key_file": key, "filter": "exampl?"}),
            ),
            call(
                5,
                "kq_unpack",
                json!({"archive": unrelated, "output": rejected, "key_file": key}),
            ),
            call(6, "kq_unpack", json!({"archive": archive, "output": bare})),
        ],
    );
    assert_eq!(
        replies[0]["result"]["structuredContent"]["files"],
        json!(["example.nss"])
    );
    assert_eq!(
        std::fs::read(named.join("example.nss")).unwrap(),
        b"void main() {}"
    );
    assert_eq!(replies[1]["result"]["isError"], true, "{replies:?}");
    assert!(!rejected.exists());
    assert_eq!(
        std::fs::read(bare.join("0.nss")).unwrap(),
        b"void main() {}"
    );

    // A filtered read only needs the BIFs that contain matching resources.
    std::fs::remove_file(root.join("data/notes.bif")).unwrap();
    let scripts = scratch.join("scripts");
    let replies = session(
        &scratch,
        &[call(
            7,
            "kq_unpack",
            json!({"archive": key, "output": scripts, "filter": "*.nss"}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        std::fs::read(scripts.join("example.nss")).unwrap(),
        b"void main() {}"
    );
    assert!(!scripts.join("example.txt").exists());
}

#[test]
fn module_sound_emitter_audit_resolves_blueprint_and_inline_clips() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixture");
    let init = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["init-game", "--game", "k2", "--output"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(init.status.success(), "{:?}", init.stderr);

    let setup = session(
        &root,
        &[
            call(
                1,
                "kq_sound_build",
                json!({
                    "blueprint":{"resref":"study_tone","tag":"study_tone","sounds":["tone_a"],"volume":100,"priority":5},
                    "to":"module:study"
                }),
            ),
            call(
                2,
                "kq_sound_add",
                json!({
                    "target":"atrium.git","sound":{"template":"study_tone","position":[2,0,0]},
                    "from":"study.mod","to":"module:study"
                }),
            ),
        ],
    );
    for reply in setup {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }

    let module = root.join("modules/study.mod");
    let extracted = dir.path().join("extracted");
    std::fs::create_dir(&extracted).unwrap();
    let unpack = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["unpack"])
        .arg(&module)
        .arg("--output")
        .arg(&extracted)
        .output()
        .unwrap();
    assert!(unpack.status.success(), "{:?}", unpack.stderr);
    let native = std::fs::read(extracted.join("atrium.git")).unwrap();
    let mut git = GffFile::parse(&native, "atrium.git").unwrap();
    let FieldValue::List(placements) = &mut git.root.field_mut("SoundList").unwrap().value else {
        panic!("missing SoundList");
    };
    let mut clip = GffStruct::new();
    clip.add_field(GffField::new(
        "Sound",
        FieldValue::ResRef("inline_clip".into()),
    ));
    placements[0].add_field(GffField::new("Sounds", FieldValue::List(vec![clip])));
    let path = dir.path().join("atrium.git");
    std::fs::write(&path, git.to_bytes().unwrap()).unwrap();
    let imported = session(
        &root,
        &[call(
            3,
            "kq_import",
            json!({"file":path,"as":"atrium.git","to":"module:study"}),
        )],
    );
    assert_eq!(imported[0]["result"]["isError"], false, "{imported:?}");
    let bank = root.join("streamsounds");
    std::fs::create_dir_all(&bank).unwrap();
    std::fs::write(bank.join("tone_a.wav"), b"fixture").unwrap();

    let audit = || {
        session(
            &root,
            &[call(
                3,
                "kq_module_check",
                json!({
                    "module":"study","sound_emitters":true
                }),
            )],
        )
    };
    let report = audit()[0]["result"]["structuredContent"].clone();
    assert_eq!(report["valid"], false);
    let checks = report["sound_emitters"].as_array().unwrap();
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0]["asset_source"], "streamsounds/tone_a.wav");
    assert_eq!(checks[1]["field"], "SoundList[0].Sounds[0].Sound");
    assert_eq!(checks[1]["problem"], "referenced sound clip was not found");

    let before = std::fs::read(&module).unwrap();
    std::fs::write(bank.join("inline_clip.wav"), b"fixture").unwrap();
    let report = audit()[0]["result"]["structuredContent"].clone();
    assert_eq!(report["valid"], true);
    assert_eq!(std::fs::read(&module).unwrap(), before);
}

#[test]
fn module_audio_audit_uses_positional_rows_and_the_matching_stream_bank() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixture");
    let init = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["init-game", "--game", "k2", "--output"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(init.status.success(), "{:?}", init.stderr);
    let module = root.join("modules/study.mod");
    let music = dir.path().join("music.csv");
    std::fs::write(&music, "row,resource\n40,****\n32,study_tone\n").unwrap();
    let setup = session(
        &root,
        &[
            call(
                1,
                "kq_import",
                json!({"file":music, "as":"ambientmusic.2da"}),
            ),
            call(
                2,
                "kq_set",
                json!({
                    "target":"atrium.git", "path":"AreaProperties.MusicDay",
                    "value":"1", "from":"study.mod", "to":"module:study"
                }),
            ),
        ],
    );
    for response in setup {
        assert_eq!(response["result"]["isError"], false, "{response}");
    }

    let wrong_bank = root.join("streamsounds");
    std::fs::create_dir_all(&wrong_bank).unwrap();
    std::fs::write(wrong_bank.join("study_tone.wav"), b"fixture bytes").unwrap();
    let original = std::fs::read(&module).unwrap();
    let audit = || {
        session(
            &root,
            &[call(
                3,
                "kq_module_check",
                json!({"module":"study","audio":true}),
            )],
        )
    };
    let replies = audit();
    let report = &replies[0]["result"]["structuredContent"];
    let day = &report["audio"][0];
    assert_eq!(report["valid"], false);
    assert_eq!(day["field"], "MusicDay");
    assert_eq!(day["row"], 1);
    assert_eq!(day["asset"], "study_tone");
    assert_eq!(day["problem"], "referenced audio resource was not found");

    let music_bank = root.join("streammusic");
    std::fs::create_dir_all(&music_bank).unwrap();
    std::fs::rename(
        wrong_bank.join("study_tone.wav"),
        music_bank.join("study_tone.wav"),
    )
    .unwrap();
    let replies = audit();
    let report = &replies[0]["result"]["structuredContent"];
    assert_eq!(report["valid"], true);
    assert!(report["audio"][0]["asset_source"]
        .as_str()
        .unwrap()
        .contains("streammusic"));
    assert_eq!(std::fs::read(module).unwrap(), original);
}

#[test]
fn module_check_audits_store_and_event_script_references() {
    use odyssey_formats::erf::{extension_to_res_type, ArchiveKind, ErfFile, Resource};
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("study.mod");
    let mut ifo = GffFile::new_file("IFO ", "module.ifo");
    ifo.root
        .add_field(GffField::new("Mod_Entry_Area", F::ResRef("study".into())));
    ifo.root.add_field(GffField::new(
        "Mod_OnModLoad",
        F::ResRef("module_load".into()),
    ));
    let mut git = GffFile::new_file("GIT ", "study.git");
    let mut store = GffStruct::new();
    store.add_field(GffField::new("ResRef", F::ResRef("shop".into())));
    git.root
        .add_field(GffField::new("StoreList", F::List(vec![store])));
    git.root.add_field(GffField::new(
        "WaypointList",
        F::List(vec![GffStruct::new()]),
    ));
    let mut capsule = ErfFile::create("study.mod", ArchiveKind::Mod);
    for (name, ext, file) in [
        ("module", "ifo", ifo),
        ("study", "git", git),
        ("study", "are", GffFile::new_file("ARE ", "study.are")),
    ] {
        capsule
            .upsert_resource(Resource {
                resref: name.into(),
                res_type: extension_to_res_type(ext),
                reserved_erf: 0,
                reserved_rim: 0,
                data: file.to_bytes().unwrap(),
            })
            .unwrap();
    }
    std::fs::write(&archive, capsule.to_bytes().unwrap()).unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args([
            "module-check",
            "--blueprints",
            "--scripts",
            "--no-cache",
            "-i",
        ])
        .arg(&archive)
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(5));
    let report: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(report["blueprints"][0]["resource"], "shop.utm");
    assert_eq!(report["blueprints"][0]["problem"], "missing blueprint");

    capsule
        .upsert_resource(Resource {
            resref: "shop".into(),
            res_type: extension_to_res_type("utm"),
            reserved_erf: 0,
            reserved_rim: 0,
            data: GffFile::new_file("UTM ", "shop.utm").to_bytes().unwrap(),
        })
        .unwrap();
    assert_eq!(report["scripts"][0]["field"], "Mod_OnModLoad");
    assert_eq!(report["scripts"][0]["problem"], "missing compiled script");
    capsule
        .upsert_resource(Resource {
            resref: "module_load".into(),
            res_type: extension_to_res_type("ncs"),
            reserved_erf: 0,
            reserved_rim: 0,
            data: b"NCS V1.0B\0\0\0\x0f\x20\0".to_vec(),
        })
        .unwrap();
    let original = capsule.to_bytes().unwrap();
    std::fs::write(&archive, &original).unwrap();
    let replies = session(
        &archive,
        &[
            call(
                1,
                "kq_module_check",
                json!({"blueprints": true, "scripts": true}),
            ),
            call(2, "kq_module_check", json!({})),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let rows = &replies[0]["result"]["structuredContent"]["blueprints"];
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["resource"], "shop.utm");
    assert_eq!(rows[0]["list"], "StoreList");
    assert_eq!(rows[0]["problem"], Value::Null);
    assert!(replies[1]["result"]["structuredContent"]
        .get("blueprints")
        .is_none());
    let valid = &replies[0]["result"]["structuredContent"];
    assert_eq!(valid["scripts"][0]["script"], "module_load.ncs");
    assert_eq!(valid["scripts"][0]["problem"], Value::Null);
    assert!(replies[1]["result"]["structuredContent"]
        .get("scripts")
        .is_none());
    assert_eq!(std::fs::read(&archive).unwrap(), original);
}

#[test]
fn module_dialogue_check_follows_inline_conversations_and_scripts() {
    use odyssey_formats::erf::{extension_to_res_type, ArchiveKind, ErfFile, Resource};
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("study.mod");
    let mut ifo = GffFile::new_file("IFO ", "module.ifo");
    ifo.root
        .add_field(GffField::new("Mod_Entry_Area", F::ResRef("study".into())));
    let areas = ["study", "annex"].map(|name| {
        let mut area = GffStruct::new();
        area.add_field(GffField::new("Area_Name", F::ResRef(name.into())));
        area
    });
    ifo.root
        .add_field(GffField::new("Mod_Area_list", F::List(areas.into())));
    let mut git = GffFile::new_file("GIT ", "study.git");
    let placements = ["fixture", ""].map(|name| {
        let mut row = GffStruct::new();
        row.add_field(GffField::new(
            "TemplateResRef",
            F::ResRef("blueprint".into()),
        ));
        row.add_field(GffField::new("Conversation", F::ResRef(name.into())));
        row
    });
    git.root
        .add_field(GffField::new("Creature List", F::List(placements.into())));
    let mut camera = GffStruct::new();
    camera.type_id = 14;
    camera.add_field(GffField::new("CameraID", F::Int(208)));
    git.root
        .add_field(GffField::new("CameraList", F::List(vec![camera])));
    let mut annex = GffFile::new_file("GIT ", "annex.git");
    let mut door = GffStruct::new();
    door.add_field(GffField::new(
        "TemplateResRef",
        F::ResRef("annex_door".into()),
    ));
    annex
        .root
        .add_field(GffField::new("Door List", F::List(vec![door])));
    let mut door = GffFile::new_file("UTD ", "annex_door.utd");
    door.root
        .add_field(GffField::new("Conversation", F::ResRef("fixture".into())));
    let mut blueprint = GffFile::new_file("UTC ", "blueprint.utc");
    blueprint
        .root
        .add_field(GffField::new("Conversation", F::ResRef("ignored".into())));
    let mut dlg = GffFile::new_file("DLG ", "fixture.dlg");
    dlg.root
        .add_field(GffField::new("EndConversation", F::ResRef("finish".into())));
    let mut entry = GffStruct::new();
    entry.add_field(GffField::new("CameraAngle", F::Dword(6)));
    entry.add_field(GffField::new("CameraID", F::Int(208)));
    dlg.root
        .add_field(GffField::new("EntryList", F::List(vec![entry])));
    let mut capsule = ErfFile::create("study.mod", ArchiveKind::Mod);
    for (name, extension, file) in [
        ("module", "ifo", ifo),
        ("study", "git", git),
        ("study", "are", GffFile::new_file("ARE ", "study.are")),
        ("annex", "git", annex),
        ("annex", "are", GffFile::new_file("ARE ", "annex.are")),
        ("annex_door", "utd", door),
        ("blueprint", "utc", blueprint),
        ("fixture", "dlg", dlg),
    ] {
        capsule
            .upsert_resource(Resource {
                resref: name.into(),
                res_type: extension_to_res_type(extension),
                reserved_erf: 0,
                reserved_rim: 0,
                data: file.to_bytes().unwrap(),
            })
            .unwrap();
    }
    let original = capsule.to_bytes().unwrap();
    std::fs::write(&path, &original).unwrap();

    let replies = session(
        &path,
        &[
            call(1, "kq_module_check", json!({"dialogues": true})),
            call(
                2,
                "kq_module_check",
                json!({"dialogues": true, "scripts": true}),
            ),
            call(
                3,
                "kq_module_check",
                json!({"dialogues": true, "dialogue_cameras": true}),
            ),
            call(
                4,
                "kq_module_check",
                json!({"all_areas": true, "dialogues": true, "dialogue_cameras": true}),
            ),
            call(5, "kq_module_check", json!({"dialogue_cameras": true})),
        ],
    );
    let scope = &replies[0]["result"]["structuredContent"];
    assert_eq!(scope["valid"], true);
    let dialogues = scope["dialogues"].as_array().unwrap();
    assert_eq!(dialogues.len(), 1);
    assert_eq!(dialogues[0]["dialogue"], "fixture.dlg");
    assert_eq!(dialogues[0]["index"], 0);
    assert!(dialogues[0].get("static_cameras").is_none());
    assert!(dialogues[0]["owner"]
        .as_str()
        .unwrap()
        .ends_with("study.git"));
    let scripts = &replies[1]["result"]["structuredContent"];
    assert_eq!(scripts["valid"], false);
    assert_eq!(scripts["scripts"][0]["script"], "finish.ncs");
    assert_eq!(scripts["scripts"][0]["problem"], "missing compiled script");
    let entry = &replies[2]["result"]["structuredContent"];
    assert_eq!(entry["valid"], true);
    assert_eq!(
        entry["dialogues"][0]["static_cameras"]["references"][0]["status"],
        "found"
    );
    let module = &replies[3]["result"]["structuredContent"];
    assert_eq!(module["valid"], false);
    let rows = module["dialogues"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let annex = rows.iter().find(|row| row["area"] == "annex").unwrap();
    assert!(annex["owner"].as_str().unwrap().ends_with("annex_door.utd"));
    assert_eq!(
        annex["static_cameras"]["references"][0],
        json!({"entry":0,"camera_id":208,"status":"missing"})
    );
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn mcp_init_game_previews_and_creates_original_menu_assets() {
    let dir = tempfile::tempdir().unwrap();
    for (game, layout) in [
        ("k1", "override/mainmenu16x12.gui"),
        ("k2", "override/mainmenu8x6_p.gui"),
    ] {
        let root = dir.path().join(game);
        let preview = session(
            dir.path(),
            &[call(
                1,
                "kq_init_game",
                json!({"game": game, "output": root, "menu": true, "dry_run": true}),
            )],
        );
        let preview = &preview[0]["result"];
        assert_eq!(preview["isError"], false, "{preview}");
        assert!(!root.exists());
        let files = preview["structuredContent"]["files"].as_array().unwrap();
        assert!(files.contains(&json!(layout)));
        assert!(files.contains(&json!("override/dialogfont16x16.tga")));
        assert!(files.contains(&json!("override/dialogfont16x16.txi")));
        assert!(files.contains(&json!("override/study_sky.tga")));
        assert!(files.contains(&json!("streamsounds/study_click.wav")));

        let creation = session(
            dir.path(),
            &[call(
                2,
                "kq_init_game",
                json!({"game": game, "output": root, "menu": true}),
            )],
        );
        let creation = &creation[0]["result"];
        assert_eq!(creation["isError"], false, "{creation}");
        assert_eq!(creation["structuredContent"]["files"], json!(files));
        assert!(root.join(layout).is_file());
        assert!(root.join("override/study_sky.tga").is_file());
    }
}

#[test]
fn mcp_init_game_reports_retail_layout_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let layout = dir.path().join("layout.json");
    std::fs::write(
        &layout,
        r#"{"game":"k2","files":["streamvoice/example.wav","swkotor2.exe"]}"#,
    )
    .unwrap();
    let root = dir.path().join("game");
    let replies = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k2", "output": root, "layout": layout}),
        )],
    );
    let result = &replies[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let report = &result["structuredContent"]["retail_layout"];
    assert_eq!(
        report["generated_files"],
        json!(["streamvoice/example.wav"])
    );
    assert_eq!(report["unsupported_files"], json!(["swkotor2.exe"]));
    assert!(root.join("streamvoice/example.wav").is_file());
    assert!(!root.join("swkotor2.exe").exists());
}

#[test]
fn install_layout_round_trips_standalone_camera_models() {
    for game in ["k1", "k2"] {
        let dir = tempfile::tempdir().unwrap();
        let layout = dir.path().join("camera-layout.json");
        let root = dir.path().join("source");
        let output = dir.path().join("camera-export.json");
        let regenerated = dir.path().join("regenerated");
        let path = "override/SampleCamera.mdl";
        let clips = json!(["Arrival", "Departure"]);
        std::fs::write(
            &layout,
            serde_json::to_vec(&json!({
                "game": game,
                "files": [path],
                "loose_camera_models": {(path): clips}
            }))
            .unwrap(),
        )
        .unwrap();
        let built = session(
            dir.path(),
            &[call(
                1,
                "kq_init_game",
                json!({"game":game,"output":root,"layout":layout}),
            )],
        );
        assert_eq!(built[0]["result"]["isError"], false, "{built:?}");
        let bytes = std::fs::read(root.join(path)).unwrap();
        assert_eq!(&bytes[8..12], &[0, 0, 0, 0], "MDX byte count");
        assert!(!root.join("override/SampleCamera.mdx").exists());

        let exported = session(
            &root,
            &[call(
                2,
                "kq_install_layout",
                json!({"output":output,"camera_model_shapes":true}),
            )],
        );
        assert_eq!(exported[0]["result"]["isError"], false, "{exported:?}");
        let exported = std::fs::read(&output).unwrap();
        let projected: Value = serde_json::from_slice(&exported).unwrap();
        assert_eq!(projected["loose_camera_models"][path], clips);
        let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["--no-cache", "-i"])
            .arg(&root)
            .args(["install-layout", "--camera-model-shapes"])
            .output()
            .unwrap();
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        assert_eq!(cli.stdout, exported);
        let rebuilt = session(
            dir.path(),
            &[call(
                3,
                "kq_init_game",
                json!({"game":game,"output":regenerated,"layout":output}),
            )],
        );
        assert_eq!(rebuilt[0]["result"]["isError"], false, "{rebuilt:?}");
        assert_eq!(std::fs::read(regenerated.join(path)).unwrap(), bytes);
        assert!(!regenerated.join("override/SampleCamera.mdx").exists());

        let bad = dir.path().join("conflict.json");
        let rejected = dir.path().join("rejected");
        std::fs::write(
            &bad,
            serde_json::to_vec(&json!({
                "game": game,
                "files": [path, "override/SampleCamera.mdx"],
                "loose_camera_models": {(path): clips}
            }))
            .unwrap(),
        )
        .unwrap();
        let result = session(
            dir.path(),
            &[call(
                4,
                "kq_init_game",
                json!({"game":game,"output":rejected,"layout":bad}),
            )],
        );
        assert_eq!(result[0]["result"]["isError"], true, "{result:?}");
        assert!(!rejected.exists());
    }
}

#[test]
fn install_layout_exports_room_names_for_fresh_generation() {
    let dir = tempfile::tempdir().unwrap();
    let layout = dir.path().join("layout.json");
    let root = dir.path().join("source");
    let exported = dir.path().join("room-shapes.json");
    let regenerated = dir.path().join("regenerated");
    let source = json!({
        "game":"k2",
        "files":["data/layouts.bif","modules/inventory.rim"],
        "bif_members":{"data/layouts.bif":["relay.lyt","relay.vis","room_a.mdl","room_a.mdx"]},
        "bif_room_layouts":{"relay":["room_a","****","room_a"]},
        "bif_visibility_rooms":{"relay":["room_b"]},
        "bif_missing_room_resources":["room_a.wok"],
        "capsule_members":{"modules/inventory.rim":["relay.are","relay.lyt","relay.vis"]},
        "capsule_room_layouts":{"modules/inventory.rim":{"relay.lyt":["room_b","****","room_b"]}},
        "capsule_visibility_rooms":{"modules/inventory.rim":{"relay.vis":["room_c"]}},
        "capsule_area_rooms":{"modules/inventory.rim":{"relay.are":["room_b","room_a"]}}
    });
    std::fs::write(&layout, serde_json::to_vec(&source).unwrap()).unwrap();
    let creation = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game":"k2","output":root,"layout":layout}),
        )],
    );
    assert_eq!(creation[0]["result"]["isError"], false, "{creation:?}");
    let preview = session(
        &root,
        &[call(
            2,
            "kq_install_layout",
            json!({"output":exported,"room_shapes":true,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert_eq!(preview[0]["result"]["structuredContent"]["room_shapes"], 5);
    assert!(!exported.exists());

    let export = session(
        &root,
        &[call(
            3,
            "kq_install_layout",
            json!({"output":exported,"room_shapes":true}),
        )],
    );
    assert_eq!(export[0]["result"]["isError"], false, "{export:?}");
    let bytes = std::fs::read(&exported).unwrap();
    let projected: Value = serde_json::from_slice(&bytes).unwrap();
    for field in [
        "bif_room_layouts",
        "bif_visibility_rooms",
        "bif_missing_room_resources",
        "capsule_area_rooms",
        "capsule_room_layouts",
        "capsule_visibility_rooms",
    ] {
        assert_eq!(projected[field], source[field], "{field}");
    }
    let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["--no-cache", "-i"])
        .arg(&root)
        .args(["install-layout", "--room-shapes"])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    assert_eq!(cli.stdout, bytes);

    let replay = session(
        dir.path(),
        &[call(
            4,
            "kq_init_game",
            json!({"game":"k2","output":regenerated,"layout":exported}),
        )],
    );
    assert_eq!(replay[0]["result"]["isError"], false, "{replay:?}");
    for path in ["data/layouts.bif", "modules/inventory.rim"] {
        assert_eq!(
            std::fs::read(regenerated.join(path)).unwrap(),
            std::fs::read(root.join(path)).unwrap(),
            "{path}"
        );
    }
}

#[test]
fn install_layout_includes_unindexed_paths_only_when_requested() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("fixture");
    let output = dir.path().join("layout.json");
    let result = session(
        dir.path(),
        &[call(1, "kq_init_game", json!({"game":"k1","output":root}))],
    );
    assert_eq!(result[0]["result"]["isError"], false, "{result:?}");
    std::fs::create_dir(root.join("runtime")).unwrap();
    std::fs::write(root.join("runtime/Example.dll"), b"original marker").unwrap();

    let result = session(
        &root,
        &[call(
            2,
            "kq_install_layout",
            json!({"output":output,"all_files":true}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false, "{result:?}");
    let bytes = std::fs::read(&output).unwrap();
    let layout: Value = serde_json::from_slice(&bytes).unwrap();
    let filename = json!("runtime/Example.dll");
    assert!(layout["files"].as_array().unwrap().contains(&filename));

    let cli = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["--no-cache", "-i"])
            .arg(&root)
            .arg("install-layout")
            .args(flags)
            .output()
            .unwrap()
    };
    let complete = cli(&["--all-files"]);
    assert!(complete.status.success(), "{:?}", complete.stderr);
    assert_eq!(complete.stdout, bytes);
    let indexed = cli(&[]);
    assert!(indexed.status.success(), "{:?}", indexed.stderr);
    let layout: Value = serde_json::from_slice(&indexed.stdout).unwrap();
    assert!(!layout["files"].as_array().unwrap().contains(&filename));

    let output_root = dir.path().join("generated");
    let result = session(
        dir.path(),
        &[call(
            3,
            "kq_init_game",
            json!({"game":"k1","output":output_root,"layout":output}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false, "{result:?}");
    assert!(
        result[0]["result"]["structuredContent"]["retail_layout"]["unsupported_files"]
            .as_array()
            .unwrap()
            .contains(&filename)
    );
    assert!(!output_root.join("runtime/Example.dll").exists());
}

#[test]
fn install_layout_preserves_talk_table_count_without_source_text() {
    let dir = tempfile::tempdir().unwrap();
    let layout = dir.path().join("source-layout.json");
    let root = dir.path().join("source");
    let exported = dir.path().join("talk-table.json");
    let regenerated = dir.path().join("regenerated");
    std::fs::write(
        &layout,
        r#"{"game":"k1","files":["dialog.tlk"],"dialog_tlk":
            {"entry_count":12,"entries":[{"strref":11,"text":"Original source-only caption"}]}}"#,
    )
    .unwrap();
    let creation = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game":"k1","output":root,"layout":layout}),
        )],
    );
    assert_eq!(creation[0]["result"]["isError"], false, "{creation:?}");
    let preview = session(
        &root,
        &[call(
            2,
            "kq_install_layout",
            json!({"output":exported,"talk_table_shape":true,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert_eq!(
        preview[0]["result"]["structuredContent"]["talk_table_entries"],
        12
    );
    assert!(!exported.exists());

    let export = session(
        &root,
        &[call(
            3,
            "kq_install_layout",
            json!({"output":exported,"talk_table_shape":true}),
        )],
    );
    assert_eq!(export[0]["result"]["isError"], false, "{export:?}");
    let bytes = std::fs::read(&exported).unwrap();
    let projected: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(projected["dialog_tlk"], json!({"entry_count":12}));
    assert!(!String::from_utf8_lossy(&bytes).contains("Original source-only caption"));
    let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["--no-cache", "-i"])
        .arg(&root)
        .args(["install-layout", "--talk-table-shape"])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{:?}", cli.stderr);
    assert_eq!(cli.stdout, bytes);

    let replay = session(
        dir.path(),
        &[call(
            4,
            "kq_init_game",
            json!({"game":"k1","output":regenerated,"layout":exported}),
        )],
    );
    assert_eq!(replay[0]["result"]["isError"], false, "{replay:?}");
    let pure =
        odyssey_formats::tlk::TlkFile::load(regenerated.join("dialog.tlk").to_str().unwrap())
            .unwrap();
    assert_eq!(pure.count(), 12);
    assert_eq!(pure.entry(0).unwrap().text, "Sky Study");
    assert_eq!(pure.entry(11).unwrap().flags, 0);
    assert!(pure.entry(11).unwrap().text.is_empty());
}

#[test]
fn install_layout_round_trips_indexed_names_and_physical_copies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("source");
    let layout = dir.path().join("input.json");
    std::fs::write(
        &layout,
        r#"{"game":"k2","files":["data/items.bif","modules/inventory.rim","patch.erf","lips/empty.mod","rims/empty.rim"],
          "bif_members":{"data/items.bif":["inventory.uti"]},
          "capsule_members":{"modules/inventory.rim":["inventory.uti","inventorycopy.uti","fixture.mdx"],
                             "patch.erf":["Fixture.mdl","Voice.lip","voice.wav"]}}"#,
    )
    .unwrap();
    let creation = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k2", "output": root, "layout": layout}),
        )],
    );
    assert_eq!(creation[0]["result"]["isError"], false, "{creation:?}");

    // Stock ERFs can contain embedded spaces even when the authoring API
    // normalizes them. Supply an independent native RIM directory name.
    let rim = root.join("modules/inventory.rim");
    let mut original = std::fs::read(&rim).unwrap();
    let mut old_name = [0; 16];
    old_name[..13].copy_from_slice(b"inventorycopy");
    let at = original
        .windows(16)
        .position(|key| key == old_name)
        .unwrap();
    original[at..at + 14].copy_from_slice(b"inventory copy");
    std::fs::write(rim, original).unwrap();

    let exported = dir.path().join("projected.json");
    let preview = session(
        &root,
        &[call(
            2,
            "kq_install_layout",
            json!({"output": exported, "dry_run": true}),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert!(!exported.exists());
    let export = session(
        &root,
        &[call(3, "kq_install_layout", json!({"output": exported}))],
    );
    assert_eq!(export[0]["result"]["isError"], false, "{export:?}");
    let bytes = std::fs::read(&exported).unwrap();
    let projected: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(projected["game"], "k2");
    assert_eq!(
        projected["bif_members"]["data/items.bif"],
        json!(["inventory.uti"])
    );
    assert_eq!(
        projected["capsule_members"]["modules/inventory.rim"],
        json!(["fixture.mdx", "inventory copy.uti", "inventory.uti"])
    );
    assert_eq!(
        projected["capsule_members"]["patch.erf"],
        json!(["Fixture.mdl", "Voice.lip", "voice.wav"])
    );
    for empty in ["lips/empty.mod", "rims/empty.rim"] {
        assert_eq!(projected["capsule_members"][empty], json!([]));
    }
    let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["--no-cache", "-i"])
        .arg(&root)
        .arg("install-layout")
        .output()
        .unwrap();
    assert!(cli.status.success(), "{:?}", cli.stderr);
    assert_eq!(cli.stdout, bytes);

    let regenerated = dir.path().join("regenerated");
    let replay = session(
        dir.path(),
        &[call(
            4,
            "kq_init_game",
            json!({"game": "k2", "output": regenerated, "layout": exported}),
        )],
    );
    assert_eq!(replay[0]["result"]["isError"], false, "{replay:?}");
    assert_eq!(
        replay[0]["result"]["structuredContent"]["retail_layout"]["generated_members"]
            ["modules/inventory.rim"],
        json!(["fixture.mdx", "inventory copy.uti", "inventory.uti"])
    );
    assert_eq!(
        std::fs::read(regenerated.join("patch.erf")).unwrap(),
        std::fs::read(root.join("patch.erf")).unwrap()
    );
    for empty in ["lips/empty.mod", "rims/empty.rim"] {
        assert_eq!(
            std::fs::read(regenerated.join(empty)).unwrap(),
            std::fs::read(root.join(empty)).unwrap()
        );
    }
    let replay_member = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["--no-cache", "-i"])
        .arg(&regenerated)
        .args(["cat", "inventory copy.uti", "--from", "inventory.rim"])
        .output()
        .unwrap();
    assert!(
        replay_member.status.success(),
        "{}",
        String::from_utf8_lossy(&replay_member.stderr)
    );
    let document: Value = serde_json::from_slice(&replay_member.stdout).unwrap();
    assert_eq!(document["name"], "inventory copy.uti");
    assert!(regenerated.join("modules/inventory.rim").is_file());
    assert!(regenerated.join("data/items.bif").is_file());
    assert_eq!(
        std::fs::read(regenerated.join("modules/study.mod")).unwrap(),
        std::fs::read(root.join("modules/study.mod")).unwrap()
    );
}

#[test]
fn walkmesh_build_supports_object_outputs_and_preview() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("hooks.json");
    let dwk = dir.path().join("hinge0.dwk");
    let pwk = dir.path().join("stand.pwk");
    std::fs::write(
        &source,
        r#"{"vertices":[],"triangles":[],"relative_hooks":[[-1,0,0],[1,0,0]]}"#,
    )
    .unwrap();
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_walkmesh_build",
                json!({"file": source, "output": pwk, "dry_run": true}),
            ),
            call(
                2,
                "kq_walkmesh_build",
                json!({"file": source, "output": dwk}),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(!pwk.exists());
    let bytes = std::fs::read(&dwk).unwrap();
    let exported = session(
        dir.path(),
        &[call(
            3,
            "kq_cat",
            json!({"resref":"hinge0.dwk","from":dwk,"format":"walkmesh-source"}),
        )],
    );
    let result = &exported[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["relative_hooks"],
        json!([[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]])
    );
    std::fs::write(&source, result["structuredContent"].to_string()).unwrap();
    assert_eq!(&bytes[..12], b"BWM V1.0\0\0\0\0");
    assert_eq!(bytes.len(), 136);
    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .current_dir(dir.path())
        .args(["walkmesh-build"])
        .arg(source)
        .arg("-o")
        .arg(&pwk)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(std::fs::read(pwk).unwrap(), bytes);
}

#[test]
fn sound_emitter_build_and_place_use_native_types() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("area.git");
    let installed = dir.path().join("placed.git");
    let uts = dir.path().join("study_tone.uts");
    let area = odyssey_formats::gff::GffFile::new_file("GIT ", "area.git");
    std::fs::write(&source, area.to_bytes().unwrap()).unwrap();
    let spec = json!({
        "resref": "study_tone", "tag": "study_tone", "sounds": ["tone_a", "tone_b"],
        "active": true, "volume": 107, "priority": 5, "interval_ms": 1500,
        "distance": {"min": 0.5, "max": 20}
    });
    let sound = json!({"template": "study_tone", "position": [2, -3, 0]});
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_sound_build",
                json!({"blueprint": spec, "output": uts}),
            ),
            call(
                2,
                "kq_sound_add",
                json!({"target": source, "sound": sound, "output": installed, "dry_run": true}),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(!installed.exists());
    let replies = session(
        dir.path(),
        &[call(
            3,
            "kq_sound_add",
            json!({"target": source, "sound": sound, "output": installed}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    use odyssey_formats::gff::{FieldValue as F, GffFile};
    let blueprint = GffFile::parse(&std::fs::read(uts).unwrap(), "sound.uts").unwrap();
    assert_eq!(blueprint.type_name().trim(), "UTS");
    assert_eq!(
        blueprint.root.field("Interval").unwrap().value,
        F::Dword(1500)
    );
    let F::List(sounds) = &blueprint.root.field("Sounds").unwrap().value else {
        panic!("missing audio list");
    };
    assert_eq!(
        sounds[1].field("Sound").unwrap().value,
        F::ResRef("tone_b".into())
    );
    let git = GffFile::parse(&std::fs::read(installed).unwrap(), "placed.git").unwrap();
    let F::List(rows) = &git.root.field("SoundList").unwrap().value else {
        panic!("missing emitter list");
    };
    assert_eq!(rows[0].type_id, 6);
    assert_eq!(rows[0].field("YPosition").unwrap().value, F::Float(-3.0));
    assert_eq!(std::fs::read(source).unwrap(), area.to_bytes().unwrap());
}

#[test]
fn door_blueprint_matches_cli_and_respects_preview() {
    let dir = tempfile::tempdir().unwrap();
    let preview = dir.path().join("preview.utd");
    let mcp_output = dir.path().join("mcp.utd");
    let cli_output = dir.path().join("cli.utd");
    let blueprint = json!({
        "resref": "study_gate", "tag": "StudyGate", "name": "Study gate",
        "generic_type": 7, "lock_dc": 23, "on_open": "study_open"
    });
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_door_build",
                json!({
                    "blueprint": blueprint, "output": preview, "dry_run": true
                }),
            ),
            call(
                2,
                "kq_door_build",
                json!({
                    "blueprint": blueprint, "output": mcp_output
                }),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(!preview.exists());
    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .current_dir(dir.path())
        .arg("door-build")
        .arg(blueprint.to_string())
        .arg("-o")
        .arg(&cli_output)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    let mcp_bytes = std::fs::read(mcp_output).unwrap();
    assert_eq!(mcp_bytes, std::fs::read(cli_output).unwrap());
    let gff = odyssey_formats::gff::GffFile::parse(&mcp_bytes, "study_gate.utd").unwrap();
    use odyssey_formats::gff::FieldValue as F;
    assert_eq!(gff.type_name().trim(), "UTD");
    for (field, expected) in [
        ("GenericType", F::Byte(7)),
        ("Locked", F::Byte(1)),
        ("OpenLockDC", F::Byte(23)),
        ("OnOpen", F::ResRef("study_open".into())),
    ] {
        assert_eq!(gff.root.field(field).unwrap().value, expected);
    }
}

#[test]
fn placeable_blueprint_build_preserves_native_use_script() {
    let dir = tempfile::tempdir().unwrap();
    let preview = dir.path().join("preview.utp");
    let output = dir.path().join("beacon.utp");
    let blueprint = json!({
        "resref": "beacon", "tag": "beacon", "name": "Beacon", "appearance": 7,
        "static_object": false, "usable": true, "on_used": "beacon_use"
    });
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_placeable_build",
                json!({
                    "blueprint": blueprint, "output": preview, "dry_run": true
                }),
            ),
            call(
                2,
                "kq_placeable_build",
                json!({"blueprint": blueprint, "output": output}),
            ),
            call(3, "kq_export", json!({"target": output})),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(!preview.exists());
    assert!(std::fs::read(&output).unwrap().starts_with(b"UTP V3.2"));
    let text = replies[2]["result"]["content"][0]["text"].as_str().unwrap();
    let typed: Value = serde_json::from_str(text).unwrap();
    let fields = typed["fields"].as_array().unwrap();
    let field = |name: &str| fields.iter().find(|value| value["label"] == name).unwrap();
    assert_eq!(field("OnUsed")["type"], "ResRef");
    assert_eq!(field("OnUsed")["value"], "beacon_use");
    assert_eq!(field("Useable")["value"], 1);
    assert_eq!(field("Appearance")["value"], 7);
}

#[test]
fn item_blueprint_and_placeable_inventory_use_native_fields() {
    use odyssey_formats::gff::{FieldValue as F, GffFile};

    let temp = tempfile::tempdir().unwrap();
    let item = temp.path().join("token.uti");
    let preview = temp.path().join("preview.uti");
    let placeable = temp.path().join("cache.utp");
    let item_blueprint = json!({
        "resref":"TOKEN", "tag":"token", "name":"Study token", "base_item":0,
        "stack_size":3,
        "properties":[{
            "property_name":4, "subtype":1, "cost_table":2, "cost_value":300,
            "param1":255, "param1_value":0
        }]
    });
    let placeable_blueprint = json!({
        "resref":"cache", "tag":"cache", "name":"Study cache", "appearance":0,
        "static_object":false, "usable":true, "inventory":["TOKEN","token"]
    });
    let replies = session(
        temp.path(),
        &[
            call(
                1,
                "kq_item_build",
                json!({"blueprint":item_blueprint,"output":preview,"dry_run":true}),
            ),
            call(
                2,
                "kq_item_build",
                json!({"blueprint":item_blueprint,"output":item}),
            ),
            call(
                3,
                "kq_placeable_build",
                json!({"blueprint":placeable_blueprint,"output":placeable}),
            ),
        ],
    );
    assert!(
        replies
            .iter()
            .all(|reply| reply["result"]["isError"] == false),
        "{replies:?}"
    );
    assert!(!preview.exists());
    let uti = GffFile::parse(&std::fs::read(item).unwrap(), "token.uti").unwrap();
    assert_eq!(uti.type_name().trim(), "UTI");
    assert!(matches!(
        uti.root.field("BaseItem").unwrap().value,
        F::Int(0)
    ));
    assert!(matches!(
        uti.root.field("StackSize").unwrap().value,
        F::Word(3)
    ));
    let F::List(properties) = &uti.root.field("PropertiesList").unwrap().value else {
        panic!("expected item properties");
    };
    assert!(matches!(
        properties[0].field("CostValue").unwrap().value,
        F::Word(300)
    ));
    assert!(matches!(
        properties[0].field("ChanceAppear").unwrap().value,
        F::Byte(100)
    ));

    let utp = GffFile::parse(&std::fs::read(placeable).unwrap(), "cache.utp").unwrap();
    assert!(matches!(
        utp.root.field("HasInventory").unwrap().value,
        F::Byte(1)
    ));
    let F::List(items) = &utp.root.field("ItemList").unwrap().value else {
        panic!("expected native inventory");
    };
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| matches!(
        &item.field("InventoryRes").unwrap().value,
        F::ResRef(name) if name == "token"
    )));
}

#[test]
fn faction_write_updates_only_one_directed_pair_in_a_save_capsule() {
    use odyssey_formats::erf::{extension_to_res_type, ArchiveKind, ErfFile, Resource};
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("SAVEGAME.sav");
    let output = dir.path().join("edited.sav");
    let mut fac = GffFile::new_file("FAC ", "repute.fac");
    let factions = ["Player", "First", "Second"]
        .into_iter()
        .map(|name| {
            let mut row = GffStruct::new();
            row.add_field(GffField::new("FactionName", F::ExoString(name.into())));
            row
        })
        .collect();
    fac.root
        .add_field(GffField::new("FactionList", F::List(factions)));
    let rows = [(1, 2, 10), (2, 1, 90), (1, 2, 20)]
        .into_iter()
        .map(|(observer, subject, value)| {
            let mut row = GffStruct::new();
            for (key, value) in [
                ("FactionID1", observer),
                ("FactionID2", subject),
                ("FactionRep", value),
            ] {
                row.add_field(GffField::new(key, F::Dword(value)));
            }
            row
        })
        .collect();
    fac.root.add_field(GffField::new("RepList", F::List(rows)));

    let mut capsule = ErfFile::create("SAVEGAME.sav", ArchiveKind::Mod);
    for (name, ext, data) in [
        ("repute", "fac", fac.to_bytes().unwrap()),
        ("tile copy", "nss", vec![1, 2, 3]),
        ("tilecopy", "nss", vec![4, 5, 6]),
    ] {
        capsule
            .upsert_exact_resource(Resource {
                resref: name.into(),
                res_type: extension_to_res_type(ext),
                reserved_erf: 0,
                reserved_rim: 0,
                data,
            })
            .unwrap();
    }
    let original = capsule.to_bytes().unwrap();
    std::fs::write(&save, &original).unwrap();

    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_faction_set_reputation",
            json!({"target":dir.path(),"observer":"first","subject":"SECOND","value":73,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    let result = session(
        dir.path(),
        &[
            call(
                2,
                "kq_faction_set_reputation",
                json!({"target":dir.path(),"observer":"first","subject":"SECOND","value":73,"output":output}),
            ),
            call(3, "kq_faction_show", json!({"target":output})),
            call(
                4,
                "kq_faction_set_reputation",
                json!({"target":save,"observer":"First","subject":"Player","value":10,"in_place":true}),
            ),
        ],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    let table = &result[1]["result"]["structuredContent"];
    assert_eq!(table["factions"][1]["global_effect"], true);
    assert_eq!(
        table["reputations"],
        json!([
            {"observer":1,"subject":2,"value":10},
            {"observer":2,"subject":1,"value":90},
            {"observer":1,"subject":2,"value":73}
        ])
    );
    assert_eq!(result[2]["result"]["isError"], true);
    assert_eq!(std::fs::read(save).unwrap(), original);

    let edited =
        ErfFile::parse_preserving_names(&std::fs::read(output).unwrap(), "edited.sav").unwrap();
    assert_eq!(edited.kind, ArchiveKind::Mod);
    let neighbors: Vec<_> = edited
        .resources()
        .iter()
        .filter(|resource| resource.res_type == extension_to_res_type("nss"))
        .map(|resource| (resource.resref.as_str(), resource.data.as_slice()))
        .collect();
    assert_eq!(
        neighbors,
        vec![("tile copy", &[1, 2, 3][..]), ("tilecopy", &[4, 5, 6][..])]
    );
}

#[test]
fn area_lighting_set_validates_fog_and_preserves_unrelated_fields() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile};

    let dir = tempfile::tempdir().unwrap();
    let area = dir.path().join("atrium.are");
    let output = dir.path().join("edited.are");
    let mut file = GffFile::new_file("ARE ", "atrium.are");
    file.root.add_field(GffField::new("MoonFogOn", F::Byte(1)));
    file.root
        .add_field(GffField::new("SunDiffuseColor", F::Dword(0x33_22_11)));
    let original = file.to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();

    let lighting = json!({
        "sun_ambient":[12,34,56], "sun_shadows":false, "shadow_opacity":0,
        "sun_fog":{"enabled":true,"near":2.5,"far":16.0,"color":[7,23,41]}
    });
    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_area_lighting_set",
            json!({"target":area,"lighting":lighting,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let applied = session(
        dir.path(),
        &[call(
            2,
            "kq_area_lighting_set",
            json!({"target":area,"lighting":lighting,"output":output}),
        )],
    );
    assert_eq!(applied[0]["result"]["isError"], false);
    assert_eq!(std::fs::read(&area).unwrap(), original);
    let bytes = std::fs::read(&output).unwrap();
    let edited = GffFile::parse(&bytes, "edited.are").unwrap();
    for (label, value) in [
        ("SunAmbientColor", F::Dword(0x38_22_0c)),
        ("SunDiffuseColor", F::Dword(0x33_22_11)),
        ("SunShadows", F::Byte(0)),
        ("ShadowOpacity", F::Byte(0)),
        ("SunFogOn", F::Byte(1)),
        ("SunFogNear", F::Float(2.5)),
        ("SunFogFar", F::Float(16.0)),
        ("SunFogColor", F::Dword(0x29_17_07)),
        ("MoonFogOn", F::Byte(1)),
    ] {
        assert_eq!(edited.root.field(label).unwrap().value, value);
    }

    let mut invalid = lighting;
    invalid["sun_fog"]["far"] = json!(1.0);
    let refused = session(
        dir.path(),
        &[call(
            3,
            "kq_area_lighting_set",
            json!({"target":area,"lighting":invalid,"output":output}),
        )],
    );
    assert_eq!(refused[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output).unwrap(), bytes);
}

#[test]
fn area_audio_set_preserves_placements_and_separate_night_values() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let area = dir.path().join("atrium.git");
    let output = dir.path().join("edited.git");
    let mut file = GffFile::new_file("GIT ", "atrium.git");
    let mut properties = GffStruct::new();
    properties.type_id = 123;
    properties.add_field(GffField::new("MusicDay", F::Int(3)));
    properties.add_field(GffField::new("Unknown", F::Byte(83)));
    file.root
        .add_field(GffField::new("AreaProperties", F::Struct(properties)));
    let placements = GffField::new("CameraList", F::List(vec![GffStruct::new()]));
    file.root.add_field(placements.clone());
    let original = file.to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();

    let audio = json!({"music_night":9,"ambient_night_volume":12,"ambient_night":5});
    let result = session(
        dir.path(),
        &[call(
            1,
            "kq_area_audio_set",
            json!({"target":area,"audio":audio,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(result[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let result = session(
        dir.path(),
        &[call(
            2,
            "kq_area_audio_set",
            json!({"target":area,"audio":audio,"output":output}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    assert_eq!(std::fs::read(area).unwrap(), original);
    let bytes = std::fs::read(output).unwrap();
    let edited = GffFile::parse(&bytes, "edited.git").unwrap();
    assert_eq!(edited.root.field("CameraList"), Some(&placements));
    let F::Struct(properties) = &edited.root.field("AreaProperties").unwrap().value else {
        panic!("expected GIT AreaProperties");
    };
    assert_eq!(properties.type_id, 123);
    for (label, value) in [
        ("MusicDay", F::Int(3)),
        ("MusicNight", F::Int(9)),
        ("AmbientSndNitVol", F::Int(12)),
        ("AmbientSndNight", F::Int(5)),
        ("Unknown", F::Byte(83)),
    ] {
        assert_eq!(properties.field(label).unwrap().value, value);
    }
}

#[test]
fn area_map_set_preserves_native_map_struct_and_rejects_collapsed_anchors() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let area = dir.path().join("study.are");
    let output = dir.path().join("calibrated.are");
    let mut file = GffFile::new_file("ARE ", "study.are");
    let mut map = GffStruct::new();
    map.type_id = 14;
    map.add_field(GffField::new("Fixture", F::Byte(87)));
    file.root.add_field(GffField::new("Map", F::Struct(map)));
    file.root
        .add_field(GffField::new("Tag", F::ExoString("study".into())));
    let original = file.to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();
    let mut calibration = json!({
        "north_axis":"negative_x","resolution_x":24,"zoom":2,
        "world_points":[[-5,-5],[5,5]],
        "map_points":{"units":"normalized","game":"k2","points":[[0.125,0.25],[0.875,0.75]]}
    });
    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_area_map_set",
            json!({"target":area,"calibration":calibration,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let result = session(
        dir.path(),
        &[call(
            2,
            "kq_area_map_set",
            json!({"target":area,"calibration":calibration,"output":output}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    assert_eq!(std::fs::read(&area).unwrap(), original);
    let encoded = std::fs::read(&output).unwrap();
    let edited = GffFile::parse(&encoded, "calibrated.are").unwrap();
    assert!(
        matches!(&edited.root.field("Tag").unwrap().value, F::ExoString(value) if value == "study")
    );
    let F::Struct(map) = &edited.root.field("Map").unwrap().value else {
        panic!("expected ARE Map");
    };
    assert_eq!(map.type_id, 14);
    assert!(matches!(map.field("Fixture").unwrap().value, F::Byte(87)));
    assert!(matches!(map.field("NorthAxis").unwrap().value, F::Int(3)));
    assert!(matches!(
        map.field("MapPt1X").unwrap().value,
        F::Float(0.125)
    ));

    calibration["map_points"]["points"] = json!([[0.5, 0.25], [0.50001, 0.75]]);
    let refused = session(
        dir.path(),
        &[call(
            3,
            "kq_area_map_set",
            json!({"target":area,"calibration":calibration,"output":output}),
        )],
    );
    assert_eq!(refused[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output).unwrap(), encoded);
}

#[test]
fn camera_add_previews_appends_and_refuses_duplicate_ids() {
    use odyssey_formats::gff::{FieldValue as F, GffFile};

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let area = dir.join("study.git");
    let output = dir.join("placed.git");
    let original = GffFile::new_file("GIT ", "study.git").to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();
    let camera = json!({
        "camera_id":7,"position":[1,2,3],"orientation":[0.25,0.5,0.75,-0.5],
        "field_of_view":55,"height":1.5,"pitch":84.5,"mic_range":16
    });
    let preview = session(
        &dir,
        &[call(
            1,
            "kq_camera_add",
            json!({
                "target":area,"camera":camera,"output":output,"dry_run":true
            }),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let placed = session(
        &dir,
        &[call(
            2,
            "kq_camera_add",
            json!({"target":area,"camera":camera,"output":output}),
        )],
    );
    assert_eq!(placed[0]["result"]["isError"], false);
    let encoded = std::fs::read(&output).unwrap();
    let gff = GffFile::parse(&encoded, "placed.git").unwrap();
    let F::List(cameras) = &gff.root.field("CameraList").unwrap().value else {
        panic!("expected a camera list");
    };
    assert_eq!(cameras.len(), 1);
    assert_eq!(cameras[0].type_id, 14);
    assert!(matches!(
        cameras[0].field("CameraID").unwrap().value,
        F::Int(7)
    ));
    assert!(matches!(
        cameras[0].field("Position").unwrap().value,
        F::Position([1.0, 2.0, 3.0])
    ));
    assert!(matches!(
        cameras[0].field("Orientation").unwrap().value,
        F::Orientation([0.25, 0.5, 0.75, -0.5])
    ));
    assert!(matches!(
        cameras[0].field("Pitch").unwrap().value,
        F::Float(84.5)
    ));
    assert!(matches!(
        cameras[0].field("MicRange").unwrap().value,
        F::Float(16.0)
    ));

    let duplicate = session(
        &dir,
        &[call(
            3,
            "kq_camera_add",
            json!({"target":output,"camera":camera,"output":output}),
        )],
    );
    assert_eq!(duplicate[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(&output).unwrap(), encoded);
    assert_eq!(std::fs::read(&area).unwrap(), original);
}

#[test]
fn waypoint_blueprint_copies_localized_fields_and_disabled_map_note() {
    use odyssey_formats::gff::{FieldValue as F, GffFile};

    let dir = tempfile::tempdir().unwrap();
    let template = dir.path().join("marker.utw");
    let area = dir.path().join("study.git");
    let output = dir.path().join("placed.git");
    let original = GffFile::new_file("GIT ", "study.git").to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();
    let spec = json!({"resref":"marker","tag":"template_tag","name":"Marker","map_note":{"strref":42},"map_note_enabled":false});
    let waypoint = json!({"tag":"placed","position":[4,-1.25,0],"bearing_degrees":90});
    let result = session(
        dir.path(),
        &[
            call(
                1,
                "kq_waypoint_build",
                json!({"blueprint":spec,"output":template}),
            ),
            call(
                2,
                "kq_waypoint_add",
                json!({"target":area,"waypoint":waypoint,"blueprint":template,"output":output,"dry_run":true}),
            ),
        ],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    assert_eq!(result[1]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let result = session(
        dir.path(),
        &[call(
            3,
            "kq_waypoint_add",
            json!({"target":area,"waypoint":waypoint,"blueprint":template,"output":output}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    assert_eq!(std::fs::read(area).unwrap(), original);

    let blueprint = GffFile::parse(&std::fs::read(template).unwrap(), "marker.utw").unwrap();
    let placed = GffFile::parse(&std::fs::read(output).unwrap(), "placed.git").unwrap();
    let F::List(waypoints) = &placed.root.field("WaypointList").unwrap().value else {
        panic!("expected native waypoint list");
    };
    let entry = &waypoints[0];
    assert_eq!(entry.type_id, 5);
    assert!(matches!(&entry.field("Tag").unwrap().value, F::ExoString(tag) if tag == "placed"));
    assert!(
        matches!(&entry.field("TemplateResRef").unwrap().value, F::ResRef(name) if name == "marker")
    );
    assert!(matches!(
        entry.field("HasMapNote").unwrap().value,
        F::Byte(1)
    ));
    assert!(matches!(
        entry.field("MapNoteEnabled").unwrap().value,
        F::Byte(0)
    ));
    for label in ["LocalizedName", "MapNote"] {
        let Some(F::ExoLocString(expected)) = blueprint.root.field(label).map(|field| &field.value)
        else {
            panic!("expected a localized string");
        };
        assert!(
            matches!(&entry.field(label).unwrap().value, F::ExoLocString(actual) if actual == expected)
        );
    }
}

#[test]
fn encounter_build_and_placement_preserve_native_coordinates_and_existing_lists() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile};

    let root = tempfile::tempdir().unwrap();
    let area = root.path().join("study.git");
    let ute = root.path().join("ambush.ute");
    let output = root.path().join("placed.git");
    let mut git = GffFile::new_file("GIT ", "study.git");
    git.root
        .add_field(GffField::new("Creature List", F::List(Vec::new())));
    let original = git.to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();
    let blueprint = json!({
        "resref":"ambush","tag":"ambush","faction":2,"difficulty_index":1,
        "recommended_creatures":1,"max_creatures":2,
        "creatures":[{"template":"keeper","appearance":0,"challenge_rating":1.5,"guaranteed_count":1}],
        "respawn":{"delay_seconds":30,"count":2}
    });
    let placement = json!({
        "template":"ambush","position":[2,1,0],"geometry":[[-1,-1,0],[1,-1,0],[1,2,0]],
        "spawn_points":[{"position":[3,-1.5,0],"orientation":0.75}]
    });
    let preview = session(
        root.path(),
        &[call(
            1,
            "kq_encounter_add",
            json!({"target":area,"encounter":placement,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let result = session(
        root.path(),
        &[
            call(
                2,
                "kq_encounter_build",
                json!({"blueprint":blueprint,"output":ute}),
            ),
            call(
                3,
                "kq_encounter_add",
                json!({"target":area,"encounter":placement,"output":output}),
            ),
        ],
    );
    assert!(result
        .iter()
        .all(|reply| reply["result"]["isError"] == false));
    assert_eq!(std::fs::read(area).unwrap(), original);

    let blueprint = GffFile::parse(&std::fs::read(ute).unwrap(), "ambush.ute").unwrap();
    assert!(matches!(
        blueprint.root.field("SpawnOption").unwrap().value,
        F::Int(1)
    ));
    assert!(matches!(
        blueprint.root.field("Reset").unwrap().value,
        F::Byte(1)
    ));
    let F::List(creatures) = &blueprint.root.field("CreatureList").unwrap().value else {
        panic!("expected native creature list");
    };
    assert!(matches!(
        creatures[0].field("GuaranteedCount").unwrap().value,
        F::Int(1)
    ));

    let placed = GffFile::parse(&std::fs::read(output).unwrap(), "placed.git").unwrap();
    assert!(
        matches!(&placed.root.field("Creature List").unwrap().value, F::List(creatures) if creatures.is_empty())
    );
    let F::List(encounters) = &placed.root.field("Encounter List").unwrap().value else {
        panic!("expected native encounter list");
    };
    assert_eq!(encounters[0].type_id, 7);
    let F::List(vertices) = &encounters[0].field("Geometry").unwrap().value else {
        panic!("expected relative vertices");
    };
    assert_eq!(vertices[0].type_id, 1);
    assert!(matches!(
        vertices[0].field("X").unwrap().value,
        F::Float(-1.0)
    ));
    let F::List(spawns) = &encounters[0].field("SpawnPointList").unwrap().value else {
        panic!("expected absolute spawn points");
    };
    assert_eq!(spawns[0].type_id, 2);
    assert!(matches!(spawns[0].field("X").unwrap().value, F::Float(3.0)));
}

#[test]
fn creature_blueprint_and_placement_use_native_fields() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let template = dir.path().join("keeper.utc");
    let area = dir.path().join("study.git");
    let output = dir.path().join("placed.git");
    let mut git = GffFile::new_file("GIT ", "study.git");
    let mut original_creature = GffStruct::new();
    original_creature.type_id = 4;
    original_creature.add_field(GffField::new("TemplateResRef", F::ResRef("other".into())));
    git.root.add_field(GffField::new(
        "Creature List",
        F::List(vec![original_creature]),
    ));
    git.root
        .add_field(GffField::new("StoreList", F::List(Vec::new())));
    let original = git.to_bytes().unwrap();
    std::fs::write(&area, &original).unwrap();

    let blueprint = json!({
        "resref":"keeper","tag":"keeper","name":"Study Keeper","appearance":0,
        "faction":2,"race":0,"gender":0,"class":0,"level":2,"hit_points":24,
        "conversation":"study_chat"
    });
    let creature = json!({"template":"keeper","position":[3,-1.5,0],"bearing":0.75});
    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_creature_add",
            json!({"target":area,"creature":creature,"output":output,"dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let results = session(
        dir.path(),
        &[
            call(
                2,
                "kq_creature_build",
                json!({"blueprint":blueprint,"output":template}),
            ),
            call(
                3,
                "kq_creature_add",
                json!({"target":area,"creature":creature,"output":output}),
            ),
        ],
    );
    assert!(results
        .iter()
        .all(|reply| reply["result"]["isError"] == false));
    assert_eq!(std::fs::read(area).unwrap(), original);

    let utc = GffFile::parse(&std::fs::read(template).unwrap(), "keeper.utc").unwrap();
    assert!(
        matches!(&utc.root.field("Conversation").unwrap().value, F::ResRef(value) if value == "study_chat")
    );
    assert!(
        matches!(&utc.root.field("SkillList").unwrap().value, F::List(skills) if skills.len() == 8)
    );

    let placed = GffFile::parse(&std::fs::read(output).unwrap(), "placed.git").unwrap();
    let F::List(creatures) = &placed.root.field("Creature List").unwrap().value else {
        panic!("expected Creature List");
    };
    assert_eq!(creatures.len(), 2);
    assert!(
        matches!(&creatures[0].field("TemplateResRef").unwrap().value, F::ResRef(value) if value == "other")
    );
    assert_eq!(creatures[1].type_id, 4);
    assert!(
        matches!(&creatures[1].field("TemplateResRef").unwrap().value, F::ResRef(value) if value == "keeper")
    );
    assert!(matches!(
        creatures[1].field("XPosition").unwrap().value,
        F::Float(3.0)
    ));
    assert!(
        matches!(&placed.root.field("StoreList").unwrap().value, F::List(stores) if stores.is_empty())
    );
}

#[test]
fn store_blueprint_and_placement_use_native_fields() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("area.git");
    let preview = root.join("preview.git");
    let result = root.join("placed.git");
    let utm_path = root.join("shop.utm");

    let mut git = GffFile::new_file("GIT ", "area.git");
    let mut existing = GffStruct::new();
    existing.type_id = 11;
    existing.add_field(GffField::new("ResRef", F::ResRef("old_shop".into())));
    git.root
        .add_field(GffField::new("StoreList", F::List(vec![existing])));
    git.root.add_field(GffField::new("Preserve", F::Dword(72)));
    let bytes = git.to_bytes().unwrap();
    std::fs::write(&source, &bytes).unwrap();

    let blueprint = json!({
        "resref":"SHOP", "tag":"shop", "name":"Supply shop",
        "mark_up":25, "mark_down":10, "can_buy":false, "can_sell":true,
        "on_open":"market_open", "inventory":[{"item":"TOKEN","infinite":true}]
    });
    let store = json!({"template":"SHOP", "position":[1.0,2.0,3.0], "bearing":0.0});
    let replies = session(
        root,
        &[
            call(
                1,
                "kq_store_build",
                json!({"blueprint":blueprint,"output":utm_path}),
            ),
            call(
                2,
                "kq_store_add",
                json!({"store":store,"target":source,"output":preview,"dry_run":true}),
            ),
            call(
                3,
                "kq_store_add",
                json!({"store":store,"target":source,"output":result}),
            ),
        ],
    );
    assert!(
        replies
            .iter()
            .all(|reply| reply["result"]["isError"] == false),
        "{replies:?}"
    );
    assert!(!preview.exists());
    assert_eq!(std::fs::read(source).unwrap(), bytes);
    let utm = GffFile::parse(&std::fs::read(utm_path).unwrap(), "shop.utm").unwrap();
    assert_eq!(utm.type_name().trim(), "UTM");
    assert!(matches!(
        utm.root.field("MarkUp").unwrap().value,
        F::Int(25)
    ));
    assert!(matches!(
        utm.root.field("MarkDown").unwrap().value,
        F::Int(10)
    ));
    assert!(matches!(
        utm.root.field("BuySellFlag").unwrap().value,
        F::Byte(2)
    ));
    let F::List(stock) = &utm.root.field("ItemList").unwrap().value else {
        panic!("expected merchant stock");
    };
    assert!(matches!(
        stock[0].field("Infinite").unwrap().value,
        F::Byte(1)
    ));
    assert!(
        matches!(&stock[0].field("InventoryRes").unwrap().value, F::ResRef(name) if name == "token")
    );

    let placed = GffFile::parse(&std::fs::read(result).unwrap(), "placed.git").unwrap();
    assert!(matches!(
        placed.root.field("Preserve").unwrap().value,
        F::Dword(72)
    ));
    let F::List(stores) = &placed.root.field("StoreList").unwrap().value else {
        panic!("expected placed stores");
    };
    assert_eq!(stores.len(), 2);
    assert!(
        matches!(&stores[0].field("ResRef").unwrap().value, F::ResRef(name) if name == "old_shop")
    );
    assert_eq!(stores[1].type_id, 11);
    assert!(matches!(&stores[1].field("ResRef").unwrap().value, F::ResRef(name) if name == "shop"));
    assert!(matches!(
        stores[1].field("YPosition").unwrap().value,
        F::Float(2.0)
    ));
    assert!(matches!(
        stores[1].field("YOrientation").unwrap().value,
        F::Float(1.0)
    ));
}

#[test]
fn full_session_against_a_loose_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hello.nss"), "void main() { int x = 1; }\n").unwrap();

    let replies = session(
        dir.path(),
        &[
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            call(3, "kq_ls", json!({})),
            call(4, "kq_grep", json!({"pattern": "int x"})),
            call(5, "kq_grep", json!({"pattern": "no_such_text"})),
            call(6, "kq_cat", json!({"resref": "hello.nss"})),
            call(7, "kq_info", json!({"install": "/definitely/not/here"})),
        ],
    );

    // The notification gets no reply, so seven requests produce seven replies.
    assert_eq!(replies.len(), 7);
    let by_id = |id: u64| replies.iter().find(|r| r["id"] == id).unwrap();

    assert_eq!(by_id(1)["result"]["protocolVersion"], "2025-11-25");
    let tools: Vec<&str> = by_id(2)["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for t in [
        "kq_info",
        "kq_ls",
        "kq_which",
        "kq_cat",
        "kq_grep",
        "kq_layout_check",
        "kq_module_check",
        "kq_graph",
        "kq_delta",
        "kq_get",
        "kq_export",
        "kq_set",
        "kq_compile",
        "kq_reconstruct",
        "kq_recover_nss",
        "kq_nss_families",
        "kq_mod_install",
        "kq_unset",
        "kq_add",
        "kq_new",
        "kq_init_game",
        "kq_waypoint_add",
        "kq_camera_add",
        "kq_placeable_add",
        "kq_placeable_build",
        "kq_module_entry",
        "kq_key_pack",
        "kq_path_build",
        "kq_model_build",
        "kq_walkmesh_build",
        "kq_texture_convert",
        "kq_ltr_edit",
        "kq_trigger_add",
        "kq_import",
        "kq_pack",
        "kq_unpack",
        "kq_rm",
    ] {
        assert!(tools.contains(&t), "missing {t}");
    }

    let text = |id| {
        by_id(id)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(by_id(3)["result"]["isError"], false);
    assert!(text(3).contains("hello.nss"));
    assert!(text(4).contains("int x = 1"));
    assert_eq!(text(5), "No matches.");
    assert!(text(6).contains("void main()"));
    assert_eq!(by_id(7)["result"]["isError"], true);
    assert!(text(7).contains("install"));
}

#[test]
fn trigger_placement_uses_native_types_and_safe_write_transport() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("area.git");
    let output = dir.path().join("placed.git");
    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["new", "git", "area", "-o"])
        .arg(&target)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    let before = std::fs::read(&target).unwrap();
    let trigger = json!({"tag":"threshold", "template":"study_gate",
        "position":[4,2,1], "geometry":[[-1,-2,0],[1,-2,0],[1,2,0],[-1,2,0]]});
    let replies = session(
        dir.path(),
        &[call(
            1,
            "kq_trigger_add",
            json!({"target":target, "trigger":trigger, "output":output, "dry_run":true}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert!(!output.exists());
    assert_eq!(std::fs::read(&target).unwrap(), before);
    let replies = session(
        dir.path(),
        &[
            call(
                2,
                "kq_trigger_add",
                json!({"target":target, "trigger":trigger, "output":output, "no_backup":true}),
            ),
            call(3, "kq_export", json!({"target":output})),
            call(
                4,
                "kq_trigger_add",
                json!({"target":target, "trigger": {"tag":"", "template":"study_gate", "position":[0,0,0], "geometry":[[0,0,0],[1,0,0],[0,1,0]]}, "output":output}),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(std::fs::read(&target).unwrap(), before);
    let text = replies[1]["result"]["content"][0]["text"].as_str().unwrap();
    let typed: Value = serde_json::from_str(text).unwrap();
    let instance = &typed["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["label"] == "TriggerList")
        .unwrap()["value"][0];
    assert_eq!(instance["struct_id"], 1);
    let fields = instance["fields"].as_array().unwrap();
    let field = |name: &str| fields.iter().find(|f| f["label"] == name).unwrap();
    assert_eq!(field("TemplateResRef")["type"], "ResRef");
    assert_eq!(field("TemplateResRef")["value"], "study_gate");
    assert_eq!(field("XPosition")["value"], 4.0);
    for axis in ["X", "Y", "Z"] {
        assert_eq!(field(&format!("{axis}Orientation"))["value"], 0.0);
    }
    let points = field("Geometry")["value"].as_array().unwrap();
    assert_eq!(points.len(), 4);
    assert!(points.iter().all(|p| p["struct_id"] == 3));
    assert_eq!(points[0]["fields"][0]["label"], "PointX");
    assert_eq!(points[0]["fields"][0]["value"], -1.0);
    assert!(!fields
        .iter()
        .any(|f| f["label"].as_str().unwrap().starts_with("Script")));
}

#[test]
fn mcp_check_txi_reports_validity_and_line_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("texture.txi");
    std::fs::write(&path, "mipmap 1\nupperleftcoords 1\n0 0 0\n").unwrap();
    let replies = session(
        dir.path(),
        &[call(1, "kq_check_txi", json!({"target": path}))],
    );
    assert_eq!(replies[0]["result"]["structuredContent"]["valid"], true);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["upper_left_coordinates"],
        1
    );
    std::fs::write(&path, "mipmap 3\n").unwrap();
    let replies = session(
        dir.path(),
        &[call(2, "kq_check_txi", json!({"target": path}))],
    );
    assert_eq!(replies[0]["result"]["isError"], true);
    assert!(replies[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("expected 0 or 1"));
}

#[test]
fn mcp_gui_resize_preserves_source_and_rescales_the_panel() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    fn control(rect: [i32; 4]) -> GffStruct {
        let mut extent = GffStruct::new();
        for (label, value) in ["LEFT", "TOP", "WIDTH", "HEIGHT"].into_iter().zip(rect) {
            extent.add_field(GffField::new(label, FieldValue::Int(value)));
        }
        let mut control = GffStruct::new();
        control.add_field(GffField::new("EXTENT", FieldValue::Struct(extent)));
        control
    }

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("menu.gui");
    let output = dir.path().join("wide.gui");
    let mut gui = GffFile::new_file("GUI ", "menu.gui");
    gui.root = control([0, 0, 640, 480]);
    let mut listbox = control([1, 2, 30, 40]);
    listbox.add_field(GffField::new(
        "SCROLLBAR",
        FieldValue::Struct(control([-3, 1, 10, 10])),
    ));
    gui.root
        .add_field(GffField::new("CONTROLS", FieldValue::List(vec![listbox])));
    let original = gui.to_bytes().unwrap();
    std::fs::write(&source, &original).unwrap();

    let resize = |id, width, dry_run| {
        call(
            id,
            "kq_gui_resize",
            json!({
                "target": source, "width": width, "height": 720,
                "output": output, "dry_run": dry_run
            }),
        )
    };
    let preview = session(dir.path(), &[resize(1, 1280, true)]);
    assert_eq!(
        preview[0]["result"]["structuredContent"]["source_size"],
        json!([640, 480])
    );
    assert!(!output.exists());

    let applied = session(dir.path(), &[resize(2, 1280, false)]);
    assert_eq!(applied[0]["result"]["isError"], false, "{applied:?}");
    let bytes = std::fs::read(&output).unwrap();
    let resized = kq_edit::Doc::parse(&bytes, "gui", "wide.gui").unwrap();
    let kq_edit::Doc::Gff(gui) = resized else {
        panic!("expected GUI")
    };
    assert_eq!(
        gui.field_at(r"EXTENT\WIDTH").unwrap().unwrap().value,
        FieldValue::Int(1280)
    );
    assert_eq!(
        gui.field_at(r"CONTROLS\0\SCROLLBAR\EXTENT\LEFT")
            .unwrap()
            .unwrap()
            .value,
        FieldValue::Int(-6)
    );
    assert_eq!(std::fs::read(&source).unwrap(), original);

    let invalid = session(dir.path(), &[resize(3, 0, false)]);
    assert_eq!(invalid[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(&output).unwrap(), bytes);

    let batch = dir.path().join("batch");
    let args = json!({
        "inputs": [source, output],
        "resolutions": ["1280x720", "640x480"],
        "output": batch,
    });
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let reply = session(dir.path(), &[call(4, "kq_gui_resize_batch", preview)]);
    assert_eq!(
        reply[0]["result"]["structuredContent"]["files"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(!batch.exists());

    let reply = session(dir.path(), &[call(5, "kq_gui_resize_batch", args.clone())]);
    assert_eq!(reply[0]["result"]["isError"], false, "{reply:?}");
    assert_eq!(
        std::fs::read(batch.join("1280x720/menu.gui")).unwrap(),
        bytes
    );
    let existing = session(dir.path(), &[call(6, "kq_gui_resize_batch", args.clone())]);
    assert_eq!(existing[0]["result"]["isError"], true);
    let invalid_target = dir.path().join("malformed.gui");
    std::fs::write(&invalid_target, b"not a native GUI").unwrap();
    let rejected = dir.path().join("rejected");
    let mut invalid = args;
    invalid["inputs"] = json!([source, invalid_target]);
    invalid["output"] = json!(rejected);
    let reply = session(dir.path(), &[call(7, "kq_gui_resize_batch", invalid)]);
    assert_eq!(reply[0]["result"]["isError"], true);
    assert!(!rejected.exists());
}

#[test]
fn mcp_txi_set_previews_and_preserves_other_directives() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("texture.txi");
    let output = dir.path().join("edited.txi");
    let original = b"mipmap 1\r\n# Keep the earlier setting\r\nMipmap  0 \r\n";
    std::fs::write(&source, original).unwrap();

    let set = |id, value, dry_run| {
        call(
            id,
            "kq_txi_set",
            json!({
                "target": source, "directive": "mipmap", "value": value,
                "output": output, "dry_run": dry_run
            }),
        )
    };
    let preview = session(dir.path(), &[set(1, "1", true)]);
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let applied = session(dir.path(), &[set(2, "1", false)]);
    assert_eq!(applied[0]["result"]["isError"], false, "{applied:?}");
    let expected = b"mipmap 1\r\n# Keep the earlier setting\r\nMipmap  1 \r\n";
    assert_eq!(std::fs::read(&output).unwrap(), expected);
    assert_eq!(std::fs::read(&source).unwrap(), original);

    let invalid = session(dir.path(), &[set(3, "2", false)]);
    assert_eq!(invalid[0]["result"]["isError"], true, "{invalid:?}");
    assert_eq!(std::fs::read(&output).unwrap(), expected);
}

#[test]
fn mcp_txi_set_embedded_keeps_the_native_texture_prefix() {
    use odyssey_formats::tpc::{PixelFormat, Texture};

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("floor.tpc");
    let output = dir.path().join("edited.tpc");
    let mut prefix = Texture::new(2, 2, PixelFormat::Gray, vec![32, 64, 128, 255])
        .to_bytes()
        .unwrap();
    prefix[42] = 0x99;
    let original = [prefix.as_slice(), b"clamp 1\r\n\0\0"].concat();
    std::fs::write(&source, &original).unwrap();
    let mut args = json!({
        "target":source,"embedded":true,"directive":"envmaptexture",
        "value":"reflection","output":output,"dry_run":true
    });
    let reply = session(dir.path(), &[call(1, "kq_txi_set", args.clone())]);
    assert_eq!(reply[0]["result"]["isError"], false);
    assert!(!output.exists());
    args["dry_run"] = json!(false);
    let reply = session(dir.path(), &[call(2, "kq_txi_set", args.clone())]);
    assert_eq!(reply[0]["result"]["isError"], false);
    let edited = std::fs::read(&output).unwrap();
    assert_eq!(
        edited,
        [
            prefix.as_slice(),
            b"clamp 1\r\nenvmaptexture reflection\r\n\0\0"
        ]
        .concat()
    );
    assert_eq!(std::fs::read(source).unwrap(), original);

    args["directive"] = json!("numx");
    args["value"] = json!("2");
    let reply = session(dir.path(), &[call(3, "kq_txi_set", args)]);
    assert_eq!(reply[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output).unwrap(), edited);
}

#[test]
fn layout_model_audit_reports_missing_lightmaps_and_short_vertex_buffers() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("game");
    let init = session(
        temp.path(),
        &[call(1, "kq_init_game", json!({"game":"k1","output":root}))],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");
    let module = root.join("modules/study.mod");
    let original = std::fs::read(&module).unwrap();
    let lightmap = root.join("override/studylight.tga");
    let saved = temp.path().join("studylight.tga");
    let override_mdx = root.join("override/platform.mdx");

    let requests = [
        call(
            2,
            "kq_layout_check",
            json!({"area":"atrium","module":"study","models":true}),
        ),
        call(
            3,
            "kq_module_check",
            json!({"module":"study","layout":true,"layout_models":true}),
        ),
        call(
            4,
            "kq_layout_check",
            json!({"area":"atrium","module":"study"}),
        ),
    ];
    let clean = session(&root, &requests);
    let layout = &clean[0]["result"]["structuredContent"];
    assert_eq!(clean[1]["result"]["structuredContent"]["valid"], true);
    let valid = layout["models"].as_array().unwrap();
    assert!(valid
        .iter()
        .any(|row| row["source"] == "override/studylight.tga"));
    assert!(clean[2]["result"]["structuredContent"]
        .get("models")
        .is_none());

    std::fs::rename(lightmap, saved).unwrap();
    std::fs::write(override_mdx, [0]).unwrap();
    let broken = session(&root, &requests);
    let layout = &broken[0]["result"]["structuredContent"];
    let module_report = &broken[1]["result"]["structuredContent"];
    assert_eq!(module_report["valid"], false);
    assert_eq!(
        module_report["layouts"][0]["checked"]["models"],
        layout["models"]
    );
    let findings = layout["models"].as_array().unwrap();
    assert!(findings.iter().any(|row| {
        row["kind"] == "lightmap" && row["resource"] == "studylight" && row["source"].is_null()
    }));
    assert!(findings.iter().any(|row| {
        row["kind"] == "vertex_buffer"
            && row["source"] == "override/platform.mdx"
            && row["problem"]
                .as_str()
                .is_some_and(|error| error.contains("only 1"))
    }));
    assert_eq!(std::fs::read(module).unwrap(), original);
}

#[test]
fn module_layout_preflight_reuses_the_scoped_layout_report() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("game");
    let init = session(
        temp.path(),
        &[call(1, "kq_init_game", json!({"game":"k1","output":root}))],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");
    let module = root.join("modules/study.mod");
    let original = std::fs::read(&module).unwrap();
    std::fs::write(
        root.join("override/atrium.vis"),
        b"platform 1\n  missing_room\n",
    )
    .unwrap();

    let replies = session(
        &root,
        &[
            call(
                2,
                "kq_layout_check",
                json!({"area":"atrium","module":"study","walkmeshes":true}),
            ),
            call(
                3,
                "kq_module_check",
                json!({"module":"study","all_areas":true,"layout":true}),
            ),
            call(4, "kq_module_check", json!({"module":"study"})),
        ],
    );
    let expected = &replies[0]["result"]["structuredContent"];
    let module_report = &replies[1]["result"]["structuredContent"];
    assert_eq!(module_report["valid"], false);
    let area = &module_report["layouts"][0];
    assert_eq!(area["area"], "atrium");
    assert_eq!(area["valid"], false);
    let checked = &area["checked"];
    assert_eq!(checked["vis_source"], "override/atrium.vis");
    assert_eq!(checked["missing"], 1);
    assert_eq!(checked["diagnostics"], expected["diagnostics"]);
    assert_eq!(checked["walkmeshes"], expected["walkmeshes"]);
    assert!(replies[2]["result"]["structuredContent"]
        .get("layouts")
        .is_none());
    std::fs::write(
        root.join("override/atrium.vis"),
        b"platform 2\n  missing_room\n",
    )
    .unwrap();
    let recovered = session(
        &root,
        &[
            call(
                5,
                "kq_module_check",
                json!({"module":"study","layout":true}),
            ),
            call(
                6,
                "kq_module_check",
                json!({"module":"study","layout":true,"layout_compatible":true}),
            ),
            call(
                7,
                "kq_layout_check",
                json!({"area":"atrium","module":"study","walkmeshes":true,"compatible":true}),
            ),
        ],
    );
    let strict = &recovered[0]["result"]["structuredContent"]["layouts"][0];
    assert!(strict["problem"].as_str().unwrap().contains("invalid VIS"));
    let compatible = &recovered[1]["result"]["structuredContent"]["layouts"][0];
    assert_eq!(compatible["valid"], false);
    assert_eq!(compatible["checked"]["missing"], 1);
    let source_diagnostics = &compatible["checked"]["source_diagnostics"];
    assert_eq!(
        source_diagnostics,
        &json!([{
            "source":"override/atrium.vis", "kind":"vis_count_mismatch", "line":1, "declared":2, "observed":1
        }])
    );
    assert_eq!(
        &recovered[2]["result"]["structuredContent"]["source_diagnostics"],
        source_diagnostics
    );
    assert_eq!(std::fs::read(&module).unwrap(), original);
}

#[test]
fn layout_check_returns_missing_visibility_room() {
    let dir = tempfile::tempdir().unwrap();
    let lyt = dir.path().join("room.lyt");
    let vis = dir.path().join("room.vis");
    std::fs::write(&lyt, "beginlayout\nroomcount 1\nFloor 0 0 0\ntrackcount 0\nobstaclecount 0\ndoorhookcount 0\ndonelayout\n").unwrap();
    std::fs::write(&vis, "floor 1\n  attic\n").unwrap();
    let replies = session(
        dir.path(),
        &[call(1, "kq_layout_check", json!({"lyt": lyt, "vis": vis}))],
    );
    let report = &replies[0]["result"]["structuredContent"];
    assert_eq!(report["missing"], 1);
    assert_eq!(report["diagnostics"][0]["room"], "attic");
}

#[test]
fn mcp_twine_import_builds_dialogue_and_previews_writes() {
    let dir = tempfile::tempdir().unwrap();
    let story_path = dir.path().join("story.json");
    let output = dir.path().join("created.dlg");
    let mut story = json!({
        "startnode": 2,
        "kq-startnodes": ["2", "1"],
        "passages": [
            {"name":"Other entry", "pid":"1", "tags":["entry"], "text":"Later."},
            {"name":"Welcome", "pid":"2", "tags":["entry"], "text":"Welcome. [[Answer|Reply]]",
             "metadata":{"custom":{"strref":"12", "speaker":"guide"}}},
            {"name":"Reply", "pid":"3", "tags":["reply"], "text":"Again? [[Welcome<-Again]]"}
        ]
    });
    std::fs::write(&story_path, serde_json::to_vec(&story).unwrap()).unwrap();

    let import = |id, dry_run| {
        call(
            id,
            "kq_dialogue_twine_import",
            json!({
                "story": story_path, "resref": "created", "output": output, "dry_run": dry_run
            }),
        )
    };
    let preview = session(dir.path(), &[import(1, true)]);
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let applied = session(dir.path(), &[import(2, false)]);
    assert_eq!(applied[0]["result"]["isError"], false, "{applied:?}");
    let created = std::fs::read(&output).unwrap();
    let exported = session(
        dir.path(),
        &[call(
            3,
            "kq_dialogue_twine_export",
            json!({"target":output}),
        )],
    );
    let graph = &exported[0]["result"]["structuredContent"];
    assert_eq!(graph["kq-startnodes"], json!(["2", "1"]));
    assert_eq!(graph["passages"][1]["text"], "Welcome. [[reply 0]]");
    assert_eq!(
        graph["passages"][1]["metadata"]["custom"],
        json!({"strref":"12","speaker":"guide"})
    );
    assert_eq!(graph["passages"][2]["text"], "Again? [[entry 1]]");

    for invalid in ["Other entry", "Missing"] {
        story["passages"][1]["text"] = json!(format!("[[{invalid}]]"));
        std::fs::write(&story_path, serde_json::to_vec(&story).unwrap()).unwrap();
        let failed = session(dir.path(), &[import(4, false)]);
        assert_eq!(failed[0]["result"]["isError"], true, "{failed:?}");
        assert_eq!(std::fs::read(&output).unwrap(), created);
    }
}

#[test]
fn mcp_twine_apply_preserves_the_link_condition_and_other_translation() {
    use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("example.dlg");
    let output = dir.path().join("edited.dlg");
    let story_path = dir.path().join("story.json");

    let mut line = ExoLocString::default();
    line.add_string(0, "Original text").unwrap();
    line.add_string(3, "Version française").unwrap();
    let mut link = GffStruct::new();
    link.add_field(GffField::new("Index", FieldValue::Dword(0)));
    link.add_field(GffField::new(
        "Active",
        FieldValue::ResRef("condition".into()),
    ));
    let mut entry = GffStruct::new();
    entry.add_field(GffField::new(
        "Text",
        FieldValue::ExoLocString(line.clone()),
    ));
    entry.add_field(GffField::new("RepliesList", FieldValue::List(vec![link])));
    let mut dlg = GffFile::new_file("DLG ", "example.dlg");
    dlg.root
        .add_field(GffField::new("EntryList", FieldValue::List(vec![entry])));
    dlg.root.add_field(GffField::new(
        "ReplyList",
        FieldValue::List(vec![GffStruct::new(), GffStruct::new()]),
    ));
    let original = dlg.to_bytes().unwrap();
    std::fs::write(&target, &original).unwrap();

    let export = session(
        dir.path(),
        &[call(
            1,
            "kq_dialogue_twine_export",
            json!({"target": target}),
        )],
    );
    let mut story = export[0]["result"]["structuredContent"].clone();
    story["passages"][0]["text"] = json!("Changed text [[Continue->reply 1]]");
    story["passages"].as_array_mut().unwrap().reverse();
    std::fs::write(&story_path, serde_json::to_vec(&story).unwrap()).unwrap();

    let mut args =
        json!({"target": target, "story": story_path, "output": output, "dry_run": true});
    let preview = session(
        dir.path(),
        &[call(2, "kq_dialogue_twine_apply", args.clone())],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["changes"], 2);
    assert!(!output.exists());

    args["dry_run"] = json!(false);
    let applied = session(
        dir.path(),
        &[call(3, "kq_dialogue_twine_apply", args.clone())],
    );
    assert_eq!(applied[0]["result"]["isError"], false);
    assert_eq!(std::fs::read(&target).unwrap(), original);
    line.add_string(0, "Changed text").unwrap();
    let FieldValue::List(entries) = &mut dlg.root.field_mut("EntryList").unwrap().value else {
        unreachable!();
    };
    entries[0].field_mut("Text").unwrap().value = FieldValue::ExoLocString(line);
    assert!(dlg
        .change_field_value(r"EntryList\0\RepliesList\0\Index", "1")
        .unwrap());
    let expected = dlg.to_bytes().unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), expected);

    story["ifid"] = json!("wrong-dlg");
    std::fs::write(story_path, serde_json::to_vec(&story).unwrap()).unwrap();
    let invalid = session(dir.path(), &[call(4, "kq_dialogue_twine_apply", args)]);
    assert_eq!(invalid[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output).unwrap(), expected);
}

#[test]
fn mcp_dialogue_build_preserves_link_order_and_validates_before_writing() {
    use odyssey_formats::gff::{FieldValue as F, GffFile};

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("new.dlg");
    let blueprint = json!({
        "resref": "new",
        "starts": [{"target": "second", "condition": "can_start"}, {"target": "first"}],
        "entries": [
            {"id": "first", "text": "Welcome", "links": [{"target": "leave"}]},
            {"id": "second", "text": {"strref": 42}, "script2": "entry_two", "static_camera_id": 208}
        ],
        "replies": [{"id": "leave", "text": "Goodbye", "links": [{"target": "first"}]}]
    });
    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_dialogue_build",
            json!({"blueprint": blueprint, "output": output, "dry_run": true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let result = session(
        dir.path(),
        &[
            call(
                2,
                "kq_dialogue_build",
                json!({"blueprint": blueprint, "output": output}),
            ),
            call(3, "kq_dialogue_graph", json!({"target": output})),
        ],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    let links = result[1]["result"]["structuredContent"]["links"]
        .as_array()
        .unwrap();
    assert_eq!(links[0]["target"]["index"], 1);
    assert_eq!(links[1]["target"]["index"], 0);
    assert_eq!(links[2]["target"]["index"], 0);
    assert_eq!(links[3]["target"]["index"], 0);
    assert!(links.iter().all(|link| link["dangling"] == false));

    let before = std::fs::read(&output).unwrap();
    let gff = GffFile::parse(&before, "new.dlg").unwrap();
    let F::List(entries) = &gff.root.field("EntryList").unwrap().value else {
        panic!("expected entries");
    };
    assert!(entries[0].field("CameraAngle").is_none());
    assert!(entries[0].field("CameraID").is_none());
    assert!(matches!(
        entries[1].field("CameraAngle").unwrap().value,
        F::Dword(6)
    ));
    assert!(matches!(
        entries[1].field("CameraID").unwrap().value,
        F::Int(208)
    ));

    let ncs = b"NCS V1.0B\0\0\0\x0f\x20\0";
    std::fs::write(dir.path().join("can_start.ncs"), ncs).unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["dialogue", "graph", "--scripts", "-i"])
        .arg(dir.path())
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(5));
    let report: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(report["scripts"]["valid"], false);
    assert_eq!(
        report["scripts"]["bindings"][1]["field"],
        "EntryList[1].Script2"
    );
    assert_eq!(
        report["scripts"]["bindings"][1]["problem"],
        "missing compiled script"
    );
    std::fs::write(dir.path().join("entry_two.ncs"), ncs).unwrap();
    let checked = session(
        dir.path(),
        &[call(
            6,
            "kq_dialogue_graph",
            json!({"target":output,"scripts":true}),
        )],
    );
    let scripts = &checked[0]["result"]["structuredContent"]["scripts"];
    assert_eq!(scripts["valid"], true);
    assert_eq!(scripts["bindings"][0]["field"], "StartingList[0].Active");
    assert_eq!(scripts["bindings"][1]["script"], "entry_two.ncs");

    let mut invalid_camera = blueprint.clone();
    invalid_camera["entries"][1]["static_camera_id"] = json!(0);
    let refused_camera = session(
        dir.path(),
        &[call(
            4,
            "kq_dialogue_build",
            json!({"blueprint":invalid_camera,"output":output}),
        )],
    );
    assert_eq!(refused_camera[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(&output).unwrap(), before);

    let mut invalid = blueprint;
    invalid["entries"][0]["links"][0]["target"] = json!("missing");
    let refused = session(
        dir.path(),
        &[call(
            5,
            "kq_dialogue_build",
            json!({"blueprint": invalid, "output": output}),
        )],
    );
    assert_eq!(refused[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output).unwrap(), before);
}

#[test]
fn dialogue_graph_checks_static_cameras_in_the_explicit_area() {
    use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let target = dir.join("check.dlg");
    let area_path = dir.join("atrium.git");
    let mut dialogue = GffFile::new_file("DLG ", "check.dlg");
    let fields = |angle, id| {
        let mut node = GffStruct::new();
        node.add_field(GffField::new("CameraAngle", F::Dword(angle)));
        node.add_field(GffField::new("CameraID", id));
        node
    };
    dialogue.root.add_field(GffField::new(
        "EntryList",
        F::List(vec![
            fields(6, F::Int(3)),
            fields(6, F::Int(4)),
            fields(6, F::Int(5)),
            fields(6, F::Dword(3)),
            fields(4, F::Int(999)),
        ]),
    ));
    let mut area = GffFile::new_file("GIT ", "atrium.git");
    let rows = [F::Int(3), F::Int(5), F::Int(5), F::Dword(7)]
        .map(|id| {
            let mut row = GffStruct::new();
            row.type_id = 14;
            row.add_field(GffField::new("CameraID", id));
            row
        })
        .into();
    area.root
        .add_field(GffField::new("CameraList", F::List(rows)));
    let dialogue_bytes = dialogue.to_bytes().unwrap();
    let area_bytes = area.to_bytes().unwrap();
    std::fs::write(&target, &dialogue_bytes).unwrap();
    std::fs::write(&area_path, &area_bytes).unwrap();

    let result = session(
        &dir,
        &[
            call(1, "kq_dialogue_graph", json!({"target":target})),
            call(
                2,
                "kq_dialogue_graph",
                json!({"target":target,"camera_area":area_path}),
            ),
        ],
    );
    assert_eq!(result[0]["result"]["isError"], false);
    assert!(result[0]["result"]["structuredContent"]
        .get("static_cameras")
        .is_none());
    assert_eq!(result[1]["result"]["isError"], false);
    let check = &result[1]["result"]["structuredContent"]["static_cameras"]["check"];
    assert_eq!(check["valid"], false);
    assert_eq!(check["duplicate_camera_ids"], json!([5]));
    assert_eq!(check["invalid_camera_rows"], json!([3]));
    assert_eq!(
        check["references"],
        json!([
            {"entry":0,"camera_id":3,"status":"found"},
            {"entry":1,"camera_id":4,"status":"missing"},
            {"entry":2,"camera_id":5,"status":"ambiguous"},
            {"entry":3,"camera_id":null,"status":"invalid_id"}
        ])
    );
    assert_eq!(std::fs::read(target).unwrap(), dialogue_bytes);
    assert_eq!(std::fs::read(area_path).unwrap(), area_bytes);
}

#[test]
fn mcp_dialogue_previews_and_retargets_only_an_existing_link() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("example.dlg");
    let output = dir.path().join("edited.dlg");
    let mut starter = GffStruct::new();
    starter.add_field(GffField::new("Index", FieldValue::Dword(0)));
    starter.add_field(GffField::new(
        "Active",
        FieldValue::ResRef("original".into()),
    ));
    let mut dlg = GffFile::new_file("DLG ", "example.dlg");
    dlg.root.add_field(GffField::new(
        "StartingList",
        FieldValue::List(vec![starter]),
    ));
    dlg.root.add_field(GffField::new(
        "EntryList",
        FieldValue::List(vec![GffStruct::new(), GffStruct::new()]),
    ));
    let original = dlg.to_bytes().unwrap();
    std::fs::write(&target, &original).unwrap();

    let graph = session(
        dir.path(),
        &[call(1, "kq_dialogue_graph", json!({"target": target}))],
    );
    let link = &graph[0]["result"]["structuredContent"]["links"][0];
    assert_eq!(link["target"]["index"], 0);
    assert_eq!(link["dangling"], false);

    let twine = session(
        dir.path(),
        &[call(
            6,
            "kq_dialogue_twine_export",
            json!({"target": target}),
        )],
    );
    let story = &twine[0]["result"]["structuredContent"];
    assert_eq!(story["startnode"], "1");
    assert_eq!(story["passages"][0]["name"], "entry 0");
    assert_eq!(story["passages"][1]["tags"], json!(["entry"]));

    let previews = session(
        dir.path(),
        &[
            call(
                2,
                "kq_dialogue_redirect",
                json!({"target": target, "link": "StartingList[0]", "index": 1, "output": output, "dry_run": true}),
            ),
            call(
                3,
                "kq_dialogue_redirect",
                json!({"target": target, "link": "StartingList[0]", "index": 2, "output": output}),
            ),
        ],
    );
    assert_eq!(previews[0]["result"]["structuredContent"]["dry_run"], true);
    assert_eq!(previews[1]["result"]["isError"], true);
    assert!(!output.exists());

    let applied = session(
        dir.path(),
        &[
            call(
                4,
                "kq_dialogue_redirect",
                json!({"target": target, "link": link["link"], "index": 1, "output": output}),
            ),
            call(5, "kq_dialogue_graph", json!({"target": output})),
        ],
    );
    assert_eq!(applied[0]["result"]["isError"], false);
    assert_eq!(
        applied[1]["result"]["structuredContent"]["links"][0]["target"]["index"],
        1
    );
    assert_eq!(std::fs::read(target).unwrap(), original);
    assert!(dlg
        .change_field_value("StartingList\\0\\Index", "1")
        .unwrap());
    assert_eq!(std::fs::read(output).unwrap(), dlg.to_bytes().unwrap());
}

#[test]
fn mcp_get_set_dry_run_and_write_to_output() {
    let dir = tempfile::tempdir().unwrap();
    let utc = dir.path().join("hero.utc");
    let out_utc = dir.path().join("hero_edited.utc");

    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_new",
                json!({
                    "type": "utc",
                    "resref": "hero",
                    "output": utc.to_str().unwrap(),
                    "no_backup": true
                }),
            ),
            call(
                2,
                "kq_set",
                json!({
                    "target": utc.to_str().unwrap(),
                    "path": "Tag",
                    "value": "c_hero",
                    "type": "ExoString",
                    "in_place": true,
                    "no_backup": true
                }),
            ),
            call(
                3,
                "kq_get",
                json!({
                    "target": utc.to_str().unwrap(),
                    "path": "Tag"
                }),
            ),
            call(
                4,
                "kq_set",
                json!({
                    "target": utc.to_str().unwrap(),
                    "path": "Tag",
                    "value": "c_preview",
                    "dry_run": true
                }),
            ),
            call(
                5,
                "kq_set",
                json!({
                    "target": utc.to_str().unwrap(),
                    "path": "Tag",
                    "value": "c_final",
                    "output": out_utc.to_str().unwrap(),
                    "no_backup": true
                }),
            ),
            call(
                6,
                "kq_get",
                json!({
                    "target": out_utc.to_str().unwrap(),
                    "path": "Tag"
                }),
            ),
        ],
    );

    let by_id = |id: u64| replies.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(by_id(1)["result"]["isError"], false);
    assert_eq!(by_id(2)["result"]["isError"], false);
    assert_eq!(by_id(3)["result"]["structuredContent"]["value"], "c_hero");
    assert_eq!(by_id(4)["result"]["structuredContent"]["dry_run"], true);
    assert_eq!(by_id(4)["result"]["structuredContent"]["changes"], 1);
    assert_eq!(by_id(5)["result"]["isError"], false);
    assert_eq!(by_id(6)["result"]["structuredContent"]["value"], "c_final");
}

#[test]
fn mcp_read_only_flag_hides_writes() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["mcp", "--read-only", "--no-cache", "-i"])
        .arg(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn kq mcp --read-only");
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}"#).unwrap();
    }
    let out = BufReader::new(child.stdout.take().unwrap());
    let replies: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    let names: Vec<&str> = replies[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"kq_set"));
    assert!(!names.contains(&"kq_compile"));
    assert!(!names.contains(&"kq_mod_install"));
    assert!(!names.contains(&"kq_walkmesh_build"));
    assert!(names.contains(&"kq_get"));
    assert!(names.contains(&"kq_delta"));
}

#[test]
fn mcp_sound_convert_previews_and_wraps_indexed_mp3_without_transcoding() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("music.mp3");
    let output = dir.path().join("music.bmu");
    let payload = [0xff, 0xfb, 0x90, 0x64];
    std::fs::write(source, payload).unwrap();

    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_sound_convert",
            json!({"target": "music.mp3", "format": "bmu", "output": output, "dry_run": true}),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false);
    assert!(!output.exists());

    let write = session(
        dir.path(),
        &[call(
            2,
            "kq_sound_convert",
            json!({"target": "music.mp3", "format": "bmu", "output": output}),
        )],
    );
    assert_eq!(write[0]["result"]["isError"], false);
    assert_eq!(
        std::fs::read(output).unwrap(),
        [b"BMU V1.0".as_slice(), &payload].concat()
    );
}

#[test]
fn mcp_texture_convert_preserves_dds_blocks_and_native_alpha() {
    use odyssey_formats::{
        bioware_dds::{self, BlockCompression},
        dds,
        tpc::Texture,
    };
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("compact.dds");
    let standard = dir.path().join("standard.dds");
    let tpc_file = dir.path().join("texture.tpc");
    let blocks = [[0x10; 16], [0x20; 16], [0x30; 16]];
    let native = bioware_dds::Texture {
        width: 4,
        height: 4,
        compression: BlockCompression::Bc3,
        alpha_bits: 0.25f32.to_bits(),
        levels: blocks.iter().map(|level| level.as_slice()).collect(),
        trailing: &[],
    };
    std::fs::write(&input, native.to_bytes().unwrap()).unwrap();
    let request = json!({"input": input, "output": tpc_file, "to": "tpc"});
    let mut preview = request.clone();
    preview["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(1, "kq_texture_convert", preview)]);
    let reply = &replies[0]["result"];
    assert_eq!(reply["isError"], false, "{reply}");
    assert!(!tpc_file.exists());

    let replies = session(
        dir.path(),
        &[
            call(2, "kq_texture_convert", request),
            call(
                3,
                "kq_texture_convert",
                json!({"input": tpc_file, "output": standard, "to": "dds"}),
            ),
        ],
    );
    assert!(
        replies.iter().all(|r| r["result"]["isError"] == false),
        "{replies:?}"
    );
    let tpc = Texture::parse(&std::fs::read(tpc_file).unwrap()).unwrap();
    assert_eq!(tpc.alpha_test.to_bits(), native.alpha_bits);
    let encoded = std::fs::read(&standard).unwrap();
    let dds = dds::Texture::parse(&encoded).unwrap();
    assert_eq!(dds.levels, native.levels);

    let tga = dir.path().join("mip.tga");
    let replies = session(
        dir.path(),
        &[call(
            7,
            "kq_texture_convert",
            json!({"input": standard, "output": tga, "to": "tga", "level": 1}),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false);
    let bytes = std::fs::read(tga).unwrap();
    assert_eq!(&bytes[12..16], &[2, 0, 2, 0]);
    assert_eq!(bytes[17] & 0x20, 0x20);

    let orphan = dir.path().join("suffix.dds");
    let rejected = dir.path().join("rejected.dds");
    let retained = dir.path().join("retained.dds");
    let mut native = native;
    native.trailing = b"opaque";
    let bytes = native.to_bytes().unwrap();
    std::fs::write(&orphan, &bytes).unwrap();
    let replies = session(
        dir.path(),
        &[
            call(
                4,
                "kq_texture_convert",
                json!({"input": orphan, "output": rejected, "to": "dds"}),
            ),
            call(
                5,
                "kq_texture_convert",
                json!({"input": orphan, "output": retained, "to": "bioware-dds"}),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], true);
    assert!(!rejected.exists());
    assert_eq!(replies[1]["result"]["isError"], false);
    assert_eq!(std::fs::read(retained).unwrap(), bytes);
}

#[test]
fn mcp_generate_patch_previews_and_writes_an_override_change() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let modified = dir.path().join("modified");
    let output = dir.path().join("mod");
    let args = json!({
        "base": base,
        "modified": modified,
        "output": output,
        "resources": ["camerastyle.2da"]
    });

    let prepared = session(
        dir.path(),
        &[
            call(1, "kq_init_game", json!({"game": "k1", "output": base})),
            call(2, "kq_init_game", json!({"game": "k1", "output": modified})),
            call(
                3,
                "kq_set",
                json!({
                    "target": modified.join("override/camerastyle.2da"),
                    "path": "0.distance",
                    "value": "9",
                    "in_place": true,
                    "no_backup": true
                }),
            ),
        ],
    );
    assert!(prepared
        .iter()
        .all(|reply| reply["result"]["isError"] == false));

    let mut dry = args.clone();
    dry["dry_run"] = json!(true);
    let preview = session(dir.path(), &[call(4, "kq_generate_patch", dry)]);
    assert_eq!(preview[0]["result"]["isError"], false);
    assert!(!output.exists());

    let write = session(dir.path(), &[call(5, "kq_generate_patch", args)]);
    assert_eq!(write[0]["result"]["isError"], false);
    let ini = std::fs::read_to_string(output.join("tslpatchdata/changes.ini")).unwrap();
    assert!(ini.contains("distance=9"));

    let scan_output = dir.path().join("scanned");
    let notice = modified.join("override/notice.txt");
    std::fs::write(&notice, b"Original patch data").unwrap();
    let scan = json!({
        "base": base, "modified": modified, "output": scan_output, "scan": true,
    });
    let scan_write = session(dir.path(), &[call(6, "kq_generate_patch", scan.clone())]);
    let scan_result = &scan_write[0]["result"];
    assert_eq!(scan_result["isError"], false, "{scan_result}");
    assert_eq!(
        scan_result["structuredContent"]["changed"],
        json!(["camerastyle.2da", "notice.txt"]),
    );
    assert_eq!(
        std::fs::read(scan_output.join("tslpatchdata/notice.txt")).unwrap(),
        b"Original patch data"
    );

    std::fs::remove_file(modified.join("override/camerastyle.2da")).unwrap();
    let rejected = dir.path().join("rejected");
    let mut scan = scan;
    scan["output"] = json!(rejected);
    let error = session(dir.path(), &[call(7, "kq_generate_patch", scan)]);
    assert_eq!(error[0]["result"]["isError"], true);
    assert!(!rejected.exists());
}

#[test]
fn mcp_generate_patch_scans_one_module_and_ignores_override() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let modified = dir.path().join("modified");
    let output = dir.path().join("package");
    let prepared = session(
        dir.path(),
        &[
            call(1, "kq_init_game", json!({"game": "k2", "output": base})),
            call(2, "kq_init_game", json!({"game": "k2", "output": modified})),
        ],
    );
    assert!(prepared
        .iter()
        .all(|reply| reply["result"]["isError"] == false));
    let module = modified.join("modules/study.mod");
    let base_bytes = std::fs::read(base.join("modules/study.mod")).unwrap();
    let edits = session(
        &modified,
        &[
            call(
                3,
                "kq_set",
                json!({"target": "module.ifo", "from": "study.mod",
                "path": "Mod_Version", "value": "47", "to": "override", "no_backup": true}),
            ),
            call(
                4,
                "kq_set",
                json!({"target": "module.ifo", "from": "study.mod",
                "path": "Mod_Version", "value": "9", "to": "module:study", "no_backup": true}),
            ),
        ],
    );
    assert!(
        edits
            .iter()
            .all(|reply| reply["result"]["isError"] == false),
        "{edits:?}"
    );
    let modified_bytes = std::fs::read(&module).unwrap();

    let preview = session(
        dir.path(),
        &[call(
            5,
            "kq_generate_patch",
            json!({
                "base": base, "modified": modified, "output": output, "module": "STUDY.MOD",
                "scan": true, "dry_run": true,
            }),
        )],
    );
    let preview = &preview[0]["result"];
    assert_eq!(preview["isError"], false, "{preview}");
    assert_eq!(
        preview["structuredContent"]["changed"],
        json!(["module.ifo"])
    );
    assert!(!output.exists());

    let run = session(
        dir.path(),
        &[call(
            6,
            "kq_generate_patch",
            json!({
                "base": base, "modified": modified, "output": output, "module": "study.mod",
                "resources": ["MODULE.IFO"],
            }),
        )],
    );
    let result = &run[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    let ini = std::fs::read_to_string(output.join("tslpatchdata/changes.ini")).unwrap();
    assert_eq!(
        preview["structuredContent"]["changes_ini"].as_str(),
        Some(ini.as_str())
    );
    assert!(ini.contains("!Destination=Modules\\study.mod"));
    assert!(ini.contains("Mod_Version=9"));
    assert!(!ini.contains("Mod_Version=47"));
    assert_eq!(
        std::fs::read(base.join("modules/study.mod")).unwrap(),
        base_bytes
    );
    assert_eq!(std::fs::read(module).unwrap(), modified_bytes);

    for root in [&base, &modified] {
        std::fs::write(root.join("modules/second.mod"), &base_bytes).unwrap();
    }
    let second_edit = session(
        &modified,
        &[call(
            9,
            "kq_set",
            json!({"target": "module.ifo", "from": "second.mod",
                "path": "Mod_Version", "value": "22", "to": "module:second", "no_backup": true}),
        )],
    );
    assert_eq!(
        second_edit[0]["result"]["isError"], false,
        "{second_edit:?}"
    );
    let multi = dir.path().join("multi");
    let runs = session(
        dir.path(),
        &[call(
            10,
            "kq_generate_patch",
            json!({
                "base": base, "modified": modified, "output": multi,
                "modules": ["study.mod", "second.mod"], "scan": true,
            }),
        )],
    );
    let result = &runs[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["changed"],
        json!([
            r"Modules\second.mod\module.ifo",
            r"Modules\study.mod\module.ifo"
        ])
    );
    let ini = std::fs::read_to_string(multi.join("tslpatchdata/changes.ini")).unwrap();
    for (slot, archive, version) in [(0, "study.mod", 9), (1, "second.mod", 22)] {
        assert!(ini.contains(&format!(
            "[mod-{slot}-module.ifo]\n!Destination=Modules\\{archive}\n!SourceFile=module.ifo\n!SaveAs=module.ifo\nMod_Version={version}\n"
        )));
    }

    let removed = session(
        &modified,
        &[call(
            7,
            "kq_unset",
            json!({"target": "module.ifo", "from": "study.mod",
            "path": "Mod_Tag", "to": "module:study", "no_backup": true}),
        )],
    );
    assert_eq!(removed[0]["result"]["isError"], false, "{removed:?}");
    let rejected = dir.path().join("rejected-module-patch");
    let run = session(
        dir.path(),
        &[call(
            8,
            "kq_generate_patch",
            json!({
                "base": base, "modified": modified, "output": rejected, "module": "study.mod",
                "scan": true,
            }),
        )],
    );
    let error = &run[0]["result"];
    assert_eq!(error["isError"], true, "{error}");
    assert!(error.to_string().contains("was removed"), "{error}");
    assert!(!rejected.exists());
}

#[test]
fn mcp_generate_patch_keeps_same_named_new_module_resources_separate() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile};
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let modified = dir.path().join("modified");
    let output = dir.path().join("package");
    let prepared = session(
        dir.path(),
        &[
            call(1, "kq_init_game", json!({"game":"k2","output":base})),
            call(2, "kq_init_game", json!({"game":"k2","output":modified})),
        ],
    );
    assert!(prepared
        .iter()
        .all(|reply| reply["result"]["isError"] == false));
    let baseline = std::fs::read(base.join("modules/study.mod")).unwrap();
    std::fs::write(base.join("modules/second.mod"), &baseline).unwrap();
    let mut payloads = Vec::new();
    for (index, module) in ["study.mod", "second.mod"].into_iter().enumerate() {
        let mut fixture = GffFile::new_file("UTS ", "tone.uts");
        fixture
            .root
            .add_field(GffField::new("Tag", FieldValue::ExoString(module.into())));
        let data = fixture.to_bytes().unwrap();
        let mut archive = kq_edit::Doc::parse(&baseline, "mod", module).unwrap();
        archive
            .add_archive_member("tone.uts", &data, false)
            .unwrap();
        std::fs::write(
            modified.join("modules").join(module),
            archive.encode().unwrap(),
        )
        .unwrap();
        payloads.push(data);
        assert!(!output.join(format!("tslpatchdata/module-{index}")).exists());
    }
    let mut args = json!({
        "base":base,"modified":modified,"output":output,
        "modules":["study.mod","second.mod"],"scan":true,"dry_run":true
    });
    let preview = session(dir.path(), &[call(3, "kq_generate_patch", args.clone())]);
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert!(!output.exists());
    args["dry_run"] = json!(false);
    let replies = session(dir.path(), &[call(4, "kq_generate_patch", args)]);
    let result = &replies[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["changed"],
        json!([
            r"Modules\second.mod\tone.uts",
            r"Modules\study.mod\tone.uts"
        ])
    );
    let ini = std::fs::read_to_string(output.join("tslpatchdata/changes.ini")).unwrap();
    for (index, payload) in payloads.iter().enumerate() {
        let folder = format!("module-{index}");
        assert!(ini.contains(&format!("!SourceFolder={folder}\nFile0=tone.uts\n")));
        assert_eq!(
            &std::fs::read(output.join("tslpatchdata").join(folder).join("tone.uts")).unwrap(),
            payload
        );
    }
}

#[test]
fn layout_position_set_previews_and_preserves_compatible_source() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("atrium.lyt");
    let output = dir.path().join("moved.lyt");
    let original = b"beginlayout\r\nroomcount 1\r\n  floor  0\t2 3\r\ntrackcount 0\r\nobstaclecount 0\r\ndoorhookcount 0\r\ndonelayout\r\nlegacy\r\n";
    std::fs::write(&source, original).unwrap();
    let edit = |id, dry_run| {
        call(
            id,
            "kq_layout_position_set",
            json!({
                "target": source, "section": "room", "index": 0, "position": [-2.5, 2, 3],
                "output": output, "compatible": true, "preserve_source": true, "dry_run": dry_run
            }),
        )
    };
    let preview = session(dir.path(), &[edit(1, true)]);
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert!(!output.exists());

    let applied = session(dir.path(), &[edit(2, false)]);
    assert_eq!(applied[0]["result"]["isError"], false, "{applied:?}");
    let expected = b"beginlayout\r\nroomcount 1\r\n  floor  -2.5\t2 3\r\ntrackcount 0\r\nobstaclecount 0\r\ndoorhookcount 0\r\ndonelayout\r\nlegacy\r\n";
    assert_eq!(std::fs::read(output).unwrap(), expected);
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[test]
fn mcp_layout_build_previews_publishes_and_rejects_existing_or_invalid_output() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("layout");
    let source = json!({
        "resref": "Atrium",
        "rooms": [{"model":"Floor", "position":[0,0,0]}, {"model":"Hall", "position":[8,0,0]}],
        "tracks": [{"model":"rail", "position":[1,2,3]}],
        "obstacles": [{"model":"pillar", "position":[2,0,0]}],
        "door_hooks": [{"room":"floor", "door":"exit", "position":[4,0,0], "orientation":[0,0,0,1]}],
        "visibility": {"Floor":["Hall", "hall"], "hall":[]}
    });
    let preview = session(
        dir.path(),
        &[call(
            1,
            "kq_layout_build",
            json!({"source":source, "output":output, "dry_run":true}),
        )],
    );
    assert_eq!(preview[0]["result"]["structuredContent"]["dry_run"], true);
    assert_eq!(
        preview[0]["result"]["structuredContent"]["visibility_edges"],
        1
    );
    assert!(!output.exists());
    let created = session(
        dir.path(),
        &[call(
            2,
            "kq_layout_build",
            json!({"source":source, "output":output}),
        )],
    );
    assert_eq!(created[0]["result"]["isError"], false);
    let lyt = std::fs::read(output.join("atrium.lyt")).unwrap();
    let vis = std::fs::read(output.join("atrium.vis")).unwrap();
    let layout = odyssey_formats::lyt::LytFile::parse(&lyt).unwrap();
    assert_eq!(layout.rooms.len(), 2);
    assert_eq!(layout.tracks[0].position, [1., 2., 3.]);
    assert_eq!(layout.obstacles.len(), 1);
    assert_eq!(layout.door_hooks[0].orientation, [0., 0., 0., 1.]);
    assert_eq!(vis, b"floor 1\r\n  hall\r\nhall 0\r\n");
    let existing = session(
        dir.path(),
        &[call(
            3,
            "kq_layout_build",
            json!({"source":source, "output":output,"no_backup":true}),
        )],
    );
    assert_eq!(existing[0]["result"]["isError"], true);
    assert_eq!(std::fs::read(output.join("atrium.lyt")).unwrap(), lyt);
    for invalid in [
        json!({"resref":"bad","rooms":[],"visibility":{"ghost":[]}}),
        json!({"resref":"bad","rooms":[],"door_hooks":[{"room":"ghost","door":"d","position":[0,0,0],"orientation":[0,0,0,1]}]}),
    ] {
        let bad = dir.path().join("bad");
        let replies = session(
            dir.path(),
            &[call(
                4,
                "kq_layout_build",
                json!({"source":invalid,"output":bad}),
            )],
        );
        assert_eq!(replies[0]["result"]["isError"], true);
        assert!(!bad.exists());
    }
}

#[test]
fn mcp_import_and_export_odyssey_lip() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("signal.json");
    let output = dir.path().join("signal.lip");
    let preview = dir.path().join("preview.lip");
    let invalid = dir.path().join("invalid.json");
    let track = json!({
        "schema": "kq-typed-1",
        "format": "LIP",
        "length": 1.25,
        "keyframes": [
            { "time": 0.0, "shape": 0 },
            { "time": 0.5, "shape": 255 },
            { "time": 0.5, "shape": 7 },
            { "time": 0.25, "shape": 9 }
        ]
    });
    std::fs::write(&source, track.to_string()).unwrap();
    let mut bad_track = track.clone();
    bad_track["keyframes"][1]["time"] = json!(1.5);
    std::fs::write(&invalid, bad_track.to_string()).unwrap();

    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_import",
                json!({ "file": source, "output": preview, "dry_run": true }),
            ),
            call(
                2,
                "kq_import",
                json!({ "file": source, "output": output, "no_backup": true }),
            ),
            call(
                3,
                "kq_import",
                json!({ "file": invalid, "output": output, "validate_timeline": true }),
            ),
            call(4, "kq_export", json!({ "target": output })),
            call(
                5,
                "kq_import",
                json!({ "file": source, "output": preview, "validate_timeline": true }),
            ),
        ],
    );
    assert_eq!(replies.len(), 5);
    for index in [0, 1, 3] {
        assert_eq!(replies[index]["result"]["isError"], false, "{replies:?}");
    }
    assert!(!preview.exists());
    assert_eq!(replies[2]["result"]["isError"], true);
    assert!(replies[2]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("outside the duration"));

    assert_eq!(replies[4]["result"]["isError"], true);
    assert!(replies[4]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("out of time order"));

    let decoded: Value =
        serde_json::from_str(replies[3]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(decoded, track);

    let mut expected = b"LIP V1.0".to_vec();
    expected.extend(1.25f32.to_le_bytes());
    expected.extend(4u32.to_le_bytes());
    for (time, shape) in [(0.0f32, 0), (0.5, 255), (0.5, 7), (0.25, 9)] {
        expected.extend(time.to_le_bytes());
        expected.push(shape);
    }
    assert_eq!(std::fs::read(output).unwrap(), expected);
}

#[test]
fn mcp_save_rename_previews_and_preserves_unnamed_autosave_metadata() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("SAVENFO.RES");
    let output = dir.path().join("renamed.res");
    let mut table = GffFile::new_file("NFO ", "savenfo.res");
    for (name, value) in [
        ("AREANAME", FieldValue::ExoString("Sky Study".into())),
        ("LASTMODULE", FieldValue::ExoString("study".into())),
        ("TIMEPLAYED", FieldValue::Dword(123)),
        ("PCAUTOSAVE", FieldValue::Byte(1)),
    ] {
        table.root.add_field(GffField::new(name, value));
    }
    let original = table.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let title = "Étude at dusk";
    let request = |id, dry_run| {
        call(
            id,
            "kq_save_rename",
            json!({"target": dir.path(), "title": title, "output": output, "dry_run": dry_run}),
        )
    };
    let replies = session(
        dir.path(),
        &[
            call(1, "kq_save_metadata", json!({"target": dir.path()})),
            request(2, true),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false);
    let before = &replies[0]["result"]["structuredContent"]["metadata"];
    assert_eq!(before["title"], Value::Null);
    assert_eq!(before["area_name"], "Sky Study");
    assert_eq!(before["last_module"], "study");
    assert_eq!(before["time_played"], 123);
    assert_eq!(replies[1]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    let applied = session(dir.path(), &[request(3, false)]);
    assert_eq!(applied[0]["result"]["isError"], false);
    let copy = GffFile::parse(&std::fs::read(output).unwrap(), "renamed.res").unwrap();
    assert_eq!(
        copy.root.field("SAVEGAMENAME").unwrap().value,
        FieldValue::ExoString(title.into())
    );
    for name in ["AREANAME", "LASTMODULE", "TIMEPLAYED", "PCAUTOSAVE"] {
        assert_eq!(
            copy.root.field(name).unwrap().value,
            table.root.field(name).unwrap().value
        );
    }
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_save_rename_accepts_a_mod_header_capsule() {
    use odyssey_formats::erf::{extension_to_res_type, ArchiveKind, ErfFile, Resource};
    use odyssey_formats::gff::{FieldValue, GffField, GffFile};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("SAVEGAME.sav");
    let output = dir.path().join("renamed.sav");
    let mut metadata = GffFile::new_file("NFO ", "savenfo.res");
    metadata.root.add_field(GffField::new(
        "SAVEGAMENAME",
        FieldValue::ExoString("Original title".into()),
    ));
    let globals = GffFile::new_file("GVT ", "globalvars.res")
        .to_bytes()
        .unwrap();
    let mut capsule = ErfFile::create("SAVEGAME.sav", ArchiveKind::Mod);
    for (name, data) in [
        ("SaveNfo", metadata.to_bytes().unwrap()),
        ("GlobalVars", globals.clone()),
    ] {
        capsule
            .upsert_resource(Resource {
                resref: name.into(),
                res_type: extension_to_res_type("res"),
                reserved_erf: 0,
                reserved_rim: 0,
                data,
            })
            .unwrap();
    }
    let original = capsule.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let replies = session(
        dir.path(),
        &[
            call(1, "kq_save_metadata", json!({"target": dir.path()})),
            call(
                2,
                "kq_save_rename",
                json!({"target": input, "title": "New title", "output": output}),
            ),
            call(3, "kq_save_metadata", json!({"target": output})),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert_eq!(
        replies[0]["result"]["structuredContent"]["metadata"]["title"],
        "Original title"
    );
    assert_eq!(
        replies[2]["result"]["structuredContent"]["metadata"]["title"],
        "New title"
    );
    let renamed = std::fs::read(output).unwrap();
    assert!(renamed.starts_with(b"MOD V1.0"));
    let parsed = ErfFile::parse_preserving_names(&renamed, "renamed.sav").unwrap();
    assert_eq!(parsed.resources().len(), 2);
    assert!(parsed
        .resources()
        .iter()
        .any(|resource| resource.resref == "SaveNfo"));
    assert!(parsed
        .resources()
        .iter()
        .any(|resource| { resource.resref == "GlobalVars" && resource.data == globals }));
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_save_globals_previews_and_updates_a_named_boolean() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("GLOBALVARS.RES");
    let output = dir.path().join("copy.res");

    let mut name = GffStruct::new();
    name.add_field(GffField::new("Name", FieldValue::ExoString("FLAG".into())));
    let mut table = GffFile::new_file("GVT ", "globalvars.res");
    table
        .root
        .add_field(GffField::new("CatBoolean", FieldValue::List(vec![name])));
    table
        .root
        .add_field(GffField::new("ValBoolean", FieldValue::Void(vec![0x81])));
    let original = table.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let requests = [
        call(1, "kq_save_globals", json!({"target": dir.path()})),
        call(
            2,
            "kq_save_set_global",
            json!({
                "target": dir.path(), "name": "flag", "value": false, "dry_run": true, "output": output,
            }),
        ),
    ];
    let replies = session(dir.path(), &requests);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["globals"][0]["value"],
        true
    );
    assert_eq!(replies[1]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    let applied = session(
        dir.path(),
        &[call(
            3,
            "kq_save_set_global",
            json!({
                "target": dir.path(), "name": "flag", "value": false, "output": output,
            }),
        )],
    );
    assert_eq!(applied[0]["result"]["isError"], false);
    let copy = GffFile::parse(&std::fs::read(output).unwrap(), "copy.res").unwrap();
    assert_eq!(
        copy.root.field("ValBoolean").unwrap().value,
        FieldValue::Void(vec![0x01])
    );
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_save_party_keeps_member_and_experience_field_types() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("PARTYTABLE.RES");
    let output = dir.path().join("copy.res");
    let mut table = GffFile::new_file("PT  ", "partytable.res");
    let mut member = GffStruct::new();
    member.add_field(GffField::new("PT_MEMBER_ID", FieldValue::Int(-1)));
    member.add_field(GffField::new("PT_IS_LEADER", FieldValue::Byte(1)));
    table
        .root
        .add_field(GffField::new("PT_GOLD", FieldValue::Dword(20)));
    table
        .root
        .add_field(GffField::new("PT_XP_POOL", FieldValue::Int(1200)));
    table
        .root
        .add_field(GffField::new("PT_NUM_MEMBERS", FieldValue::Byte(1)));
    table
        .root
        .add_field(GffField::new("PT_MEMBERS", FieldValue::List(vec![member])));
    let original = table.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let requests = [
        call(1, "kq_save_party", json!({"target": dir.path()})),
        call(
            2,
            "kq_save_set_party",
            json!({
                "target": dir.path(), "field": "credits", "value": 50, "dry_run": true, "output": output,
            }),
        ),
    ];
    let replies = session(dir.path(), &requests);
    let party = &replies[0]["result"]["structuredContent"]["party"];
    assert_eq!(party["credits"], 20);
    assert_eq!(party["members"][0]["npc_slot"], -1);
    assert_eq!(replies[1]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    let applied = session(
        dir.path(),
        &[call(
            3,
            "kq_save_set_party",
            json!({
                "target": dir.path(), "field": "credits", "value": 50, "output": output,
            }),
        )],
    );
    assert_eq!(applied[0]["result"]["isError"], false);
    let copy = GffFile::parse(&std::fs::read(output).unwrap(), "copy.res").unwrap();
    assert_eq!(
        copy.root.field("PT_GOLD").unwrap().value,
        FieldValue::Dword(50)
    );
    assert_eq!(
        copy.root.field("PT_XP_POOL").unwrap().value,
        FieldValue::Int(1200)
    );
    assert_eq!(
        copy.root.field("PT_NUM_MEMBERS").unwrap().value,
        FieldValue::Byte(1)
    );
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_save_inventory_edits_a_nested_item_without_rebuilding_it() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("INVENTORY.RES");
    let output = dir.path().join("copy.res");
    let mut table = GffFile::new_file("INV ", "inventory.res");
    let mut container = GffStruct::new();
    let mut item = GffStruct::new();
    item.add_field(GffField::new("StackSize", FieldValue::Word(2)));
    item.add_field(GffField::new("Charges", FieldValue::Byte(3)));
    item.add_field(GffField::new("MaxCharges", FieldValue::Byte(8)));
    item.add_field(GffField::new("UpgradeSlot0", FieldValue::Int(17)));
    container.add_field(GffField::new("ItemList", FieldValue::List(vec![item])));
    table
        .root
        .add_field(GffField::new("ItemList", FieldValue::List(vec![container])));
    let original = table.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let mut args = json!({
        "target": dir.path(), "item": "0.0", "field": "stack-size", "value": 12, "output": output,
    });
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let replies = session(
        dir.path(),
        &[
            call(1, "kq_save_inventory", json!({"target": dir.path()})),
            call(2, "kq_save_set_inventory", preview),
        ],
    );
    assert_eq!(
        replies[0]["result"]["structuredContent"]["inventory"][0]["contents"][0]["stack_size"],
        2
    );
    assert_eq!(replies[1]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    args["value"] = json!(0);
    let replies = session(
        dir.path(),
        &[call(3, "kq_save_set_inventory", args.clone())],
    );
    assert_eq!(replies[0]["result"]["isError"], true);
    assert!(!output.exists());

    args["value"] = json!(12);
    let replies = session(dir.path(), &[call(4, "kq_save_set_inventory", args)]);
    assert_eq!(replies[0]["result"]["isError"], false);
    assert!(table
        .change_field_value(r"ItemList\0\ItemList\0\StackSize", "12")
        .unwrap());
    assert_eq!(std::fs::read(output).unwrap(), table.to_bytes().unwrap());
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_texture_conversion_uses_the_same_native_pixels_as_cli() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("color.tga");
    let output = dir.path().join("color.tpc");
    let mut bytes = vec![0; 18];
    bytes[2] = 2;
    bytes[12] = 1;
    bytes[14] = 1;
    bytes[16] = 24;
    bytes.extend_from_slice(&[10, 20, 30]);
    std::fs::write(&input, bytes).unwrap();

    let request = json!({
        "input": input,
        "to": "tpc",
        "output": output,
        "dry_run": true
    });
    let preview = session(
        dir.path(),
        &[call(1, "kq_texture_convert", request.clone())],
    );
    assert_eq!(preview[0]["result"]["isError"], false);
    assert!(!output.exists());
    let mut write_request = request;
    write_request["dry_run"] = json!(false);
    let written = session(dir.path(), &[call(1, "kq_texture_convert", write_request)]);
    assert_eq!(written[0]["result"]["isError"], false);
    let bytes = std::fs::read(output).unwrap();
    assert_eq!(&bytes[128..], &[30, 20, 10]);
}

#[test]
fn mcp_ncs_transport_preserves_padding_and_rejects_invalid_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.ncs");
    let output = dir.path().join("output.ncs");
    let typed = dir.path().join("typed.json");
    let restored = dir.path().join("restored.ncs");
    let invalid = dir.path().join("invalid.ncs");
    let mut bytes = b"NCS V1.0\x42".to_vec();
    bytes.extend_from_slice(&20u32.to_be_bytes());
    bytes.extend_from_slice(&[0x20, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&source, &bytes).unwrap();
    std::fs::write(&invalid, b"NCS V1.0\x00").unwrap();
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_import",
                json!({"file":source,"format":"native","output":output}),
            ),
            call(2, "kq_export", json!({"target":output})),
            call(
                3,
                "kq_import",
                json!({"file":invalid,"format":"native","output":output}),
            ),
            call(
                4,
                "kq_import",
                json!({"file":source,"format":"native","as":"wrong.utc","output":output}),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[1]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[2]["result"]["isError"], true, "{replies:?}");
    assert_eq!(replies[3]["result"]["isError"], true, "{replies:?}");
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    let projection: Value =
        serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(projection["format"], "NCS");
    std::fs::write(&typed, projection.to_string()).unwrap();
    let roundtrip = session(
        dir.path(),
        &[call(
            5,
            "kq_import",
            json!({"file":typed,"format":"typed","output":restored}),
        )],
    );
    assert_eq!(roundtrip[0]["result"]["isError"], false, "{roundtrip:?}");
    assert_eq!(std::fs::read(restored).unwrap(), bytes);
    let in_place = session(
        dir.path(),
        &[call(
            9,
            "kq_import",
            json!({"file":typed,"format":"typed","in_place":true}),
        )],
    );
    assert_eq!(in_place[0]["result"]["isError"], true, "{in_place:?}");
    assert_eq!(
        std::fs::read_to_string(&typed).unwrap(),
        projection.to_string()
    );
    let lip = dir.path().join("lip.json");
    std::fs::write(
        &lip,
        json!({"schema":"kq-typed-1", "format":"LIP", "length":1.0, "keyframes":[]}).to_string(),
    )
    .unwrap();
    let rejected_lip = session(
        dir.path(),
        &[call(
            8,
            "kq_import",
            json!({"file":lip,"format":"typed","output":output}),
        )],
    );
    assert_eq!(
        rejected_lip[0]["result"]["isError"], true,
        "{rejected_lip:?}"
    );
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    let short = dir.path().join("short.ncs");
    let mut bad_size = bytes.clone();
    bad_size[9..13].copy_from_slice(&12u32.to_be_bytes());
    std::fs::write(&short, bad_size).unwrap();
    let wrong_output = dir.path().join("wrong.utc");
    let rejected = session(
        dir.path(),
        &[
            call(
                6,
                "kq_import",
                json!({"file":short,"format":"native","output":output}),
            ),
            call(
                7,
                "kq_import",
                json!({"file":source,"format":"native","as":"valid.ncs","output":wrong_output}),
            ),
        ],
    );
    assert!(
        rejected.iter().all(|r| r["result"]["isError"] == true),
        "{rejected:?}"
    );
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    assert!(!wrong_output.exists());
}

#[test]
fn trigger_blueprint_build_previews_and_writes_native_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let preview = dir.path().join("preview.utt");
    let output = dir.path().join("region.utt");
    let blueprint = json!({"resref":"region", "tag":"region", "on_enter":"enter_script", "on_exit":"exit_script"});
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_trigger_build",
                json!({"blueprint":blueprint, "output":preview, "dry_run":true}),
            ),
            call(
                2,
                "kq_trigger_build",
                json!({"blueprint":blueprint, "output":output}),
            ),
            call(3, "kq_export", json!({"target":output})),
            call(
                4,
                "kq_trigger_build",
                json!({"blueprint":{"resref":"region", "tag":"region"}, "output":dir.path().join("bad.utt")}),
            ),
        ],
    );
    for reply in &replies[..3] {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert_eq!(replies[3]["result"]["isError"], true);
    assert!(!preview.exists());
    assert!(std::fs::read(&output).unwrap().starts_with(b"UTT V3.2"));
    let typed: Value =
        serde_json::from_str(replies[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let fields = typed["fields"].as_array().unwrap();
    let field = |name: &str| fields.iter().find(|v| v["label"] == name).unwrap();
    assert_eq!(field("Type")["type"], "Int");
    assert_eq!(field("Type")["value"], 0);
    assert_eq!(field("ScriptOnEnter")["value"], "enter_script");
    assert_eq!(field("ScriptOnExit")["value"], "exit_script");
}

#[test]
fn module_diff_compares_named_archive_payloads() {
    use odyssey_formats::erf::{ArchiveKind, ErfFile, Resource};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let modules = root.join("Modules");
    let overrides = root.join("Override");
    std::fs::create_dir(&modules).unwrap();
    std::fs::create_dir(&overrides).unwrap();
    std::fs::write(root.join("chitin.key"), []).unwrap();
    std::fs::write(overrides.join("script.nss"), b"ignored").unwrap();

    let write_archive = |name, kind, files: &[(&str, &[u8])]| {
        let mut archive = ErfFile::create(name, kind);
        for (resref, data) in files {
            archive
                .upsert_resource(Resource {
                    resref: (*resref).into(),
                    res_type: 2009, // NSS
                    reserved_erf: 0,
                    reserved_rim: 0,
                    data: data.to_vec(),
                })
                .unwrap();
        }
        std::fs::write(modules.join(name), archive.to_bytes().unwrap()).unwrap();
    };
    write_archive(
        "before.rim",
        ArchiveKind::Rim,
        &[("removed", b""), ("script", b"ab"), ("shared", b"keep")],
    );
    write_archive(
        "after.mod",
        ArchiveKind::Mod,
        &[("shared", b"keep"), ("script", b"ac"), ("added", b"")],
    );
    write_archive(
        "repacked.erf",
        ArchiveKind::Erf,
        &[("shared", b"keep"), ("script", b"ab"), ("removed", b"")],
    );
    std::fs::write(modules.join("broken.mod"), b"not an archive").unwrap();

    let call_diff = |id, right| {
        call(
            id,
            "kq_module_diff",
            json!({"left": "BEFORE.RIM", "right": right}),
        )
    };
    let replies = session(
        root,
        &[
            call_diff(1, "after.mod"),
            call_diff(2, "repacked.erf"),
            call_diff(3, "broken.mod"),
            call(
                4,
                "kq_module_diff",
                json!({"left":"before.rim","right":"after.mod","format":"name-status","diff_filter":"AD","reverse":true}),
            ),
            call(
                5,
                "kq_module_diff",
                json!({"left":"before.rim","right":"after.mod","format":"shortstat","diff_filter":"d"}),
            ),
        ],
    );
    assert_eq!(
        replies[3]["result"]["content"][0]["text"],
        "D\tadded.nss\nA\tremoved.nss\n"
    );
    assert_eq!(
        replies[4]["result"]["content"][0]["text"],
        "1 added, 0 deleted, 1 modified\n"
    );
    let diff = &replies[0]["result"];
    assert_eq!(diff["isError"], false, "{diff}");
    assert_eq!(
        diff["structuredContent"]["changes"],
        json!([
            {"resref":"added","type_id":2009,"filename":"added.nss","change":"added","before_size":null,"after_size":0},
            {"resref":"removed","type_id":2009,"filename":"removed.nss","change":"removed","before_size":0,"after_size":null},
            {"resref":"script","type_id":2009,"filename":"script.nss","change":"modified","before_size":2,"after_size":2}
        ])
    );
    assert_eq!(replies[1]["result"]["structuredContent"]["equal"], true);
    assert_eq!(replies[2]["result"]["isError"], true);
}

#[test]
fn trigger_transition_blueprint_and_placement() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("area.git");
    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["new", "git", "area", "-o"])
        .arg(&source)
        .output()
        .unwrap();
    assert!(result.status.success());
    let utt = dir.path().join("exit.utt");
    let git = dir.path().join("out.git");
    let replies = session(
        dir.path(),
        &[
            call(
                1,
                "kq_trigger_build",
                json!({"blueprint":{"resref":"exit","tag":"exit","transition":true},"output":utt}),
            ),
            call(2, "kq_export", json!({"target":utt})),
            call(
                3,
                "kq_trigger_add",
                json!({"target":source,"trigger":{"tag":"exit","template":"exit","position":[0,0,0],"geometry":[[0,0,0],[1,0,0],[0,1,0]],"transition":{"module":"dest","waypoint":"arrival"}},"output":git}),
            ),
            call(4, "kq_export", json!({"target":git})),
        ],
    );
    for r in &replies {
        assert_eq!(r["result"]["isError"], false, "{r}");
    }
    let read = |i: usize| -> Value {
        serde_json::from_str(replies[i]["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let blueprint = read(1);
    let fields = blueprint["fields"].as_array().unwrap();
    assert_eq!(
        fields.iter().find(|f| f["label"] == "Type").unwrap()["value"],
        1
    );
    let area = read(3);
    let fields = area["fields"].as_array().unwrap();
    let entry = &fields.iter().find(|f| f["label"] == "TriggerList").unwrap()["value"][0];
    let fields = entry["fields"].as_array().unwrap();
    let field = |name: &str| fields.iter().find(|f| f["label"] == name).unwrap();
    assert_eq!(field("LinkedToModule")["value"], "dest");
    assert_eq!(field("LinkedTo")["value"], "arrival");
    assert_eq!(field("LinkedToFlags")["value"], 2);
}

#[test]
fn install_diff_keeps_archive_and_override_copies_distinct() {
    use odyssey_formats::erf::{ArchiveKind, ErfFile, Resource};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let base = root.join("before");
    let modified = root.join("after");
    let input = root.join("bif-input");
    std::fs::create_dir_all(input.join("templates")).unwrap();
    for (root, payload) in [(&base, b"old"), (&modified, b"new")] {
        std::fs::write(input.join("templates/base.nss"), payload).unwrap();
        kq_edit::key_pack::key_pack(&input, root, false).unwrap();
        std::fs::create_dir(root.join("modules")).unwrap();
        std::fs::create_dir(root.join("Override")).unwrap();
        std::fs::write(root.join("Override/item.nss"), b"same").unwrap();

        let mut archive = ErfFile::create("level.mod", ArchiveKind::Mod);
        archive
            .upsert_resource(Resource {
                resref: "item".into(),
                res_type: 2009,
                reserved_erf: 0,
                reserved_rim: 0,
                data: payload.to_vec(),
            })
            .unwrap();
        std::fs::write(root.join("modules/level.mod"), archive.to_bytes().unwrap()).unwrap();
    }
    std::fs::write(modified.join("Override/add.nss"), []).unwrap();

    let compare = |id, other, source: Option<&str>| {
        let mut arguments = json!({"other": other});
        if let Some(source) = source {
            arguments["source"] = json!(source);
        }
        call(id, "kq_install_diff", arguments)
    };
    let replies = session(
        &base,
        &[
            compare(1, &modified, None),
            compare(2, &modified, Some("module-mod")),
            compare(3, &base, None),
            call(
                4,
                "kq_install_diff",
                json!({"other":modified,"format":"name-only","diff_filter":"A"}),
            ),
            call(
                5,
                "kq_install_diff",
                json!({"other":modified,"quiet":true,"diff_filter":"D"}),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{}", replies[0]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["changes"],
        json!([
            {"path":"data/templates.bif/base.nss","type_id":2009,"source":"chitin","change":"modified","before_size":3,"after_size":3},
            {"path":"modules/level.mod/item.nss","type_id":2009,"source":"module-mod","change":"modified","before_size":3,"after_size":3},
            {"path":"override/add.nss","type_id":2009,"source":"override","change":"added","before_size":null,"after_size":0},
        ])
    );
    assert_eq!(replies[1]["result"]["structuredContent"]["before_count"], 1);
    assert_eq!(
        replies[1]["result"]["structuredContent"]["changes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(replies[2]["result"]["structuredContent"]["equal"], true);

    assert_eq!(
        replies[3]["result"]["content"][0]["text"],
        "override/add.nss\n"
    );
    assert_eq!(
        replies[4]["result"]["structuredContent"]["different"],
        false
    );
    let bif_path = modified.join("data/templates.bif");
    let mut bif = std::fs::read(&bif_path).unwrap();
    bif[8..12].fill(0); // Keep the BIF header but remove its variable table.
    std::fs::write(bif_path, bif).unwrap();
    let replies = session(&base, &[compare(4, &modified, None)]);
    assert_eq!(replies[0]["result"]["isError"], true);
    assert!(replies[0]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("KEY entries have no matching BIF row"));
}

#[test]
fn delta_checks_ncs_bytes_for_files_and_shadowed_resources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let original = root.join("original.ncs");
    let candidate = root.join("no-extension");
    let input = root.join("input");
    let install = root.join("game");
    let left = b"NCS V1.0\x42\0\0\0\x0f\x20\0";
    let right = b"NCS V1.0\x42\0\0\0\x11\x2d\0\x20\0";
    std::fs::write(&original, left).unwrap();
    std::fs::write(&candidate, right).unwrap();
    std::fs::create_dir_all(input.join("scripts")).unwrap();
    std::fs::write(input.join("scripts/test.ncs"), right).unwrap();
    kq_edit::key_pack::key_pack(&input, &install, false).unwrap();
    std::fs::create_dir_all(install.join("Override")).unwrap();
    std::fs::write(install.join("Override/test.ncs"), left).unwrap();

    let replies = session(
        &install,
        &[
            call(1, "kq_delta", json!({"left": original, "right": original})),
            call(2, "kq_delta", json!({"left": original, "right": candidate})),
            call(3, "kq_delta", json!({"left": "test.ncs", "shadow": true})),
            call(
                4,
                "kq_delta",
                json!({"left":"test.ncs","shadow":true,"disasm":true,"diff_regex":"NOP","context":0}),
            ),
            call(
                5,
                "kq_delta",
                json!({"left":"test.ncs","shadow":true,"quiet":true}),
            ),
        ],
    );
    for reply in &replies {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    assert!(replies[3]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("NOP"));
    assert_eq!(replies[4]["result"]["structuredContent"]["different"], true);
    let same = &replies[0]["result"]["structuredContent"];
    assert_eq!(same["schema"], "kq-delta-1");
    assert_eq!(same["equal"], true);
    assert_eq!(same["ncs"]["exact"], true);
    assert!(same["ncs"]["first_difference"].is_null());
    assert_eq!(
        same["ncs"]["left"]["sha256"],
        "e266369b22f1916905d82d222a4e897cf2530d231db136dc1ae8666653f4ca08"
    );
    let changed = &replies[1]["result"]["structuredContent"];
    assert_eq!(changed["equal"], false);
    let details = &changed["ncs"];
    assert_eq!(details, &replies[2]["result"]["structuredContent"]["ncs"]);
    assert_eq!(details["first_difference"]["offset"], 12);
    assert_eq!(details["first_code_difference"]["offset"], 13);
    assert_eq!(details["left"]["code_location"]["op"], "RETN");
    assert_eq!(details["right"]["code_location"]["op"], "NOP");
}

#[test]
fn diff_detects_a_trailer_even_when_decoded_ops_are_empty() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("left.ncs");
    let b = dir.path().join("right.ncs");
    std::fs::write(&a, b"NCS V1.0\x42\0\0\0\x0f\x20\0").unwrap();
    std::fs::write(&b, b"NCS V1.0\x42\0\0\0\x0f\x20\0\0").unwrap();
    for name in ["delta", "diff", "compare"] {
        let output = Command::new(env!("CARGO_BIN_EXE_kq"))
            .arg(name)
            .arg(&a)
            .arg(&b)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(5));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["equal"], false);
        assert_eq!(report["ops"], json!([]));
        assert_eq!(report["ncs"]["first_difference"]["offset"], 15);
        assert_eq!(report["ncs"]["left"]["code_location"]["kind"], "eof");
        assert_eq!(report["ncs"]["right"]["code_location"]["kind"], "trailer");
    }
    let text = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["--text", "diff"])
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    let rendered = String::from_utf8(text.stdout).unwrap();
    assert!(rendered.contains("file offset 15"));
    assert!(!rendered.contains("(no changes)"));

    // Byte sniffing, not filenames, selects NCS diagnostics.
    std::fs::write(&a, r#"{"id":1}"#).unwrap();
    std::fs::write(&b, r#"{"id":2}"#).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("diff")
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(5));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report.get("ncs").is_none());
    assert_eq!(report["changes"], 1);
    assert_eq!(report["ops"][0]["path"], "/id");
}

#[test]
fn diff_line_views_and_context() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("old.nss");
    let b = dir.path().join("new.nss");
    std::fs::write(&a, "before\nold\nafter\n").unwrap();
    std::fs::write(&b, "before\nnew\nafter\n").unwrap();
    let run = |flags: &[&str]| {
        let r = Command::new(env!("CARGO_BIN_EXE_kq"))
            .arg("diff")
            .args(flags)
            .arg(&a)
            .arg(&b)
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(5), "{:?}", r.stderr);
        String::from_utf8(r.stdout).unwrap()
    };
    let short = run(&["-U0"]);
    assert!(short.ends_with("@@ -2 +2 @@\n-old\n+new\n"));
    assert_eq!(short, run(&["--unified=0"]));
    assert_eq!(
        short,
        run(&["--format=udiff", "-U", "0", "--diff-algorithm=patience"])
    );
    assert!(run(&["-u"]).contains(" before\n-old\n+new\n after\n"));
    assert!(run(&["--numstat"]).starts_with("1\t1\t"));
    assert!(run(&["--stat"]).ends_with("| +1 -1\n"));
    let out = dir.path().join("changes.diff");
    assert_eq!(run(&["--udiff", "-o", out.to_str().unwrap()]), "");
    assert_eq!(std::fs::read_to_string(out).unwrap(), run(&["-u"]));
    let replies = session(
        dir.path(),
        &[call(
            1,
            "kq_delta",
            json!({"left":a,"right":b,"format":"unified","context":0}),
        )],
    );
    assert_eq!(replies[0]["result"]["content"][0]["text"], short);
    std::fs::write(&a, r#"{"a":1,"b":2}"#).unwrap();
    std::fs::write(&b, r#"{"a":1,"b":3}"#).unwrap();
    assert!(run(&["--udiff"]).contains("-  \"b\": 2\n+  \"b\": 3"));
    std::fs::write(&a, b"{\0\xff").unwrap();
    std::fs::write(&b, b"{\0\xfe").unwrap();
    assert!(run(&["--hex"]).contains("-00000000: 7b 00 ff"));
}

#[test]
fn diff_instructions_and_hidden_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.ncs");
    let b = dir.path().join("b.ncs");
    let left = b"NCS V1.0\x42\0\0\0\x0f\x20\0";
    std::fs::write(&a, left).unwrap();
    let run = |flag: &str, data: &[u8], code| {
        std::fs::write(&b, data).unwrap();
        let r = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["diff", flag])
            .arg(&a)
            .arg(&b)
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(code));
        String::from_utf8(r.stdout).unwrap()
    };
    assert_eq!(run("-u", left, 0), "");
    let patch = run("--disasm", b"NCS V1.0\x42\0\0\0\x11\x2d\0\x20\0", 5);
    assert!(patch.contains("NOP") && patch.contains("RETN"));
    let trailer = [left.as_slice(), &[0]].concat();
    assert_eq!(run("-u", &trailer, 5), run("--hex", &trailer, 5));
    assert!(run("-u", &trailer, 5).contains("(hex)"));
}

#[test]
fn reconstruction_is_read_only_and_handles_header_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let script = tmp.path().join("helper.nss");
    let table = tmp.path().join("nwscript.nss");
    let cache = tmp.path().join("forbidden.json");
    std::fs::write(&script, "void Helper() {}").unwrap();
    std::fs::write(&table, "").unwrap();
    let replies = session(
        tmp.path(),
        &[
            call(
                1,
                "kq_reconstruct",
                json!({"game":"k1", "target":script, "nwscript":table, "no_includes":true, "include_dir":["--test", "second"]}),
            ),
            call(
                2,
                "kq_reconstruct",
                json!({"game":"k1", "target":script, "nwscript":table, "db_cache":cache}),
            ),
            call(
                3,
                "kq_reconstruct",
                json!({"game":"k1", "target":script, "nwscript":table, "compiler":"--foo"}),
            ),
        ],
    );
    assert_eq!(
        replies[0]["result"]["structuredContent"]["status"], "include_file",
        "{replies:?}"
    );
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], true);
    }
    assert!(!cache.exists());
}

#[test]
fn model_build_accepts_decoded_effect_json_over_cli_and_mcp() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let source = dir.join("source.mdl");
    let original = dir.join("original");
    let input = dir.join("model.json");
    let cli = dir.join("cli");
    let mcp = dir.join("mcp");
    std::fs::write(
        &source,
        "newmodel spark\nclassification effect\nbeginmodelgeom spark\n\
         node dummy spark\nparent NULL\nendnode\n\
         node emitter plume\nparent spark\ntexture glow\nemitterreserved 63\nbirthrate 4\nendnode\n\
         endmodelgeom spark\nnewanim pulse spark\nlength 1\nanimroot spark\n\
         node dummy spark\nparent NULL\norientationkey 2\n0 0 0 1 0\n1 0 0 1 1.25\nendnode\n\
         node dummy plume\nparent spark\norientationpackedkey 2\n0 0x7fdffbff\n1 0xd01ffbff\nendnode\n\
         doneanim pulse spark\ndonemodel spark\n",
    )
    .unwrap();
    let kq = env!("CARGO_BIN_EXE_kq");
    let build = |source: &std::path::Path, format, dest: &std::path::Path| {
        let result = Command::new(kq)
            .args([
                "model-build",
                "--game",
                "k1",
                "--input-format",
                format,
                "--input",
            ])
            .arg(source)
            .arg("--output")
            .arg(dest)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    build(&source, "ascii", &original);
    let decoded = Command::new(kq)
        .arg("cat")
        .arg(original.join("spark.mdl"))
        .output()
        .unwrap();
    assert!(decoded.status.success(), "{decoded:?}");
    let document: Value = serde_json::from_slice(&decoded.stdout).unwrap();
    let animation_root = &document["content"]["animations"][0]["nodes"][0];
    assert!(animation_root["controllers"][0]
        .get("packed_orientation_words")
        .is_none());
    assert_eq!(
        animation_root["children"][0]["controllers"][0]["packed_orientation_words"],
        json!([0x7fdffbff_u32, 0xd01ffbff_u32])
    );
    std::fs::write(&input, decoded.stdout).unwrap();
    build(&input, "model-json", &cli);
    for dry_run in [true, false] {
        let reply = session(
            &dir,
            &[call(
                1,
                "kq_model_build",
                json!({
                    "game":"k1", "input":input, "input_format":"model-json",
                    "output":mcp, "dry_run":dry_run
                }),
            )],
        );
        assert_eq!(reply[0]["result"]["isError"], false, "{reply:?}");
        assert_eq!(mcp.exists(), !dry_run);
    }
    for member in ["spark.mdl", "spark.mdx"] {
        let expected = std::fs::read(original.join(member)).unwrap();
        assert_eq!(std::fs::read(cli.join(member)).unwrap(), expected);
        assert_eq!(std::fs::read(mcp.join(member)).unwrap(), expected);
    }
}

#[test]
fn model_build_accepts_static_ascii_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("floor.mdl");
    let output = dir.path().join("compiled");
    std::fs::write(
        &input,
        "newmodel floor\nbeginmodelgeom floor\nnode dummy floor\nparent NULL\nendnode\n\
         node trimesh mesh\nparent floor\nbitmap stone\nverts 3\n0 0 0\n1 0 0\n0 1 0\n\
         tverts 3\n0 0\n1 0\n0 1\nfaces 1\n0 1 2 1 0 1 2 1\nendnode\n\
         endmodelgeom floor\ndonemodel floor\n",
    )
    .unwrap();
    let request = |dry_run| {
        call(
            1,
            "kq_model_build",
            json!({"game":"k2","input":input,"input_format":"ascii","output":output,"dry_run":dry_run}),
        )
    };
    let preview = session(dir.path(), &[request(true)]);
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert!(!output.exists());
    let result = session(dir.path(), &[request(false)]);
    assert_eq!(result[0]["result"]["isError"], false, "{result:?}");
    let mdl = std::fs::read(output.join("floor.mdl")).unwrap();
    let mdx = std::fs::read(output.join("floor.mdx")).unwrap();
    let model = kq_format::mdl::read_with_mdx(&mdl, &mdx, &input).unwrap();
    assert_eq!(model.game, "k2");
    let root = model.root.unwrap();
    let mesh = root.children[0].mesh.as_ref().unwrap();
    assert_eq!(mesh.faces.len(), 1);
    assert_eq!(mesh.tverts.len(), 3);

    std::fs::remove_file(output.join("floor.mdx")).unwrap();
    std::fs::write(output.join("FLOOR.MDX"), &mdx).unwrap();
    let inspected = session(
        dir.path(),
        &[call(
            1,
            "kq_cat",
            json!({"resref":"floor.mdl","from":output.join("floor.mdl")}),
        )],
    );
    assert_eq!(inspected[0]["result"]["isError"], false, "{inspected:?}");
    let uvs = &inspected[0]["result"]["structuredContent"]["content"]["root"]["children"][0]
        ["mesh"]["tverts"];
    assert_eq!(uvs.as_array().unwrap().len(), 3);

    let exported = session(
        dir.path(),
        &[call(
            1,
            "kq_cat",
            json!({"resref":"floor.mdl","from":output.join("floor.mdl"),"format":"mdl-ascii"}),
        )],
    );
    assert_eq!(exported[0]["result"]["isError"], false, "{exported:?}");
    let ascii = exported[0]["result"]["structuredContent"]["ascii"]
        .as_str()
        .unwrap();
    let rebuilt = dir.path().join("rebuilt");
    std::fs::write(&input, ascii).unwrap();
    let result = session(
        dir.path(),
        &[call(
            1,
            "kq_model_build",
            json!({"game":"k2","input":input,"input_format":"ascii","output":rebuilt}),
        )],
    );
    assert_eq!(result[0]["result"]["isError"], false, "{result:?}");
    assert_eq!(std::fs::read(rebuilt.join("floor.mdl")).unwrap(), mdl);
    assert_eq!(std::fs::read(rebuilt.join("floor.mdx")).unwrap(), mdx);
}

#[test]
fn exports_an_indexed_model_with_its_companion_in_another_bif() {
    let dir = tempfile::tempdir().unwrap();
    for game in ["k1", "k2"] {
        let root = dir.path().join(game);
        let layout = dir.path().join(format!("{game}.json"));
        std::fs::write(
            &layout,
            json!({
                "game": game,
                "files": ["data/models.bif", "data/geometry.bif"],
                "bif_members": {
                    "data/models.bif": ["splitroom.mdl"],
                    "data/geometry.bif": ["splitroom.mdx"]
                }
            })
            .to_string(),
        )
        .unwrap();
        let generated = session(
            dir.path(),
            &[call(
                1,
                "kq_init_game",
                json!({"game": game, "output": root, "layout": layout}),
            )],
        );
        assert_eq!(generated[0]["result"]["isError"], false, "{generated:?}");

        // The selected MDL belongs to chitin.key, so a loose MDX must not win.
        std::fs::write(root.join("override/splitroom.mdx"), b"not the companion").unwrap();
        let exported = session(
            &root,
            &[call(
                1,
                "kq_cat",
                json!({"resref": "splitroom.mdl", "format": "mdl-ascii"}),
            )],
        );
        assert_eq!(exported[0]["result"]["isError"], false, "{exported:?}");
        let ascii = exported[0]["result"]["structuredContent"]["ascii"]
            .as_str()
            .unwrap();
        assert!(ascii.contains("newmodel splitroom"));
    }
}

#[test]
fn mcp_journal_previews_and_edits_one_completion_flag() {
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("example.jrl");
    let output = dir.path().join("edited.jrl");
    let mut file = GffFile::new_file("JRL ", "example.jrl");
    let mut entry = GffStruct::new();
    entry.add_field(GffField::new("ID", FieldValue::Dword(10)));
    entry.add_field(GffField::new("End", FieldValue::Word(0)));
    entry.add_field(GffField::new("XP_Percentage", FieldValue::Float(0.25)));
    let mut quest = GffStruct::new();
    quest.add_field(GffField::new(
        "Tag",
        FieldValue::ExoString("Example".into()),
    ));
    quest.add_field(GffField::new("Picture", FieldValue::Word(12)));
    quest.add_field(GffField::new("EntryList", FieldValue::List(vec![entry])));
    file.root
        .add_field(GffField::new("Categories", FieldValue::List(vec![quest])));
    let original = file.to_bytes().unwrap();
    std::fs::write(&target, &original).unwrap();
    let args = json!({
        "target": target, "quest": "example", "entry": 10,
        "state": "completed", "output": output,
    });
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let replies = session(
        dir.path(),
        &[
            call(1, "kq_journal_show", json!({"target": target})),
            call(2, "kq_journal_set_end", preview),
        ],
    );
    let quest = &replies[0]["result"]["structuredContent"]["quests"][0];
    assert_eq!(quest["picture"], 12);
    assert_eq!(quest["entries"][0]["xp_percentage"], 0.25);
    assert_eq!(replies[1]["result"]["structuredContent"]["changes"], 1);
    assert!(!output.exists());

    let applied = session(dir.path(), &[call(3, "kq_journal_set_end", args)]);
    assert_eq!(applied[0]["result"]["isError"], false);
    assert!(file
        .change_field_value(r"Categories\0\EntryList\0\End", "1")
        .unwrap());
    assert_eq!(std::fs::read(output).unwrap(), file.to_bytes().unwrap());
    assert_eq!(std::fs::read(target).unwrap(), original);
}

#[test]
fn mcp_texture_conversion_exports_one_compressed_mip() {
    use odyssey_formats::tpc::{PixelFormat, Texture};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let replies = session(
        dir.path(),
        &[call(1, "kq_init_game", json!({"game":"k1","output":root}))],
    );
    assert_eq!(replies[0]["result"]["isError"], false);
    let input = root.join("override/example.tpc");
    let output = dir.path().join("example.tga");
    let mut block = [0; 16];
    block[..2].copy_from_slice(&[250, 3]);
    block[2..8].copy_from_slice(&[0x92, 0x24, 0x49, 0x92, 0x24, 0x49]);
    block[8..10].copy_from_slice(&0xf800u16.to_le_bytes());
    let mut texture = Texture::new(4, 4, PixelFormat::Bc3, block.to_vec());
    texture.levels.push(block.to_vec());
    let original = texture.to_bytes().unwrap();
    std::fs::write(&input, &original).unwrap();

    let args =
        json!({"input":"example.tpc", "from":"override", "to":"tga", "output": output, "level": 1});
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let replies = session(&root, &[call(1, "kq_texture_convert", preview)]);
    assert_eq!(replies[0]["result"]["isError"], false);
    assert!(!output.exists());

    let replies = session(&root, &[call(2, "kq_texture_convert", args)]);
    assert_eq!(replies[0]["result"]["isError"], false);
    let data = std::fs::read(output).unwrap();
    assert_eq!(&data[12..18], &[2, 0, 2, 0, 32, 8]);
    assert_eq!(&data[18..], [0, 0, 255, 214].repeat(4));
    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn mcp_texture_conversion_exports_one_flipbook_frame() {
    use odyssey_formats::tpc::{Flipbook, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("cycle.tpc");
    let output = dir.path().join("frame.tga");
    let original = Flipbook::new(
        2,
        2,
        PixelFormat::Bc1,
        vec![
            vec![vec![0; 8]; 2],
            vec![vec![0xe0, 7, 0, 0, 0, 0, 0, 0]; 2],
        ],
        b"proceduretype cycle\r\nnumx 2\r\nnumy 1\r\nfps 10\r\n".to_vec(),
    )
    .to_bytes()
    .unwrap();
    std::fs::write(&input, &original).unwrap();
    let args = json!({"input":input,"output":output,"to":"tga","frame":1,"level":1});
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(1, "kq_texture_convert", preview)]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["source_frame_grid"],
        json!({
            "columns":2,"rows":1,"frames_per_second":10.0
        })
    );
    assert!(!output.exists());
    let replies = session(dir.path(), &[call(2, "kq_texture_convert", args)]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["exported_frame"],
        1
    );
    assert_eq!(&std::fs::read(&output).unwrap()[18..], &[0, 255, 0, 255]);
    assert_eq!(std::fs::read(&input).unwrap(), original);

    let mut legacy = original;
    let rate = legacy
        .windows(6)
        .rposition(|part| part == b"fps 10")
        .unwrap();
    legacy.remove(rate + 2);
    std::fs::write(&input, &legacy).unwrap();
    let recovered_output = dir.path().join("legacy.tga");
    let mut recovery =
        json!({"input":input,"output":recovered_output,"to":"tga","frame":1,"level":1});
    let strict = session(
        dir.path(),
        &[call(3, "kq_texture_convert", recovery.clone())],
    );
    assert_eq!(strict[0]["result"]["isError"], true);
    assert!(!recovered_output.exists());

    recovery["compatible"] = json!(true);
    let compatible = session(dir.path(), &[call(4, "kq_texture_convert", recovery)]);
    assert_eq!(
        compatible[0]["result"]["structuredContent"]["source_frame_grid"]["uses_legacy_rate"],
        true
    );
    assert_eq!(
        std::fs::read(&recovered_output).unwrap(),
        std::fs::read(&output).unwrap()
    );
    assert_eq!(std::fs::read(&input).unwrap(), legacy);
}

#[test]
fn mcp_texture_conversion_places_flipbook_frames_in_top_origin_sheet() {
    use odyssey_formats::tpc::{Flipbook, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("cycle.tpc");
    let output = dir.path().join("sheet.tga");
    let frame = |bottom: u16, top: u16| {
        let mut block = vec![0; 8];
        block[..2].copy_from_slice(&bottom.to_le_bytes());
        block[2..4].copy_from_slice(&top.to_le_bytes());
        block[5] = 5;
        vec![block.clone(), block]
    };
    let source = Flipbook::new(
        2,
        2,
        PixelFormat::Bc1,
        vec![frame(0xf800, 0x07e0), frame(0xffe0, 0x001f)],
        b"proceduretype cycle\r\nnumx 2\r\nnumy 1\r\nfps 10\r\n".to_vec(),
    )
    .to_bytes()
    .unwrap();
    std::fs::write(&input, &source).unwrap();

    let responses = session(
        dir.path(),
        &[call(
            1,
            "kq_texture_convert",
            json!({
                "input":input,"output":output,"to":"tga","sheet":true
            }),
        )],
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["exported_sheet"],
        true
    );
    let data = std::fs::read(output).unwrap();
    assert_eq!(&data[12..18], &[4, 0, 2, 0, 32, 40]);
    assert_eq!(
        &data[18..],
        &[
            [0, 255, 0, 255],
            [0, 255, 0, 255],
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
            [0, 0, 255, 255],
            [0, 255, 255, 255],
            [0, 255, 255, 255],
        ]
        .concat()
    );
}

#[test]
fn mcp_texture_conversion_compresses_tga_with_odd_mip_dimensions() {
    use odyssey_formats::tpc::{PixelFormat, Texture};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("artwork.tga");
    let output = dir.path().join("artwork.tpc");
    let mut tga = vec![0; 18];
    tga[2] = 2;
    tga[12..18].copy_from_slice(&[7, 0, 5, 0, 32, 8]);
    tga.extend_from_slice(&[0, 0, 255, 218].repeat(35));
    std::fs::write(&input, &tga).unwrap();
    let request = json!({
        "input":input,"output":output,"to":"tpc","compression":"bc3","mipmaps":true
    });
    let mut preview = request.clone();
    preview["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(1, "kq_texture_convert", preview)]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["generated_mip_levels"],
        3
    );
    assert!(!output.exists());
    let replies = session(dir.path(), &[call(2, "kq_texture_convert", request)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let texture = Texture::parse(&std::fs::read(output).unwrap()).unwrap();
    assert_eq!(texture.format, PixelFormat::Bc3);
    for (level, (width, height)) in [(7, 5), (3, 2), (1, 1)].into_iter().enumerate() {
        let mip = texture.decode_mip(level).unwrap();
        assert_eq!((mip.width, mip.height), (width, height));
        assert!(mip.pixels.chunks_exact(4).all(|p| p == [255, 0, 0, 218]));
    }
    assert_eq!(std::fs::read(input).unwrap(), tga);
}

#[test]
fn mcp_texture_convert_preserves_dx10_metadata_and_guards_alpha() {
    use odyssey_formats::dds::{self, AlphaMode, Dx10};
    use odyssey_formats::tpc::{PixelFormat, Texture};

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.dds");
    let dds_output = dir.path().join("rewrapped.dds");
    let tpc_output = dir.path().join("native.tpc");
    let blocks = [[0u8; 16]];
    let mut metadata = Dx10 {
        srgb: true,
        alpha_mode: AlphaMode::Premultiplied,
    };
    let write_dds = |metadata| {
        let source = dds::encode_dx10(4, 4, PixelFormat::Bc3, &blocks, metadata).unwrap();
        std::fs::write(&input, source).unwrap();
    };
    let request = |id, to, output| {
        call(
            id,
            "kq_texture_convert",
            json!({"input":input,"to":to,"output":output}),
        )
    };
    write_dds(metadata);

    let replies = session(
        dir.path(),
        &[
            request(1, "dds", &dds_output),
            request(2, "tpc", &tpc_output),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[1]["result"]["isError"], true, "{replies:?}");
    assert!(!tpc_output.exists());
    let bytes = std::fs::read(&dds_output).unwrap();
    let rewrapped = dds::Texture::parse(&bytes).unwrap();
    assert_eq!(rewrapped.dx10, Some(metadata));
    assert_eq!(rewrapped.levels, [&blocks[0][..]]);

    metadata.alpha_mode = AlphaMode::Straight;
    write_dds(metadata);
    let replies = session(dir.path(), &[request(3, "tpc", &tpc_output)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let native = Texture::parse(&std::fs::read(tpc_output).unwrap()).unwrap();
    assert_eq!(native.levels, [blocks[0].to_vec()]);
}

#[test]
fn mcp_texture_convert_preserves_explicit_txi_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.tga");
    let sidecar = dir.path().join("input.txi");
    let texture = dir.path().join("output.tpc");
    let extracted = dir.path().join("output.txi");
    let mut tga = [0; 18].to_vec();
    tga[2] = 2;
    tga[12] = 1;
    tga[14] = 1;
    tga[16] = 24;
    tga.extend([10, 20, 30]);
    std::fs::write(&input, tga).unwrap();
    let txi = b"blending additive\r\nclamp 1\r\n\0\0";
    std::fs::write(&sidecar, txi).unwrap();

    let import = json!({"input":input,"txi":sidecar,"to":"tpc","output":texture});
    let replies = session(dir.path(), &[call(1, "kq_texture_convert", import)]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["embedded_txi_bytes"],
        txi.len()
    );
    assert!(std::fs::read(&texture).unwrap().ends_with(txi));

    let mut export = json!({"input":texture,"to":"txi","output":extracted,"dry_run":true});
    let replies = session(dir.path(), &[call(2, "kq_texture_convert", export.clone())]);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["source_txi_bytes"],
        txi.len()
    );
    assert!(!extracted.exists());

    export["dry_run"] = json!(false);
    let replies = session(dir.path(), &[call(3, "kq_texture_convert", export)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(std::fs::read(extracted).unwrap(), txi);
}

#[test]
fn mcp_flipbook_build_preserves_frame_sequence_and_mips() {
    use odyssey_formats::dds;
    use odyssey_formats::tpc::{Flipbook, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.dds");
    let second = dir.path().join("second.dds");
    let output = dir.path().join("effect.tpc");
    let red = vec![0, 0xf8, 0, 0, 0, 0, 0, 0];
    let green = vec![0xe0, 7, 0, 0, 0, 0, 0, 0];
    let first_levels = vec![red; 3];
    let second_levels = vec![green; 3];
    std::fs::write(
        &first,
        dds::encode(4, 4, PixelFormat::Bc1, &first_levels).unwrap(),
    )
    .unwrap();
    std::fs::write(
        &second,
        dds::encode(4, 4, PixelFormat::Bc1, &second_levels).unwrap(),
    )
    .unwrap();
    let args = json!({
        "frames":[second,first],"columns":2,"rows":1,"fps":12.5,"output":output
    });
    let mut preview = args.clone();
    preview["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(1, "kq_flipbook_build", preview)]);
    assert_eq!(replies[0]["result"]["structuredContent"]["frames"], 2);
    assert!(!output.exists());

    let replies = session(dir.path(), &[call(2, "kq_flipbook_build", args)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let tpc = Flipbook::parse(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(tpc.frames, vec![second_levels, first_levels]);
    assert_eq!(tpc.grid().unwrap().frames_per_second, 12.5);
}

#[test]
fn mcp_flipbook_build_splits_tga_sheet_in_playback_order() {
    use odyssey_formats::tpc::{Flipbook, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let sheet = dir.path().join("sheet.tga");
    let output = dir.path().join("effect.tpc");
    let colors = [
        [255, 0, 0, 64],
        [0, 255, 0, 128],
        [0, 0, 255, 192],
        [255, 255, 0, 255],
    ];
    let mut tga = vec![0; 18];
    tga[2] = 2;
    tga[12] = 8;
    tga[14] = 4;
    tga[16] = 32;
    tga[17] = 0x28;
    for y in 0..4 {
        for x in 0..8 {
            let [r, g, b, a] = colors[(y / 2) * 2 + x / 4];
            tga.extend_from_slice(&[b, g, r, a]);
        }
    }
    std::fs::write(&sheet, tga).unwrap();
    let mut args = json!({
        "sheet":sheet,"columns":2,"rows":2,"fps":12.5,"output":output,"dry_run":true
    });
    let preview = session(dir.path(), &[call(1, "kq_flipbook_build", args.clone())]);
    assert_eq!(preview[0]["result"]["structuredContent"]["mip_levels"], 2);
    assert!(!output.exists());
    args["dry_run"] = json!(false);
    let replies = session(dir.path(), &[call(2, "kq_flipbook_build", args)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let sheet_tpc = std::fs::read(&output).unwrap();
    let tpc = Flipbook::parse(&sheet_tpc).unwrap();
    assert_eq!(
        (tpc.frame_width, tpc.frame_height, tpc.format),
        (4, 2, PixelFormat::Bc3)
    );
    for (frame, color) in colors.iter().enumerate() {
        let mip = tpc.decode_frame_mip(frame, 1).unwrap();
        assert!(mip.pixels.chunks_exact(4).all(|pixel| pixel == color));
    }

    let frames: Vec<_> = colors
        .iter()
        .enumerate()
        .map(|(index, &[r, g, b, a])| {
            let frame = dir.path().join(format!("frame-{index}.tga"));
            let mut pixels = vec![0; 18];
            pixels[2] = 10;
            pixels[12] = 4;
            pixels[14] = 2;
            pixels[16] = 32;
            pixels[17] = 0x28;
            pixels.extend_from_slice(&[0x87, b, g, r, a]);
            std::fs::write(&frame, pixels).unwrap();
            frame
        })
        .collect();
    let ordered = dir.path().join("ordered.tpc");
    let mut request = json!({
        "frames":frames,"compression":"bc3","columns":2,"rows":2,"fps":12.5,"output":ordered
    });
    let reply = session(dir.path(), &[call(3, "kq_flipbook_build", request.clone())]);
    assert_eq!(reply[0]["result"]["isError"], false, "{reply:?}");
    assert_eq!(std::fs::read(&ordered).unwrap(), sheet_tpc);

    request["frames"][3] = json!(sheet);
    let reply = session(dir.path(), &[call(4, "kq_flipbook_build", request)]);
    assert_eq!(reply[0]["result"]["isError"], true, "{reply:?}");
    assert_eq!(std::fs::read(ordered).unwrap(), sheet_tpc);
}

#[test]
fn mcp_flipbook_build_trims_only_optional_rectangular_mips() {
    use odyssey_formats::dds;
    use odyssey_formats::tpc::{Flipbook, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let frame = dir.path().join("frame.dds");
    let output = dir.path().join("effect.tpc");
    let levels = [vec![1; 16], vec![2; 8], vec![3; 8], vec![4; 8]];
    let write_dds =
        |mips| std::fs::write(&frame, dds::encode(8, 4, PixelFormat::Bc1, mips).unwrap()).unwrap();
    write_dds(&levels);

    let mut args = json!({
        "frames":[frame],"columns":1,"rows":1,"fps":12.5,"output":output
    });
    let replies = session(dir.path(), &[call(1, "kq_flipbook_build", args.clone())]);
    assert_eq!(replies[0]["result"]["isError"], true, "{replies:?}");
    assert!(!output.exists());

    args["trim_mip_tail"] = json!(true);
    args["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(2, "kq_flipbook_build", args.clone())]);
    assert_eq!(replies[0]["result"]["structuredContent"]["mip_levels"], 3);
    assert_eq!(
        replies[0]["result"]["structuredContent"]["omitted_mip_levels"],
        1
    );
    assert!(!output.exists());

    args["dry_run"] = json!(false);
    write_dds(&levels[..2]);
    let replies = session(dir.path(), &[call(3, "kq_flipbook_build", args.clone())]);
    assert_eq!(replies[0]["result"]["isError"], true, "{replies:?}");
    assert!(!output.exists());

    write_dds(&levels);
    let replies = session(dir.path(), &[call(4, "kq_flipbook_build", args)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let texture = Flipbook::parse(&std::fs::read(output).unwrap()).unwrap();
    assert_eq!(texture.frames, [levels[..3].to_vec()]);
}

#[test]
fn mcp_cubemap_build_preserves_native_face_order() {
    use odyssey_formats::dds;
    use odyssey_formats::tpc::{Cubemap, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("reflection.tpc");
    let colors = [0xf800u16, 0x07e0, 0x001f, 0xffff, 0xffe0, 0xf81f];
    let faces = colors.map(|color| {
        let mut block = vec![0; 8];
        block[..2].copy_from_slice(&color.to_le_bytes());
        vec![block]
    });
    let mut paths = Vec::new();
    for (index, face) in faces.iter().enumerate() {
        let path = dir.path().join(format!("face-{index}.dds"));
        let bytes = dds::encode(4, 4, PixelFormat::Bc1, face).unwrap();
        std::fs::write(&path, bytes).unwrap();
        paths.push(path);
    }

    let request = json!({"output":output,"faces":paths});
    let mut preview = request.clone();
    preview["dry_run"] = json!(true);
    let replies = session(dir.path(), &[call(1, "kq_cubemap_build", preview)]);
    assert_eq!(replies[0]["result"]["structuredContent"]["faces"], 6);
    assert!(!output.exists());

    let replies = session(dir.path(), &[call(2, "kq_cubemap_build", request)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let result = Cubemap::parse(&std::fs::read(output).unwrap()).unwrap();
    assert_eq!(result.faces, faces);
}

#[test]
fn mcp_cubemap_build_compresses_tga_faces_with_full_mips() {
    use odyssey_formats::tpc::{Cubemap, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("reflection.tpc");
    let colors = [
        [255, 0, 0, 64],
        [0, 255, 0, 128],
        [0, 0, 255, 192],
        [255, 255, 255, 255],
        [255, 255, 0, 128],
        [255, 0, 255, 64],
    ];
    let paths: Vec<_> = colors
        .iter()
        .enumerate()
        .map(|(index, &[r, g, b, a])| {
            let path = dir.path().join(format!("face-{index}.tga"));
            let mut tga = vec![0; 18];
            tga[2] = 10;
            tga[12] = 4;
            tga[14] = 4;
            tga[16] = 32;
            tga[17] = 0x28;
            tga.extend_from_slice(&[0x8f, b, g, r, a]);
            std::fs::write(&path, tga).unwrap();
            path
        })
        .collect();

    let request = json!({"output":output,"faces":paths,"compression":"bc3"});
    let replies = session(dir.path(), &[call(1, "kq_cubemap_build", request)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[0]["result"]["structuredContent"]["mip_levels"], 3);
    let cube = Cubemap::parse(&std::fs::read(output).unwrap()).unwrap();
    assert_eq!((cube.side, cube.format), (4, PixelFormat::Bc3));
    for (index, color) in colors.iter().enumerate() {
        assert_eq!(
            cube.decode_face_mip(index, 2).unwrap().pixels.as_ref(),
            color
        );
    }
}

#[test]
fn mcp_cubemap_strip_preserves_native_face_order() {
    use odyssey_formats::tpc::{Cubemap, PixelFormat};

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.tpc");
    let strip = dir.path().join("faces.tga");
    let rebuilt = dir.path().join("rebuilt.tpc");
    let colors = [0xf800u16, 0x07e0, 0x001f, 0xffff, 0xffe0, 0xf81f];
    let faces = colors.map(|color| {
        let mut block = vec![0; 8];
        block[..2].copy_from_slice(&color.to_le_bytes());
        vec![block]
    });
    let mut original = Cubemap::new(4, PixelFormat::Bc1, faces);
    original.txi = b"cube 1\r\n".to_vec();
    std::fs::write(&source, original.to_bytes().unwrap()).unwrap();

    let export = json!({"input":source,"output":strip,"to":"tga","cube_strip":true});
    let replies = session(dir.path(), &[call(1, "kq_texture_convert", export)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        replies[0]["result"]["structuredContent"]["exported_cube_strip"],
        true
    );
    let tga = std::fs::read(&strip).unwrap();
    assert_eq!(&tga[12..16], &[4, 0, 24, 0]);

    let import = json!({"output":rebuilt,"sheet":strip,"compression":"bc1"});
    let replies = session(dir.path(), &[call(2, "kq_cubemap_build", import)]);
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let cube = Cubemap::parse(&std::fs::read(rebuilt).unwrap()).unwrap();
    assert_eq!(cube.faces[0].len(), 3);
    for face in 0..6 {
        assert_eq!(
            original.decode_face_mip(face, 0).unwrap().pixels,
            cube.decode_face_mip(face, 0).unwrap().pixels
        );
    }
}

#[test]
fn install_layout_preserves_physical_override_layout_and_visibility_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let output = dir.path().join("generated");
    let layout = dir.path().join("loose-room-layout.json");
    let [init] = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game":"k2","output":source}),
        )],
    )
    .try_into()
    .unwrap();
    assert_eq!(init["result"]["isError"], false, "{init:?}");
    let lyt = b"beginlayout\nroomcount 3\nRoomA 8 9 10\n**** 0 0 0\nRoomA 0 1 2\ntrackcount 0\nobstaclecount 0\ndoorhookcount 0\ndonelayout\n";
    let vis = b"RoomA 1\n  RoomB\nRoomB 0\n";
    std::fs::write(source.join("override/Relay.LYT"), lyt).unwrap();
    std::fs::write(source.join("override/Relay.VIS"), vis).unwrap();

    let [export] = session(
        &source,
        &[call(
            2,
            "kq_install_layout",
            json!({"room_shapes":true,"output":layout}),
        )],
    )
    .try_into()
    .unwrap();
    assert_eq!(export["result"]["isError"], false, "{export:?}");
    let shape: Value = serde_json::from_slice(&std::fs::read(&layout).unwrap()).unwrap();
    assert_eq!(
        shape["loose_room_shapes"],
        json!({
            "override/Relay.LYT": ["RoomA","****","RoomA"],
            "override/Relay.VIS": ["rooma","roomb"]
        }),
    );
    let replay = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["init-game", "--game", "k2", "--layout"])
        .arg(&layout)
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap();
    assert!(replay.status.success(), "{replay:?}");
    let generated_lyt = std::fs::read_to_string(output.join("override/Relay.LYT")).unwrap();
    assert!(generated_lyt.contains("RoomA 0 0 0"));
    assert!(generated_lyt.contains("**** 4 0 0"));
    assert!(generated_lyt.contains("RoomA 8 0 0"));
    assert!(!generated_lyt.contains("8 9 10"));
    let generated_vis = std::fs::read_to_string(output.join("override/Relay.VIS")).unwrap();
    assert_eq!(
        generated_vis.split_whitespace().collect::<Vec<_>>(),
        ["rooma", "0", "roomb", "0"],
    );
}

#[test]
fn install_layout_round_trips_the_riff_container_of_named_mp3_files() {
    let dir = tempfile::tempdir().unwrap();
    let authored = dir.path().join("audio.json");
    let source = dir.path().join("source");
    let exported = dir.path().join("export.json");
    let regenerated = dir.path().join("regenerated");
    let wrapped = "streammusic/OriginalTone.MP3";
    let raw = "streammusic/rawtone.mp3";
    let layout = json!({
        "game": "k2",
        "files": [wrapped, raw],
        "riff_mp3_files": [wrapped],
    });
    std::fs::write(&authored, serde_json::to_vec(&layout).unwrap()).unwrap();
    let created = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k2", "layout": authored, "output": source}),
        )],
    );
    assert_eq!(created[0]["result"]["isError"], false, "{created:?}");

    let preview = session(
        &source,
        &[call(
            2,
            "kq_install_layout",
            json!({"audio_shapes": true, "output": exported, "dry_run": true}),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert_eq!(
        preview[0]["result"]["structuredContent"]["riff_mp3_files"],
        1
    );
    assert!(!exported.exists());

    let captured = session(
        &source,
        &[call(
            3,
            "kq_install_layout",
            json!({"audio_shapes": true, "output": exported}),
        )],
    );
    assert_eq!(captured[0]["result"]["isError"], false, "{captured:?}");
    let projected: Value = serde_json::from_slice(&std::fs::read(&exported).unwrap()).unwrap();
    assert_eq!(projected["riff_mp3_files"], json!([wrapped]));

    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["init-game", "--game", "k2", "--layout"])
        .arg(&exported)
        .arg("--output")
        .arg(&regenerated)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let bytes = std::fs::read(regenerated.join(wrapped)).unwrap();
    let riff = kq_format::wav::read(&bytes, std::path::Path::new(wrapped)).unwrap();
    assert_eq!(riff.encoding, Some(0x55));
    assert_eq!(riff.channels, Some(2));
    assert_eq!(riff.sample_rate, Some(48_000));
    assert_eq!(bytes, std::fs::read(source.join(wrapped)).unwrap());
    let raw_bytes = std::fs::read(regenerated.join(raw)).unwrap();
    assert!(!raw_bytes.starts_with(b"RIFF"));
    assert_eq!(raw_bytes, std::fs::read(source.join(raw)).unwrap());
}

#[test]
fn mcp_scene_lifecycle_matches_cli_on_generated_roots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    let listed = session(
        &root,
        &[call(
            2,
            "kq_scene_list",
            json!({"target": "atrium.git", "from": "study.mod"}),
        )],
    );
    assert_eq!(listed[0]["result"]["isError"], false, "{listed:?}");
    let count = listed[0]["result"]["structuredContent"]["count"]
        .as_u64()
        .unwrap();
    assert!(
        count >= 1,
        "expected at least one placed entity in study.git"
    );
    let first = &listed[0]["result"]["structuredContent"]["entities"][0];
    let kind = first["kind"].as_str().unwrap();
    let index = first["index"].as_u64().unwrap();

    let mcp_out = dir.path().join("mcp-moved.git");
    let cli_out = dir.path().join("cli-moved.git");
    let preview = session(
        &root,
        &[call(
            3,
            "kq_scene_transform",
            json!({
                "target": "atrium.git",
                "from": "study.mod",
                "kind": kind,
                "index": index,
                "translate": [1.5, -2.0, 0.25],
                "output": mcp_out,
                "dry_run": true,
            }),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
    assert!(
        preview[0]["result"]["structuredContent"]["changes"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert!(!mcp_out.exists());

    let moved = session(
        &root,
        &[call(
            4,
            "kq_scene_transform",
            json!({
                "target": "atrium.git",
                "from": "study.mod",
                "kind": kind,
                "index": index,
                "translate": [1.5, -2.0, 0.25],
                "output": mcp_out,
                "no_backup": true,
            }),
        )],
    );
    assert_eq!(moved[0]["result"]["isError"], false, "{moved:?}");

    let cli_move = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .args([
            "scene",
            "transform",
            "atrium.git",
            "--from",
            "study.mod",
            "--kind",
            kind,
            "--index",
            &index.to_string(),
            "--translate",
            "1.5,-2.0,0.25",
            "-o",
        ])
        .arg(&cli_out)
        .arg("--no-backup")
        .output()
        .unwrap();
    assert!(cli_move.status.success(), "{cli_move:?}");
    assert_eq!(
        std::fs::read(&mcp_out).unwrap(),
        std::fs::read(&cli_out).unwrap()
    );

    let mcp_removed = dir.path().join("mcp-removed.git");
    let cli_removed = dir.path().join("cli-removed.git");
    let rm = session(
        &root,
        &[call(
            5,
            "kq_scene_remove",
            json!({
                "target": mcp_out,
                "kind": kind,
                "index": index,
                "output": mcp_removed,
                "no_backup": true,
            }),
        )],
    );
    assert_eq!(rm[0]["result"]["isError"], false, "{rm:?}");
    let cli_rm = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["scene", "remove"])
        .arg(&cli_out)
        .args(["--kind", kind, "--index", &index.to_string(), "-o"])
        .arg(&cli_removed)
        .arg("--no-backup")
        .output()
        .unwrap();
    assert!(cli_rm.status.success(), "{cli_rm:?}");
    assert_eq!(
        std::fs::read(&mcp_removed).unwrap(),
        std::fs::read(&cli_removed).unwrap()
    );

    let after = session(
        dir.path(),
        &[call(6, "kq_scene_list", json!({"target": mcp_removed}))],
    );
    assert_eq!(
        after[0]["result"]["structuredContent"]["count"]
            .as_u64()
            .unwrap(),
        count - 1
    );
}

#[test]
fn mcp_cat_obj_exports_generated_model_and_walkmesh() {
    let dir = tempfile::tempdir().unwrap();
    for game in ["k1", "k2"] {
        let root = dir.path().join(game);
        let init = session(
            dir.path(),
            &[call(
                1,
                "kq_init_game",
                json!({"game": game, "output": root}),
            )],
        );
        assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

        let replies = session(
            &root,
            &[
                call(
                    2,
                    "kq_cat",
                    json!({"resref": "platform.mdl", "from": "study.mod", "format": "obj"}),
                ),
                call(
                    3,
                    "kq_cat",
                    json!({"resref": "platform.wok", "from": "study.mod", "format": "obj"}),
                ),
                call(
                    4,
                    "kq_cat",
                    json!({"resref": "atrium.git", "from": "study.mod", "format": "obj"}),
                ),
            ],
        );
        assert_eq!(
            replies[0]["result"]["isError"], false,
            "{game} mdl: {:?}",
            replies[0]
        );
        assert_eq!(
            replies[1]["result"]["isError"], false,
            "{game} wok: {:?}",
            replies[1]
        );
        assert_eq!(
            replies[2]["result"]["isError"], true,
            "{game} git should fail"
        );

        let mdl_obj = replies[0]["result"]["structuredContent"]["obj"]
            .as_str()
            .unwrap();
        let wok_obj = replies[1]["result"]["structuredContent"]["obj"]
            .as_str()
            .unwrap();
        assert!(mdl_obj.starts_with("# Exported by kq from Odyssey MDL:"));
        assert!(mdl_obj.contains("\nv ") && mdl_obj.contains("\nf "));
        assert!(wok_obj.starts_with("# Exported by kq from Odyssey BWM:"));
        assert!(wok_obj.contains("\nv ") && wok_obj.contains("\nf "));

        for (resref, expected) in [("platform.mdl", mdl_obj), ("platform.wok", wok_obj)] {
            let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["cat", resref, "--from", "study.mod", "--format", "obj"])
                .output()
                .unwrap();
            assert!(cli.status.success(), "{cli:?}");
            assert_eq!(String::from_utf8(cli.stdout).unwrap(), expected);
        }
    }
}

#[test]
fn mcp_cat_gltf_and_glb_export_generated_assets() {
    use base64::Engine;

    let dir = tempfile::tempdir().unwrap();
    for game in ["k1", "k2"] {
        let root = dir.path().join(game);
        let init = session(
            dir.path(),
            &[call(
                1,
                "kq_init_game",
                json!({"game": game, "output": root}),
            )],
        );
        assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

        for resref in ["platform.mdl", "platform.wok"] {
            let replies = session(
                &root,
                &[
                    call(
                        2,
                        "kq_cat",
                        json!({"resref": resref, "from": "study.mod", "format": "gltf"}),
                    ),
                    call(
                        3,
                        "kq_cat",
                        json!({"resref": resref, "from": "study.mod", "format": "glb"}),
                    ),
                ],
            );
            assert_eq!(
                replies[0]["result"]["isError"], false,
                "{game} {resref} gltf"
            );
            assert_eq!(
                replies[1]["result"]["isError"], false,
                "{game} {resref} glb"
            );
            assert_eq!(
                replies[0]["result"]["structuredContent"]["asset"]["version"],
                "2.0"
            );

            let cli_gltf = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["cat", resref, "--from", "study.mod", "--format", "gltf"])
                .output()
                .unwrap();
            assert!(cli_gltf.status.success());
            let cli_doc: Value = serde_json::from_slice(&cli_gltf.stdout).unwrap();
            assert_eq!(cli_doc, replies[0]["result"]["structuredContent"]);

            let glb_b64 = replies[1]["result"]["structuredContent"]["glb_base64"]
                .as_str()
                .unwrap();
            let mcp_glb = base64::engine::general_purpose::STANDARD
                .decode(glb_b64)
                .unwrap();
            assert_eq!(&mcp_glb[0..4], b"glTF");
            let cli_glb = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["cat", resref, "--from", "study.mod", "--format", "glb"])
                .output()
                .unwrap();
            assert!(cli_glb.status.success());
            assert_eq!(cli_glb.stdout, mcp_glb);
        }
    }
}

#[test]
fn mcp_obj_roundtrip_builds_model_and_walkmesh() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    let mdl_obj_path = dir.path().join("platform.obj");
    let wok_obj_path = dir.path().join("platform_wok.obj");
    for (resref, out) in [
        ("platform.mdl", &mdl_obj_path),
        ("platform.wok", &wok_obj_path),
    ] {
        let exported = Command::new(env!("CARGO_BIN_EXE_kq"))
            .arg("-i")
            .arg(&root)
            .args(["cat", resref, "--from", "study.mod", "--format", "obj"])
            .output()
            .unwrap();
        assert!(exported.status.success(), "{exported:?}");
        std::fs::write(out, &exported.stdout).unwrap();
    }

    let mcp_mdl_dir = dir.path().join("mcp-mdl");
    let cli_mdl_dir = dir.path().join("cli-mdl");
    let mcp_wok = dir.path().join("mcp.wok");
    let cli_wok = dir.path().join("cli.wok");
    let preview = session(
        &root,
        &[call(
            2,
            "kq_model_build",
            json!({
                "game": "k1",
                "input": mdl_obj_path,
                "input_format": "obj",
                "output": mcp_mdl_dir,
                "dry_run": true,
            }),
        )],
    );
    assert_eq!(preview[0]["result"]["isError"], false, "{:?}", preview[0]);
    assert!(!mcp_mdl_dir.exists());

    let replies = session(
        &root,
        &[
            call(
                3,
                "kq_model_build",
                json!({
                    "game": "k1",
                    "input": mdl_obj_path,
                    "input_format": "obj",
                    "output": mcp_mdl_dir,
                }),
            ),
            call(
                4,
                "kq_walkmesh_build",
                json!({
                    "file": wok_obj_path,
                    "input_format": "obj",
                    "output": mcp_wok,
                    "no_backup": true,
                }),
            ),
        ],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{:?}", replies[0]);
    assert_eq!(replies[1]["result"]["isError"], false, "{:?}", replies[1]);

    let cli_mdl = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["model-build", "--game", "k1", "--input"])
        .arg(&mdl_obj_path)
        .args(["--input-format", "obj", "--output"])
        .arg(&cli_mdl_dir)
        .output()
        .unwrap();
    assert!(cli_mdl.status.success(), "{cli_mdl:?}");
    let cli_report: serde_json::Value = serde_json::from_slice(&cli_mdl.stdout).unwrap();
    let mcp_report: serde_json::Value =
        serde_json::from_str(replies[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mcp_report["mdl"], cli_report["mdl"]);
    assert_eq!(mcp_report["mdx"], cli_report["mdx"]);
    for key in ["mdl", "mdx"] {
        let name = cli_report[key].as_str().unwrap();
        assert_eq!(
            std::fs::read(mcp_mdl_dir.join(name)).unwrap(),
            std::fs::read(cli_mdl_dir.join(name)).unwrap()
        );
    }

    let cli_w = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["walkmesh-build"])
        .arg(&wok_obj_path)
        .args(["--input-format", "obj", "-o"])
        .arg(&cli_wok)
        .arg("--no-backup")
        .output()
        .unwrap();
    assert!(cli_w.status.success(), "{cli_w:?}");
    assert_eq!(
        std::fs::read(&mcp_wok).unwrap(),
        std::fs::read(&cli_wok).unwrap()
    );
}

#[test]
fn mcp_gltf_and_glb_roundtrip_builds_model_and_walkmesh() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    for format in ["gltf", "glb"] {
        let mdl_path = dir.path().join(format!("platform.{format}"));
        let wok_path = dir.path().join(format!("platform_wok.{format}"));
        for (resref, out) in [("platform.mdl", &mdl_path), ("platform.wok", &wok_path)] {
            let exported = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["cat", resref, "--from", "study.mod", "--format", format])
                .output()
                .unwrap();
            assert!(exported.status.success(), "{exported:?}");
            std::fs::write(out, &exported.stdout).unwrap();
        }

        let mcp_mdl_dir = dir.path().join(format!("mcp-mdl-{format}"));
        let cli_mdl_dir = dir.path().join(format!("cli-mdl-{format}"));
        let mcp_wok = dir.path().join(format!("mcp-{format}.wok"));
        let cli_wok = dir.path().join(format!("cli-{format}.wok"));

        // dry_run previews without writing files.
        let preview = session(
            &root,
            &[
                call(
                    2,
                    "kq_model_build",
                    json!({
                        "game": "k1",
                        "input": mdl_path,
                        "input_format": format,
                        "output": mcp_mdl_dir,
                        "dry_run": true,
                    }),
                ),
                call(
                    3,
                    "kq_walkmesh_build",
                    json!({
                        "file": wok_path,
                        "input_format": format,
                        "output": mcp_wok,
                        "dry_run": true,
                        "no_backup": true,
                    }),
                ),
            ],
        );
        assert_eq!(preview[0]["result"]["isError"], false, "{:?}", preview[0]);
        assert_eq!(preview[1]["result"]["isError"], false, "{:?}", preview[1]);
        assert!(!mcp_mdl_dir.exists());
        assert!(!mcp_wok.exists());

        // Real MCP builds.
        let replies = session(
            &root,
            &[
                call(
                    4,
                    "kq_model_build",
                    json!({
                        "game": "k1",
                        "input": mdl_path,
                        "input_format": format,
                        "output": mcp_mdl_dir,
                    }),
                ),
                call(
                    5,
                    "kq_walkmesh_build",
                    json!({
                        "file": wok_path,
                        "input_format": format,
                        "output": mcp_wok,
                        "no_backup": true,
                    }),
                ),
            ],
        );
        assert_eq!(replies[0]["result"]["isError"], false, "{:?}", replies[0]);
        assert_eq!(replies[1]["result"]["isError"], false, "{:?}", replies[1]);

        // Matching CLI builds.
        let cli_mdl = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["model-build", "--game", "k1", "--input"])
            .arg(&mdl_path)
            .args(["--input-format", format, "--output"])
            .arg(&cli_mdl_dir)
            .output()
            .unwrap();
        assert!(cli_mdl.status.success(), "{cli_mdl:?}");
        let cli_report: serde_json::Value = serde_json::from_slice(&cli_mdl.stdout).unwrap();
        let mcp_report: serde_json::Value =
            serde_json::from_str(replies[0]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(mcp_report["mdl"], cli_report["mdl"]);
        assert_eq!(mcp_report["mdx"], cli_report["mdx"]);
        for key in ["mdl", "mdx"] {
            let name = cli_report[key].as_str().unwrap();
            assert_eq!(
                std::fs::read(mcp_mdl_dir.join(name)).unwrap(),
                std::fs::read(cli_mdl_dir.join(name)).unwrap(),
                "{format} {key} mismatch between MCP and CLI"
            );
        }

        let cli_w = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["walkmesh-build"])
            .arg(&wok_path)
            .args(["--input-format", format, "-o"])
            .arg(&cli_wok)
            .arg("--no-backup")
            .output()
            .unwrap();
        assert!(cli_w.status.success(), "{cli_w:?}");
        assert_eq!(
            std::fs::read(&mcp_wok).unwrap(),
            std::fs::read(&cli_wok).unwrap(),
            "{format} wok mismatch between MCP and CLI"
        );

        // Verify rebuilt MDL/MDX and WOK decode cleanly as valid binary resources.
        let mdl_name = cli_report["mdl"].as_str().unwrap();
        let mdx_name = cli_report["mdx"].as_str().unwrap();
        let rebuilt_mdl = std::fs::read(mcp_mdl_dir.join(mdl_name)).unwrap();
        let rebuilt_mdx = std::fs::read(mcp_mdl_dir.join(mdx_name)).unwrap();
        let parsed_mdl =
            kq_format::mdl::read_with_mdx(&rebuilt_mdl, &rebuilt_mdx, &mcp_mdl_dir.join(mdl_name))
                .expect("rebuilt MDL/MDX must decode cleanly");
        assert!(!parsed_mdl.name.is_empty());

        let rebuilt_wok = std::fs::read(&mcp_wok).unwrap();
        let parsed_wok =
            kq_format::bwm::read(&rebuilt_wok, &mcp_wok).expect("rebuilt WOK must decode cleanly");
        assert!(!parsed_wok.vertices.is_empty());
        assert!(!parsed_wok.faces.is_empty());

        // Compare rebuilt WOK vertex/face counts against original Sky Study platform.wok.
        let orig_wok_export = Command::new(env!("CARGO_BIN_EXE_kq"))
            .arg("-i")
            .arg(&root)
            .args([
                "cat",
                "platform.wok",
                "--from",
                "study.mod",
                "--format",
                "json",
            ])
            .output()
            .unwrap();
        assert!(orig_wok_export.status.success());
        let orig_wok_json: serde_json::Value =
            serde_json::from_slice(&orig_wok_export.stdout).unwrap();
        let orig_verts = orig_wok_json["content"]["vertices"]
            .as_array()
            .unwrap()
            .len();
        let orig_faces = orig_wok_json["content"]["faces"].as_array().unwrap().len();
        assert_eq!(parsed_wok.vertices.len(), orig_verts);
        assert_eq!(parsed_wok.faces.len(), orig_faces);

        // Verify .dwk and .pwk outputs round-trip identically via CLI and MCP.
        for ext in ["dwk", "pwk"] {
            let mcp_obj = dir.path().join(format!("mcp-{format}.{ext}"));
            let cli_obj = dir.path().join(format!("cli-{format}.{ext}"));
            let mcp_reply = session(
                &root,
                &[call(
                    6,
                    "kq_walkmesh_build",
                    json!({
                        "file": wok_path,
                        "input_format": format,
                        "output": mcp_obj,
                        "no_backup": true,
                    }),
                )],
            );
            assert_eq!(
                mcp_reply[0]["result"]["isError"], false,
                "{:?}",
                mcp_reply[0]
            );
            let cli_obj_out = Command::new(env!("CARGO_BIN_EXE_kq"))
                .args(["walkmesh-build"])
                .arg(&wok_path)
                .args(["--input-format", format, "-o"])
                .arg(&cli_obj)
                .arg("--no-backup")
                .output()
                .unwrap();
            assert!(cli_obj_out.status.success(), "{cli_obj_out:?}");
            let mcp_bytes = std::fs::read(&mcp_obj).unwrap();
            assert_eq!(
                mcp_bytes,
                std::fs::read(&cli_obj).unwrap(),
                "{format} {ext} mismatch between MCP and CLI"
            );
            let parsed_obj = kq_format::bwm::read(&mcp_bytes, &mcp_obj)
                .expect("rebuilt object walkmesh must decode cleanly");
            assert_eq!(parsed_obj.walkmesh_type, 0);
            assert_eq!(parsed_obj.vertices.len(), orig_verts);
            assert_eq!(parsed_obj.faces.len(), orig_faces);
        }
    }
}

#[test]
fn mcp_module_build_matches_cli_for_k1_and_k2() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    for game in ["k1", "k2"] {
        let spec = json!({
            "game": game,
            "area": "dockbay1",
            "name": "Docking Bay One",
            "tag": "dock_bay",
            "entry_position": [1.5, -2.0, 0.25],
            "entry_bearing_deg": 90.0,
            "rooms": [
                { "model": "dock_a", "position": [0.0, 0.0, 0.0] },
                { "model": "dock_b", "position": [12.0, 0.0, 0.0], "visible": ["dock_a"] },
            ],
            "camera_style": 1,
            "on_enter": "k_on_enter",
            "on_mod_load": "k_mod_load",
            "default_env_map": "env_dock",
        });
        let spec_path = dir.path().join(format!("{game}-spec.json"));
        std::fs::write(&spec_path, serde_json::to_vec(&spec).unwrap()).unwrap();

        let mcp_mod = dir.path().join(format!("{game}-mcp.mod"));
        let cli_mod = dir.path().join(format!("{game}-cli.mod"));

        let preview = session(
            dir.path(),
            &[call(
                2,
                "kq_module_build",
                json!({
                    "spec": spec,
                    "output": mcp_mod,
                    "dry_run": true,
                }),
            )],
        );
        assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
        assert!(!mcp_mod.exists());

        let built = session(
            dir.path(),
            &[call(
                3,
                "kq_module_build",
                json!({
                    "spec": spec,
                    "output": mcp_mod,
                    "no_backup": true,
                }),
            )],
        );
        assert_eq!(built[0]["result"]["isError"], false, "{built:?}");

        let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["module-build"])
            .arg(&spec_path)
            .args(["-o"])
            .arg(&cli_mod)
            .arg("--no-backup")
            .output()
            .unwrap();
        assert!(cli.status.success(), "{cli:?}");
        assert_eq!(
            std::fs::read(&mcp_mod).unwrap(),
            std::fs::read(&cli_mod).unwrap()
        );

        if game == "k1" {
            let mod_dest = root.join("modules").join("dockbay1.mod");
            std::fs::copy(&mcp_mod, &mod_dest).unwrap();

            let scene = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["scene", "list", "dockbay1.git", "--from", "dockbay1.mod"])
                .output()
                .unwrap();
            assert!(scene.status.success(), "{scene:?}");

            let layout = Command::new(env!("CARGO_BIN_EXE_kq"))
                .arg("-i")
                .arg(&root)
                .args(["layout-check", "--area", "dockbay1", "--module", "dockbay1"])
                .output()
                .unwrap();
            assert!(layout.status.success(), "{layout:?}");
        }
    }
}

#[test]
fn mcp_kit_build_rotate_and_zero_rotation_byte_identical() {
    use kq_edit::door::{build_blueprint, Blueprint};
    use kq_edit::walkmesh::{WalkmeshSource, WalkmeshTriangle};
    use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};
    use odyssey_formats::mdl::{encode_static_mesh, Edition, Vertex};

    let dir = tempfile::tempdir().unwrap();
    let kit = dir.path().join("kit");
    std::fs::create_dir_all(&kit).unwrap();

    let wok = WalkmeshSource {
        vertices: vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        triangles: vec![WalkmeshTriangle {
            vertices: [0, 1, 2],
            material: 1,
            walkable: Some(true),
            transitions: [None, None, None],
        }],
        position: [0.0, 0.0, 0.0],
    }
    .encode()
    .unwrap();
    let mdl_pair = encode_static_mesh(
        Edition::K1,
        "rm_a",
        "wall",
        &[
            Vertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
            },
            Vertex {
                position: [4.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
            },
            Vertex {
                position: [4.0, 2.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
            },
        ],
        &[[0, 1, 2]],
    )
    .unwrap();
    let utd = build_blueprint(&Blueprint {
        resref: "steel_d".into(),
        tag: "steel_d".into(),
        name: "Steel Door".into(),
        generic_type: 0,
        lock_dc: None,
        on_open: None,
        ..Default::default()
    })
    .unwrap();
    let mut doors_git = GffFile::new_file("GIT ", "door-placements.git");
    let mut door = GffStruct::new();
    door.type_id = 8;
    for (k, v) in [
        ("Tag", FieldValue::ExoString("d1".into())),
        ("TemplateResRef", FieldValue::ResRef("steel_d".into())),
        ("X", FieldValue::Float(3.0)),
        ("Y", FieldValue::Float(0.0)),
        ("Z", FieldValue::Float(0.0)),
        ("Bearing", FieldValue::Float(0.25)),
    ] {
        door.add_field(GffField::new(k, v));
    }
    doors_git
        .root
        .add_field(GffField::new("Door List", FieldValue::List(vec![door])));

    std::fs::write(kit.join("rm_a.wok"), &wok).unwrap();
    std::fs::write(kit.join("rm_a.mdl"), &mdl_pair.mdl).unwrap();
    std::fs::write(kit.join("rm_a.mdx"), &mdl_pair.mdx).unwrap();
    std::fs::write(kit.join("wall.tga"), [0u8; 4]).unwrap();
    std::fs::write(kit.join("steel_d.utd"), utd.to_bytes().unwrap()).unwrap();
    std::fs::write(
        kit.join("door-placements.git"),
        doors_git.to_bytes().unwrap(),
    )
    .unwrap();
    std::fs::write(
        kit.join("rotarea.lyt"),
        "beginlayout\nroomcount 1\n  rm_a 2.0 0.0 0.0\ntrackcount 0\nobstaclecount 0\ndoorhookcount 1\n  rm_a door_0 0.0 1.0 0.0 0.0 0.0 0.0 0.0 1.0\ndonelayout\n",
    )
    .unwrap();
    std::fs::write(kit.join("rotarea.vis"), "rm_a 1\n  rm_a\n").unwrap();
    std::fs::write(
        kit.join("kit.json"),
        serde_json::to_vec(&json!({
            "format": "kq-connected-room-kit-1",
            "area": "rotarea",
            "assets": ["rm_a.wok", "rm_a.mdl", "rm_a.mdx", "wall.tga", "steel_d.utd"],
            "door_placements": true,
        }))
        .unwrap(),
    )
    .unwrap();

    let out_zero_cli = dir.path().join("out_zero_cli");
    let out_zero_rot = dir.path().join("out_zero_rot");
    let out_rot_cli = dir.path().join("out_rot_cli");
    let out_rot_mcp = dir.path().join("out_rot_mcp");

    let run = |args: &[&str], out: &std::path::Path| {
        let output = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["kit-build"])
            .arg(&kit)
            .args(args)
            .arg("-o")
            .arg(out)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    run(&["--offset=10,20,3"], &out_zero_cli);
    run(&["--offset=10,20,3", "--rotate=0"], &out_zero_rot);
    for name in [
        "rm_a.wok",
        "rm_a.mdl",
        "rm_a.mdx",
        "rotarea.lyt",
        "rotarea.git",
    ] {
        assert_eq!(
            std::fs::read(out_zero_cli.join(name)).unwrap(),
            std::fs::read(out_zero_rot.join(name)).unwrap(),
            "zero rotation differed for {name}"
        );
    }

    run(&["--offset=10,20,3", "--rotate=90"], &out_rot_cli);
    let replies = session(
        dir.path(),
        &[call(
            1,
            "kq_kit_build",
            json!({
                "kit": kit,
                "offset": "10,20,3",
                "rotate": 90,
                "output": out_rot_mcp,
            }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(replies[0]["result"]["structuredContent"]["rotate"], 90.0);

    for name in [
        "rm_a.wok",
        "rm_a.mdl",
        "rm_a.mdx",
        "rotarea.lyt",
        "rotarea.git",
    ] {
        assert_eq!(
            std::fs::read(out_rot_cli.join(name)).unwrap(),
            std::fs::read(out_rot_mcp.join(name)).unwrap(),
            "CLI vs MCP differed for {name}"
        );
    }

    let lyt =
        kq_format::layout::LytFile::parse(&std::fs::read(out_rot_mcp.join("rotarea.lyt")).unwrap())
            .unwrap();
    assert!((lyt.rooms[0].position[0] - 10.0).abs() < 1e-4);
    assert!((lyt.rooms[0].position[1] - 22.0).abs() < 1e-4);
    assert!((lyt.rooms[0].position[2] - 3.0).abs() < 1e-4);
    assert!((lyt.door_hooks[0].position[0] - 10.0).abs() < 1e-4);
    assert!((lyt.door_hooks[0].position[1] - 21.0).abs() < 1e-4);
    let half = std::f32::consts::FRAC_PI_4;
    assert!(lyt.door_hooks[0].orientation[0].abs() < 1e-5);
    assert!(lyt.door_hooks[0].orientation[1].abs() < 1e-5);
    assert!((lyt.door_hooks[0].orientation[2] - half.sin()).abs() < 1e-5);
    assert!((lyt.door_hooks[0].orientation[3] - half.cos()).abs() < 1e-5);

    let wok = kq_format::bwm::read(
        &std::fs::read(out_rot_mcp.join("rm_a.wok")).unwrap(),
        std::path::Path::new("rm_a.wok"),
    )
    .unwrap();
    assert!((wok.vertices[1].x - 10.0).abs() < 1e-4);
    assert!((wok.vertices[1].y - 26.0).abs() < 1e-4);
    assert!((wok.vertices[1].z - 3.0).abs() < 1e-4);

    let mdl = kq_format::mdl::read_with_mdx(
        &std::fs::read(out_rot_mcp.join("rm_a.mdl")).unwrap(),
        &std::fs::read(out_rot_mcp.join("rm_a.mdx")).unwrap(),
        std::path::Path::new("rm_a.mdl"),
    )
    .unwrap();
    let q = mdl.root.unwrap().orientation;
    assert!((q.w - half.cos()).abs() < 1e-5);
    assert!((q.z - half.sin()).abs() < 1e-5);
    assert!((mdl.bmin.x - -2.0).abs() < 1e-4);
    assert!((mdl.bmax.y - 4.0).abs() < 1e-4);

    let git = GffFile::parse(
        &std::fs::read(out_rot_mcp.join("rotarea.git")).unwrap(),
        "rotarea.git",
    )
    .unwrap();
    let placed_door = match git.root.field("Door List").unwrap().value {
        FieldValue::List(ref rows) => &rows[0],
        ref other => panic!("expected Door List, got {other:?}"),
    };
    let gf = |k| match placed_door.field(k).unwrap().value {
        FieldValue::Float(v) => v,
        ref other => panic!("expected float for {k}, got {other:?}"),
    };
    assert!((gf("X") - 10.0).abs() < 1e-4);
    assert!((gf("Y") - 23.0).abs() < 1e-4);
    assert!((gf("Z") - 3.0).abs() < 1e-4);
    assert!((gf("Bearing") - (0.25 + std::f32::consts::FRAC_PI_2)).abs() < 1e-4);
}

#[test]
fn mcp_kit_export_allow_missing_models_reports_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    let unpacked = dir.path().join("unpacked");
    let unpack = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .arg("unpack")
        .arg(root.join("modules").join("study.mod"))
        .arg("-o")
        .arg(&unpacked)
        .output()
        .unwrap();
    assert!(unpack.status.success(), "{unpack:?}");
    std::fs::remove_file(unpacked.join("platform.mdl")).unwrap();
    std::fs::remove_file(unpacked.join("platform.mdx")).unwrap();
    let pack = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["pack"])
        .arg(&unpacked)
        .args(["-o"])
        .arg(root.join("modules").join("study.mod"))
        .output()
        .unwrap();
    assert!(pack.status.success(), "{pack:?}");

    let out_fail = dir.path().join("kit_fail");
    let fail = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .args(["kit-export", "--module", "study", "--area", "atrium", "-o"])
        .arg(&out_fail)
        .output()
        .unwrap();
    assert!(!fail.status.success());
    assert!(!out_fail.exists());

    let out_cli = dir.path().join("kit_cli");
    let ok_cli = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .args([
            "kit-export",
            "--module",
            "study",
            "--area",
            "atrium",
            "--allow-missing-models",
            "-o",
        ])
        .arg(&out_cli)
        .args(["--json"])
        .output()
        .unwrap();
    assert!(ok_cli.status.success(), "{ok_cli:?}");
    let cli_json: Value = serde_json::from_slice(&ok_cli.stdout).unwrap();
    assert_eq!(
        cli_json["missing_models"],
        json!([{ "model": "platform", "missing": ["mdl", "mdx"] }])
    );

    let out_mcp = dir.path().join("kit_mcp");
    let replies = session(
        &root,
        &[call(
            2,
            "kq_kit_export",
            json!({
                "module": "study",
                "area": "atrium",
                "output": out_mcp,
                "allow_missing_models": true,
            }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    assert_eq!(
        replies[0]["result"]["structuredContent"]["missing_models"],
        json!([{ "model": "platform", "missing": ["mdl", "mdx"] }])
    );
}

#[test]
fn mcp_area_build_matches_cli_for_k1_and_k2() {
    let dir = tempfile::tempdir().unwrap();
    for game in ["k1", "k2"] {
        let spec = json!({
            "game": game,
            "tag": "dock_are",
            "name": "Docking Area",
            "comments": "Parity test",
            "rooms": ["dock_a", "dock_b"],
            "camera_style": 2,
            "default_env_map": "env_dock",
            "flags": 1,
            "sun_ambient_color": 1118481,
            "sun_diffuse_color": 2236962,
            "sun_fog_on": true,
            "sun_fog_near": 10.0,
            "sun_fog_far": 80.0,
            "sun_fog_color": 3355443,
            "dynamic_ambient_color": 4473924,
            "stealth_xp": true,
            "unescapable": true,
            "disable_transit": false,
            "alpha_test": 0.25,
            "scripts": {
                "on_enter": "a_enter",
                "on_exit": "a_exit",
                "on_heartbeat": "a_hb",
                "on_user_defined": "a_ud"
            },
            "grass": {
                "texture": "grs_01",
                "density": 1.25,
                "quad_size": 1.5,
                "ambient": 100,
                "diffuse": 200
            },
            "map": {
                "north_axis": 2,
                "world_pt1_x": -5.0,
                "world_pt1_y": -5.0,
                "world_pt2_x": 15.0,
                "world_pt2_y": 15.0,
                "map_pt1_x": 0.0,
                "map_pt1_y": 0.0,
                "map_pt2_x": 1.0,
                "map_pt2_y": 1.0,
                "map_res_x": 128,
                "map_zoom": 1
            }
        });
        let spec_path = dir.path().join(format!("{game}-area.json"));
        std::fs::write(&spec_path, serde_json::to_vec(&spec).unwrap()).unwrap();
        let mcp_are = dir.path().join(format!("{game}-mcp.are"));
        let cli_are = dir.path().join(format!("{game}-cli.are"));

        let preview = session(
            dir.path(),
            &[call(
                1,
                "kq_area_build",
                json!({
                    "spec": spec,
                    "output": mcp_are,
                    "dry_run": true,
                }),
            )],
        );
        assert_eq!(preview[0]["result"]["isError"], false, "{preview:?}");
        assert!(!mcp_are.exists());

        let built = session(
            dir.path(),
            &[call(
                2,
                "kq_area_build",
                json!({
                    "spec": spec,
                    "output": mcp_are,
                    "no_backup": true,
                }),
            )],
        );
        assert_eq!(built[0]["result"]["isError"], false, "{built:?}");

        let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
            .args(["area-build"])
            .arg(&spec_path)
            .args(["-o"])
            .arg(&cli_are)
            .arg("--no-backup")
            .output()
            .unwrap();
        assert!(cli.status.success(), "{cli:?}");
        assert_eq!(
            std::fs::read(&mcp_are).unwrap(),
            std::fs::read(&cli_are).unwrap()
        );
    }
}

#[test]
fn mcp_extended_blueprint_fields_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    let creature_out = root.join("Override").join("rich_npc.utc");
    let reply = session(
        &root,
        &[call(
            2,
            "kq_creature_build",
            json!({
                "blueprint": {
                    "resref": "rich_npc",
                    "tag": "RICH_NPC",
                    "name": "Rich NPC",
                    "appearance": 5,
                    "faction": 1,
                    "race": 6,
                    "gender": 0,
                    "class": 1,
                    "level": 3,
                    "hit_points": 32,
                    "subrace": 1,
                    "alignment_good_evil": 60,
                    "attributes": { "str": 14, "dex": 12, "con": 13, "int": 10, "wis": 11, "cha": 12 },
                    "plot": true,
                    "scripts": { "on_spawn": "r_spawn" },
                    "feats": [1, 2],
                    "inventory": ["medpac_01"]
                },
                "output": creature_out,
                "no_backup": true
            }),
        )],
    );
    assert_eq!(reply[0]["result"]["isError"], false, "{reply:?}");
    let bytes = std::fs::read(&creature_out).unwrap();
    let gff = odyssey_formats::gff::GffFile::parse(&bytes, "rich_npc.utc").unwrap();
    let extracted = kq_edit::creature::extract_blueprint(&gff).unwrap();
    assert_eq!(extracted.resref, "rich_npc");
    assert_eq!(extracted.feats, vec![1, 2]);
    assert_eq!(extracted.inventory, vec!["medpac_01"]);
    assert_eq!(extracted.attributes.unwrap().str, 14);
}

#[test]
fn mcp_kit_build_snap_aligns_hook_position_and_bearing() {
    use kq_edit::walkmesh::{WalkmeshSource, WalkmeshTriangle};
    use odyssey_formats::mdl::{encode_static_mesh, Edition, Vertex};

    let dir = tempfile::tempdir().unwrap();
    let kit = dir.path().join("kit");
    std::fs::create_dir_all(&kit).unwrap();

    let wok = WalkmeshSource {
        vertices: vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        triangles: vec![WalkmeshTriangle {
            vertices: [0, 1, 2],
            material: 1,
            walkable: Some(true),
            transitions: [None, None, None],
        }],
        position: [0.0, 0.0, 0.0],
    }
    .encode()
    .unwrap();
    let mdl_pair = encode_static_mesh(
        Edition::K1,
        "rm_a",
        "wall",
        &[
            Vertex {
                position: [0.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
            },
            Vertex {
                position: [4.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 0.0],
            },
            Vertex {
                position: [4.0, 2.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                uv: [1.0, 1.0],
            },
        ],
        &[[0, 1, 2]],
    )
    .unwrap();

    std::fs::write(kit.join("rm_a.wok"), &wok).unwrap();
    std::fs::write(kit.join("rm_a.mdl"), &mdl_pair.mdl).unwrap();
    std::fs::write(kit.join("rm_a.mdx"), &mdl_pair.mdx).unwrap();
    std::fs::write(kit.join("wall.tga"), [0u8; 4]).unwrap();
    std::fs::write(
        kit.join("snaparea.lyt"),
        "beginlayout\nroomcount 1\n  rm_a 0.0 0.0 0.0\ntrackcount 0\nobstaclecount 0\ndoorhookcount 1\n  rm_a door_0 0.0 2.0 1.0 0.5 0.0 0.0 0.0 1.0\ndonelayout\n",
    )
    .unwrap();
    std::fs::write(kit.join("snaparea.vis"), "rm_a 1\n  rm_a\n").unwrap();
    std::fs::write(
        kit.join("kit.json"),
        serde_json::to_vec(&json!({
            "format": "kq-connected-room-kit-1",
            "area": "snaparea",
            "assets": ["rm_a.wok", "rm_a.mdl", "rm_a.mdx", "wall.tga"],
        }))
        .unwrap(),
    )
    .unwrap();

    let out_cli = dir.path().join("out_cli");
    let out_mcp = dir.path().join("out_mcp");
    let cli = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["kit-build"])
        .arg(&kit)
        .args(["--snap=RM_A:DOOR_0=10,20,3,90", "-o"])
        .arg(&out_cli)
        .arg("--json")
        .output()
        .unwrap();
    assert!(cli.status.success(), "{cli:?}");
    let cli_json: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(cli_json["snap"]["room"], "rm_a");
    assert_eq!(cli_json["snap"]["door"], "door_0");

    let replies = session(
        dir.path(),
        &[call(
            1,
            "kq_kit_build",
            json!({
                "kit": kit,
                "snap": "RM_A:DOOR_0=10,20,3,90",
                "output": out_mcp,
            }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    for name in ["rm_a.wok", "rm_a.mdl", "rm_a.mdx", "snaparea.lyt"] {
        assert_eq!(
            std::fs::read(out_cli.join(name)).unwrap(),
            std::fs::read(out_mcp.join(name)).unwrap(),
            "CLI vs MCP differed for {name}"
        );
    }
    let lyt =
        kq_format::layout::LytFile::parse(&std::fs::read(out_mcp.join("snaparea.lyt")).unwrap())
            .unwrap();
    let h = &lyt.door_hooks[0];
    assert!((h.position[0] - 10.0).abs() < 1e-4, "hx={}", h.position[0]);
    assert!((h.position[1] - 20.0).abs() < 1e-4, "hy={}", h.position[1]);
    assert!((h.position[2] - 3.0).abs() < 1e-4, "hz={}", h.position[2]);
    let half = std::f32::consts::FRAC_PI_4;
    assert!((h.orientation[2] - half.sin()).abs() < 1e-5);
    assert!((h.orientation[3] - half.cos()).abs() < 1e-5);

    // Reject conflicting --offset with --snap.
    let bad = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["kit-build"])
        .arg(&kit)
        .args(["--snap=rm_a:door_0=10,20,3", "--offset=1,0,0", "-o"])
        .arg(dir.path().join("bad"))
        .output()
        .unwrap();
    assert!(!bad.status.success());
}

#[test]
fn mcp_kit_export_allow_missing_assets_reports_all_categories() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("k1");
    let init = session(
        dir.path(),
        &[call(
            1,
            "kq_init_game",
            json!({"game": "k1", "output": root}),
        )],
    );
    assert_eq!(init[0]["result"]["isError"], false, "{init:?}");

    let unpacked = dir.path().join("unpacked");
    let unpack = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .arg("unpack")
        .arg(root.join("modules").join("study.mod"))
        .arg("-o")
        .arg(&unpacked)
        .output()
        .unwrap();
    assert!(unpack.status.success(), "{unpack:?}");
    for name in ["platform.wok", "platform.mdl", "platform.mdx"] {
        std::fs::remove_file(unpacked.join(name)).unwrap();
    }
    let pack = Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(["pack"])
        .arg(&unpacked)
        .args(["-o"])
        .arg(root.join("modules").join("study.mod"))
        .output()
        .unwrap();
    assert!(pack.status.success(), "{pack:?}");

    let out_fail = dir.path().join("kit_fail");
    let fail = Command::new(env!("CARGO_BIN_EXE_kq"))
        .arg("-i")
        .arg(&root)
        .args([
            "kit-export",
            "--module",
            "study",
            "--area",
            "atrium",
            "--allow-missing-models",
            "-o",
        ])
        .arg(&out_fail)
        .output()
        .unwrap();
    assert!(!fail.status.success());

    let out_mcp = dir.path().join("kit_mcp");
    let replies = session(
        &root,
        &[call(
            2,
            "kq_kit_export",
            json!({
                "module": "study",
                "area": "atrium",
                "output": out_mcp,
                "allow_missing_assets": true,
            }),
        )],
    );
    assert_eq!(replies[0]["result"]["isError"], false, "{replies:?}");
    let sc = &replies[0]["result"]["structuredContent"];
    assert_eq!(sc["missing_walkmeshes"], json!(["platform"]));
    assert_eq!(
        sc["missing_models"],
        json!([{ "model": "platform", "missing": ["mdl", "mdx"] }])
    );
    assert_eq!(sc["missing_textures"], json!([]));
    assert_eq!(sc["missing_blueprints"], json!([]));
}
