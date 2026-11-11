//! The Rhai engine, built from the ground up so that nothing is there that was not asked for.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rhai::packages::{Package, StandardPackage};
use rhai::{Dynamic, Engine, EvalAltResult, ImmutableString, OptimizationLevel, Scope};

use crate::format::{Arg, py_float_repr_any, py_format};
use crate::value::Value;

/// A script that did not compile or did not finish, with the line it stopped at (0 if unknown).
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: {}", self.line, self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}

impl std::error::Error for ScriptError {}

/// How much a script may do before it is stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub operations: u64,
    pub call_depth: usize,
    pub expr_depth: usize,
    pub string_size: usize,
    pub array_size: usize,
    pub map_size: usize,
    pub wall_time: Duration,
}

impl Limits {
    /// A rule: it only reads and sets a few numbers.
    pub fn rule() -> Limits {
        Limits {
            operations: 2_000_000,
            call_depth: 64,
            expr_depth: 64,
            string_size: 1 << 20,
            array_size: 100_000,
            map_size: 100_000,
            wall_time: Duration::from_secs(10),
        }
    }

    /// A code feature: it builds geometry with loops of its own.
    pub fn code_feature() -> Limits {
        Limits {
            operations: 20_000_000,
            wall_time: Duration::from_secs(60),
            ..Limits::rule()
        }
    }
}

/// What a script that finished left behind.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOutput {
    pub value: Value,
    /// What it printed, one entry a call to `print` (or `debug`).
    pub log: Vec<String>,
    pub operations: u64,
}

/// A language the documents' scripts can be written in. Rhai is the only one; the trait is
/// there so another can be added without the commands knowing.
pub trait ScriptHost {
    fn name(&self) -> &'static str;
    /// Does the source compile? Nothing runs.
    fn check(&self, source: &str) -> Result<(), ScriptError>;
    /// Run the source with these variables in scope and give back the value of its last
    /// expression.
    fn run(&self, source: &str, variables: &[(String, Value)]) -> Result<RunOutput, ScriptError>;
}

#[derive(Debug, Clone, Copy)]
pub struct RhaiHost {
    pub limits: Limits,
}

impl RhaiHost {
    pub fn new(limits: Limits) -> RhaiHost {
        RhaiHost { limits }
    }
}

fn without_position(text: String) -> String {
    match text.rfind(" (line ") {
        Some(at) => text[..at].to_owned(),
        None => text,
    }
}

/// The text of an error without the position Rhai appends to it, and the line it is at.
fn explain(err: &EvalAltResult) -> ScriptError {
    let mut line = err.position().line().unwrap_or(0);
    let mut inner = err;
    // an error inside a function the script defined: the line is that of the call, and what
    // went wrong is what happened inside
    while let EvalAltResult::ErrorInFunctionCall(_, _, next, _) = inner {
        inner = next;
    }
    if line == 0 {
        line = inner.position().line().unwrap_or(0);
    }
    // a script stopped by the host says why in the token it was stopped with
    let message = match inner {
        EvalAltResult::ErrorTerminated(token, _) => token.to_string(),
        EvalAltResult::ErrorRuntime(what, _) if what.is_string() => what.to_string(),
        other => without_position(other.to_string()),
    };
    ScriptError { line, message }
}

fn explain_parse(err: &rhai::ParseError) -> ScriptError {
    ScriptError {
        line: err.position().line().unwrap_or(0),
        message: without_position(err.to_string()),
    }
}

fn arg_of(d: &Dynamic) -> Arg {
    match Value::from_dynamic(d) {
        Value::Int(i) => Arg::Int(i),
        Value::Float(f) => Arg::Float(f),
        Value::Bool(b) => Arg::Bool(b),
        Value::Str(s) => Arg::Str(s),
        _ => Arg::Other(d.to_string()),
    }
}

fn run_format(format: &str, args: &[Arg]) -> Result<String, Box<EvalAltResult>> {
    py_format(format, args)
        .map_err(|m| EvalAltResult::ErrorRuntime(m.into(), rhai::Position::NONE).into())
}

