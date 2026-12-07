use std::fs;

use mdz::error::Report;
use mdz::links::{check, extract};
use mdz::package::{load_dir, Package};

fn manifest(documents: &str, assets: &str) -> String {
    format!(
        r#"{{"specVersion":"0.1","entry":"doc.md","documents":[{documents}],"assets":[{assets}]}}"#
    )
}

/// Build a package whose `doc.md` contains `doc`, plus any extra files.
fn package(doc: &str, documents: &str, assets: &str, extras: &[(&str, &str)]) -> Package {
    let dir = tempfile::tempdir().unwrap();
    let json = manifest(documents, assets);
    fs::write(dir.path().join("mdz.json"), json).unwrap();
    fs::write(dir.path().join("doc.md"), doc).unwrap();
    for (path, contents) in extras {
        let target = dir.path().join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(target, contents).unwrap();
    }
    load_dir(dir.path()).expect("package should load")
}

/// Check a root document containing `doc`, optionally listing extra documents
/// and assets in the manifest.
fn checked(doc: &str, documents: &str, assets: &str, extras: &[(&str, &str)]) -> Report {
    check(&package(doc, documents, assets, extras))
}

#[track_caller]
fn assert_codes(report: &Report, expected: &[&str]) {
    let got: Vec<&str> = report.errors.iter().map(|d| d.code).collect();
    assert_eq!(got, expected, "unexpected diagnostics: {:?}", report.errors);
}

#[test]
fn extracts_inline_reference_and_image_links() {
    let md = "[a](b.md) ![i](img/x.png)\n\n[r][id]\n\n[id]: ../up.md\n";
    let got = extract(md);
    assert!(got.contains(&"b.md".to_string()));
    assert!(got.contains(&"img/x.png".to_string()));
    assert!(got.contains(&"../up.md".to_string()));
}

#[test]
fn extracts_destinations_in_document_order() {
    let md = "[a](one.md) and ![b](two.png)";
    assert_eq!(extract(md), vec!["one.md", "two.png"]);
}

#[test]
fn extracts_unused_reference_definitions() {
    let md = "[used][a]\n\n[a]: one.md\n[unused]: two.md\n";
    assert_eq!(extract(md), vec!["one.md", "two.md"]);
}

#[test]
fn ignores_external_schemes() {
    let md = "[w](https://example.com/x) [m](mailto:a@b.c)";
    assert_eq!(extract(md), vec!["https://example.com/x", "mailto:a@b.c"]);
}

#[test]
fn existing_document_link_is_ok() {
    let report = checked(
        "[a](other.md)",
        r#"{"path":"doc.md"},{"path":"other.md"}"#,
        "",
        &[("other.md", "# other")],
    );
    assert_codes(&report, &[]);
}

#[test]
fn link_to_asset_and_manifest_is_ok() {
    let report = checked(
        "[i](img/x.png) [m](mdz.json)",
        r#"{"path":"doc.md"}"#,
        r#"{"path":"img/x.png","mediaType":"image/png"}"#,
        &[("img/x.png", "png")],
    );
    assert_codes(&report, &[]);
}

#[test]
fn missing_target_is_e401() {
    let report = checked("[a](nope.md)", r#"{"path":"doc.md"}"#, "", &[]);
    assert_codes(&report, &["E401"]);
    assert_eq!(report.errors[0].path.as_deref(), Some("doc.md"));
}

#[test]
fn escaping_target_is_e400() {
    let report = checked("[a](../../x.md)", r#"{"path":"doc.md"}"#, "", &[]);
    assert_codes(&report, &["E400"]);
    assert_eq!(report.errors[0].path.as_deref(), Some("doc.md"));
}

#[test]
fn root_absolute_target_is_e402() {
    let report = checked("[a](/x.md)", r#"{"path":"doc.md"}"#, "", &[]);
    assert_codes(&report, &["E402"]);
}

#[test]
fn percent_encoded_target_is_decoded() {
    let report = checked(
        "[a](a%20b.md)",
        r#"{"path":"doc.md"},{"path":"a b.md"}"#,
        "",
        &[("a b.md", "# spaces")],
    );
    assert_codes(&report, &[]);
}

#[test]
fn fragment_and_query_are_stripped() {
    let report = checked(
        "[a](other.md#sec) [b](other.md?x=1)",
        r#"{"path":"doc.md"},{"path":"other.md"}"#,
        "",
        &[("other.md", "# other")],
    );
    assert_codes(&report, &[]);
}

#[test]
fn self_fragment_and_query_links_are_ignored() {
    let report = checked("[a](#sec) [b](?x=1)", r#"{"path":"doc.md"}"#, "", &[]);
    assert_codes(&report, &[]);
}

#[test]
fn external_links_are_ignored() {
    let report = checked(
        "[w](https://example.com/x) [m](mailto:a@b.c)",
        r#"{"path":"doc.md"}"#,
        "",
        &[],
    );
    assert_codes(&report, &[]);
}

#[test]
fn protocol_relative_destination_is_root_absolute() {
    // No scheme, but it starts with `/`, so it is a root-absolute path.
    let report = checked(
        "[a](//foo) [b](//example.com/y)",
        r#"{"path":"doc.md"}"#,
        "",
        &[],
    );
    assert_codes(&report, &["E402", "E402"]);
}

#[test]
fn directory_target_is_e401() {
    let report = checked("[a](dir/) [b](.)", r#"{"path":"doc.md"}"#, "", &[]);
    assert_codes(&report, &["E401", "E401"]);
}

#[test]
fn link_inside_asset_is_not_checked() {
    let report = checked(
        "# no links here",
        r#"{"path":"doc.md"}"#,
        r#"{"path":"notes.txt","mediaType":"text/plain"}"#,
        &[("notes.txt", "[a](nope.md)")],
    );
    assert_codes(&report, &[]);
}

#[test]
fn validate_reports_link_errors() {
    let package = package("[a](nope.md)", r#"{"path":"doc.md"}"#, "", &[]);
    let report = mdz::validate::validate(&package, &mdz::error::Options::default());
    assert_codes(&report, &["E401"]);
}
