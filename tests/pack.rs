//! `mdz pack`: directory packages become canonical `.mdz` archives.

use std::path::Path;

use assert_cmd::Command as AssertCommand;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use mdz::error::{Options, Report};
use mdz::pack::{pack_dir, pack_to};
use mdz::package::Package;
use mdz::validate::validate;
use mdz::zip::read;

const MANIFEST: &[u8] = br#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"},{"path":"zeta.md"}],"assets":[{"path":"assets/logo.png","mediaType":"image/png"}],"x-custom":{"keep":[1,2,3]}}"#;
const DOCUMENT: &[u8] = b"# Hello\n\nA minimal MDZ package.\n";
const ZETA: &[u8] = b"# Zeta\n\nThe last document.\n";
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

/// A valid tree: manifest, two documents, one asset.
fn write_tree(root: &Path) {
    write_file(root, "mdz.json", MANIFEST);
    write_file(root, "doc.md", DOCUMENT);
    write_file(root, "zeta.md", ZETA);
    write_file(root, "assets/logo.png", PNG);
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn error_codes(report: &Report) -> Vec<&'static str> {
    report.errors.iter().map(|d| d.code).collect()
}

fn assert_has(report: &Report, code: &str) {
    assert!(
        report.errors.iter().any(|d| d.code == code),
        "expected {code}, got {:?}",
        error_codes(report)
    );
}

fn cli() -> AssertCommand {
    AssertCommand::cargo_bin("mdz").expect("binary exists")
}

#[test]
fn packs_minimal_tree_with_manifest_first() {
    let dir = tempdir();
    write_tree(dir.path());

    let bytes = pack_dir(dir.path(), false).expect("pack succeeds");
    let archive = read::open(&bytes).expect("archive opens");

    let first = &archive.entries[0];
    assert_eq!(first.name, "mdz.json");
    assert_eq!(first.method, 0, "mdz.json must be STORED");

    let packed_manifest = archive.read_entry("mdz.json").expect("read manifest");
    let source_manifest = std::fs::read(dir.path().join("mdz.json")).expect("read source");
    assert_eq!(
        packed_manifest, source_manifest,
        "plain pack copies bytes verbatim"
    );
}

#[test]
fn entries_after_manifest_are_sorted_by_path_bytes() {
    let dir = tempdir();
    write_tree(dir.path());

    let bytes = pack_dir(dir.path(), false).expect("pack succeeds");
    let archive = read::open(&bytes).expect("archive opens");

    let names: Vec<&str> = archive.entries[1..]
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    assert_eq!(names, sorted);
    assert_eq!(names, ["assets/logo.png", "doc.md", "zeta.md"]);
}

#[test]
fn packing_twice_is_byte_identical() {
    let dir = tempdir();
    write_tree(dir.path());

    let first = pack_dir(dir.path(), false).expect("first pack");
    let second = pack_dir(dir.path(), false).expect("second pack");
    assert_eq!(first, second);
}

#[test]
fn seal_hashes_every_document_and_asset_without_touching_source() {
    let dir = tempdir();
    write_tree(dir.path());
    let source_before = std::fs::read(dir.path().join("mdz.json")).expect("read source");

    let bytes = pack_dir(dir.path(), true).expect("sealed pack succeeds");
    let archive = read::open(&bytes).expect("archive opens");
    let packed = archive.read_entry("mdz.json").expect("read manifest");
    let value: serde_json::Value = serde_json::from_slice(&packed).expect("valid JSON");

    let expected = [
        ("documents", "doc.md", DOCUMENT),
        ("documents", "zeta.md", ZETA),
        ("assets", "assets/logo.png", PNG),
    ];
    for (key, path, data) in expected {
        let item = value[key]
            .as_array()
            .expect("array")
            .iter()
            .find(|item| item["path"] == path)
            .unwrap_or_else(|| panic!("{path} missing from {key}"));
        assert_eq!(item["sha256"], serde_json::Value::String(sha256_hex(data)));
    }

    assert_eq!(value["x-custom"], serde_json::json!({"keep": [1, 2, 3]}));
    assert_eq!(
        std::fs::read(dir.path().join("mdz.json")).expect("read source"),
        source_before,
        "pack must not modify the input directory"
    );
}

#[test]
fn plain_pack_rejects_stale_hash_and_writes_nothing() {
    let dir = tempdir();
    let stale = format!(
        r#"{{"specVersion":"0.1","entry":"doc.md","documents":[{{"path":"doc.md","sha256":"{}"}}],"assets":[]}}"#,
        "0".repeat(64)
    );
    write_file(dir.path(), "mdz.json", stale.as_bytes());
    write_file(dir.path(), "doc.md", DOCUMENT);

    let report = pack_dir(dir.path(), false).expect_err("stale seal is rejected");
    assert_has(&report, "E601");

    let out = dir.path().join("out.mdz");
    let report = pack_to(dir.path(), &out, false).expect_err("stale seal is rejected");
    assert_has(&report, "E601");
    assert!(!out.exists(), "no output file on validation failure");
}

