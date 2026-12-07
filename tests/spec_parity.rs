//! Structural parity test for the bilingual normative specification.
//!
//! Both `spec/SPEC.zh.md` and `spec/SPEC.en.md` are normative text. They must
//! carry the same numbered heading sequence so section numbers line up
//! one-to-one. This test compares the level and leading numeric token of every
//! numbered Markdown heading.
//!
//! The specification lives in `mdz-org/spec` after the repository split; the
//! files are read from `MDZ_SPEC_DIR` (default: the crate root) so the test
//! follows the same checkout as the conformance corpus.

#[allow(dead_code)]
mod common;

use common::spec_dir;

fn heading_keys(md: &str) -> Vec<(usize, String)> {
    md.lines()
        .filter_map(|line| {
            let t = line.trim_start();
            let level = t.chars().take_while(|c| *c == '#').count();
            if level == 0 || level > 6 {
                return None;
            }
            let rest = t[level..].strip_prefix(' ')?;
            let token = rest.split_whitespace().next()?.trim_end_matches('.');
            if !token.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            Some((level, token.to_string()))
        })
        .collect()
}

fn spec_text(name: &str) -> String {
    let path = spec_dir().join("spec").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

#[test]
fn heading_key_extraction() {
    let md = "# Title\n## 1. 概述\n### 1.1 范围\n";
    assert_eq!(heading_keys(md), vec![(2, "1".into()), (3, "1.1".into())]);
}

#[test]
fn spec_heading_sequences_match() {
    let zh = spec_text("SPEC.zh.md");
    let en = spec_text("SPEC.en.md");
    assert_eq!(heading_keys(&zh), heading_keys(&en));
}
