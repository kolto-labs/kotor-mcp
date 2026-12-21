//! Exercise the public CLI with a deterministic stand-in for the compiler.
#![cfg(unix)]
use serde_json::Value;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn candidate_and_reference_must_really_match() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("nwscript.nss"), "").unwrap();
    fs::write(root.join("a.nss"), "void main(){}").unwrap();
    fs::write(root.join("b.nss"), "void main(){ }").unwrap();
    let mut code = b"NCS V1.0\x42\0\0\0\x17\x1e\0\0\0\0\x08\x20\0\x20\0".to_vec();
    fs::write(root.join("good.ncs"), &code).unwrap();
    code[18] = 7;
    fs::write(root.join("wrong.ncs"), &code).unwrap();
    let compiler = root.join("compiler");
    fs::write(
        &compiler,
        r#"#!/bin/sh
cp "$(dirname "$0")/good.ncs" output.ncs
"#,
    )
    .unwrap();
    fs::set_permissions(&compiler, fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str], expected| {
        let out = Command::new(env!("CARGO_BIN_EXE_kq"))
            .current_dir(root)
            .args([
                "reconstruct",
                "--game",
                "1",
                "--nwscript",
                "nwscript.nss",
                "--compiler",
            ])
            .arg(&compiler)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let report = run(&["a.nss", "--candidate", "b.nss", "--diff"], 0);
    assert_eq!(report["reference"], "local_build");
    assert!(report["diff"].as_str().unwrap().contains("+void main(){ }"));
    for args in [
        ["a.nss", "--authoritative-ncs", "wrong.ncs"],
        ["wrong.ncs", "--candidate", "b.nss"],
    ] {
        let r = run(&args, 5);
        assert_eq!(r["exact_bytecode_match"], false);
        assert_ne!(r["baseline_sha256"], r["reconstructed_sha256"]);
        assert!(r["reconstructed_source"].is_null());
    }
}
