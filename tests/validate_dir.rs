use std::fs;

use mdz::error::{Diagnostic, Options, Report};
use mdz::package::{load_dir, Package};
use mdz::validate::validate;
use tempfile::TempDir;

/// Write a tree of UTF-8 files into a fresh temporary directory.
fn tree(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, contents) in files {
        let target = dir.path().join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, contents).unwrap();
    }
    dir
}

fn manifest(documents: &str, assets: &str, entry: &str) -> String {
    format!(
        r#"{{"specVersion":"0.1","entry":"{entry}","documents":[{documents}],"assets":[{assets}]}}"#
    )
}

fn manifest_with(documents: &str, assets: &str, entry: &str, extra: &str) -> String {
    format!(
        r#"{{"specVersion":"0.1","entry":"{entry}","documents":[{documents}],"assets":[{assets}]{extra}}}"#
    )
}

fn load(dir: &TempDir) -> Result<Package, Report> {
    load_dir(dir.path())
}

#[track_caller]
fn assert_has(report: &Report, code: &str) {
    assert!(
        report.errors.iter().any(|d| d.code == code),
        "expected {code}, got {:?}",
        report.errors.iter().map(|d| d.code).collect::<Vec<_>>()
    );
}

fn checked(files: &[(&str, &str)]) -> Report {
    let dir = tree(files);
    let package = load(&dir).expect("package should load");
    validate(&package, &Options::default())
}

