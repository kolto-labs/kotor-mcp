//! End-to-end tests for `kq` write verbs (`get`, `set`, `unset`, `add`, `new`,
//! `export`, `import`, `pack`, `unpack`, `rm`) using synthetic files and
//! disposable KotOR installs.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn kq(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kq"))
        .args(args)
        .output()
        .expect("run kq")
}

fn kq_json(args: &[&str]) -> Value {
    let out = kq(args);
    assert!(
        out.status.success(),
        "kq {:?} failed (status={:?})\nstdout: {}\nstderr: {}",
        args,
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "kq {:?} did not emit JSON: {e}\nstdout: {}",
            args,
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn minimal_key_v1() -> Vec<u8> {
    let mut key = vec![0u8; 64];
    key[0..4].copy_from_slice(b"KEY ");
    key[4..8].copy_from_slice(b"V1  ");
    key[16..20].copy_from_slice(&64u32.to_le_bytes());
    key[20..24].copy_from_slice(&64u32.to_le_bytes());
    key
}

fn setup_fake_install(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("chitin.key"), minimal_key_v1()).unwrap();
    fs::create_dir_all(dir.join("modules")).unwrap();
    fs::create_dir_all(dir.join("Override")).unwrap();
}

#[test]
fn cat_explicit_file_keeps_bare_resource_lookup() {
    let tmp = tempfile::tempdir().unwrap();
    let install = tmp.path().join("install");
    setup_fake_install(&install);
    fs::write(install.join("Override/door.nss"), b"// installed").unwrap();
    let local = tmp.path().join("file kit");
    fs::create_dir(&local).unwrap();
    let loose_file = local.join("door.nss");
    fs::write(&loose_file, b"// loose").unwrap();

    for (target, expected) in [
        ("door.nss", b"// installed".as_slice()),
        ("./door.nss", b"// loose".as_slice()),
        (loose_file.to_str().unwrap(), b"// loose".as_slice()),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_kq"))
            .current_dir(&local)
            .arg("--install")
            .arg(&install)
            .args(["cat", target, "--raw"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{target}: {output:?}");
        assert_eq!(output.stdout, expected, "{target}");
    }
}

#[test]
fn file_target_requires_in_place_or_output() {
    let tmp = tempfile::tempdir().unwrap();
    let utc = tmp.path().join("hero.utc");
    kq_json(&[
        "new",
        "utc",
        "hero",
        "-o",
        utc.to_str().unwrap(),
        "--no-backup",
    ]);

    let err_out = kq(&[
        "set",
        utc.to_str().unwrap(),
        "Tag",
        "bad",
        "--type",
        "ExoString",
    ]);
    assert!(!err_out.status.success());
    let stderr = String::from_utf8_lossy(&err_out.stderr);
    assert!(stderr.contains("--in-place"), "{stderr}");
    assert!(stderr.contains("-o"), "{stderr}");
}

#[test]
fn new_set_get_unset_add_dry_run_export_import_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let utc = tmp.path().join("hero.utc");
    let utc_str = utc.to_str().unwrap();

    // `new` blank UTC
    let created = kq_json(&["new", "utc", "hero", "-o", utc_str, "--no-backup"]);
    assert_eq!(created["written"], utc_str);

    // `set --type` + `get`
    kq_json(&[
        "set",
        utc_str,
        "Tag",
        "c_hero",
        "--type",
        "ExoString",
        "--in-place",
        "--no-backup",
    ]);
    kq_json(&[
        "set",
        utc_str,
        "HitPoints",
        "45",
        "--type",
        "Short",
        "--in-place",
        "--no-backup",
    ]);
    kq_json(&[
        "set",
        utc_str,
        "ClassList",
        "[]",
        "--type",
        "List",
        "--in-place",
        "--no-backup",
    ]);
    assert_eq!(kq_json(&["get", utc_str, "Tag"])["value"], "c_hero");
    assert_eq!(kq_json(&["get", utc_str, "HitPoints"])["value"], 45);

    // `get` without PATH delegates to `cat`
    let cat_out = kq_json(&["get", utc_str]);
    assert_eq!(cat_out["content"]["Tag"], "c_hero");

    // `add` to GFF list + `set` nested dot-bracket + negative number
    kq_json(&[
        "add",
        utc_str,
        "ClassList",
        r#"{"struct_id":2,"fields":[{"label":"Class","type":"Int","value":0},{"label":"ClassLevel","type":"Short","value":1}]}"#,
        "--in-place",
        "--no-backup",
    ]);
    kq_json(&[
        "set",
        utc_str,
        "ClassList[0].Class",
        "-1",
        "--in-place",
        "--no-backup",
    ]);
    assert_eq!(
        kq_json(&["get", utc_str, "ClassList[0].Class"])["value"],
        -1
    );

    // `--dry-run` emits kq-delta-1 and does not modify disk
    let dry = kq_json(&["set", utc_str, "HitPoints", "99", "--dry-run"]);
    assert_eq!(dry["schema"], "kq-delta-1");
    assert_eq!(dry["dry_run"], true);
    assert!(dry["changes"].as_u64().unwrap() >= 1);
    assert_eq!(kq_json(&["get", utc_str, "HitPoints"])["value"], 45);

    // `unset` (and `delete-field` alias)
    kq_json(&[
        "delete-field",
        utc_str,
        "ClassList[0].ClassLevel",
        "--in-place",
        "--no-backup",
    ]);
    assert!(!kq(&["get", utc_str, "ClassList[0].ClassLevel"])
        .status
        .success());

    // `export --format typed` -> `import` -> round-trips cleanly
    let typed_path = tmp.path().join("hero.typed.json");
    kq_json(&[
        "export",
        utc_str,
        "--format",
        "typed",
        "-o",
        typed_path.to_str().unwrap(),
        "--no-backup",
    ]);
    let reimported = tmp.path().join("hero2.utc");
    kq_json(&[
        "import",
        typed_path.to_str().unwrap(),
        "-o",
        reimported.to_str().unwrap(),
        "--no-backup",
    ]);
    assert_eq!(
        kq_json(&["get", reimported.to_str().unwrap(), "HitPoints"])["value"],
        45
    );
}

#[test]
fn twoda_csv_export_import_and_pack_unpack_rm() {
    let tmp = tempfile::tempdir().unwrap();
    let table_path = tmp.path().join("custom.2da");
    kq_json(&[
        "new",
        "2da",
        "custom",
        "--columns",
        "label,cost",
        "-o",
        table_path.to_str().unwrap(),
        "--no-backup",
    ]);
    kq_json(&[
        "set",
        table_path.to_str().unwrap(),
        "0.label",
        "alpha",
        "--in-place",
        "--no-backup",
    ]);
    kq_json(&[
        "add",
        table_path.to_str().unwrap(),
        "@alpha",
        r#"{"label":"first_row","cost":"77"}"#,
        "--in-place",
        "--no-backup",
    ]);

    let csv_path = tmp.path().join("custom.csv");
    kq_json(&[
        "export",
        table_path.to_str().unwrap(),
        "--format",
        "csv",
        "-o",
        csv_path.to_str().unwrap(),
        "--no-backup",
    ]);
    let from_csv = tmp.path().join("from_csv.2da");
    kq_json(&[
        "import",
        csv_path.to_str().unwrap(),
        "-o",
        from_csv.to_str().unwrap(),
        "--no-backup",
    ]);
    assert_eq!(
        kq_json(&["get", from_csv.to_str().unwrap(), "@alpha.cost"])["value"],
        "77"
    );

    // Pack directory into .mod, unpack into another directory, rm member
    let src_dir = tmp.path().join("mod_src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::copy(&table_path, src_dir.join("custom.2da")).unwrap();
    fs::write(src_dir.join("readme.unrelated"), b"skip me").unwrap();

    let mod_path = tmp.path().join("bundle.mod");
    let pack_rep = kq_json(&[
        "pack",
        src_dir.to_str().unwrap(),
        "-o",
        mod_path.to_str().unwrap(),
        "--no-backup",
    ]);
    assert_eq!(pack_rep["count"], 1);

    let out_dir = tmp.path().join("unpacked");
    let unpack_rep = kq_json(&[
        "unpack",
        mod_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    assert_eq!(unpack_rep["count"], 1);
    assert!(out_dir.join("custom.2da").is_file());

    // Remove member from archive
    kq_json(&[
        "rm",
        "custom.2da",
        "--from",
        mod_path.to_str().unwrap(),
        "--no-backup",
    ]);
    let unpack_after = tmp.path().join("unpacked2");
    let after_rep = kq_json(&[
        "unpack",
        mod_path.to_str().unwrap(),
        "-o",
        unpack_after.to_str().unwrap(),
    ]);
    assert_eq!(after_rep["count"], 0);
}

#[test]
fn install_write_defaults_to_override_and_reports_effective_and_shadowed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("kotor");
    setup_fake_install(&root);

    // Seed a template .mod inside modules/mymod.mod containing target.utc
    let staging = tmp.path().join("stage");
    fs::create_dir_all(&staging).unwrap();
    let utc_seed = staging.join("target.utc");
    kq_json(&[
        "new",
        "utc",
        "target",
        "-o",
        utc_seed.to_str().unwrap(),
        "--no-backup",
    ]);
    kq_json(&[
        "set",
        utc_seed.to_str().unwrap(),
        "Tag",
        "orig",
        "--type",
        "ExoString",
        "--in-place",
        "--no-backup",
    ]);
    let mod_file = root.join("modules/mymod.mod");
    kq_json(&[
        "pack",
        staging.to_str().unwrap(),
        "-o",
        mod_file.to_str().unwrap(),
        "--no-backup",
    ]);

    // Edit ResRef inside install -> writes to Override/target.utc and reports effective=true
    let cache_dir = tmp.path().join("cache");
    let out = Command::new(env!("CARGO_BIN_EXE_kq"))
        .env("KQ_CACHE_DIR", &cache_dir)
        .args([
            "-i",
            root.to_str().unwrap(),
            "set",
            "target.utc",
            "Tag",
            "modded",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["effective"], true);
    assert!(root.join("Override/target.utc").is_file());

    // Now write into --to module:mymod while Override/target.utc still exists -> effective=false
    let out2 = Command::new(env!("CARGO_BIN_EXE_kq"))
        .env("KQ_CACHE_DIR", &cache_dir)
        .args([
            "-i",
            root.to_str().unwrap(),
            "set",
            "target.utc",
            "Tag",
            "in_mod",
            "--to",
            "module:mymod",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "{}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let report2: Value = serde_json::from_slice(&out2.stdout).unwrap();
    assert_eq!(report2["effective"], false);
    assert!(report2["shadowed_by"]
        .as_str()
        .is_some_and(|s| s.to_ascii_lowercase().contains("override")));

    // `rm target.utc --from override` removes Override copy
    let rm_out = Command::new(env!("CARGO_BIN_EXE_kq"))
        .env("KQ_CACHE_DIR", &cache_dir)
        .args([
            "-i",
            root.to_str().unwrap(),
            "rm",
            "target.utc",
            "--from",
            "override",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(rm_out.status.success());
    assert!(!root.join("Override/target.utc").exists());
}
