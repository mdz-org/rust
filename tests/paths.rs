use mdz::paths;

#[test]
fn accepts_normal_paths() {
    for p in ["doc.md", "a/b/c.png", "附件/图.md", "a/.hidden"] {
        assert_eq!(paths::check_package_path(p), Ok(()), "{p}");
    }
}

#[test]
fn rejects_unsafe_paths() {
    for p in [
        "",
        "/abs.md",
        "../x.md",
        "a/../b.md",
        "a//b.md",
        "a\\b.md",
        "a/b/",
        "a/\0b.md",
    ] {
        assert_eq!(paths::check_package_path(p), Err("E200"), "{p:?}");
    }
}

#[test]
fn rejects_dot_segments() {
    for p in [".", "./a.md", "a/./b.md", "a/."] {
        assert_eq!(paths::check_package_path(p), Err("E200"), "{p:?}");
    }
}

#[test]
fn rejects_non_ascii_control_characters() {
    for p in ["a/\u{0001}b.md", "a/\u{007f}b.md", "a/\u{0085}b.md"] {
        assert_eq!(paths::check_package_path(p), Err("E200"), "{p:?}");
    }
}

#[test]
fn rejects_non_nfc() {
    assert_eq!(paths::check_package_path("e\u{301}.md"), Err("E201"));
    assert_eq!(paths::check_package_path("é.md"), Ok(()));
}

#[test]
fn rejects_drive_letter_segments() {
    for p in ["C:/evil.md", "C:evil.md", "a/C:/b", "a/b/D:doc.md"] {
        assert_eq!(paths::check_package_path(p), Err("E200"), "{p:?}");
    }
}

#[test]
fn detects_case_collisions_and_duplicates() {
    let paths = vec!["A.md".to_string(), "a.md".to_string(), "a.md".to_string()];
    let diagnostics = paths::check_path_set(&paths);
    let codes: Vec<_> = diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"E202"));
    assert!(codes.contains(&"E203"));
    assert_eq!(codes, ["E202", "E203"]);
    assert!(diagnostics.iter().all(|d| d.path.is_some()));
    assert_eq!(diagnostics[0].path.as_deref(), Some("a.md"));
    assert_eq!(diagnostics[1].path.as_deref(), Some("a.md"));
}

#[test]
fn distinct_paths_produce_no_diagnostics() {
    let paths = vec!["a.md".to_string(), "b.md".to_string()];
    assert!(paths::check_path_set(&paths).is_empty());
}

#[test]
fn markdown_suffix_is_case_insensitive() {
    assert!(paths::is_markdown("X.MD"));
    assert!(paths::is_markdown("a.md"));
    assert!(!paths::is_markdown("a.md.txt"));
    assert!(!paths::is_markdown("md"));
}

#[test]
fn resolves_relative_links() {
    assert_eq!(
        paths::resolve_link("docs/ch1.md", "../assets/x.png").as_deref(),
        Some("assets/x.png")
    );
    assert_eq!(
        paths::resolve_link("a/b.md", "c.md").as_deref(),
        Some("a/c.md")
    );
    assert_eq!(paths::resolve_link("doc.md", "../x.md"), None);
}

#[test]
fn resolves_dot_segments_and_root_boundaries() {
    assert_eq!(
        paths::resolve_link("doc.md", "./x.md").as_deref(),
        Some("x.md")
    );
    assert_eq!(
        paths::resolve_link("a/b/c.md", "../../d.md").as_deref(),
        Some("d.md")
    );
    assert_eq!(paths::resolve_link("a/b/c.md", "../../../d.md"), None);
}
