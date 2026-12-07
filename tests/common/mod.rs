//! Shared helpers for integration tests.
//!
//! Fixtures are read from the committed conformance corpus. The corpus lives in
//! the specification repository when `MDZ_SPEC_DIR` is set, and in this crate
//! otherwise.

use std::path::PathBuf;

/// The directory that holds `conformance/` and `spec/`.
pub fn spec_dir() -> PathBuf {
    match std::env::var_os("MDZ_SPEC_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    }
}

/// Absolute path to a committed fixture under `conformance/fixtures`.
pub fn fixture(name: &str) -> PathBuf {
    spec_dir().join("conformance").join("fixtures").join(name)
}