/// The engine, with the log it prints into.
pub(crate) fn build(limits: Limits, log: &Rc<RefCell<Vec<String>>>, ops: &Rc<Cell<u64>>) -> Engine {
    let mut engine = Engine::new_raw();
    engine.register_global_module(StandardPackage::new().as_shared_module());
    engine.set_optimization_level(OptimizationLevel::None);
    // the operators on whole numbers are ours (checked, with the line on an error)
    engine.set_fast_operators(false);
    engine.set_max_operations(limits.operations.max(1));
    engine.set_max_call_levels(limits.call_depth);
    engine.set_max_expr_depths(limits.expr_depth, limits.expr_depth);
    engine.set_max_string_size(limits.string_size);
    engine.set_max_array_size(limits.array_size);
    engine.set_max_map_size(limits.map_size);
    // nothing is evaluated from text, and nothing is loaded
    engine.disable_symbol("eval");
    engine.disable_symbol("import");
    engine.disable_symbol("export");
    let sink = Rc::clone(log);
    engine.on_print(move |s| sink.borrow_mut().push(s.to_owned()));
    let sink = Rc::clone(log);
    engine.on_debug(move |s, _, _| sink.borrow_mut().push(s.to_owned()));
    let started = Instant::now();
    let ticks = Cell::new(0u32);
    let counted = Rc::clone(ops);
    engine.on_progress(move |n| {
        counted.set(n);
        // the clock is looked at now and then, not at every operation
        ticks.set(ticks.get().wrapping_add(1));
        if ticks.get().is_multiple_of(1024) && started.elapsed() > limits.wall_time {
            Some("the script ran for too long".into())
        } else {
            None
        }
    });

    crate::numbers::register(&mut engine);
    engine.register_fn("repr", |x: f64| py_float_repr_any(x));
    engine.register_fn("repr", |x: i64| x.to_string());
    engine.register_fn("to_string", |x: f64| py_float_repr_any(x));
    engine.register_fn("to_debug", |x: f64| py_float_repr_any(x));
    engine.register_fn("join", |items: rhai::Array, separator: &str| {
        items
            .iter()
            .map(crate::pystr::text)
            .collect::<Vec<_>>()
            .join(separator)
    });
    engine.register_fn("fmt", |f: &str, args: rhai::Array| {
        let args: Vec<Arg> = args.iter().map(arg_of).collect();
        run_format(f, &args)
    });
    engine.register_fn("fmt", |f: &str, one: Dynamic| {
        run_format(f, &[arg_of(&one)])
    });
    engine.register_fn("%", |f: ImmutableString, args: rhai::Array| {
        let args: Vec<Arg> = args.iter().map(arg_of).collect();
        run_format(&f, &args)
    });
    engine.register_fn("%", |f: ImmutableString, v: i64| {
        run_format(&f, &[Arg::Int(v)])
    });
    engine.register_fn("%", |f: ImmutableString, v: f64| {
        run_format(&f, &[Arg::Float(v)])
    });
    engine.register_fn("%", |f: ImmutableString, v: bool| {
        run_format(&f, &[Arg::Bool(v)])
    });
    engine.register_fn("%", |f: ImmutableString, v: ImmutableString| {
        run_format(&f, &[Arg::Str(v.to_string())])
    });
    engine
}

impl ScriptHost for RhaiHost {
    fn name(&self) -> &'static str {
        "rhai"
    }

    fn check(&self, source: &str) -> Result<(), ScriptError> {
        let engine = build(self.limits, &Rc::default(), &Rc::default());
        engine
            .compile(source)
            .map(|_| ())
            .map_err(|e| explain_parse(&e))
    }

    fn run(&self, source: &str, variables: &[(String, Value)]) -> Result<RunOutput, ScriptError> {
        let log = Rc::default();
        let (result, operations) = self.run_script(source, variables, &log, |_, _| {});
        let log = log.borrow().clone();
        result.map(|value| RunOutput {
            value,
            log,
            operations,
        })
    }
}

impl RhaiHost {
    /// Run with a table of parameters in scope as `params`, readable and writable by name.
    pub fn run_with_params(
        &self,
        source: &str,
        params: &crate::named::Params,
        variables: &[(String, Value)],
    ) -> Result<RunOutput, ScriptError> {
        let log = Rc::default();
        let (result, operations) = self.run_script(source, variables, &log, |engine, scope| {
            params.register(engine);
            scope.push("params", params.clone());
        });
        let log = log.borrow().clone();
        result.map(|value| RunOutput {
            value,
            log,
            operations,
        })
    }

    /// As `run_script`, and also gives back what the variable `body` held when the script
    /// finished (if it made one).
    pub(crate) fn run_script_with_scope(
        &self,
        source: &str,
        variables: &[(String, Value)],
        log: &Rc<RefCell<Vec<String>>>,
        setup: impl FnOnce(&mut Engine, &mut Scope),
    ) -> (Result<Value, ScriptError>, u64, Option<Dynamic>) {
        let ops = Rc::new(Cell::new(0));
        let mut engine = build(self.limits, log, &ops);
        let mut scope = Scope::new();
        for (name, value) in variables {
            scope.push_dynamic(name.as_str(), value.to_dynamic());
        }
        setup(&mut engine, &mut scope);
        let result = match engine.compile(source) {
            Err(e) => Err(explain_parse(&e)),
            Ok(ast) => engine
                .eval_ast_with_scope::<Dynamic>(&mut scope, &ast)
                .map(|d| Value::from_dynamic(&d))
                .map_err(|e| explain(&e)),
        };
        let body = scope.get_value::<Dynamic>("body");
        (result, ops.get(), body)
    }

    /// Run a script with whatever the caller sets up in the engine and scope, and give back
    /// what it answered or why it stopped, and how many operations it took. What it prints
    /// goes into `log`, which the caller's own functions can write to as well, so the two come
    /// in the order they happened.
    pub(crate) fn run_script(
        &self,
        source: &str,
        variables: &[(String, Value)],
        log: &Rc<RefCell<Vec<String>>>,
        setup: impl FnOnce(&mut Engine, &mut Scope),
    ) -> (Result<Value, ScriptError>, u64) {
        let ops = Rc::new(Cell::new(0));
        let mut engine = build(self.limits, log, &ops);
        let mut scope = Scope::new();
        for (name, value) in variables {
            scope.push_dynamic(name.as_str(), value.to_dynamic());
        }
        setup(&mut engine, &mut scope);
        let result = match engine.compile(source) {
            Err(e) => Err(explain_parse(&e)),
            Ok(ast) => engine
                .eval_ast_with_scope::<Dynamic>(&mut scope, &ast)
                .map(|d| Value::from_dynamic(&d))
                .map_err(|e| explain(&e)),
        };
        (result, ops.get())
    }
}