#[test]
fn seal_refreshes_stale_hashes() {
    let dir = tempdir();
    let stale = format!(
        r#"{{"specVersion":"0.1","entry":"doc.md","documents":[{{"path":"doc.md","sha256":"{}"}}],"assets":[]}}"#,
        "0".repeat(64)
    );
    write_file(dir.path(), "mdz.json", stale.as_bytes());
    write_file(dir.path(), "doc.md", DOCUMENT);

    let bytes = pack_dir(dir.path(), true).expect("sealed pack succeeds");
    let archive = read::open(&bytes).expect("archive opens");
    let packed = archive.read_entry("mdz.json").expect("read manifest");
    let value: serde_json::Value = serde_json::from_slice(&packed).expect("valid JSON");

    assert_eq!(
        value["documents"][0]["sha256"],
        serde_json::Value::String(sha256_hex(DOCUMENT))
    );
}

#[test]
fn skip_seal_check_suppresses_e601_but_not_e602_or_e600() {
    use mdz::manifest::{Document, Manifest};

    let document = |path: &str, sha256: Option<String>| Document {
        id: None,
        path: path.to_string(),
        title: None,
        summary: None,
        order: None,
        sha256,
    };
    let manifest = Manifest {
        spec_version: "0.1".to_string(),
        entry: "a.md".to_string(),
        documents: vec![
            // Well-formed but stale: suppressed by skip_seal_check.
            document("a.md", Some("a".repeat(64))),
            // Malformed: still E602.
            document("bad.md", Some("zzz".to_string())),
            // Absent: still E600 when a seal is required.
            document("missing.md", None),
        ],
        assets: Vec::new(),
        presentation: None,
    };
    let pkg = Package {
        manifest,
        manifest_bytes: Vec::new(),
        files: [
            ("a.md".to_string(), b"# a\n".to_vec()),
            ("bad.md".to_string(), b"# bad\n".to_vec()),
            ("missing.md".to_string(), b"# missing\n".to_vec()),
        ]
        .into_iter()
        .collect(),
    };

    let report = validate(
        &pkg,
        &Options {
            canonical: false,
            require_seal: true,
            skip_seal_check: true,
        },
    );

    assert!(
        !report.errors.iter().any(|d| d.code == "E601"),
        "skip_seal_check must suppress E601: {:?}",
        error_codes(&report)
    );
    assert_has(&report, "E602");
    assert_has(&report, "E600");
}

#[cfg(unix)]
#[test]
fn symlink_in_input_is_e205() {
    use std::os::unix::fs::symlink;

    let dir = tempdir();
    write_tree(dir.path());
    symlink("doc.md", dir.path().join("link.md")).expect("create symlink");

    let report = pack_dir(dir.path(), false).expect_err("symlink is rejected");
    assert_has(&report, "E205");
}

#[cfg(unix)]
#[test]
fn non_utf8_filename_is_e204() {
    use std::os::unix::ffi::OsStrExt;

    let dir = tempdir();
    write_tree(dir.path());
    let name = std::ffi::OsStr::from_bytes(b"bad\xff.md");
    std::fs::write(dir.path().join(name), b"x").expect("write non-UTF-8 file");

    let report = pack_dir(dir.path(), false).expect_err("non-UTF-8 name is rejected");
    assert_has(&report, "E204");
}

#[test]
fn cli_pack_writes_output_and_exits_zero() {
    let dir = tempdir();
    write_tree(dir.path());
    let out = dir.path().join("out.mdz");

    cli()
        .arg("pack")
        .arg(dir.path())
        .arg("-o")
        .arg(&out)
        .assert()
        .success();

    assert!(out.exists(), "output archive exists");
    let bytes = std::fs::read(&out).expect("read output");
    read::open(&bytes).expect("output opens");
}

#[test]
fn cli_invalid_dir_exits_one_without_writing() {
    let dir = tempdir();
    // Manifest lists doc.md but the file is absent: E301.
    write_file(
        dir.path(),
        "mdz.json",
        br#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}],"assets":[]}"#,
    );
    let out = dir.path().join("out.mdz");

    cli()
        .arg("pack")
        .arg(dir.path())
        .arg("-o")
        .arg(&out)
        .assert()
        .code(1);

    assert!(!out.exists(), "no output file on validation failure");
}

#[test]
fn cli_missing_dir_exits_three() {
    let dir = tempdir();
    let missing = dir.path().join("does-not-exist");
    let out = dir.path().join("out.mdz");

    cli()
        .arg("pack")
        .arg(&missing)
        .arg("-o")
        .arg(&out)
        .assert()
        .code(3);
}

#[test]
fn cli_json_output_parses_and_reports_failure() {
    let dir = tempdir();
    write_file(
        dir.path(),
        "mdz.json",
        br#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}],"assets":[]}"#,
    );
    let out = dir.path().join("out.mdz");

    let output = cli()
        .arg("pack")
        .arg(dir.path())
        .arg("-o")
        .arg(&out)
        .arg("--json")
        .output()
        .expect("run mdz");

    assert_eq!(output.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(value["ok"], serde_json::Value::Bool(false));
    assert_eq!(value["specVersion"], "0.1");
    assert!(value["errors"].is_array());
    assert!(value["warnings"].is_array());
    assert!(!out.exists());
}

#[test]
fn cli_json_output_reports_success() {
    let dir = tempdir();
    write_tree(dir.path());
    let out = dir.path().join("out.mdz");

    let output = cli()
        .arg("pack")
        .arg(dir.path())
        .arg("-o")
        .arg(&out)
        .arg("--json")
        .output()
        .expect("run mdz");

    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("stdout is JSON");
    assert_eq!(value["ok"], serde_json::Value::Bool(true));
}
