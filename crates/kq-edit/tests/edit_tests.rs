use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use kq_edit::ops::{add, get, set, unset};
use kq_edit::{
    from_typed_json, new_doc, to_typed_json, write_to_file, write_to_install, Dest, Doc, EditError,
    GffType, ResRefIdentity, SCHEMA_VERSION,
};
use kq_format::ResType;
use odyssey_formats::erf::{ArchiveKind, ErfFile};
use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use odyssey_formats::ssf::{SsfFile, ENTRY_LABELS};
use odyssey_formats::tlk::{TlkEntry, TlkFile, FLAG_TEXT_PRESENT};
use odyssey_formats::twoda::{self, TwoDaFile};

fn synthetic_gff() -> Doc {
    let mut gff = GffFile::new_file("UTC ", "test.utc");
    gff.root
        .add_field(GffField::new("Tag", FieldValue::ExoString("hero".into())));
    gff.root.add_field(GffField::new(
        "TemplateResRef",
        FieldValue::ResRef("c_hero".into()),
    ));
    gff.root
        .add_field(GffField::new("HitPoints", FieldValue::Short(42)));
    gff.root
        .add_field(GffField::new("SoundSetFile", FieldValue::Word(12)));
    gff.root
        .add_field(GffField::new("ChallengeRating", FieldValue::Float(1.5)));
    let mut loc = ExoLocString::new(100);
    loc.add_string(0, "Hero").unwrap();
    gff.root
        .add_field(GffField::new("FirstName", FieldValue::ExoLocString(loc)));

    let mut class_entry = GffStruct::new();
    class_entry.type_id = 2;
    class_entry.add_field(GffField::new("Class", FieldValue::Int(0)));
    class_entry.add_field(GffField::new("ClassLevel", FieldValue::Short(5)));
    gff.root.add_field(GffField::new(
        "ClassList",
        FieldValue::List(vec![class_entry]),
    ));

    gff.root.add_field(GffField::new(
        "Position",
        FieldValue::Position([1.0, 2.0, 3.0]),
    ));
    gff.root.add_field(GffField::new(
        "BinaryData",
        FieldValue::Void(vec![0xDE, 0xAD, 0xBE, 0xEF]),
    ));
    gff.root.add_field(GffField::new(
        "BigCount",
        FieldValue::Dword64(9_000_000_000u64.to_le_bytes()),
    ));
    Doc::Gff(gff)
}

fn synthetic_twoda() -> Doc {
    Doc::TwoDa(twoda::build(
        &["label", "cost", "icon"],
        &[
            ("0", vec!["row_alpha", "10", "i_alpha"]),
            ("1", vec!["row_beta", "****", "i_beta"]),
        ],
    ))
}

fn synthetic_tlk() -> Doc {
    let mut tlk = TlkFile::new_file();
    tlk.language_id = 0;
    tlk.add_entry(TlkEntry {
        flags: FLAG_TEXT_PRESENT,
        text: "Hello there.".into(),
        ..TlkEntry::default()
    })
    .unwrap();
    tlk.add_entry(TlkEntry {
        flags: FLAG_TEXT_PRESENT,
        text: "General Kenobi.".into(),
        ..TlkEntry::default()
    })
    .unwrap();
    Doc::Tlk(tlk)
}

fn synthetic_ssf() -> Doc {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"SSF V1.1");
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for i in 0..ENTRY_LABELS.len() {
        bytes.extend_from_slice(&((i as u32) + 100).to_le_bytes());
    }
    Doc::Ssf(SsfFile::parse(&bytes, "test.ssf").unwrap())
}

fn synthetic_archive() -> Doc {
    let erf = ErfFile::create("test.mod", ArchiveKind::Mod);
    let mut doc = Doc::Archive(erf);
    doc.add_archive_member("alpha.2da", &synthetic_twoda().encode().unwrap(), false)
        .unwrap();
    doc
}

