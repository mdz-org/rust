#![forbid(unsafe_code)]

pub mod canonical;
pub mod cli;
pub mod error;
pub mod links;
pub mod manifest;
pub mod pack;
pub mod package;
pub mod paths;
pub mod unpack;
pub mod validate;
pub mod zip;

/// Lowercase hexadecimal SHA-256 of `bytes`.
///
/// Shared by `validate` (seal comparison) and `pack` (sealing) so both compute
/// seals with exactly the same encoding.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    use sha2::{Digest, Sha256};

    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        write!(&mut out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}
