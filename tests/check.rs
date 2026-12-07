//! `mdz check`: readable validation of directories and archives, with the
//! canonical tier available for archives.

mod common;

use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

use mdz::pack::pack_dir;

use common::fixture;

const MANIFEST: &[u8] =
    br#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}],"assets":[]}"#;
const DOCUMENT: &[u8] = b"# Hello\n\nA minimal MDZ package.\n";

fn tempdir() -> TempDir {
    tempfile::tempdir().expect("create temp dir")
}

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, bytes).expect("write fixture file");
}

/// A valid tree: manifest plus one document.
fn write_tree(root: &Path) {
    write_file(root, "mdz.json", MANIFEST);
    write_file(root, "doc.md", DOCUMENT);
}

/// Pack a valid tree and write the archive bytes to `name` under `dir`.
fn packed_archive(dir: &TempDir, name: &str) -> std::path::PathBuf {
    let bytes = pack_dir(dir.path(), false).expect("pack succeeds");
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("write archive");
    path
}

fn cli() -> Command {
    Command::cargo_bin("mdz").expect("binary exists")
}

#[test]
fn valid_directory_exits_0() {
    let dir = tempdir();
    write_tree(dir.path());

    cli().arg("check").arg(dir.path()).assert().success();
}

#[test]
fn unlisted_file_exits_1_with_e300() {
    let dir = tempdir();
    write_tree(dir.path());
    write_file(dir.path(), "extra.txt", b"not in the manifest");

    cli()
        .arg("check")
        .arg(dir.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E300"));
}

#[test]
fn canonical_archive_from_pack_passes() {
    let dir = tempdir();
    write_tree(dir.path());
    let archive = packed_archive(&dir, "pkg.mdz");

    cli()
        .arg("check")
        .arg(&archive)
        .arg("--canonical")
        .assert()
        .success();
}

#[test]
fn foreign_archive_passes_readable_and_fails_canonical() {
    let path = fixture("foreign.zip");

    cli().arg("check").arg(&path).assert().success();

    cli()
        .arg("check")
        .arg(&path)
        .arg("--canonical")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E512"));
}

#[test]
fn json_failure_reports_ok_false_and_error_code() {
    let dir = tempdir();
    write_tree(dir.path());
    write_file(dir.path(), "extra.txt", b"not in the manifest");

    let output = cli()
        .arg("check")
        .arg(dir.path())
        .arg("--json")
        .output()
        .expect("run check");

    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(value["ok"], serde_json::Value::Bool(false));
    assert!(
        value["errors"][0]["code"].is_string(),
        "expected an error code, got {value}"
    );
}

#[test]
fn require_seal_on_unsealed_archive_exits_1_with_e600() {
    let dir = tempdir();
    write_tree(dir.path());
    let archive = packed_archive(&dir, "unsealed.mdz");

    cli()
        .arg("check")
        .arg(&archive)
        .arg("--require-seal")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E600"));
}

#[test]
fn nonexistent_path_exits_3() {
    let dir = tempdir();
    let missing = dir.path().join("missing.mdz");

    cli().arg("check").arg(&missing).assert().code(3);
}

#[test]
fn json_io_error_prints_an_empty_envelope() {
    let dir = tempdir();
    let missing = dir.path().join("missing.mdz");

    let output = cli()
        .arg("check")
        .arg(&missing)
        .arg("--json")
        .output()
        .expect("run check");

    assert_eq!(output.status.code(), Some(3));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(value["ok"], serde_json::Value::Bool(false));
    assert_eq!(value["specVersion"], "0.1");
    assert_eq!(value["errors"], serde_json::json!([]));
    assert_eq!(value["warnings"], serde_json::json!([]));
    assert!(
        !output.stderr.is_empty(),
        "the human message stays on stderr"
    );
}

#[test]
fn directory_with_missing_relative_link_exits_1_with_e401() {
    let dir = tempdir();
    write_tree(dir.path());
    write_file(
        dir.path(),
        "doc.md",
        b"# Hello\n\nSee [missing](missing.md).\n",
    );

    cli()
        .arg("check")
        .arg(dir.path())
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E401"));
}