fn assert_semantic_eq(a: &Doc, b: &Doc, label: &str) {
    match (a, b) {
        (Doc::Gff(ga), Doc::Gff(gb)) => {
            assert_eq!(ga.file_type, gb.file_type, "{label}: file_type");
            assert_gff_struct_eq(&ga.root, &gb.root, label);
        }
        (Doc::TwoDa(ta), Doc::TwoDa(tb)) => assert_twoda_eq(ta, tb, label),
        (Doc::Tlk(ta), Doc::Tlk(tb)) => {
            assert_eq!(ta.language_id, tb.language_id, "{label}: tlk language_id");
            assert_eq!(ta.count(), tb.count(), "{label}: tlk count");
            for (i, (ea, eb)) in ta.entries().iter().zip(tb.entries().iter()).enumerate() {
                assert_eq!(ea.flags, eb.flags, "{label} entry {i} flags");
                assert_eq!(ea.sound_resref, eb.sound_resref, "{label} entry {i} sound");
                assert_eq!(
                    ea.volume_variance, eb.volume_variance,
                    "{label} entry {i} vol"
                );
                assert_eq!(
                    ea.pitch_variance, eb.pitch_variance,
                    "{label} entry {i} pitch"
                );
                assert_eq!(
                    ea.sound_length.to_bits(),
                    eb.sound_length.to_bits(),
                    "{label} entry {i} len"
                );
                assert_eq!(ea.size, eb.size, "{label} entry {i} size");
                assert_eq!(ea.text, eb.text, "{label} entry {i} text");
            }
        }
        (Doc::Ssf(sa), Doc::Ssf(sb)) => {
            assert_eq!(sa.entries(), sb.entries(), "{label}: ssf entries");
        }
        (Doc::Archive(aa), Doc::Archive(ab)) => {
            assert_eq!(aa.kind, ab.kind, "{label}: archive kind");
            assert_eq!(aa.count(), ab.count(), "{label}: archive count");
            for (ra, rb) in aa.resources().iter().zip(ab.resources().iter()) {
                assert_eq!(
                    ra.resref.to_ascii_lowercase(),
                    rb.resref.to_ascii_lowercase()
                );
                assert_eq!(ra.res_type, rb.res_type);
                assert_eq!(ra.data, rb.data);
            }
        }
        _ => panic!("{label}: mismatched Doc variants"),
    }
}

fn assert_twoda_eq(a: &TwoDaFile, b: &TwoDaFile, label: &str) {
    assert_eq!(a.column_count(), b.column_count(), "{label}: col count");
    assert_eq!(a.row_count(), b.row_count(), "{label}: row count");
    for c in 0..a.column_count() {
        assert_eq!(a.column_label(c).unwrap(), b.column_label(c).unwrap());
    }
    for r in 0..a.row_count() {
        assert_eq!(a.row_label(r).unwrap(), b.row_label(r).unwrap());
        for c in 0..a.column_count() {
            assert_eq!(
                a.cell(r, c).unwrap(),
                b.cell(r, c).unwrap(),
                "{label} r={r} c={c}"
            );
        }
    }
}

fn assert_gff_struct_eq(a: &GffStruct, b: &GffStruct, label: &str) {
    assert_eq!(a.type_id, b.type_id, "{label}: struct_id");
    assert_eq!(a.len(), b.len(), "{label}: field count");
    for (fa, fb) in a.fields().iter().zip(b.fields().iter()) {
        assert_eq!(fa.label(), fb.label(), "{label}: field label");
        assert_field_value_eq(&fa.value, &fb.value, &format!("{label}.{}", fa.label()));
    }
}

fn assert_field_value_eq(a: &FieldValue, b: &FieldValue, label: &str) {
    match (a, b) {
        (FieldValue::Float(x), FieldValue::Float(y)) => {
            assert_eq!(x.to_bits(), y.to_bits(), "{label}: float");
        }
        (FieldValue::Double(x), FieldValue::Double(y)) => {
            assert_eq!(x.to_bits(), y.to_bits(), "{label}: double");
        }
        (FieldValue::Orientation(x), FieldValue::Orientation(y)) => {
            for i in 0..4 {
                assert_eq!(x[i].to_bits(), y[i].to_bits(), "{label}: orient[{i}]");
            }
        }
        (FieldValue::Position(x), FieldValue::Position(y)) => {
            for i in 0..3 {
                assert_eq!(x[i].to_bits(), y[i].to_bits(), "{label}: pos[{i}]");
            }
        }
        (FieldValue::ExoLocString(x), FieldValue::ExoLocString(y)) => {
            assert_eq!(x.strref, y.strref, "{label}: loc strref");
            assert_eq!(x.substrings, y.substrings, "{label}: loc substrings");
        }
        (FieldValue::Struct(x), FieldValue::Struct(y)) => assert_gff_struct_eq(x, y, label),
        (FieldValue::List(x), FieldValue::List(y)) => {
            assert_eq!(x.len(), y.len(), "{label}: list len");
            for (i, (sa, sb)) in x.iter().zip(y.iter()).enumerate() {
                assert_gff_struct_eq(sa, sb, &format!("{label}[{i}]"));
            }
        }
        _ => assert_eq!(a, b, "{label}"),
    }
}

