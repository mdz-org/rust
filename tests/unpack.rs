//! `mdz unpack`: traversal-safe, all-or-nothing extraction.

mod common;

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::TempDir;

use mdz::error::Options;
use mdz::pack::pack_dir;
use mdz::unpack::unpack_file;
use mdz::validate::validate_target;

use common::fixture;

const MANIFEST: &[u8] = br#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}],"assets":[{"path":"assets/logo.png","mediaType":"image/png"}]}"#;
const DOCUMENT: &[u8] = b"# Hello\n\nA minimal MDZ package.\n";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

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

/// A valid tree: manifest, one document, one asset in a subdirectory.
fn write_tree(root: &Path) {
    write_file(root, "mdz.json", MANIFEST);
    write_file(root, "doc.md", DOCUMENT);
    write_file(root, "assets/logo.png", PNG);
}

/// Pack the tree at `root` and write the archive next to it as `name`.
fn packed_archive(root: &Path, name: &str) -> PathBuf {
    let bytes = pack_dir(root, false).expect("pack succeeds");
    let path = root.join(name);
    std::fs::write(&path, bytes).expect("write archive");
    path
}

fn cli() -> Command {
    Command::cargo_bin("mdz").expect("binary exists")
}

#[test]
fn round_trip_validates_and_preserves_bytes() {
    let dir = tempdir();
    write_tree(dir.path());
    let archive = packed_archive(dir.path(), "pkg.mdz");
    let target = dir.path().join("extracted");

    let report = unpack_file(&archive, &target).expect("unpack succeeds");
    assert!(report.ok(), "unpack report: {report:?}");

    let validation = validate_target(&target, &Options::default()).expect("validate target");
    assert!(validation.ok(), "validation report: {validation:?}");

    assert_eq!(std::fs::read(target.join("mdz.json")).unwrap(), MANIFEST);
    assert_eq!(std::fs::read(target.join("doc.md")).unwrap(), DOCUMENT);
    assert_eq!(std::fs::read(target.join("assets/logo.png")).unwrap(), PNG);
}

#[test]
fn traversal_fixture_exits_1_without_writing_outside_target() {
    let dir = tempdir();
    let target = dir.path().join("extracted");

    cli()
        .arg("unpack")
        .arg(fixture("traversal.zip"))
        .arg("-d")
        .arg(&target)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E505"));

    assert!(!target.exists(), "target directory must not be created");
    assert!(
        !dir.path().join("evil.md").exists(),
        "traversal entry must not be written outside the target"
    );
}

#[test]
fn symlink_fixture_exits_1_and_creates_no_target() {
    let dir = tempdir();
    let target = dir.path().join("extracted");

    cli()
        .arg("unpack")
        .arg(fixture("symlink.zip"))
        .arg("-d")
        .arg(&target)
        .assert()
        .code(1)
        .stderr(predicate::str::contains("E506"));

    assert!(!target.exists(), "target directory must not be created");
}

#[test]
fn existing_target_exits_3_and_is_untouched() {
    let dir = tempdir();
    write_tree(dir.path());
    let archive = packed_archive(dir.path(), "pkg.mdz");
    let target = dir.path().join("existing");
    std::fs::create_dir(&target).expect("create target");
    std::fs::write(target.join("keep.txt"), b"keep").expect("write marker");

    cli()
        .arg("unpack")
        .arg(&archive)
        .arg("-d")
        .arg(&target)
        .assert()
        .code(3);

    assert_eq!(
        std::fs::read(target.join("keep.txt")).expect("marker survives"),
        b"keep"
    );
    let names: Vec<_> = std::fs::read_dir(&target)
        .expect("read target")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names.len(), 1, "target must be untouched: {names:?}");
}

#[test]
fn json_failure_reports_a_safety_code() {
    let dir = tempdir();
    let target = dir.path().join("extracted");

    let output = cli()
        .arg("unpack")
        .arg(fixture("traversal.zip"))
        .arg("-d")
        .arg(&target)
        .arg("--json")
        .output()
        .expect("run mdz unpack");

    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(value["ok"], serde_json::Value::Bool(false));
    assert_eq!(value["specVersion"], "0.1");
    assert!(value["warnings"].is_array());
    let code = value["errors"][0]["code"].as_str().expect("error code");
    assert!(
        code == "E505" || code == "E506",
        "expected E505 or E506, got {code}"
    );
}

#[test]
fn default_target_is_the_archive_stem_in_the_current_directory() {
    let dir = tempdir();
    write_tree(dir.path());
    packed_archive(dir.path(), "pkg.mdz");

    cli()
        .current_dir(dir.path())
        .arg("unpack")
        .arg("pkg.mdz")
        .assert()
        .success();

    assert!(
        dir.path().join("pkg").join("mdz.json").exists(),
        "default target is the archive file stem"
    );
}
