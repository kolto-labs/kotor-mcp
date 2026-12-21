//! Resource projections and explicit Git filesystem comparisons use the same CLI.
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, args: &[&str], code: i32) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_kq"))
        .current_dir(dir)
        .env("GIT_EXTERNAL_DIFF", "must-not-run")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "diff.external")
        .env("GIT_CONFIG_VALUE_0", "must-not-run")
        .arg("diff")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn resource_controls_are_native_and_reverse_json_too() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("a.json"), r#"{"x":1}"#).unwrap();
    fs::write(dir.join("b.json"), r#"{"x":2}"#).unwrap();
    let call = |opts: &[&str]| run(dir, &[opts, &["a.json", "b.json"]].concat(), 5);
    let report: Value = serde_json::from_str(&call(&["-R"])).unwrap();
    assert_eq!(report["left"], "b.json");
    assert_eq!(report["ops"][0]["old"], 2);
    assert_eq!(call(&["--quiet"]), "");
    assert_eq!(call(&["-z", "--name-status"]), "M\0b.json\0");
    assert_eq!(call(&["--format=name-only", "-R"]), "a.json\n");
    assert!(call(&["--shortstat"]).contains("1 file changed"));
    let patch = call(&["--patch-with-stat", "--default-prefix", "--line-prefix=> "]);
    assert!(patch.contains("> --- a/a.json\n> +++ b/b.json\n> @@"));
    assert!(patch.contains("+1 -1"));
    assert!(call(&["--color=always", "-p"]).contains("\x1b[32m+"));
    assert_eq!(call(&["-p", "-o", "out.diff", "--color=always"]), "");
    assert!(!fs::read_to_string(dir.join("out.diff"))
        .unwrap()
        .contains('\x1b'));
    run(dir, &["--stat", "--name-status", "a.json", "b.json"], 2);
    run(dir, &["--no-index", "--shadow", "a.json"], 2);
}

#[test]
fn git_filters_operate_on_decoded_lines_and_keep_content_intact() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let call = |opts: &[&str], code| run(dir, &[opts, &["a.nss", "b.nss"]].concat(), code);
    fs::write(dir.join("a.nss"), "void main() {\n    int count = 1;\n}\n").unwrap();
    fs::write(
        dir.join("b.nss"),
        "void main() {\n    int count = 1;  \n}\n",
    )
    .unwrap();
    for flag in [
        "-w",
        "-b",
        "--ignore-space-at-eol",
        "-Icount",
        "-Sabsent",
        "-Gabsent",
    ] {
        assert_eq!(call(&[flag], 0), "");
    }
    assert!(call(&["--check"], 5).contains("b.nss:2: trailing whitespace"));
    fs::write(dir.join("b.nss"), "void main() {\n    int count = 2;\n}\n").unwrap();
    assert_eq!(call(&["--check"], 0), "");
    assert_eq!(call(&["-Gcount", "--quiet"], 5), "");
    assert_eq!(call(&["-Scount", "--quiet"], 0), "");
    assert!(call(&["-S2", "--word-diff", "--word-diff-regex=[0-9]+"], 5).contains("[-1-]{+2+}"));
    for flag in [
        "--histogram",
        "--minimal",
        "--patience",
        "--diff-algorithm=histogram",
        "--anchored=void",
        "--inter-hunk-context=2",
        "-W",
    ] {
        let patch = call(&[flag], 5);
        assert!(patch.starts_with("--- a.nss\n+++ b.nss\n@@"));
        assert!(patch.contains("+    int count = 2;"));
    }
    fs::write(dir.join("b.nss"), "--- left\n+++ right\nleft => right\n").unwrap();
    assert!(call(&["--histogram"], 5).contains("+--- left\n++++ right\n+left => right\n"));
    run(dir, &["--no-index", "-G[", "a.nss", "b.nss"], 1);
}

#[test]
fn directories_detect_renames_and_binary_patch_replays() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for name in ["before", "after"] {
        fs::create_dir(dir.join(name)).unwrap();
    }
    fs::write(dir.join("before/old.nss"), "void main(){}\n").unwrap();
    fs::write(dir.join("after/new.nss"), "void main(){}\n").unwrap();
    let listing = run(
        dir,
        &[
            "--no-index",
            "--name-status",
            "-M",
            "--diff-filter=R",
            "before",
            "after",
        ],
        5,
    );
    assert!(listing.contains("R100\tbefore/old.nss\tafter/new.nss"));
    let left = b"NCS V1.0\x42\0\0\0\x0f\x20\0";
    let right = b"NCS V1.0\x42\0\0\0\x11\x2d\0\x20\0";
    fs::write(dir.join("before/test.ncs"), left).unwrap();
    fs::write(dir.join("after/test.ncs"), right).unwrap();
    let patch = run(
        dir,
        &[
            "--no-index",
            "--binary",
            "before/test.ncs",
            "after/test.ncs",
        ],
        5,
    );
    assert!(patch.contains("GIT binary patch"));
    fs::write(dir.join("test.ncs"), left).unwrap();
    fs::write(dir.join("binary.patch"), patch).unwrap();
    assert!(Command::new("git")
        .current_dir(dir)
        .args(["apply", "-p2", "binary.patch"])
        .status()
        .unwrap()
        .success());
    assert_eq!(fs::read(dir.join("test.ncs")).unwrap(), right);
}