#[test]
fn typed_json_round_trips_all_formats() {
    for (ext, mut doc) in [
        ("utc", synthetic_gff()),
        ("2da", synthetic_twoda()),
        ("tlk", synthetic_tlk()),
        ("ssf", synthetic_ssf()),
        ("mod", synthetic_archive()),
    ] {
        let typed = to_typed_json(&doc);
        assert_eq!(typed["schema"], SCHEMA_VERSION);
        let mut rebuilt = from_typed_json(&typed).unwrap();
        let encoded = rebuilt.encode().unwrap();
        let reparsed = Doc::parse(&encoded, ext, &format!("roundtrip.{ext}")).unwrap();
        assert_semantic_eq(&doc, &reparsed, ext);
        let _ = doc.encode().unwrap();
    }
}

#[test]
fn typed_json_preserves_nonfinite_gff_bits() {
    use serde_json::{json, Value};

    let mut gff = GffFile::new_file("UTI ", "special.uti");
    for (label, value) in [
        ("Single", FieldValue::Float(f32::from_bits(0xffc0_1234))),
        (
            "Double",
            FieldValue::Double(f64::from_bits(0x7ff8_0000_0000_4321)),
        ),
        (
            "Orientation",
            FieldValue::Orientation([f32::INFINITY, f32::NEG_INFINITY, -0.0, 1.5]),
        ),
        (
            "Position",
            FieldValue::Position([f32::from_bits(0x7f80_0001), 2.0, 3.0]),
        ),
    ] {
        gff.root.add_field(GffField::new(label, value));
    }
    let expected = Doc::Gff(gff).encode().unwrap();
    let parsed = Doc::parse(&expected, "uti", "special.uti").unwrap();
    let typed = to_typed_json(&parsed);
    assert_eq!(typed["fields"][0]["value"], json!({"bits":"0xffc01234"}));
    assert_eq!(
        typed["fields"][1]["value"],
        json!({"bits":"0x7ff8000000004321"})
    );
    assert_eq!(
        typed["fields"][2]["value"],
        json!([{"bits":"0x7f800000"}, {"bits":"0xff800000"}, -0.0, 1.5])
    );

    let serialized = serde_json::to_vec(&typed).unwrap();
    let decoded: Value = serde_json::from_slice(&serialized).unwrap();
    assert_eq!(
        from_typed_json(&decoded).unwrap().encode().unwrap(),
        expected
    );

    for (field, invalid) in [
        (0, json!(null)),
        (0, json!(1.0e100)),
        (0, json!({"bits":"0x3f800000"})),
        (0, json!({"bits":"0x7f800000", "extra":1})),
        (1, json!({"bits":"0x7f800000"})),
        (3, json!([2.0, 3.0, {"bits":"0xn0000000"}])),
    ] {
        let mut invalid_doc = typed.clone();
        invalid_doc["fields"][field]["value"] = invalid;
        assert!(from_typed_json(&invalid_doc).is_err());
    }
}

#[test]
fn typed_json_preserves_nonfinite_tlk_sound_length() {
    use serde_json::json;

    let mut source = synthetic_tlk().encode().unwrap();
    source[56..60].copy_from_slice(&0xffc0_1234u32.to_le_bytes());
    let parsed = Doc::parse(&source, "tlk", "special.tlk").unwrap();
    let mut typed = to_typed_json(&parsed);
    assert_eq!(
        typed["entries"][0]["sound_length"],
        json!({"bits":"0xffc01234"})
    );
    assert_eq!(from_typed_json(&typed).unwrap().encode().unwrap(), source);

    typed["entries"][0]["sound_length"] = json!(null);
    let legacy = from_typed_json(&typed).unwrap().encode().unwrap();
    assert_eq!(&legacy[56..60], &0.0f32.to_le_bytes());
    typed["entries"][0]["sound_length"] = json!({"bits":"0x7f8000000"});
    assert!(from_typed_json(&typed).is_err());
}

