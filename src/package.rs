//! Loading directory packages.
//!
//! A package is a directory containing `mdz.json` at its root plus every file
//! that manifest lists. Non-fatal structural problems (a file name that is not
//! UTF-8, a symlink or special file, an unreadable file or subdirectory) are
//! recorded in [`Package::diagnostics`] so validation can aggregate them with
//! the rest of its checks. Loading itself fails only when the manifest is
//! missing or unreadable, or when the package root cannot be walked.

use std::collections::BTreeMap;
use std::path::Path;

use crate::error::{Diagnostic, Report};
use crate::manifest::{self, Manifest};

/// A directory package loaded into memory.
#[derive(Debug, Clone)]
pub struct Package {
    /// Parsed manifest.
    pub manifest: Manifest,
    /// Raw bytes of `mdz.json`, preserved for byte-exact packing.
    pub manifest_bytes: Vec<u8>,
    /// Package files keyed by package-relative path. Excludes `mdz.json`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Non-fatal diagnostics collected while walking the directory.
    ///
    /// [`crate::validate::validate`] folds these into its report so a single run
    /// reports both loading problems and validation problems. Packages built
    /// from an archive leave this empty.
    pub diagnostics: Vec<Diagnostic>,
}

/// Load every file under `root` and parse its manifest.
///
/// Returns a [`Report`] with `E100` when the manifest is missing and `E206` when
/// the root or the manifest cannot be read; those failures are fatal because no
/// package can be built. Other walk problems (`E204` non-UTF-8 name, `E205`
/// symlink or non-regular file, `E206` unreadable file or subdirectory) are
/// stored in [`Package::diagnostics`] and returned with an `Ok` package.
pub fn load_dir(root: &Path) -> Result<Package, Report> {
    let mut walk = Walk::default();
    walk.walk(root, "");

    if walk.root_unreadable {
        let mut report = Report {
            errors: walk.errors,
            warnings: Vec::new(),
        };
        report.sort();
        return Err(report);
    }

    let Some(manifest_bytes) = walk.manifest_bytes else {
        if !walk.saw_manifest {
            walk.errors.push(Diagnostic::new(
                "E100",
                Some("mdz.json".to_string()),
                "package has no mdz.json",
            ));
        }
        let mut report = Report {
            errors: walk.errors,
            warnings: Vec::new(),
        };
        report.sort();
        return Err(report);
    };

    match manifest::parse(&manifest_bytes) {
        Ok(manifest) => Ok(Package {
            manifest,
            manifest_bytes,
            files: walk.files,
            diagnostics: walk.errors,
        }),
        Err(diagnostic) => {
            let mut report = Report {
                errors: walk.errors,
                warnings: Vec::new(),
            };
            report.errors.push(diagnostic);
            report.sort();
            Err(report)
        }
    }
}

#[derive(Default)]
struct Walk {
    manifest_bytes: Option<Vec<u8>>,
    saw_manifest: bool,
    root_unreadable: bool,
    files: BTreeMap<String, Vec<u8>>,
    errors: Vec<Diagnostic>,
}

impl Walk {
    fn walk(&mut self, dir: &Path, prefix: &str) {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) => {
                if prefix.is_empty() {
                    self.root_unreadable = true;
                }
                self.errors.push(Diagnostic::new(
                    "E206",
                    directory_path(prefix),
                    format!("cannot read directory: {err}"),
                ));
                return;
            }
        };

        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    self.errors.push(Diagnostic::new(
                        "E206",
                        directory_path(prefix),
                        format!("cannot read directory entry: {err}"),
                    ));
                    continue;
                }
            };

            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(err) => {
                    let rel = lossy_path(prefix, &entry.file_name());
                    self.errors.push(Diagnostic::new(
                        "E206",
                        Some(rel),
                        format!("cannot inspect file: {err}"),
                    ));
                    continue;
                }
            };

            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                self.errors.push(Diagnostic::new(
                    "E204",
                    Some(lossy_path(prefix, &name_os)),
                    "file name is not valid UTF-8",
                ));
                continue;
            };

            let rel = join_path(prefix, name);

            if file_type.is_dir() {
                self.walk(&entry.path(), &rel);
                continue;
            }

            if !file_type.is_file() {
                self.errors.push(Diagnostic::new(
                    "E205",
                    Some(rel),
                    "symbolic links and special files are not allowed",
                ));
                continue;
            }

            if rel == "mdz.json" {
                self.saw_manifest = true;
                match std::fs::read(entry.path()) {
                    Ok(bytes) => self.manifest_bytes = Some(bytes),
                    Err(err) => self.errors.push(Diagnostic::new(
                        "E206",
                        Some(rel),
                        format!("cannot read file: {err}"),
                    )),
                }
                continue;
            }

            match std::fs::read(entry.path()) {
                Ok(bytes) => {
                    self.files.insert(rel, bytes);
                }
                Err(err) => self.errors.push(Diagnostic::new(
                    "E206",
                    Some(rel),
                    format!("cannot read file: {err}"),
                )),
            }
        }
    }
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

fn lossy_path(prefix: &str, name: &std::ffi::OsStr) -> String {
    join_path(prefix, &name.to_string_lossy())
}

fn directory_path(prefix: &str) -> Option<String> {
    (!prefix.is_empty()).then(|| prefix.to_string())
}
