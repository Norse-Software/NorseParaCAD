//! The command layer: every operation is a named, typed command that takes JSON
//! and gives JSON back. The ribbon, the command line, scripts and MCP all call
//! the same ones, so there is one surface to keep right and to test.
//!
//! A command validates its input before anything is changed, and a command that
//! changes the model either succeeds completely or leaves it as it was.

mod builtin;
mod error;
mod registry;

pub use builtin::register_core;
pub use error::CommandError;
pub use registry::{
    CommandHooks, CommandKind, CommandRegistry, CommandSpec, Edition, NoInput, Output, Reply, Tier,
};

/// What a command gives back: a value and any warnings, or a structured error.
pub type CommandResult = Result<Output, CommandError>;
