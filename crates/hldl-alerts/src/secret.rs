//! A string that never shows up in `Debug` output, logs or errors.

use std::fmt;

/// `Debug` prints `Secret(***)`; there is no `Display` or `Serialize`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Never log it or format it into an error.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_redacted() {
        let s = Secret::new("123456:very-secret-token");
        let dbg = format!("{s:?}");
        assert_eq!(dbg, "Secret(***)");
        assert!(!dbg.contains("very-secret"));
        assert_eq!(s.expose(), "123456:very-secret-token");
    }
}
