//! Package path rules and relative link resolution.
//!
//! The rules are defined by the MDZ specification, section 5 ("Paths and
//! Naming"), and summarized in the design doc §7.4. Package paths are relative
//! POSIX paths: UTF-8, NFC normalized, with no empty, `.` or `..` segments.

use std::collections::{HashMap, HashSet};

use unicode_normalization::is_nfc;

use crate::error::Diagnostic;

/// Validate a single package-internal path.
///
/// Returns `Err("E200")` when the path is structurally invalid (empty, absolute,
/// trailing `/`, backslash, control character, an empty / `.` / `..` segment, or
/// a Windows drive prefix such as `C:` in any segment) and `Err("E201")` when it
/// is not NFC normalized.
pub fn check_package_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty()
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return Err("E200");
    }

    if path.split('/').any(|segment| {
        segment.is_empty() || segment == "." || segment == ".." || has_drive_prefix(segment)
    }) {
        return Err("E200");
    }

    if !is_nfc(path) {
        return Err("E201");
    }

    Ok(())
}

/// Whether `segment` starts with a Windows drive prefix (`^[A-Za-z]:`).
///
/// A drive prefix anywhere would let a naive `Path::join` resolve to another
/// volume, so every segment is checked, not just the first.
fn has_drive_prefix(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Check a set of paths for case-only collisions and exact duplicates.
///
/// `E202` is reported for a path that equals an earlier, distinct path under
/// Unicode lowercase folding. `E203` is reported for an exact repeat of an
/// earlier path. Each diagnostic carries the offending path.
pub fn check_path_set(paths: &[String]) -> Vec<Diagnostic> {
    let mut seen = HashSet::new();
    let mut folded: HashMap<String, String> = HashMap::new();
    let mut diagnostics = Vec::new();

    for path in paths {
        if !seen.insert(path.as_str()) {
            diagnostics.push(Diagnostic::new(
                "E203",
                Some(path.clone()),
                format!("duplicate path `{path}`"),
            ));
            continue;
        }

        let key = path.to_lowercase();
        match folded.get(&key) {
            Some(first) if first != path => diagnostics.push(Diagnostic::new(
                "E202",
                Some(path.clone()),
                format!("path `{path}` differs only by case from `{first}`"),
            )),
            Some(_) => {}
            None => {
                folded.insert(key, path.clone());
            }
        }
    }

    diagnostics
}

/// Whether `path` names a Markdown document (case-insensitive `.md` suffix).
pub fn is_markdown(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("md"))
}

/// Resolve `dest` relative to the directory containing `containing_file`.
///
/// `dest` is an already percent-decoded relative path. `.` and empty segments
/// are dropped; `..` pops the last resolved segment. Returns `None` when the
/// resolution would climb above the package root.
pub fn resolve_link(containing_file: &str, dest: &str) -> Option<String> {
    if dest.starts_with('/') {
        return None;
    }

    let mut stack: Vec<&str> = containing_file.split('/').collect();
    // Drop the containing file name; a root file leaves an empty base.
    stack.pop();

    for segment in dest.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            segment => stack.push(segment),
        }
    }

    Some(stack.join("/"))
}
