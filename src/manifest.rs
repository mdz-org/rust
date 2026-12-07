//! Manifest (`mdz.json`) types and parsing.
//!
//! The manifest field names and semantics are defined by the MDZ specification
//! (design doc §7.3) and mirrored by `schema/mdz.schema.json`.

use serde::Deserialize;

use crate::error::Diagnostic;

/// Package manifest.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub spec_version: String,
    pub entry: String,
    pub documents: Vec<Document>,
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub presentation: Option<Presentation>,
}

/// A Markdown document listed in the manifest.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default)]
    pub id: Option<String>,
    pub path: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub order: Option<i64>,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// A non-Markdown asset listed in the manifest.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub path: String,
    pub media_type: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// Non-normative rendering hints.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presentation {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}

/// Parse manifest bytes.
///
/// Rejects a leading BOM or invalid UTF-8 with `E101`, JSON syntax errors with
/// `E102`, shape/required/type errors with `E103`, and a well-formed
/// `specVersion` whose major is not `0` with `E104`.
pub fn parse(bytes: &[u8]) -> Result<Manifest, Diagnostic> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(Diagnostic::new(
            "E101",
            None,
            "manifest must not start with a UTF-8 BOM",
        ));
    }

    let text = std::str::from_utf8(bytes).map_err(|err| {
        Diagnostic::new("E101", None, format!("manifest is not valid UTF-8: {err}"))
    })?;

    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|err| Diagnostic::new("E102", None, format!("invalid JSON: {err}")))?;

    let manifest: Manifest = serde_json::from_value(value)
        .map_err(|err| Diagnostic::new("E103", None, format!("invalid manifest: {err}")))?;

    match major(&manifest.spec_version) {
        Some(0) => Ok(manifest),
        Some(found) => Err(Diagnostic::new(
            "E104",
            Some("specVersion".to_string()),
            format!("unsupported specVersion major {found}; expected 0"),
        )),
        None => Err(Diagnostic::new(
            "E103",
            Some("specVersion".to_string()),
            format!("specVersion {:?} is not major.minor", manifest.spec_version),
        )),
    }
}

/// Return the major component of a `major.minor` version string.
///
/// Returns `None` unless the whole string is exactly two non-empty components
/// of ASCII digits.
pub fn major(spec_version: &str) -> Option<u32> {
    let mut parts = spec_version.split('.');
    let major = parts.next()?;
    let minor = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !is_digits(major) || !is_digits(minor) {
        return None;
    }
    major.parse().ok()
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Documents sorted for reading: `order` ascending (`None` last), then `path`.
pub fn ordered(documents: &[Document]) -> Vec<&Document> {
    let mut sorted: Vec<&Document> = documents.iter().collect();
    sorted.sort_by(|a, b| {
        let by_order = match (a.order, b.order) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        by_order.then_with(|| a.path.as_bytes().cmp(b.path.as_bytes()))
    });
    sorted
}
