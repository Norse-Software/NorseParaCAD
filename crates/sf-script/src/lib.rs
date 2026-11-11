//! Scripts inside documents: the language host, and what it is made safe and exact with.
//!
//! Rhai is the language. A script gets no way to read a
//! file or the clock, cannot load other code, and is stopped by limits on how long it runs and
//! how much it makes. Numbers are `f64` and `i64`, nothing narrower; integer overflow is an
//! error, never a wrap; nothing is folded or rounded behind the script's back. The helpers
//! that Python had and Rhai lacks (`floor_div`, `floor_mod`, `round_even`, `"%d" % x`,
//! `repr`) are made to give what Python gives, digit for digit.

mod commands;
mod convert;
mod engine;
mod env;
mod format;
pub mod geometry;
mod help;
mod materials;
mod named;
mod numbers;
mod pystr;
mod rule;
mod runner;
mod session;
mod toolkit;
mod trust;
mod value;

pub use commands::register;
pub use engine::{Limits, RhaiHost, RunOutput, ScriptError, ScriptHost};
pub use env::FormMode;
pub use format::py_format;
pub use help::HELP;
pub use named::{Params, ReadParams};
pub use rule::{LANGUAGE, Rule, RuleResult, RuleSet, TRIGGERS};
pub use runner::{Event, NOT_RUNNABLE, run_rule, run_rule_with};
pub use session::{
    ScriptHooks, ScriptState, Which, code_limits, configure_limits, notes, register_hooks,
    rule_limits, run_rules, set_code_limits, state, trusted,
};
pub use toolkit::Built;
pub use trust::{Trust, default_store, store_in};
pub use value::Value;
