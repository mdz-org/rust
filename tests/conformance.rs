//! Conformance corpus: every case under `conformance/cases` matches its
//! `expected.json`, and the real CLI maps the same cases to exit codes.

#[allow(dead_code)]
mod common;

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use mdz::error::Options;
use mdz::validate::validate_target;
use serde::Deserialize;

use common::spec_dir;

#[derive(Debug, Deserialize)]
struct Expected {
    ok: bool,
    #[serde(default)]
    codes: Vec<String>,
    #[serde(default)]
    canonical: bool,
}

struct Case {
    name: String,
    expected: Expected,
    target: PathBuf,
}

fn cases_dir() -> PathBuf {
    spec_dir().join("conformance").join("cases")
}

/// The directory input for a case, or its archive input when there is no
/// directory tree.
fn case_target(case_dir: &Path) -> PathBuf {
    let input = case_dir.join("input");
    if input.is_dir() {
        input
    } else {
        case_dir.join("input.mdz")
    }
}

/// Load every case, sorted by name for deterministic failures.
fn cases() -> Vec<Case> {
    let mut names: Vec<String> = fs::read_dir(cases_dir())
        .expect("conformance/cases must exist")
        .map(|entry| entry.expect("case entry"))
        .filter(|entry| entry.file_type().expect("case type").is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();

    names
        .into_iter()
        .map(|name| {
            let case_dir = cases_dir().join(&name);
            let expected_bytes = fs::read(case_dir.join("expected.json"))
                .unwrap_or_else(|err| panic!("case {name} has no expected.json: {err}"));
            let expected: Expected = serde_json::from_slice(&expected_bytes)
                .unwrap_or_else(|err| panic!("case {name} has invalid expected.json: {err}"));
            let target = case_target(&case_dir);
            Case {
                name,
                expected,
                target,
            }
        })
        .collect()
}

fn options(case: &Case) -> Options {
    Options {
        canonical: case.expected.canonical,
        require_seal: false,
        skip_seal_check: false,
    }
}

#[test]
fn cases_match_expected_reports() {
    let cases = cases();
    assert!(!cases.is_empty(), "conformance corpus must not be empty");

    for case in &cases {
        assert!(case.target.exists(), "case {} has no input", case.name);

        let report = validate_target(&case.target, &options(case))
            .unwrap_or_else(|err| panic!("case {} cannot be read: {err}", case.name));
        let codes: Vec<&str> = report
            .errors
            .iter()
            .map(|diagnostic| diagnostic.code)
            .collect();

        assert_eq!(
            report.ok(),
            case.expected.ok,
            "case {}: ok mismatch (errors: {codes:?})",
            case.name
        );
        for code in &case.expected.codes {
            assert!(
                codes.contains(&code.as_str()),
                "case {}: expected {code} in {codes:?}",
                case.name
            );
        }
    }
}

#[test]
fn cli_exit_codes_follow_expected_outcome() {
    for case in cases() {
        let mut command = Command::cargo_bin("mdz").expect("binary exists");
        command.arg("check").arg(&case.target);
        if case.expected.canonical {
            command.arg("--canonical");
        }

        if case.expected.ok {
            command.assert().success();
        } else {
            command.assert().code(1);
        }
    }
}
