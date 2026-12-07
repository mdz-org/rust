//! The stable error codes in the implementation and the normative
//! specification must agree in both directions.
//!
//! The source scan looks for `E` followed by three digits inside a string
//! literal. The spec scan accepts the same token anywhere (tables, prose, and
//! notes), since the appendix mixes those forms.

#[allow(dead_code)]
mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::spec_dir;

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read src directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// Codes that appear as a whole string literal in Rust source.
fn codes_in_source(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut codes = BTreeSet::new();

    for index in 1..bytes.len().saturating_sub(4) {
        if bytes[index] != b'E'
            || bytes[index - 1] != b'"'
            || bytes[index + 4] != b'"'
            || !bytes[index + 1].is_ascii_digit()
            || !bytes[index + 2].is_ascii_digit()
            || !bytes[index + 3].is_ascii_digit()
        {
            continue;
        }
        codes.insert(text[index..index + 4].to_string());
    }

    codes
}

/// Codes that appear as a standalone `E` plus three digits in spec text.
fn codes_in_spec(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut codes = BTreeSet::new();

    for index in 0..bytes.len().saturating_sub(3) {
        if bytes[index] != b'E'
            || !bytes[index + 1].is_ascii_digit()
            || !bytes[index + 2].is_ascii_digit()
            || !bytes[index + 3].is_ascii_digit()
        {
            continue;
        }
        if bytes.get(index + 4).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        codes.insert(text[index..index + 4].to_string());
    }

    codes
}

fn source_codes() -> BTreeSet<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&src, &mut files);
    assert!(!files.is_empty(), "no Rust sources found under src/");

    let mut codes = BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|err| panic!("read {}: {err}", file.display()));
        codes.extend(codes_in_source(&text));
    }
    codes
}

fn spec_codes(name: &str) -> BTreeSet<String> {
    let path = spec_dir().join("spec").join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    let mut codes = codes_in_spec(&text);
    codes.extend(codes_in_source(&text));
    codes
}

#[test]
fn source_code_extraction() {
    let codes = codes_in_source(r#"Diagnostic::new("E103", None, "x")"#);
    assert_eq!(codes.into_iter().collect::<Vec<_>>(), ["E103".to_string()]);
    assert!(codes_in_spec("code `E509` and E5xx").contains("E509"));
}

#[test]
fn every_source_code_appears_in_both_specs() {
    let source = source_codes();
    assert!(!source.is_empty(), "the source emits no error codes");

    for name in ["SPEC.zh.md", "SPEC.en.md"] {
        let spec = spec_codes(name);
        for code in &source {
            assert!(spec.contains(code), "{name} is missing error code {code}");
        }
    }
}

#[test]
fn every_spec_code_appears_in_the_source() {
    let source = source_codes();

    for name in ["SPEC.zh.md", "SPEC.en.md"] {
        for code in spec_codes(name) {
            assert!(
                source.contains(&code),
                "{name} documents error code {code}, but src/ never emits it"
            );
        }
    }
}
