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

/// A collection of validation diagnostics.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Diagnostics that make the input invalid.
    pub errors: Vec<Diagnostic>,
    /// Non-fatal diagnostics.
    pub warnings: Vec<Diagnostic>,
}

impl Report {
    /// Whether the input passed every error-level check.
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// Sort diagnostics into the canonical output order.
    ///
    /// Diagnostics are ordered by error-code tier (`E1xx` < `E2xx` < ...),
    /// then by path bytes (`None` before `Some`), then by code.
    pub fn sort(&mut self) {
        self.errors.sort_by(compare);
        self.warnings.sort_by(compare);
    }
}

/// Options controlling package validation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Require canonical archive layout (validated by later archive checks).
    pub canonical: bool,
    /// Report `E600` for every document or asset without a seal.
    pub require_seal: bool,
    /// Skip checking seals against file contents (`E601`).
    pub skip_seal_check: bool,
}

fn compare(a: &Diagnostic, b: &Diagnostic) -> std::cmp::Ordering {
    tier(a.code)
        .cmp(&tier(b.code))
        .then_with(|| {
            a.path
                .as_deref()
                .map(str::as_bytes)
                .cmp(&b.path.as_deref().map(str::as_bytes))
        })
        .then_with(|| a.code.cmp(b.code))
}

/// The hundreds digit of a `E<digits>` diagnostic code.
fn tier(code: &str) -> u8 {
    code.as_bytes()
        .get(1)
        .copied()
        .filter(u8::is_ascii_digit)
        .map_or(0, |digit| digit - b'0')
}
