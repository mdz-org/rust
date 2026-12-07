//! Packing a directory package into a canonical `.mdz` archive.
//!
//! Packing loads and validates the directory, guards against inputs that the
//! v0.1 canonical writer cannot represent (zip64), optionally seals the
//! manifest, and emits deterministic ZIP bytes. The input directory is never
//! modified: sealing rewrites only the manifest copy placed in the archive.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::canonical::{method_for, Method};
use crate::error::{Diagnostic, Options, Report};
use crate::package::{self, Package};
use crate::sha256_hex;
use crate::validate;
use crate::zip::write::{build, ZipEntry};

/// Largest value representable by the 32-bit ZIP fields.
const MAX_U32: u64 = u32::MAX as u64;
/// Largest number of entries the v0.1 writer accepts.
///
/// The ZIP end-of-central-directory field is 16 bits, but `0xFFFF` is the
/// zip64 sentinel that the reader rejects (`E503`). The writer therefore caps
/// the total at 65,534 entries, manifest included.
const MAX_ENTRIES: usize = u16::MAX as usize - 1;
/// Largest entry-name length representable by the 16-bit ZIP field.
const MAX_NAME: usize = u16::MAX as usize;

/// Build the canonical archive bytes for the directory package at `root`.
///
/// The package is validated first; any diagnostic report is returned as the
/// error and no archive bytes are produced. When `seal` is set, stale seals are
/// ignored and every document and asset is re-hashed into the archived
/// manifest; otherwise the manifest is copied byte for byte and existing seals
/// are verified.
pub fn pack_dir(root: &Path, seal: bool) -> Result<Vec<u8>, Report> {
    let pkg = package::load_dir(root)?;

    let report = validate::validate(
        &pkg,
        &Options {
            canonical: false,
            require_seal: false,
            skip_seal_check: seal,
        },
    );
    if !report.ok() {
        return Err(report);
    }

    check_zip64_supported(&pkg)?;

    let manifest = if seal {
        sealed_manifest(&pkg)?
    } else {
        pkg.manifest_bytes.clone()
    };

    let mut entries: Vec<ZipEntry<'_>> = Vec::with_capacity(pkg.files.len() + 1);
    entries.push(ZipEntry {
        name: "mdz.json",
        data: &manifest,
        method: method_for("mdz.json"),
    });
    for (name, data) in &pkg.files {
        entries.push(ZipEntry {
            name,
            data,
            method: method_for(name),
        });
    }

    Ok(build(&entries))
}

/// Build the archive and write it to `out` atomically.
///
/// The bytes are written to a temporary file in the output directory and then
/// renamed over `out`, so an interrupted or failed write never leaves a partial
/// archive. Validation failures are returned before anything is written.
///
/// Errors carrying `E206` are I/O failures; every other error is a validation
/// failure.
pub fn pack_to(root: &Path, out: &Path, seal: bool) -> Result<Report, Report> {
    let bytes = pack_dir(root, seal)?;
    write_atomic(out, &bytes).map_err(|err| {
        report(Diagnostic::new(
            "E206",
            Some(out.display().to_string()),
            format!("cannot write output archive: {err}"),
        ))
    })?;
    Ok(Report::default())
}

