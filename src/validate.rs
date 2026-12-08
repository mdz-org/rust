//! Core package validation (`mdz check`).
//!
//! Covers manifest completeness, path rules, inventory, Markdown placement,
//! entry/id/cover membership, links, and seals. Archive-layout checks belong to
//! later validation stages.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::error::{Diagnostic, Options, Report};
use crate::links;
use crate::manifest;
use crate::package::{self, Package};
use crate::paths;
use crate::sha256_hex;
use crate::zip::read::{self, Archive};

/// Validate a loaded package and return every diagnostic found.
///
/// Diagnostics collected while loading the directory (for example `E205` for a
/// symlink) are folded in first, so one run reports both loading and validation
/// problems.
pub fn validate(pkg: &Package, opts: &Options) -> Report {
    let mut report = Report::default();
    report.errors.extend(pkg.diagnostics.iter().cloned());

    check_paths(pkg, &mut report);
    check_inventory(pkg, &mut report);
    check_markdown_placement(pkg, &mut report);
    check_entry(pkg, &mut report);
    check_ids(pkg, &mut report);
    check_cover(pkg, &mut report);
    report.errors.extend(links::check(pkg).errors);
    check_seals(pkg, opts, &mut report);

    report.sort();
    report
}

/// Validate a directory package or an archive.
///
/// Directories are loaded and validated as directory packages. Archives are
/// opened, their `mdz.json` entry is parsed into a package, and the remaining
/// entries are validated as package files. Archive-layout diagnostics are added
/// only when `opts.canonical` is set, since the canonical tier is a property of
/// archives alone. Every diagnostic is aggregated and sorted.
///
/// An `Err` carries the message for an unreadable path (exit code 3).
pub fn validate_target(path: &Path, opts: &Options) -> Result<Report, String> {
    if path.is_dir() {
        return match package::load_dir(path) {
            Ok(pkg) => Ok(validate(&pkg, opts)),
            Err(report) => Ok(report),
        };
    }

    // A FIFO or device would block or produce unbounded input; refuse anything
    // that is not a regular file before reading it.
    let metadata = std::fs::metadata(path)
        .map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("`{}` is not a regular file", path.display()));
    }

    let bytes =
        std::fs::read(path).map_err(|err| format!("cannot read `{}`: {err}", path.display()))?;
    match read::open(&bytes) {
        Ok(archive) => Ok(validate_archive(&archive, opts)),
        Err(mut report) => {
            report.sort();
            Ok(report)
        }
    }
}

/// Validate an opened archive by reconstructing its package view.
fn validate_archive(archive: &Archive<'_>, opts: &Options) -> Report {
    let mut report = Report::default();

    // An unreadable manifest short-circuits: no package can be built without it.
    let Some(manifest_bytes) = read_manifest(archive, &mut report) else {
        report.sort();
        return report;
    };
    let manifest = match manifest::parse(&manifest_bytes) {
        Ok(manifest) => manifest,
        Err(diagnostic) => {
            report.errors.push(diagnostic);
            report.sort();
            return report;
        }
    };

    let mut files = BTreeMap::new();
    for entry in &archive.entries {
        if entry.name == "mdz.json" {
            continue;
        }
        match archive.read_entry(&entry.name) {
            Ok(bytes) => {
                files.insert(entry.name.clone(), bytes);
            }
            Err(diagnostic) => report.errors.push(diagnostic),
        }
    }

    let pkg = Package {
        manifest,
        manifest_bytes,
        files,
        diagnostics: Vec::new(),
    };
    let package_report = validate(&pkg, opts);
    report.errors.extend(package_report.errors);
    report.warnings.extend(package_report.warnings);

    if opts.canonical {
        report.errors.extend(read::check_canonical(archive).errors);
    }

    report.sort();
    report
}

/// Read the `mdz.json` entry, reporting `E100` when the archive has none.
fn read_manifest(archive: &Archive<'_>, report: &mut Report) -> Option<Vec<u8>> {
    let present = archive.entries.iter().any(|entry| entry.name == "mdz.json");
    if !present {
        report.errors.push(Diagnostic::new(
            "E100",
            Some("mdz.json".to_string()),
            "package has no mdz.json",
        ));
        return None;
    }

    match archive.read_entry("mdz.json") {
        Ok(bytes) => Some(bytes),
        Err(diagnostic) => {
            report.errors.push(diagnostic);
            None
        }
    }
}

/// Apply the package path rules to every listed path and every file key.
fn check_paths(pkg: &Package, report: &mut Report) {
    let manifest = &pkg.manifest;
    let mut union: Vec<String> = manifest
        .documents
        .iter()
        .map(|document| document.path.clone())
        .chain(manifest.assets.iter().map(|asset| asset.path.clone()))
        .collect();
    let listed: HashSet<&str> = union.iter().map(String::as_str).collect();
    let unlisted: Vec<String> = pkg
        .files
        .keys()
        .filter(|path| !listed.contains(path.as_str()))
        .cloned()
        .collect();
    union.extend(unlisted);

    let mut checked = HashSet::new();
    for path in &union {
        if !checked.insert(path.as_str()) {
            continue;
        }
        match paths::check_package_path(path) {
            Ok(()) => {}
            Err("E201") => report.errors.push(Diagnostic::new(
                "E201",
                Some(path.clone()),
                format!("path `{path}` is not NFC normalized"),
            )),
            Err(code) => report.errors.push(Diagnostic::new(
                code,
                Some(path.clone()),
                format!("invalid package path `{path}`"),
            )),
        }
    }

    report.errors.extend(paths::check_path_set(&union));
}

