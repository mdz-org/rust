//! Shared helpers for integration tests.
//!
//! Fixtures are read from the committed conformance corpus. The corpus lives in
//! the specification repository when `MDZ_SPEC_DIR` is set, and in this crate
//! otherwise.
//!
//! `MDZ_SPEC_DIR` points at the root of an `mdz-org/spec` checkout (the
//! directory that contains `spec/`, `schema/`, `examples/`, and
//! `conformance/`). Unset, it defaults to `CARGO_MANIFEST_DIR`, so the tests
//! work inside the monorepo. After the repository split, CI checks out the
//! specification repository at a tag and sets `MDZ_SPEC_DIR` to that checkout.

use std::path::PathBuf;

/// The directory that holds `spec/`, `schema/`, `examples/`, and `conformance/`.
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
