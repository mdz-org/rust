//! Validation diagnostics.
//!
//! Error codes are stable identifiers defined by the MDZ specification.

/// A single validation diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable spec error code, such as `E101`.
    pub code: &'static str,
    /// Location of the problem within the input, when known.
    pub path: Option<String>,
    /// Human-readable explanation.
    pub message: String,
}

impl Diagnostic {
    /// Create a diagnostic.
    pub fn new(code: &'static str, path: Option<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            path,
            message: message.into(),
        }
    }
}
