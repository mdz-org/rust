//! Canonical compression rule.
//!
//! The archive format fixes which entries are STORED and which are DEFLATED so
//! that every implementation produces the same structural layout for the same
//! package. The bytes inside a DEFLATE stream still depend on the encoder
//! (design doc §8.5); only the layout is fixed.

/// Compression method stored in a ZIP entry header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// No compression; the entry data is written verbatim.
    Store,
    /// Raw DEFLATE (no zlib wrapper) at level 6.
    Deflate,
}

/// File extensions whose contents are already compressed and must be STORED.
const STORED_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "avif", "mp3", "mp4", "webm", "ogg", "opus", "flac",
    "zip", "gz", "xz", "zst", "woff2", "7z",
];

/// Select the canonical compression method for a package-relative path.
///
/// `mdz.json` (exact) and the known compressed extensions are [`Method::Store`];
/// everything else is [`Method::Deflate`]. The extension is the text after the
/// last `.`, compared lowercased.
pub fn method_for(path: &str) -> Method {
    if path == "mdz.json" {
        return Method::Store;
    }

    if let Some((_, ext)) = path.rsplit_once('.') {
        if STORED_EXTS.contains(&ext.to_ascii_lowercase().as_str()) {
            return Method::Store;
        }
    }

    Method::Deflate
}
