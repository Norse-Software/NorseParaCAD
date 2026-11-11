use std::fmt;

use serde_json::{Value, json};

/// The parts of an error.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorData {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    pub details: Option<Value>,
}

/// Why a command failed, in a form an agent or a person can act on: a stable
/// `code` to branch on, a `message` that says what is wrong, a `hint` that says
/// what to try, and optional `details`. Read the parts through `Deref`; the error
/// is boxed so a `Result` carrying it stays small.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandError(Box<ErrorData>);

impl std::ops::Deref for CommandError {
    type Target = ErrorData;
    fn deref(&self) -> &ErrorData {
        &self.0
    }
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        CommandError(Box::new(ErrorData {
            code: code.to_owned(),
            message: message.into(),
            hint: None,
            details: None,
        }))
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.0.hint = Some(hint.into());
        self
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.0.details = Some(details);
        self
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"code": self.code, "message": self.message});
        if let Some(h) = &self.hint {
            v["hint"] = json!(h);
        }
        if let Some(d) = &self.details {
            v["details"] = d.clone();
        }
        v
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CommandError {}