#[test]
fn valid_package_is_ok() {
    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let report = checked(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    assert!(report.ok(), "unexpected errors: {:?}", report.errors);
}

#[test]
fn missing_manifest_is_e100() {
    let dir = tree(&[("doc.md", "# hi")]);
    let report = load(&dir).expect_err("load must fail without a manifest");
    assert_has(&report, "E100");
}

#[test]
fn unlisted_file_is_e300() {
    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let report = checked(&[
        ("mdz.json", json.as_str()),
        ("doc.md", "# hi"),
        ("extra.md", "extra"),
    ]);
    assert_has(&report, "E300");
}

#[test]
fn listed_missing_file_is_e301() {
    let json = manifest(r#"{"path":"gone.md"}"#, "", "gone.md");
    let report = checked(&[("mdz.json", json.as_str())]);
    assert_has(&report, "E301");
}

#[test]
fn duplicate_listing_across_arrays_is_e302() {
    let json = manifest(
        r#"{"path":"doc.md"}"#,
        r#"{"path":"doc.md","mediaType":"text/markdown"}"#,
        "doc.md",
    );
    let report = checked(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    assert_has(&report, "E302");
}

#[test]
fn non_markdown_document_is_e303() {
    let json = manifest(r#"{"path":"a.txt"}"#, "", "a.txt");
    let report = checked(&[("mdz.json", json.as_str()), ("a.txt", "text")]);
    assert_has(&report, "E303");
}

#[test]
fn markdown_asset_is_e304() {
    let json = manifest(
        r#"{"path":"doc.md"}"#,
        r#"{"path":"notes.md","mediaType":"text/markdown"}"#,
        "doc.md",
    );
    let report = checked(&[
        ("mdz.json", json.as_str()),
        ("doc.md", "# hi"),
        ("notes.md", "notes"),
    ]);
    assert_has(&report, "E304");
}

#[test]
fn entry_outside_documents_is_e305() {
    let json = manifest(r#"{"path":"doc.md"}"#, "", "other.md");
    let report = checked(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    assert_has(&report, "E305");
}

#[test]
fn duplicate_document_ids_is_e306() {
    let json = manifest(
        r#"{"id":"x","path":"a.md"},{"id":"x","path":"b.md"}"#,
        "",
        "a.md",
    );
    let report = checked(&[
        ("mdz.json", json.as_str()),
        ("a.md", "# a"),
        ("b.md", "# b"),
    ]);
    assert_has(&report, "E306");
}

#[test]
fn implicit_path_id_takes_part_in_uniqueness() {
    // `a.md` has the implicit id `a.md`; the second document explicitly claims
    // the same id.
    let json = manifest(r#"{"path":"a.md"},{"id":"a.md","path":"b.md"}"#, "", "a.md");
    let report = checked(&[
        ("mdz.json", json.as_str()),
        ("a.md", "# a"),
        ("b.md", "# b"),
    ]);
    assert_has(&report, "E306");
}

#[test]
fn cover_outside_assets_is_e307() {
    let json = manifest_with(
        r#"{"path":"doc.md"}"#,
        "",
        "doc.md",
        r#","presentation":{"cover":"nope.png"}"#,
    );
    let report = checked(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    assert_has(&report, "E307");
}

#[test]
fn wrong_seal_is_e601() {
    let zero = "0".repeat(64);
    let document = format!(r#"{{"path":"doc.md","sha256":"{zero}"}}"#);
    let json = manifest(&document, "", "doc.md");
    let report = checked(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    assert_has(&report, "E601");
}

#[test]
fn unsealed_package_with_require_seal_is_e600() {
    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    let package = load(&dir).unwrap();
    let options = Options {
        require_seal: true,
        ..Options::default()
    };
    let report = validate(&package, &options);
    assert_has(&report, "E600");
}

#[test]
fn malformed_seal_is_e602() {
    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    let mut package = load(&dir).unwrap();
    // The manifest parser rejects a malformed sha256 via the schema, but
    // `validate` must still defend against one reaching it.
    package.manifest.documents[0].sha256 = Some("zz".to_string());
    let report = validate(&package, &Options::default());
    assert_has(&report, "E602");
}

#[test]
fn sorts_by_tier_then_path_then_code() {
    let mut report = Report::default();
    report.errors.push(Diagnostic::new(
        "E300",
        Some("a.md".to_string()),
        "unlisted",
    ));
    report
        .errors
        .push(Diagnostic::new("E201", Some("a.md".to_string()), "nfc"));
    report
        .errors
        .push(Diagnostic::new("E200", Some("z.md".to_string()), "bad"));
    report
        .errors
        .push(Diagnostic::new("E200", None, "absolute"));
    report
        .errors
        .push(Diagnostic::new("E200", Some("a.md".to_string()), "bad"));
    report.errors.push(Diagnostic::new(
        "E100",
        Some("z.md".to_string()),
        "manifest",
    ));

    report.sort();

    let order: Vec<(&str, Option<&str>)> = report
        .errors
        .iter()
        .map(|d| (d.code, d.path.as_deref()))
        .collect();
    assert_eq!(
        order,
        vec![
            ("E100", Some("z.md")),
            ("E200", None),
            ("E200", Some("a.md")),
            ("E201", Some("a.md")),
            ("E200", Some("z.md")),
            ("E300", Some("a.md")),
        ]
    );
}

// ---------------------------------------------------------------------------
// Walk diagnostics: non-fatal loading problems are aggregated by `validate`.
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn non_utf8_filename_is_aggregated_as_e204() {
    use std::os::unix::ffi::OsStrExt;

    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    let name = std::ffi::OsStr::from_bytes(b"bad\xff.md");
    fs::write(dir.path().join(name), b"x").expect("write non-UTF-8 file");

    let package = load(&dir).expect("non-fatal walk problem still loads");
    assert!(
        package.diagnostics.iter().any(|d| d.code == "E204"),
        "expected E204, got {:?}",
        package.diagnostics
    );
    let report = validate(&package, &Options::default());
    assert_has(&report, "E204");
}

#[cfg(unix)]
#[test]
fn symlink_is_aggregated_as_e205() {
    use std::os::unix::fs::symlink;

    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[("mdz.json", json.as_str()), ("doc.md", "# hi")]);
    symlink("doc.md", dir.path().join("link.md")).expect("create symlink");

    let package = load(&dir).expect("a symlink is a non-fatal walk problem");
    assert!(
        package.diagnostics.iter().any(|d| d.code == "E205"),
        "expected E205, got {:?}",
        package.diagnostics
    );
    assert_has(&validate(&package, &Options::default()), "E205");
}

#[cfg(unix)]
#[test]
fn unreadable_file_is_aggregated_as_e206() {
    use std::os::unix::fs::PermissionsExt;

    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[
        ("mdz.json", json.as_str()),
        ("doc.md", "# hi"),
        ("secret.txt", "hidden"),
    ]);
    let secret = dir.path().join("secret.txt");
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).expect("chmod");

    if fs::read(&secret).is_ok() {
        // Running as root: permissions do not make the file unreadable.
        return;
    }

    let package = load(&dir).expect("an unreadable file is a non-fatal walk problem");
    assert!(
        package.diagnostics.iter().any(|d| d.code == "E206"),
        "expected E206, got {:?}",
        package.diagnostics
    );
    assert_has(&validate(&package, &Options::default()), "E206");
}

#[cfg(unix)]
#[test]
fn symlink_and_broken_link_are_reported_together() {
    use std::os::unix::fs::symlink;

    let json = manifest(r#"{"path":"doc.md"}"#, "", "doc.md");
    let dir = tree(&[
        ("mdz.json", json.as_str()),
        ("doc.md", "# hi\n\nSee [missing](missing.md).\n"),
    ]);
    symlink("doc.md", dir.path().join("link.md")).expect("create symlink");

    let package = load(&dir).expect("the load itself succeeds");
    let report = validate(&package, &Options::default());

    assert_has(&report, "E205");
    assert_has(&report, "E401");
}
