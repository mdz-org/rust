//! ZIP container support.
//!
//! The writer in [`write`] emits the canonical, byte-deterministic layout. The
//! reader in [`read`] parses arbitrary archives, applies the readable safety
//! checks, and optionally verifies canonical conformance.

pub mod read;
pub mod write;

pub use read::{Archive, ArchiveEntry};
pub use write::{build, method_for, Method, ZipEntry};