/// Re-serialize the manifest with a fresh `sha256` on every document and asset.
///
/// Sealing must preserve unknown top-level fields and unknown keys, so the
/// manifest is edited as a [`serde_json::Value`] rather than through the typed
/// manifest struct.
fn sealed_manifest(pkg: &Package) -> Result<Vec<u8>, Report> {
    let mut value: Value = serde_json::from_slice(&pkg.manifest_bytes).map_err(|err| {
        report(Diagnostic::new(
            "E102",
            None,
            format!("invalid JSON in mdz.json: {err}"),
        ))
    })?;

    for key in ["documents", "assets"] {
        let Some(items) = value.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Some(bytes) = pkg.files.get(path) else {
                return Err(report(Diagnostic::new(
                    "E301",
                    Some(path.to_string()),
                    format!("listed path `{path}` does not exist in the package"),
                )));
            };
            let hash = Value::String(sha256_hex(bytes));
            if let Some(object) = item.as_object_mut() {
                object.insert("sha256".to_string(), hash);
            }
        }
    }

    let mut bytes = serde_json::to_vec_pretty(&value).map_err(|err| {
        report(Diagnostic::new(
            "E102",
            None,
            format!("cannot serialize manifest: {err}"),
        ))
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Reject inputs the v0.1 canonical writer cannot encode without zip64.
///
/// The writer panics on oversized input, so every limit is enforced here first:
/// entry count, entry-name length, per-file size, and total archive size.
fn check_zip64_supported(pkg: &Package) -> Result<(), Report> {
    if pkg.files.len() + 1 > MAX_ENTRIES {
        return Err(report(Diagnostic::new(
            "E503",
            None,
            "package has more than 65534 entries (manifest included)",
        )));
    }

    let mut total = 22_u64; // end-of-central-directory record
    total = add_entry_size(
        total,
        "mdz.json",
        pkg.manifest_bytes.len(),
        method_for("mdz.json"),
    )?;
    for (name, data) in &pkg.files {
        total = add_entry_size(total, name, data.len(), method_for(name))?;
    }

    if total > MAX_U32 {
        return Err(report(Diagnostic::new(
            "E503",
            None,
            "archive would be larger than 4 GiB",
        )));
    }

    Ok(())
}

/// Add one entry's worst-case archive footprint, checking the per-entry limits.
fn add_entry_size(total: u64, name: &str, data_len: usize, method: Method) -> Result<u64, Report> {
    if name.len() > MAX_NAME {
        return Err(report(Diagnostic::new(
            "E503",
            Some(name.to_string()),
            "entry name is longer than 65535 bytes",
        )));
    }
    let data_len = data_len as u64;
    if data_len > MAX_U32 {
        return Err(report(Diagnostic::new(
            "E503",
            Some(name.to_string()),
            format!("file `{name}` is larger than 4 GiB"),
        )));
    }

    // Local header name + data, plus central header name.
    let name_len = name.len() as u64;
    let stored = match method {
        Method::Store => data_len,
        Method::Deflate => deflate_upper_bound(data_len),
    };
    Ok(total
        .saturating_add(30 + name_len)
        .saturating_add(stored)
        .saturating_add(46 + name_len))
}

/// A conservative upper bound on DEFLATE output for `len` input bytes.
fn deflate_upper_bound(len: u64) -> u64 {
    len.saturating_add(len / 1000).saturating_add(64)
}

fn report(diagnostic: Diagnostic) -> Report {
    Report {
        errors: vec![diagnostic],
        warnings: Vec::new(),
    }
}

/// Why the input or output path cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    /// The paths are individually valid but the combination is not: exit 2.
    Usage(String),
    /// A path could not be resolved on the filesystem: exit 3.
    Io(String),
}

impl PathError {
    /// Human-readable message for stderr.
    pub fn message(&self) -> &str {
        match self {
            PathError::Usage(message) | PathError::Io(message) => message,
        }
    }
}

/// Resolve the input directory and output file to absolute paths.
///
/// The input directory is canonicalized, and the output path is canonicalized
/// through its parent and then joined with its file name, so `..` segments and
/// symlinks cannot disguise an output that lands inside the input. An output
/// equal to or inside the input directory is a usage error: packing would
/// either overwrite a package file or add an unlisted file to the source tree.
pub fn resolve_pack_paths(root: &Path, out: &Path) -> Result<(PathBuf, PathBuf), PathError> {
    let root = root
        .canonicalize()
        .map_err(|err| PathError::Io(format!("cannot resolve `{}`: {err}", root.display())))?;

    let parent = out
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = parent
        .canonicalize()
        .map_err(|err| PathError::Io(format!("cannot resolve `{}`: {err}", parent.display())))?;
    let name = out
        .file_name()
        .ok_or_else(|| PathError::Usage(format!("invalid output path `{}`", out.display())))?;
    let out = parent.join(name);

    if out.starts_with(&root) {
        return Err(PathError::Usage(format!(
            "output `{}` must be outside the input directory `{}`",
            out.display(),
            root.display()
        )));
    }

    Ok((root, out))
}

/// Write `bytes` to a temporary file next to `out`, then rename it into place.
fn write_atomic(out: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = match out.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let file_name = out
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive.mdz".to_string());
    let pid = std::process::id();

    for attempt in 0..16 {
        let temp = dir.join(format!(".{file_name}.tmp-{pid}-{attempt}"));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(mut file) => {
                let written = file.write_all(bytes).and_then(|()| file.sync_all());
                drop(file);
                if let Err(err) = written {
                    let _ = std::fs::remove_file(&temp);
                    return Err(err);
                }
                return std::fs::rename(&temp, out).inspect_err(|_| {
                    let _ = std::fs::remove_file(&temp);
                });
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a temporary output file",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Document, Manifest};

    fn package_with_files(count: usize) -> Package {
        let manifest = Manifest {
            spec_version: "0.1".to_string(),
            entry: "d0.md".to_string(),
            documents: vec![Document {
                id: None,
                path: "d0.md".to_string(),
                title: None,
                summary: None,
                order: None,
                sha256: None,
            }],
            assets: Vec::new(),
            presentation: None,
        };
        let files = (0..count)
            .map(|index| (format!("f{index}.md"), Vec::new()))
            .collect();
        Package {
            manifest,
            manifest_bytes: Vec::new(),
            files,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn entry_limit_is_65534_including_the_manifest() {
        // 65,533 files + mdz.json = 65,534 entries: the maximum.
        assert!(check_zip64_supported(&package_with_files(65_533)).is_ok());
        // One more file would need the 0xFFFF sentinel the reader rejects.
        let report = check_zip64_supported(&package_with_files(65_534)).expect_err("too many");
        assert_eq!(report.errors[0].code, "E503");
    }
}
