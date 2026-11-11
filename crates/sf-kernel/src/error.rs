//! The one error type of the kernel.

use std::fmt;

/// A modelling operation failed. The text is meant for the user: for the common
/// failures it is the old app's wording ("fillet failed - radius 50.000 is
/// probably too large").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelError(pub String);

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KernelError {}

impl From<cxx::Exception> for KernelError {
    fn from(e: cxx::Exception) -> Self {
        KernelError(e.what().to_owned())
    }
}

pub(crate) fn fail<T>(text: &str) -> Result<T, KernelError> {
    Err(KernelError(text.to_owned()))
}
