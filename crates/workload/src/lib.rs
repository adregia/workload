//! Workload: a language for training programs, compatible with Liftoscript.
//!
//! This crate is an independent implementation. It is written only from the
//! public Liftoscript documentation and from behavior observed in an
//! unmodified Liftosaur build. See the clean-implementation rule in the README.

mod diagnostic;
mod line;

pub use diagnostic::{Diagnostic, Expected};
pub use line::{Line, LineEnding, LineKind, Parse, Tree, parse};

/// The version of this crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!VERSION.is_empty());
    }
}
