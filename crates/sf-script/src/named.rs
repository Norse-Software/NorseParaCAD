//! Named values a script reads and writes with a dot (`params.width`), the way Python had it.
//!
//! Rhai has no "any property" hook, so the names that exist when the script starts are given
//! getters and setters one by one, and every name (also a new one) works with an index:
//! `params["clearance"] = 0.2`. A name that does not exist is an error that says so.

use std::cell::RefCell;
use std::rc::Rc;

use indexmap::IndexMap;
use rhai::{Engine, EvalAltResult, Position};

pub type Table = Rc<RefCell<IndexMap<String, f64>>>;

/// Parameters as a script sees them: a shared table of numbers.
#[derive(Clone)]
pub struct Params {
    pub table: Table,
}

type Fail = Box<EvalAltResult>;

fn missing(name: &str) -> Fail {
    EvalAltResult::ErrorRuntime(
        format!("there is no parameter called '{name}'").into(),
        Position::NONE,
    )
    .into()
}

impl Params {
    pub fn new(values: impl IntoIterator<Item = (String, f64)>) -> Params {
        Params {
            table: Rc::new(RefCell::new(values.into_iter().collect())),
        }
    }

    fn get(&self, name: &str) -> Result<f64, Fail> {
        self.table
            .borrow()
            .get(name)
            .copied()
            .ok_or_else(|| missing(name))
    }

    fn set(&self, name: &str, value: f64) {
        self.table.borrow_mut().insert(name.to_owned(), value);
    }

    /// Teach an engine the type and the names that exist now.
    pub fn register(&self, engine: &mut Engine) {
        engine.register_type_with_name::<Params>("Params");
        engine.register_indexer_get(|p: &mut Params, name: &str| p.get(name));
        engine.register_indexer_set(|p: &mut Params, name: &str, v: f64| p.set(name, v));
        engine.register_indexer_set(|p: &mut Params, name: &str, v: i64| p.set(name, v as f64));
        engine.register_fn("contains", |p: &mut Params, name: &str| {
            p.table.borrow().contains_key(name)
        });
        engine.register_fn("names", |p: &mut Params| -> rhai::Array {
            p.table.borrow().keys().map(|k| k.as_str().into()).collect()
        });
        let names: Vec<String> = self.table.borrow().keys().cloned().collect();
        for name in names {
            let (get, set_f, set_i) = (name.clone(), name.clone(), name);
            engine.register_get(get.clone(), move |p: &mut Params| p.get(&get));
            engine.register_set(set_f.clone(), move |p: &mut Params, v: f64| {
                p.set(&set_f, v)
            });
            engine.register_set(set_i.clone(), move |p: &mut Params, v: i64| {
                p.set(&set_i, v as f64)
            });
        }
    }
}

/// Parameters as a code feature sees them: to be read, never set. A feature that changed what
/// the rebuild was reading would change what the rebuild builds, so a rule is the place for that.
#[derive(Clone)]
pub struct ReadParams {
    values: Rc<IndexMap<String, f64>>,
}

fn read_only(name: &str) -> Fail {
    EvalAltResult::ErrorRuntime(
        format!("a code feature reads parameters; set '{name}' from a rule instead").into(),
        Position::NONE,
    )
    .into()
}

impl ReadParams {
    pub fn new(values: impl IntoIterator<Item = (String, f64)>) -> ReadParams {
        let mut v: Vec<(String, f64)> = values.into_iter().collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        ReadParams {
            values: Rc::new(v.into_iter().collect()),
        }
    }

    fn get(&self, name: &str) -> Result<f64, Fail> {
        self.values.get(name).copied().ok_or_else(|| missing(name))
    }

    pub fn register(&self, engine: &mut Engine) {
        engine.register_type_with_name::<ReadParams>("Params");
        engine.register_indexer_get(|p: &mut ReadParams, name: &str| p.get(name));
        engine.register_indexer_set(
            |_: &mut ReadParams, name: &str, _v: f64| -> Result<(), Fail> { Err(read_only(name)) },
        );
        engine.register_indexer_set(
            |_: &mut ReadParams, name: &str, _v: i64| -> Result<(), Fail> { Err(read_only(name)) },
        );
        engine.register_indexer_set(
            |_: &mut ReadParams, name: &str, _v: &str| -> Result<(), Fail> { Err(read_only(name)) },
        );
        engine.register_fn("contains", |p: &mut ReadParams, name: &str| {
            p.values.contains_key(name)
        });
        engine.register_fn("names", |p: &mut ReadParams| -> rhai::Array {
            p.values.keys().map(|k| k.as_str().into()).collect()
        });
        engine.register_fn("get", |p: &mut ReadParams, name: &str, default: f64| {
            p.values.get(name).copied().unwrap_or(default)
        });
        engine.register_fn("get", |p: &mut ReadParams, name: &str, default: i64| {
            p.values.get(name).copied().unwrap_or(default as f64)
        });
        let names: Vec<String> = self.values.keys().cloned().collect();
        for name in names.into_iter().filter(|n| {
            sf_core::params::is_identifier(n) && !matches!(n.as_str(), "names" | "contains" | "get")
        }) {
            let (g, a, b, c) = (name.clone(), name.clone(), name.clone(), name);
            engine.register_get(g.clone(), move |p: &mut ReadParams| p.get(&g));
            engine.register_set(
                a.clone(),
                move |_: &mut ReadParams, _v: f64| -> Result<(), Fail> { Err(read_only(&a)) },
            );
            engine.register_set(
                b.clone(),
                move |_: &mut ReadParams, _v: i64| -> Result<(), Fail> { Err(read_only(&b)) },
            );
            engine.register_set(
                c.clone(),
                move |_: &mut ReadParams, _v: &str| -> Result<(), Fail> { Err(read_only(&c)) },
            );
        }
    }
}
