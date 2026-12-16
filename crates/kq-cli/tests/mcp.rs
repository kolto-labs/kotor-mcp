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
        "kq_graph",
        "kq_delta",
        "kq_get",
        "kq_export",
        "kq_set",
        "kq_compile",
        "kq_mod_install",
        "kq_unset",
        "kq_add",
        "kq_new",
        "kq_init_game",
        "kq_waypoint_add",
        "kq_key_pack",
        "kq_texture_convert",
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
    assert!(names.contains(&"kq_get"));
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