/// Every file is listed exactly once and every listed path exists.
fn check_inventory(pkg: &Package, report: &mut Report) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for document in &pkg.manifest.documents {
        *counts.entry(document.path.as_str()).or_default() += 1;
    }
    for asset in &pkg.manifest.assets {
        *counts.entry(asset.path.as_str()).or_default() += 1;
    }

    for (path, count) in &counts {
        if *count > 1 {
            report.errors.push(Diagnostic::new(
                "E302",
                Some((*path).to_string()),
                format!("path `{path}` is listed more than once"),
            ));
        }
        if !pkg.files.contains_key(*path) {
            report.errors.push(Diagnostic::new(
                "E301",
                Some((*path).to_string()),
                format!("listed path `{path}` does not exist in the package"),
            ));
        }
    }

    for path in pkg.files.keys() {
        if !counts.contains_key(path.as_str()) {
            report.errors.push(Diagnostic::new(
                "E300",
                Some(path.clone()),
                format!("file `{path}` is not listed in documents or assets"),
            ));
        }
    }
}

/// Documents are Markdown and assets are not.
fn check_markdown_placement(pkg: &Package, report: &mut Report) {
    for document in &pkg.manifest.documents {
        if !paths::is_markdown(&document.path) {
            report.errors.push(Diagnostic::new(
                "E303",
                Some(document.path.clone()),
                format!("document path `{}` must end in .md", document.path),
            ));
        }
    }
    for asset in &pkg.manifest.assets {
        if paths::is_markdown(&asset.path) {
            report.errors.push(Diagnostic::new(
                "E304",
                Some(asset.path.clone()),
                format!("asset path `{}` must not end in .md", asset.path),
            ));
        }
    }
}

/// `entry` names one of the documents.
fn check_entry(pkg: &Package, report: &mut Report) {
    let manifest = &pkg.manifest;
    if !manifest
        .documents
        .iter()
        .any(|document| document.path == manifest.entry)
    {
        report.errors.push(Diagnostic::new(
            "E305",
            Some(manifest.entry.clone()),
            format!("entry `{}` is not a document path", manifest.entry),
        ));
    }
}

/// Document identifiers are unique.
///
/// A document without an explicit `id` uses its `path`, so the default takes
/// part in uniqueness too: an explicit `id` equal to another document's path is
/// a duplicate.
fn check_ids(pkg: &Package, report: &mut Report) {
    let mut seen: HashSet<&str> = HashSet::new();
    for document in &pkg.manifest.documents {
        let id = document.id.as_deref().unwrap_or(&document.path);
        if !seen.insert(id) {
            report.errors.push(Diagnostic::new(
                "E306",
                Some(document.path.clone()),
                format!("duplicate document id `{id}`"),
            ));
        }
    }
}

/// `presentation.cover`, when present, names an asset.
fn check_cover(pkg: &Package, report: &mut Report) {
    let manifest = &pkg.manifest;
    let Some(cover) = manifest
        .presentation
        .as_ref()
        .and_then(|presentation| presentation.cover.as_deref())
    else {
        return;
    };
    if !manifest
        .assets
        .iter()
        .any(|asset| asset.path.as_str() == cover)
    {
        report.errors.push(Diagnostic::new(
            "E307",
            Some(cover.to_string()),
            format!("presentation.cover `{cover}` is not an asset path"),
        ));
    }
}

/// Seals are well formed, present when required, and match file bytes.
fn check_seals(pkg: &Package, opts: &Options, report: &mut Report) {
    let documents = pkg
        .manifest
        .documents
        .iter()
        .map(|document| (document.path.as_str(), document.sha256.as_deref()));
    let assets = pkg
        .manifest
        .assets
        .iter()
        .map(|asset| (asset.path.as_str(), asset.sha256.as_deref()));

    for (path, seal) in documents.chain(assets) {
        let Some(seal) = seal else {
            if opts.require_seal {
                report.errors.push(Diagnostic::new(
                    "E600",
                    Some(path.to_string()),
                    format!("no seal for `{path}` but a seal is required"),
                ));
            }
            continue;
        };

        if !is_sha256(seal) {
            report.errors.push(Diagnostic::new(
                "E602",
                Some(path.to_string()),
                format!("invalid sha256 for `{path}`: expected 64 lowercase hex characters"),
            ));
            continue;
        }

        if opts.skip_seal_check {
            continue;
        }

        let Some(bytes) = pkg.files.get(path) else {
            continue;
        };
        if sha256_hex(bytes) != seal {
            report.errors.push(Diagnostic::new(
                "E601",
                Some(path.to_string()),
                format!("seal mismatch for `{path}`"),
            ));
        }
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