#[test]
fn gff_ops_set_missing_requires_type_and_rejects_invalid_values() {
    let mut doc = synthetic_gff();

    // Missing field without --type errors cleanly.
    let err = set(&mut doc, "Comment", "hi", None).unwrap_err();
    assert!(matches!(err, EditError::MissingFieldNeedsType { .. }));

    // With --type creates the field.
    set(&mut doc, "Comment", "custom note", Some(GffType::ExoString)).unwrap();
    assert_eq!(get(&doc, "Comment").unwrap(), "custom note");

    // Existing field silent-ignore pitfall check: non-integer into Short errors!
    let err = set(&mut doc, "HitPoints", "not_a_number", None).unwrap_err();
    assert!(matches!(err, EditError::InvalidValue { .. }));
    assert_eq!(get(&doc, "HitPoints").unwrap(), 42);

    // Overflow check for Byte/Short.
    assert!(matches!(
        set(&mut doc, "HitPoints", "999999", None).unwrap_err(),
        EditError::InvalidValue { .. }
    ));

    // Setting valid nested list item field in both dot-bracket and backslash syntax.
    set(&mut doc, "ClassList[0].ClassLevel", "9", None).unwrap();
    assert_eq!(get(&doc, r"ClassList\0\ClassLevel").unwrap(), 9);

    // Setting localized substring + strref.
    set(&mut doc, "FirstName(lang0)", "Carth", None).unwrap();
    set(&mut doc, "FirstName(strref)", "555", None).unwrap();
    assert_eq!(get(&doc, "FirstName(lang0)").unwrap(), "Carth");
    assert_eq!(get(&doc, "FirstName(strref)").unwrap(), 555);

    // Append struct to ClassList using `add`.
    let added = add(
        &mut doc,
        "ClassList",
        serde_json::json!({
            "struct_id": 2,
            "fields": [
                { "label": "Class", "type": "Int", "value": 4 },
                { "label": "ClassLevel", "type": "Short", "value": 3 }
            ]
        }),
    )
    .unwrap();
    assert_eq!(added["added_index"], 1);
    assert_eq!(get(&doc, "ClassList[1].Class").unwrap(), 4);

    // Delete nested field + list item via `unset`.
    unset(&mut doc, "ClassList[1].Class").unwrap();
    assert!(get(&doc, "ClassList[1].Class").is_err());
    unset(&mut doc, "ClassList[1]").unwrap();
    assert!(get(&doc, "ClassList[1]").is_err());
}

#[test]
fn typed_archives_preserve_observed_names_and_accept_legacy_input() {
    let tpc = ResType::from_extension("tpc").unwrap().0;
    let mut capsule = ErfFile::create("room.mod", ArchiveKind::Mod);
    for (resref, byte) in [("tile copy", 1), ("tilecopy", 2)] {
        capsule
            .upsert_exact_resource(odyssey_formats::erf::Resource {
                resref: resref.into(),
                res_type: tpc,
                reserved_erf: 4,
                reserved_rim: 0,
                data: vec![byte],
            })
            .unwrap();
    }
    let mut doc = Doc::parse(&capsule.to_bytes().unwrap(), "mod", "room.mod").unwrap();
    doc.add_archive_member("tile copy.tpc", &[3], true).unwrap();
    assert!(doc
        .add_archive_member("tile  copy.tpc", &[9], true)
        .is_err());
    let json = to_typed_json(&doc);
    assert_eq!(json["ordered_directory"], true);
    let resources = json["resources"].as_array().unwrap();
    assert!(resources
        .iter()
        .any(|r| r["resref"] == "tile copy" && r["resref_exact"] == true));
    assert!(resources
        .iter()
        .any(|r| r["resref"] == "tilecopy" && r.get("resref_exact").is_none()));
    let Doc::Archive(edited) = from_typed_json(&json).unwrap() else {
        panic!("expected archive");
    };
    assert_eq!(edited.resource_data("tile copy", tpc).unwrap(), &[3]);
    assert_eq!(edited.resource_data("tilecopy", tpc).unwrap(), &[2]);
    let legacy = serde_json::json!({
        "schema": SCHEMA_VERSION,
        "format": "ARCHIVE",
        "kind": "mod",
        "resources": [{"resref": "tile copy", "res_type": tpc, "data_base64": "AQ=="}],
    });
    let mut ordered = legacy.clone();
    ordered["ordered_directory"] = serde_json::json!(true);
    let Doc::Archive(ordered) = from_typed_json(&ordered).unwrap() else {
        panic!("expected archive");
    };
    assert_eq!(ordered.resource_data("tile copy", tpc).unwrap(), &[1]);
    assert!(ordered.resource_data("tilecopy", tpc).is_err());

    let Doc::Archive(legacy) = from_typed_json(&legacy).unwrap() else {
        panic!("expected archive");
    };
    assert_eq!(legacy.resource_data("tilecopy", tpc).unwrap(), &[1]);
    assert!(legacy.resource_data("tile copy", tpc).is_err());
}

