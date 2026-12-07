//! ZIP container support.
//!
//! The writer in [`write`] emits the canonical, byte-deterministic layout; a
//! reader is out of scope for v0.1.

pub mod write;

pub use write::{build, method_for, Method, ZipEntry};
