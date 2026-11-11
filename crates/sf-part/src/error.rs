use std::fmt;

use sf_core::expr::ExprError;
use sf_kernel::KernelError;

/// A feature could not be built. The text is meant for the user and is the old
/// program's wording, "Name: what went wrong".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureError(pub String);

impl fmt::Display for FeatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FeatureError {}

impl From<KernelError> for FeatureError {
    fn from(e: KernelError) -> Self {
        FeatureError(e.0)
    }
}

impl From<ExprError> for FeatureError {
    fn from(e: ExprError) -> Self {
        FeatureError(e.0)
    }
}

pub(crate) type Built<T = ()> = Result<T, FeatureError>;

pub(crate) fn fail<T>(text: impl Into<String>) -> Built<T> {
    Err(FeatureError(text.into()))
}