#[test]
fn ordered_archive_rejects_invalid_wire_metadata() {
    let ordered = serde_json::json!({
        "schema": SCHEMA_VERSION,
        "format": "ARCHIVE",
        "ordered_directory": true,
        "kind": "mod",
        "loc_string_strref": u32::MAX,
        "rim_unknown": u32::MAX,
        "loc_strings": [{"language_id": u32::MAX, "text": "Fixture"}],
        "resources": [{
            "resref": "room",
            "res_type": 0,
            "reserved_erf": u16::MAX,
            "reserved_rim": u16::MAX,
            "data_base64": "AQ==",
        }],
    });
    let decoded = to_typed_json(&from_typed_json(&ordered).unwrap());
    assert_eq!(decoded["loc_string_strref"], u32::MAX);
    assert_eq!(decoded["rim_unknown"], u32::MAX);
    assert_eq!(decoded["loc_strings"], ordered["loc_strings"]);
    assert_eq!(decoded["resources"][0]["reserved_erf"], u16::MAX);
    assert_eq!(decoded["resources"][0]["reserved_rim"], u16::MAX);

    let mut defaults = ordered.clone();
    for (pointer, field, value) in [
        (
            "/resources/0/reserved_erf",
            "reserved_erf",
            serde_json::json!(65536),
        ),
        (
            "/resources/0/reserved_rim",
            "reserved_rim",
            serde_json::json!(false),
        ),
        (
            "/loc_string_strref",
            "loc_string_strref",
            serde_json::json!(-1),
        ),
        (
            "/rim_unknown",
            "rim_unknown",
            serde_json::json!(4294967296_u64),
        ),
        (
            "/loc_strings/0/language_id",
            "language_id",
            serde_json::json!("1"),
        ),
    ] {
        let mut malformed = ordered.clone();
        *malformed.pointer_mut(pointer).unwrap() = value;
        let error = from_typed_json(&malformed)
            .err()
            .expect("invalid ordered metadata");
        assert!(error.to_string().contains(field), "{error}");
        malformed
            .as_object_mut()
            .unwrap()
            .remove("ordered_directory");
        let legacy = to_typed_json(&from_typed_json(&malformed).unwrap());
        assert_eq!(legacy.pointer(pointer).unwrap(), 0);

        let (parent, key) = pointer.rsplit_once('/').unwrap();
        defaults
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
    }
    let defaults = to_typed_json(&from_typed_json(&defaults).unwrap());
    assert_eq!(defaults["loc_string_strref"], 0);
    assert_eq!(defaults["rim_unknown"], 0);
    assert_eq!(defaults["loc_strings"][0]["language_id"], 0);
    assert_eq!(defaults["resources"][0]["reserved_erf"], 0);
    assert_eq!(defaults["resources"][0]["reserved_rim"], 0);
}

