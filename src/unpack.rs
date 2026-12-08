//! Extracting `.mdz` archives with traversal-safe, all-or-nothing writes.
//!
//! The archive reader already rejects unsafe names, symlinks, duplicates,
//! encryption, and zip64 structures. Extraction re-checks every name as defense
//! in depth, writes into a temporary directory beside the target, and renames it
//! into place only after every entry has been written. A failure removes the
//! temporary directory, so the target never holds a partial package.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{Diagnostic, Report};
use crate::paths::check_package_path;
use crate::zip::read::{self, Archive};

/// Extract `archive_path` into `target`.
///
/// Returns an unsafe or invalid archive's diagnostics as `Ok(report)` (exit
/// code 1). An `Err` carries the message for an I/O failure (exit code 3),
/// including a target that already exists.
pub fn unpack_file(archive_path: &Path, target: &Path) -> Result<Report, String> {
    if target.symlink_metadata().is_ok() {
        return Err(format!("target `{}` already exists", target.display()));
    }

    // Refuse a FIFO or device before reading: it could block forever or supply
    // unbounded input.
    let metadata = fs::metadata(archive_path)
        .map_err(|err| format!("cannot read `{}`: {err}", archive_path.display()))?;
    if !metadata.is_file() {
        return Err(format!(
            "`{}` is not a regular file",
            archive_path.display()
        ));
    }

    let bytes = fs::read(archive_path)
        .map_err(|err| format!("cannot read `{}`: {err}", archive_path.display()))?;

    let archive = match read::open(&bytes) {
        Ok(archive) => archive,
        Err(mut report) => {
            report.sort();
            return Ok(report);
        }
    };

    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let temp = create_temp_dir(parent, target)?;

    match extract(&archive, &temp) {
        Ok(()) => {}
        Err(ExtractError::Invalid(mut report)) => {
            let _ = fs::remove_dir_all(&temp);
            report.sort();
            return Ok(report);
        }
        Err(ExtractError::Io(message)) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(message);
        }
    }

    if let Err(err) = fs::rename(&temp, target) {
        let _ = fs::remove_dir_all(&temp);
        return Err(format!(
            "cannot move extracted package to `{}`: {err}",
            target.display()
        ));
    }

    Ok(Report::default())
}

/// Failure while writing entries: an archive diagnostic or an I/O message.
enum ExtractError {
    Invalid(Report),
    Io(String),
}

/// Write every archive entry beneath `root`.
fn extract(archive: &Archive<'_>, root: &Path) -> Result<(), ExtractError> {
    for entry in &archive.entries {
        if let Err(code) = check_package_path(&entry.name) {
            return Err(ExtractError::Invalid(report(Diagnostic::new(
                "E505",
                Some(entry.name.clone()),
                format!("unsafe entry name `{}` ({code})", entry.name),
            ))));
        }

        let data = archive
            .read_entry(&entry.name)
            .map_err(|diagnostic| ExtractError::Invalid(report(diagnostic)))?;

        let dest = root.join(&entry.name);
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(|err| {
                ExtractError::Io(format!("cannot create `{}`: {err}", dir.display()))
            })?;
        }
        fs::write(&dest, &data)
            .map_err(|err| ExtractError::Io(format!("cannot write `{}`: {err}", dest.display())))?;
    }
    Ok(())
}

/// Create a uniquely named temporary directory in `parent`.
///
/// The name carries the process id and a bounded attempt counter, and
/// `create_dir` supplies `create_new` semantics: an existing name is skipped.
fn create_temp_dir(parent: &Path, target: &Path) -> Result<PathBuf, String> {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "package".to_string());
    let pid = std::process::id();

    for attempt in 0..16 {
        let temp = parent.join(format!(".{name}.unpack-{pid}-{attempt}"));
        match fs::create_dir(&temp) {
            Ok(()) => return Ok(temp),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "cannot create a temporary directory in `{}`: {err}",
                    parent.display()
                ));
            }
        }
    }

    Err(format!(
        "cannot create a temporary directory in `{}`",
        parent.display()
    ))
}

fn report(diagnostic: Diagnostic) -> Report {
    Report {
        errors: vec![diagnostic],
        warnings: Vec::new(),
    }
}
