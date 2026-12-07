//! Structural parity test for the bilingual normative specification.
//!
//! Both `spec/SPEC.zh.md` and `spec/SPEC.en.md` are normative text. They must
//! carry the same numbered heading sequence so section numbers and anchors line
//! up one-to-one. This test compares the level and leading numeric token of
//! every numbered Markdown heading.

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

#[test]
fn heading_key_extraction() {
    let md = "# Title\n## 1. 概述\n### 1.1 范围\n";
    assert_eq!(heading_keys(md), vec![(2, "1".into()), (3, "1.1".into())]);
}

#[test]
fn spec_heading_sequences_match() {
    let zh = include_str!("../spec/SPEC.zh.md");
    let en = include_str!("../spec/SPEC.en.md");
    assert_eq!(heading_keys(zh), heading_keys(en));
}