#[test]
fn typed_archive_round_trip_keeps_repeated_directory_entries_in_order() {
    use odyssey_formats::erf::{ArchiveDirectory, LocString, Resource};
    use odyssey_formats::latin1::decode_nul_terminated;

    let names = ["Zed", "room", "Room", "room", "alpha"];
    let tpc = ResType::from_extension("tpc").unwrap().0;
    for (kind, format) in [(ArchiveKind::Mod, "mod"), (ArchiveKind::Rim, "rim")] {
        let resources = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| Resource {
                resref: name.into(),
                res_type: tpc,
                reserved_erf: index as u16,
                reserved_rim: if format == "rim" {
                    50 + index as u16
                } else {
                    0
                },
                data: vec![index as u8],
            })
            .collect();
        let mut source = ErfFile::from_ordered_resources("original", kind, resources).unwrap();
        if format == "mod" {
            source.loc_string_strref = 17;
            source.loc_strings.push(LocString {
                language_id: 0,
                text: "Original fixture".into(),
            });
        } else {
            source.rim_unknown = 17;
        }
        let doc = Doc::parse(&source.to_bytes().unwrap(), format, "original").unwrap();
        let typed = to_typed_json(&doc);
        let Doc::Archive(mut roundtrip) = from_typed_json(&typed).unwrap() else {
            panic!("expected archive");
        };
        let bytes = roundtrip.to_bytes().unwrap();
        let directory = ArchiveDirectory::parse(&bytes, "roundtrip").unwrap();
        assert_eq!(directory.entries().len(), names.len());
        for (index, (entry, expected_name)) in directory.entries().zip(names).enumerate() {
            assert_eq!(decode_nul_terminated(entry.resref), expected_name);
            assert_eq!(entry.res_type, tpc);
            assert_eq!(directory.payload(entry).unwrap(), &[index as u8]);
        }
        let decoded = Doc::parse(&bytes, format, "roundtrip").unwrap();
        assert_eq!(to_typed_json(&decoded), typed);
    }
}

#[test]
fn twoda_tlk_ssf_archive_ops_work() {
    // 2DA
    let mut twoda = synthetic_twoda();
    assert_eq!(get(&twoda, "0.label").unwrap(), "row_alpha");
    set(&mut twoda, "@1.cost", "25", None).unwrap();
    assert_eq!(get(&twoda, "1.cost").unwrap(), "25");
    unset(&mut twoda, "1.cost").unwrap();
    assert_eq!(get(&twoda, "1.cost").unwrap(), "****");
    let row_res = add(
        &mut twoda,
        "@2",
        serde_json::json!({ "label": "row_gamma", "cost": "99" }),
    )
    .unwrap();
    assert_eq!(row_res["added_row"], 2);
    assert_eq!(get(&twoda, "2.label").unwrap(), "row_gamma");

    // TLK
    let mut tlk = synthetic_tlk();
    assert_eq!(get(&tlk, "0.text").unwrap(), "Hello there.");
    set(&mut tlk, "0.text", "Updated line.", None).unwrap();
    assert_eq!(get(&tlk, "0.text").unwrap(), "Updated line.");
    let added_tlk = add(
        &mut tlk,
        "",
        serde_json::json!({ "text": "Third line.", "sound": "vo_line3" }),
    )
    .unwrap();
    assert_eq!(added_tlk["added_strref"], 2);
    assert_eq!(get(&tlk, "2.sound").unwrap(), "vo_line3");

    // SSF
    let mut ssf = synthetic_ssf();
    set(&mut ssf, "battlecry 1", "9876", None).unwrap();
    assert_eq!(get(&ssf, "Battlecry 1").unwrap(), 9876);
    unset(&mut ssf, "Battlecry 1").unwrap();
    assert_eq!(get(&ssf, "Battlecry 1").unwrap(), u32::MAX);

    // Archive add/get/rm
    let mut archive = synthetic_archive();
    assert_eq!(get(&archive, "alpha.2da").unwrap()["ext"], "2da");
    let mut extra_gff = new_doc("utc", "hero", None, &[]).unwrap();
    add(
        &mut archive,
        "hero.utc",
        serde_json::json!({
            "name": "hero.utc",
            "data_base64": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, extra_gff.encode().unwrap()),
        }),
    )
    .unwrap();
    assert_eq!(get(&archive, "hero.utc").unwrap()["resref"], "hero");
    unset(&mut archive, "hero.utc").unwrap();
    assert!(get(&archive, "hero.utc").is_err());
}

#[test]
fn unsupported_format_mentions_parity_roadmap() {
    let err = Doc::parse(b"BM  ", "tpc", "x.tpc").unwrap_err();
    assert!(matches!(err, EditError::Unsupported { .. }));
    assert!(err.to_string().contains("parity roadmap"));
}

