use mdz::manifest;

const VALID: &str = r#"{
  "specVersion": "0.1",
  "entry": "doc.md",
  "documents": [{"path": "doc.md", "order": 1}],
  "assets": [{"path": "assets/f.png", "mediaType": "image/png"}]
}"#;

const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn parses_valid_manifest() {
    let m = manifest::parse(VALID.as_bytes()).unwrap();
    assert_eq!(m.spec_version, "0.1");
    assert_eq!(m.entry, "doc.md");
    assert_eq!(m.documents.len(), 1);
    assert_eq!(m.assets.len(), 1);
    assert!(m.presentation.is_none());
}

#[test]
fn parses_optional_fields() {
    let text = format!(
        r#"{{
          "specVersion": "0.1",
          "entry": "doc.md",
          "documents": [{{
            "id": "intro", "path": "doc.md", "title": "Intro",
            "summary": "Summary", "order": 3, "sha256": "{sha}"
          }}],
          "assets": [{{"path": "assets/f.png", "mediaType": "image/png", "sha256": "{sha}"}}],
          "presentation": {{
            "title": "Doc", "description": "Desc", "cover": "assets/f.png", "language": "en"
          }}
        }}"#,
        sha = SHA
    );
    let m = manifest::parse(text.as_bytes()).unwrap();
    let doc = &m.documents[0];
    assert_eq!(doc.id.as_deref(), Some("intro"));
    assert_eq!(doc.title.as_deref(), Some("Intro"));
    assert_eq!(doc.summary.as_deref(), Some("Summary"));
    assert_eq!(doc.order, Some(3));
    assert_eq!(doc.sha256.as_deref(), Some(SHA));
    assert_eq!(m.assets[0].media_type, "image/png");
    let p = m.presentation.unwrap();
    assert_eq!(p.title.as_deref(), Some("Doc"));
    assert_eq!(p.description.as_deref(), Some("Desc"));
    assert_eq!(p.cover.as_deref(), Some("assets/f.png"));
    assert_eq!(p.language.as_deref(), Some("en"));
}

#[test]
fn rejects_unsupported_major() {
    let bad = VALID.replace("\"0.1\"", "\"1.0\"");
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E104");
}

#[test]
fn rejects_missing_assets() {
    let bad = r#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}]}"#;
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn ignores_unknown_top_level_fields() {
    let text = VALID.replace("{\n", "{\n  \"x-future\": 1,\n");
    assert!(manifest::parse(text.as_bytes()).is_ok());
}

#[test]
fn rejects_utf8_bom() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(VALID.as_bytes());
    assert_eq!(manifest::parse(&bytes).err().unwrap().code, "E101");
}

#[test]
fn rejects_invalid_utf8() {
    assert_eq!(manifest::parse(&[0xFF, 0xFE]).err().unwrap().code, "E101");
}

#[test]
fn rejects_json_syntax_error() {
    assert_eq!(
        manifest::parse(b"{\"specVersion\": ").err().unwrap().code,
        "E102"
    );
}

#[test]
fn rejects_malformed_spec_version() {
    let bad = VALID.replace("\"0.1\"", "\"zero.one\"");
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn rejects_wrong_field_type() {
    let bad = VALID.replace("\"entry\": \"doc.md\"", "\"entry\": 7");
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn major_extracts_leading_component() {
    assert_eq!(manifest::major("0.1"), Some(0));
    assert_eq!(manifest::major("1.42"), Some(1));
    assert_eq!(manifest::major("0"), None);
    assert_eq!(manifest::major("0.1.2"), None);
    assert_eq!(manifest::major("nope"), None);
}

#[test]
fn orders_documents() {
    let docs: Vec<manifest::Document> = serde_json::from_str(
        r#"[{"path":"b.md","order":2},{"path":"c.md"},{"path":"a.md","order":1}]"#,
    )
    .unwrap();
    let paths: Vec<_> = manifest::ordered(&docs)
        .iter()
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(paths, vec!["a.md", "b.md", "c.md"]);
}

#[test]
fn orders_documents_tie_break_by_path() {
    let docs: Vec<manifest::Document> = serde_json::from_str(
        r#"[{"path":"z.md","order":1},{"path":"a.md","order":1},{"path":"m.md"}]"#,
    )
    .unwrap();
    let paths: Vec<_> = manifest::ordered(&docs)
        .iter()
        .map(|d| d.path.as_str())
        .collect();
    assert_eq!(paths, vec!["a.md", "z.md", "m.md"]);
}

#[test]
fn schema_accepts_valid_and_rejects_empty() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/mdz.schema.json")).unwrap();
    let validator = jsonschema::JSONSchema::compile(&schema).unwrap();
    assert!(validator.is_valid(&serde_json::from_str::<serde_json::Value>(VALID).unwrap()));
    assert!(!validator.is_valid(&serde_json::json!({})));
}

#[test]
fn rejects_empty_documents() {
    let bad = VALID.replace(
        "\"documents\": [{\"path\": \"doc.md\", \"order\": 1}]",
        "\"documents\": []",
    );
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn rejects_invalid_sha256_pattern() {
    let bad = VALID.replace(
        "\"mediaType\": \"image/png\"",
        "\"mediaType\": \"image/png\", \"sha256\": \"zz\"",
    );
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn rejects_null_presentation() {
    let bad = r#"{"specVersion":"0.1","entry":"doc.md","documents":[{"path":"doc.md"}],"assets":[],"presentation":null}"#;
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn rejects_non_integer_order() {
    let bad = VALID.replace("\"order\": 1", "\"order\": 1.0");
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E103");
}

#[test]
fn rejects_spec_version_major_overflow() {
    let bad = VALID.replace("\"0.1\"", "\"4294967296.0\"");
    assert_eq!(manifest::parse(bad.as_bytes()).err().unwrap().code, "E104");
}

#[test]
fn duplicate_object_keys_keep_the_last_value() {
    // v0.1 pins last-wins for duplicate keys; rejection is out of scope.
    let text = r#"{"specVersion":"0.1","specVersion":"0.1","entry":"a.md","entry":"b.md","documents":[{"path":"a.md"},{"path":"b.md"}],"assets":[]}"#;
    let manifest = manifest::parse(text.as_bytes()).expect("duplicate keys are accepted");
    assert_eq!(manifest.entry, "b.md");
}
