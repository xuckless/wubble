//! A typed or stored password while it crosses the browser: overwritten with zeros when dropped and
//! never printed. Best effort, as the vault's threat model says: copies handed to other layers (JSON,
//! the page, Chromium's strings) are out of reach.
//!
//! Ported from wubble 0.6.6, which used the `zeroize` crate; the store may depend on serde alone, so
//! the one thing it did (zero writes the optimiser cannot drop, as `zeroize` does) is here, in safe code.

use std::fmt;
use std::sync::atomic::{Ordering, compiler_fence};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The plain text, for the one call that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Secret {
    /// Overwrite the bytes with zeros now (the text becomes NULs of the same length); Drop does it.
    pub fn wipe(&mut self) {
        // Safe code only (Chromium builds the store without `unsafe`): the same buffer, zeroed, and
        // handed to `black_box` so the optimiser cannot drop the writes; zeros are valid UTF-8.
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&mut bytes);
        compiler_fence(Ordering::SeqCst);
        self.0 = String::from_utf8(bytes).unwrap_or_default();
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.wipe();
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_value() {
        let s = Secret::from("hunter2");
        assert_eq!(format!("{s:?}"), "Secret(..)");
        assert_eq!(s.expose(), "hunter2");
        assert_eq!(s.clone(), s);
        assert!(Secret::default().is_empty());
        assert!(!s.is_empty());
    }

    #[test]
    fn wipe_zeroes_the_bytes_in_place() {
        let mut s = Secret::from("hunter2");
        s.wipe();
        assert_eq!(s.expose(), "\0".repeat(7));
    }
}
