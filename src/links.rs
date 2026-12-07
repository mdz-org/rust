//! Markdown link checking.
//!
//! Every link and image destination in every document must resolve to a file
//! that exists in the package. Destinations are classified by the MDZ
//! specification: external targets are ignored, root-absolute targets are
//! `E402`, targets that climb above the package root are `E400`, and targets
//! that do not name a package file are `E401`.

use std::collections::HashSet;

use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Parser, Tag};

use crate::error::{Diagnostic, Report};
use crate::package::Package;
use crate::paths;

/// Collect every link and image destination in a Markdown document.
///
/// Destinations appear in document order. Reference-style links are resolved
/// to their definition destinations by the parser, and definitions that no
/// link uses are appended after the others.
pub fn extract(markdown: &str) -> Vec<String> {
    let parser = Parser::new(markdown);
    let definitions: Vec<String> = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| definition.dest.to_string())
        .collect();

    let mut destinations = Vec::new();
    let mut seen = HashSet::new();
    for event in parser {
        if let Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) = event {
            seen.insert(dest_url.to_string());
            destinations.push(dest_url.to_string());
        }
    }

    let mut unused: Vec<String> = definitions
        .into_iter()
        .filter(|destination| !seen.contains(destination))
        .collect();
    unused.sort();
    unused.dedup();
    destinations.extend(unused);
    destinations
}

/// Check every link in every document of `pkg`.
pub fn check(pkg: &Package) -> Report {
    let mut report = Report::default();

    for document in &pkg.manifest.documents {
        let Some(bytes) = pkg.files.get(&document.path) else {
            continue;
        };
        let Ok(markdown) = std::str::from_utf8(bytes) else {
            continue;
        };
        for destination in extract(markdown) {
            if let Some(diagnostic) = check_destination(&document.path, &destination, pkg) {
                report.errors.push(diagnostic);
            }
        }
    }

    report
}

/// Classify one destination, returning a diagnostic when it cannot be followed.
fn check_destination(containing: &str, raw: &str, pkg: &Package) -> Option<Diagnostic> {
    let path = raw.split(['#', '?']).next().unwrap_or_default();
    let decoded = percent_decode_str(path).decode_utf8_lossy();

    // A fragment-only or query-only destination refers to the document itself.
    if decoded.is_empty() {
        return None;
    }

    // Root-absolute comes before the external check: a `//host/path`
    // destination has no scheme and starts with `/`, so it is root-absolute.
    if decoded.starts_with('/') {
        return Some(Diagnostic::new(
            "E402",
            Some(containing.to_string()),
            format!("link `{raw}` in `{containing}` is root-absolute"),
        ));
    }

    if is_external(&decoded) {
        return None;
    }

    if decoded.ends_with('/') {
        return Some(Diagnostic::new(
            "E401",
            Some(containing.to_string()),
            format!("link `{raw}` in `{containing}` points to a directory"),
        ));
    }

    let Some(target) = paths::resolve_link(containing, &decoded) else {
        return Some(Diagnostic::new(
            "E400",
            Some(containing.to_string()),
            format!("link `{raw}` in `{containing}` escapes the package root"),
        ));
    };

    // Packages have no directory entries, so the package root is not a target.
    if target.is_empty() {
        return Some(Diagnostic::new(
            "E401",
            Some(containing.to_string()),
            format!("link `{raw}` in `{containing}` points to the package root"),
        ));
    }

    // The manifest is a package entry even though it is excluded from `files`.
    if target == "mdz.json" || pkg.files.contains_key(&target) {
        return None;
    }

    Some(Diagnostic::new(
        "E401",
        Some(containing.to_string()),
        format!("link `{raw}` in `{containing}` points to missing `{target}`"),
    ))
}

/// Whether a destination leaves the package because it has a URI scheme.
///
/// Root-absolute destinations (`/...`, including `//host/path`) are handled
/// before this check and reported as `E402`.
fn is_external(destination: &str) -> bool {
    has_scheme(destination)
}

/// Match `^[A-Za-z][A-Za-z0-9+.-]*:`.
fn has_scheme(destination: &str) -> bool {
    let Some((scheme, _)) = destination.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
