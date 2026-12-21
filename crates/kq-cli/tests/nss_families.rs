//! Generated fixtures exercise the CLI without distributing game data.
use std::{fs, process::Command};

#[test]
fn module_enrichment_keeps_literals_and_deduplicates_scripts() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..40 {
        let module = dir.path().join(if i < 10 { "puzzle" } else { "other" });
        fs::create_dir_all(&module).unwrap();
        let tag = if i < 10 { "PILLAR" } else { "DOOR" };
        let src=format!("int sub{i}() {{ return GetGlobalNumber(\"{tag}\"); }}\nvoid main() {{ int n = sub{i}(); }}");
        fs::write(module.join(format!("s{i}.nss")), &src).unwrap();
        if i == 0 {
            fs::write(module.join("copy.nss"), &src).unwrap();
        }
    }
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_kq"))
            .arg("nss-families")
            .arg(dir.path())
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, run().stdout);
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(json["population"], 40);
    assert_eq!(json["duplicates"], 1);
    assert_eq!(json["tests"], 4);
    let hits = json["candidates"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    let puzzle = hits.iter().find(|r| r["module"] == "puzzle").unwrap();
    assert_eq!(puzzle["hosts"], 10);
    assert_eq!(puzzle["total_hosts"], 10);
    assert_eq!(puzzle["lift"], 4.0);
    assert!((puzzle["adjusted_p"].as_f64().unwrap() - 4.0 / 847660528.0).abs() < 1e-18);
}