#[test]
fn nul_separated_k1_2da_parses_and_encodes_cleanly() {
    let mut orig = synthetic_twoda();
    let tab_bytes = orig.encode().unwrap();

    // Convert header TAB separators and row-label TAB separators to NULs,
    // matching K1's rims/global.rim tables.
    let mut nul_bytes = tab_bytes.clone();
    let header_start = b"2DA V2.b\n".len();
    let header_nul = nul_bytes[header_start..]
        .iter()
        .position(|&b| b == 0)
        .unwrap()
        + header_start;
    for b in &mut nul_bytes[header_start..header_nul] {
        if *b == b'\t' {
            *b = 0;
        }
    }
    let row_count_at = header_nul + 1;
    let rows = u32::from_le_bytes(
        nul_bytes[row_count_at..row_count_at + 4]
            .try_into()
            .unwrap(),
    );
    let mut pos = row_count_at + 4;
    for _ in 0..rows {
        let tab = pos + nul_bytes[pos..].iter().position(|&b| b == b'\t').unwrap();
        nul_bytes[tab] = 0;
        pos = tab + 1;
    }

    let mut parsed = Doc::parse(&nul_bytes, "2da", "rims/global.rim/appearance.2da").unwrap();
    assert_semantic_eq(&orig, &parsed, "nul-2da");
    // Re-encoding emits the standard TAB-separated form.
    assert_eq!(parsed.encode().unwrap(), tab_bytes);
}

#[test]
fn install_writes_create_override_invalidate_cache_and_report_shadowing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("chitin.key"), b"KEY V1  \0\0\0\0\0\0\0\0").unwrap();
    fs::create_dir_all(root.join("modules")).unwrap();
    let cache_dir = tmp.path().join("cache");
    std::env::set_var("KQ_CACHE_DIR", &cache_dir);

    // Create a minimal valid KEY V1 file (so kq_index opens cleanly).
    let mut key = vec![0u8; 64];
    key[0..4].copy_from_slice(b"KEY ");
    key[4..8].copy_from_slice(b"V1  ");
    // bifs=0, keys=0, offset_to_file_table=64, offset_to_key_table=64
    key[16..20].copy_from_slice(&64u32.to_le_bytes());
    key[20..24].copy_from_slice(&64u32.to_le_bytes());
    fs::write(root.join("chitin.key"), &key).unwrap();

    // Seed modules/testmod.mod with hero.utc
    let mut mod_doc = Doc::Archive(ErfFile::create("testmod.mod", ArchiveKind::Mod));
    let mut gff = synthetic_gff();
    let gff_bytes = gff.encode().unwrap();
    mod_doc
        .add_archive_member("hero.utc", &gff_bytes, true)
        .unwrap();
    let mod_bytes = mod_doc.encode().unwrap();
    fs::write(root.join("modules/testmod.mod"), &mod_bytes).unwrap();

    // Write hero.utc to Override -> effective: true
    let report = write_to_install(
        root,
        &Dest::Override,
        "hero.utc",
        &gff_bytes,
        true,
        Some(&ResRefIdentity {
            resref: "hero".into(),
            restype: ResType::from_extension("utc").unwrap(),
        }),
    )
    .unwrap();
    assert!(report.effective);
    assert!(report.shadowed_by.is_none());
    assert!(root.join("Override/hero.utc").is_file());

    // Now write modules/testmod.mod while Override/hero.utc exists -> shadowed!
    let mod_report = write_to_install(
        root,
        &Dest::Module("testmod".into()),
        "testmod.mod",
        &mod_bytes,
        true,
        Some(&ResRefIdentity {
            resref: "hero".into(),
            restype: ResType::from_extension("utc").unwrap(),
        }),
    )
    .unwrap();
    assert!(!mod_report.effective);
    assert!(mod_report
        .shadowed_by
        .as_deref()
        .is_some_and(|s| s.to_ascii_lowercase().contains("override")));

    // Test atomic file write + backup behavior.
    let loose = root.join("loose.utc");
    let first = write_to_file(&loose, &gff_bytes, false).unwrap();
    assert!(first.backup.is_none()); // new file has no backup
    let second = write_to_file(&loose, &gff_bytes, false).unwrap();
    assert!(second.backup.as_ref().is_some_and(|p| p.is_file()));
    if let Some(bak) = second.backup {
        let _ = fs::remove_file(bak);
    }
}

#[test]
#[ignore = "requires KQ_TEST_INSTALL"]
fn roundtrip_real_install() {
    let install_path =
        std::env::var("KQ_TEST_INSTALL").expect("set KQ_TEST_INSTALL to a KotOR installation root");
    let (_install, index, _) =
        kq_index::open(Path::new(&install_path), false, false).expect("open KQ_TEST_INSTALL");

    let mut total = 0usize;
    let mut passed = 0usize;
    let mut by_ext: BTreeMap<String, usize> = BTreeMap::new();
    let mut known_2da_skips: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures: Vec<(String, String, String)> = Vec::new();
    let mut file_cache: std::collections::HashMap<std::path::PathBuf, Vec<u8>> =
        std::collections::HashMap::new();

    for res in &index.resources {
        let ext = match res.restype.extension() {
            Some(e) => e,
            None => continue,
        };
        if !(res.restype.is_gff() || matches!(ext, "2da" | "tlk" | "ssf")) {
            continue;
        }
        let file_path = index.file(res);
        let file_bytes = file_cache
            .entry(file_path.to_path_buf())
            .or_insert_with(|| fs::read(file_path).expect("read archive/file"));
        let start = res.offset as usize;
        let end = start + res.size as usize;
        let raw = &file_bytes[start..end];
        if raw.is_empty() {
            continue;
        }

        total += 1;
        *by_ext.entry(ext.to_string()).or_default() += 1;
        let virt = index.virt_path(res);
        let run = (|| -> std::result::Result<(), String> {
            let doc = Doc::parse(raw, ext, &virt).map_err(|e| format!("parse: {e}"))?;
            let typed = to_typed_json(&doc);
            let mut rebuilt =
                from_typed_json(&typed).map_err(|e| format!("from_typed_json: {e}"))?;
            let encoded = rebuilt.encode().map_err(|e| format!("encode: {e}"))?;
            let reparsed = Doc::parse(&encoded, ext, &virt).map_err(|e| format!("reparse: {e}"))?;
            let typed_after = to_typed_json(&reparsed);
            if typed != typed_after {
                return Err("typed JSON mismatch after round-trip".into());
            }
            Ok(())
        })();
        match run {
            Ok(()) => passed += 1,
            Err(err) if ext == "2da" && err.contains("(2DA-28)") => {
                let code = "2DA-28 (0-row empty 2da stub)";
                *known_2da_skips.entry(code.to_string()).or_default() += 1;
                eprintln!("NOTE [{ext}] {virt}: {err}");
            }
            Err(err) => {
                failures.push((ext.to_string(), virt, err));
            }
        }
    }

    println!(
        "KQ_TEST_INSTALL round-trip passed={passed}/{total}, known_2da={known_2da_skips:?}, by_ext={by_ext:?}"
    );
    if !failures.is_empty() {
        for (ext, virt, err) in &failures {
            eprintln!("FAILURE [{ext}] {virt}: {err}");
        }
        panic!(
            "{} / {total} resources failed unexpected typed round-trip",
            failures.len()
        );
    }
}

#[test]
fn ltr_document_round_trip_preserves_probability_words_and_suffix() {
    use kq_edit::{from_typed_json, to_typed_json, Doc};

    let mut bytes = b"LTR V1.0\x1c".to_vec();
    bytes.resize(9 + 4 * 3 * 28 * (1 + 28 + 28 * 28), 0);
    bytes[9..13].copy_from_slice(&0x7fc0_1234u32.to_le_bytes());
    bytes.extend_from_slice(&[0, 0xff, 0x80, 1]);
    let mut doc = Doc::parse(&bytes, "", "authored.ltr").unwrap();
    assert_eq!(doc.default_extension(), "ltr");
    assert_eq!(doc.encode().unwrap(), bytes);
    let typed = to_typed_json(&doc);
    assert_eq!(typed["format"], "LTR");
    assert_eq!(from_typed_json(&typed).unwrap().encode().unwrap(), bytes);

    let mut wrong_format = b"LIP V1.0".to_vec();
    wrong_format.extend_from_slice(&0f32.to_le_bytes());
    wrong_format.extend_from_slice(&0u32.to_le_bytes());
    assert!(Doc::parse(&wrong_format, "lip", "valid.lip").is_ok());
    assert!(Doc::parse(&wrong_format, "ltr", "mislabeled.ltr").is_err());
    assert!(Doc::parse(&bytes[..13], "ltr", "truncated.ltr").is_err());
    bytes[8] = 26;
    assert!(Doc::parse(&bytes, "ltr", "wrong-alphabet.ltr").is_err());
}
