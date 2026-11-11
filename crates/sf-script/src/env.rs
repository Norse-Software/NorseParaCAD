//! What a rule can reach in a part: its parameters, the dimensions in its sketches, its
//! features, its properties, its material. Each is a handle on the document's own model, so a
//! change a rule makes is a change to the document, written once when the rule is done.
//!
//! Dots work for the names that exist when the rule starts (and for the standard property
//! names); an index works for any name, and is how a new one is made.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rhai::{Dynamic, Engine, EvalAltResult, Position, Scope};
use serde_json::{Map, Value, json};
use sf_assembly::{Assembly, Occurrence, Placement, label_of, rotation_vector};
use sf_core::command::{CommandKind, CommandRegistry};
use sf_core::params::{ParameterTable, is_identifier, py_float_repr};
use sf_core::session::Session;
use sf_sketch::DIMENSION_KINDS;

use crate::materials;
use crate::pystr;

type Fail = Box<EvalAltResult>;

fn fail(message: impl Into<String>) -> Fail {
    EvalAltResult::ErrorRuntime(message.into().into(), Position::NONE).into()
}

/// Property names every document may have, so `props.Description` reads as empty before it is set.
pub const STANDARD_PROPERTIES: [&str; 9] = [
    "Title",
    "PartNumber",
    "Description",
    "Designer",
    "Author",
    "Company",
    "Revision",
    "Comment",
    "Keywords",
];

/// The document, taken apart for the time a rule runs.
pub(crate) struct Inner {
    pub model: RefCell<Map<String, Value>>,
    pub table: RefCell<ParameterTable>,
    pub table_dirty: Cell<bool>,
    pub changes: RefCell<Vec<String>>,
    pub log: Rc<RefCell<Vec<String>>>,
    /// Whether the document has a material to set (a part or an assembly).
    pub has_material: bool,
    /// An assembly's components, taken out of the model for the run.
    pub assembly: RefCell<Option<Assembly>>,
    pub components_dirty: Cell<bool>,
    pub forms: RefCell<FormState>,
}

/// How a rule's `form(...)` is answered.
#[derive(Debug, Clone, Default)]
pub enum FormMode {
    /// Nobody is there to ask (a script run by a command that was not given answers).
    #[default]
    Headless,
    /// The rule ran by itself, because something happened: a form never opens then.
    Automatic,
    /// The values for the controls, by parameter (or `material`).
    Answers(Map<String, Value>),
}

#[derive(Debug, Default)]
pub struct FormState {
    pub mode: FormMode,
    /// The forms the rule asked, as the controls on them.
    pub asked: Vec<Value>,
    /// The answers that were used.
    pub used: Vec<String>,
}

type Shared = Rc<Inner>;

fn quote(name: &str) -> String {
    format!("'{name}'")
}

// -- numbers to expressions ---------------------------------------------------------------

/// What a number is written as when it is set as an expression: `repr(float(x))`.
fn expression_of(x: f64) -> String {
    if x.is_nan() {
        "nan".to_owned()
    } else if x.is_infinite() {
        if x < 0.0 { "-inf" } else { "inf" }.to_owned()
    } else {
        py_float_repr(x)
    }
}

// -- parameters ---------------------------------------------------------------------------

#[derive(Clone)]
struct Params(Shared);

impl Params {
    fn get(&self, name: &str) -> Result<f64, Fail> {
        self.0
            .table
            .borrow()
            .get(name)
            .map(|p| p.value)
            .ok_or_else(|| fail(format!("there is no parameter called {}", quote(name))))
    }

    /// A number becomes `repr(float)`, a text is the expression itself. Writing what is there
    /// already is not a change, so a rule that keeps things in proportion settles.
    fn set(&self, name: &str, text: String) -> Result<(), Fail> {
        let mut table = self.0.table.borrow_mut();
        if table.contains(name) {
            if table.get(name).is_some_and(|p| p.expression == text) {
                return Ok(());
            }
            table
                .set_expression(name, &text)
                .map_err(|e| fail(e.to_string()))?;
        } else {
            table
                .add(name, &text, "mm", "")
                .map_err(|e| fail(e.to_string()))?;
        }
        self.0.table_dirty.set(true);
        self.0.changes.borrow_mut().push(name.to_owned());
        Ok(())
    }
}

fn install_params(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<Params>("Params");
    engine.register_indexer_get(|p: &mut Params, name: &str| p.get(name));
    engine.register_indexer_set(|p: &mut Params, name: &str, v: f64| p.set(name, expression_of(v)));
    engine.register_indexer_set(|p: &mut Params, name: &str, v: i64| {
        p.set(name, expression_of(v as f64))
    });
    engine.register_indexer_set(|p: &mut Params, name: &str, v: &str| p.set(name, v.to_owned()));
    engine.register_fn("contains", |p: &mut Params, name: &str| {
        p.0.table.borrow().contains(name)
    });
    engine.register_fn("names", |p: &mut Params| -> rhai::Array {
        p.0.table
            .borrow()
            .names()
            .into_iter()
            .map(Into::into)
            .collect()
    });
    engine.register_fn(
        "expression",
        |p: &mut Params, name: &str| -> Result<String, Fail> {
            p.0.table
                .borrow()
                .get(name)
                .map(|x| x.expression.clone())
                .ok_or_else(|| fail(format!("there is no parameter called {}", quote(name))))
        },
    );
    let names = inner.table.borrow().names();
    for name in names.into_iter().filter(|n| is_identifier(n)) {
        let (g, f, i, s) = (name.clone(), name.clone(), name.clone(), name);
        engine.register_get(g.clone(), move |p: &mut Params| p.get(&g));
        engine.register_set(f.clone(), move |p: &mut Params, v: f64| {
            p.set(&f, expression_of(v))
        });
        engine.register_set(i.clone(), move |p: &mut Params, v: i64| {
            p.set(&i, expression_of(v as f64))
        });
        engine.register_set(s.clone(), move |p: &mut Params, v: &str| {
            p.set(&s, v.to_owned())
        });
    }
}

// -- sketch dimensions --------------------------------------------------------------------

/// The features that carry a sketch: their index in the feature list and their name.
fn sketch_features(model: &Map<String, Value>) -> Vec<(usize, String)> {
    model
        .get("features")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .enumerate()
                .filter(|(_, f)| f.get("sketch").is_some_and(Value::is_object))
                .map(|(i, f)| (i, f["name"].as_str().unwrap_or("").to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

fn constraints_of(model: &Map<String, Value>, feature: usize) -> Vec<Value> {
    model["features"][feature]["sketch"]["constraints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[derive(Clone)]
struct Dims {
    inner: Shared,
    /// A single sketch (the first called this), or all of them.
    scope: Option<String>,
}

impl Dims {
    fn scoped(&self) -> Vec<(usize, String)> {
        let all = sketch_features(&self.inner.model.borrow());
        match &self.scope {
            None => all,
            Some(label) => all
                .into_iter()
                .find(|(_, l)| l == label)
                .into_iter()
                .collect(),
        }
    }

    /// Where the dimension is: the feature and the place in its list of constraints.
    fn find(&self, name: &str) -> Result<(String, usize, usize), Fail> {
        let model = self.inner.model.borrow();
        let mut hits = Vec::new();
        for (fi, label) in self.scoped() {
            if let Some(ci) = constraints_of(&model, fi)
                .iter()
                .position(|c| c["name"].as_str() == Some(name))
            {
                hits.push((label, fi, ci));
            }
        }
        match hits.len() {
            0 => Err(fail(format!(
                "there is no dimension called {}",
                quote(name)
            ))),
            1 => Ok(hits.remove(0)),
            _ => Err(fail(format!(
                "{} is in more than one sketch ({}); say which with sketches[\"{}\"].dims.{}",
                quote(name),
                hits.iter()
                    .map(|h| h.0.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                hits[0].0,
                name
            ))),
        }
    }

    fn get(&self, name: &str) -> Result<f64, Fail> {
        let (_, fi, ci) = self.find(name)?;
        let model = self.inner.model.borrow();
        Ok(constraints_of(&model, fi)[ci]["value"]
            .as_f64()
            .unwrap_or(0.0))
    }

    fn set(&self, name: &str, text: String, number: Option<f64>) -> Result<(), Fail> {
        let (label, fi, ci) = self.find(name)?;
        let mut model = self.inner.model.borrow_mut();
        let c = &mut model["features"][fi]["sketch"]["constraints"][ci];
        if c["expression"].as_str().unwrap_or("") == text {
            return Ok(());
        }
        c["expression"] = json!(text);
        if let Some(n) = number {
            c["value"] = json!(n);
        }
        self.inner
            .changes
            .borrow_mut()
            .push(format!("{label}.{name}"));
        Ok(())
    }

    fn names(&self) -> Vec<String> {
        let model = self.inner.model.borrow();
        let mut out: Vec<String> = Vec::new();
        for (fi, _) in self.scoped() {
            for c in constraints_of(&model, fi) {
                let name = c["name"].as_str().unwrap_or("");
                let dimension = c["kind"]
                    .as_str()
                    .is_some_and(|k| DIMENSION_KINDS.contains(&k));
                if !name.is_empty() && dimension && !out.iter().any(|n| n == name) {
                    out.push(name.to_owned());
                }
            }
        }
        out
    }
}

/// `float("12")` as Python reads it, for a dimension set with a text.
fn parse_number(text: &str) -> Option<f64> {
    text.trim().replace('_', "").parse::<f64>().ok()
}

#[derive(Clone)]
struct SketchRef {
    inner: Shared,
    label: String,
}

#[derive(Clone)]
struct Sketches(Shared);

fn install_dims(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<Dims>("Dims");
    engine.register_indexer_get(|d: &mut Dims, name: &str| d.get(name));
    engine.register_indexer_set(|d: &mut Dims, name: &str, v: f64| {
        d.set(name, expression_of(v), Some(v))
    });
    engine.register_indexer_set(|d: &mut Dims, name: &str, v: i64| {
        d.set(name, expression_of(v as f64), Some(v as f64))
    });
    engine.register_indexer_set(|d: &mut Dims, name: &str, v: &str| {
        d.set(name, v.to_owned(), parse_number(v))
    });
    engine.register_fn("contains", |d: &mut Dims, name: &str| d.find(name).is_ok());
    engine.register_fn("names", |d: &mut Dims| -> rhai::Array {
        d.names().into_iter().map(Into::into).collect()
    });
    let all = Dims {
        inner: Rc::clone(inner),
        scope: None,
    };
    for name in all.names().into_iter().filter(|n| is_identifier(n)) {
        let (g, f, i, s) = (name.clone(), name.clone(), name.clone(), name);
        engine.register_get(g.clone(), move |d: &mut Dims| d.get(&g));
        engine.register_set(f.clone(), move |d: &mut Dims, v: f64| {
            d.set(&f, expression_of(v), Some(v))
        });
        engine.register_set(i.clone(), move |d: &mut Dims, v: i64| {
            d.set(&i, expression_of(v as f64), Some(v as f64))
        });
        engine.register_set(s.clone(), move |d: &mut Dims, v: &str| {
            d.set(&s, v.to_owned(), parse_number(v))
        });
    }

    engine.register_type_with_name::<SketchRef>("Sketch");
    engine.register_get("name", |s: &mut SketchRef| s.label.clone());
    engine.register_get("dims", |s: &mut SketchRef| Dims {
        inner: Rc::clone(&s.inner),
        scope: Some(s.label.clone()),
    });

    engine.register_type_with_name::<Sketches>("Sketches");
    engine.register_indexer_get(|s: &mut Sketches, name: &str| -> Result<SketchRef, Fail> {
        let labels: Vec<String> = sketch_features(&s.0.model.borrow())
            .into_iter()
            .map(|x| x.1)
            .collect();
        if labels.iter().any(|l| l == name) {
            Ok(SketchRef {
                inner: Rc::clone(&s.0),
                label: name.to_owned(),
            })
        } else {
            Err(fail(format!(
                "there is no sketch called {}.  There are: {}",
                quote(name),
                if labels.is_empty() {
                    "none".to_owned()
                } else {
                    labels.join(", ")
                }
            )))
        }
    });
    engine.register_fn("contains", |s: &mut Sketches, name: &str| {
        sketch_features(&s.0.model.borrow())
            .iter()
            .any(|x| x.1 == name)
    });
    engine.register_fn("names", |s: &mut Sketches| -> rhai::Array {
        sketch_features(&s.0.model.borrow())
            .into_iter()
            .map(|x| x.1.into())
            .collect()
    });
}

// -- features -----------------------------------------------------------------------------

fn feature_names(model: &Map<String, Value>) -> Vec<String> {
    model
        .get("features")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|f| f["name"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone)]
struct Features(Shared);

#[derive(Clone)]
struct FeatureRef {
    inner: Shared,
    index: usize,
}

impl Features {
    fn find(&self, name: &str) -> Result<FeatureRef, Fail> {
        let names = feature_names(&self.0.model.borrow());
        names
            .iter()
            .position(|n| n == name)
            .map(|index| FeatureRef {
                inner: Rc::clone(&self.0),
                index,
            })
            .ok_or_else(|| {
                fail(format!(
                    "there is no feature called {}.  There are: {}",
                    quote(name),
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ))
            })
    }

    /// Suppress or restore a feature, and say so in what the rule changed.
    fn suppress(&self, name: &str, on: bool) -> Result<(), Fail> {
        let f = self.find(name)?;
        if f.suppressed() != on {
            f.set_suppressed(on);
            self.0.changes.borrow_mut().push(format!("feature {name}"));
        }
        Ok(())
    }
}

impl FeatureRef {
    fn suppressed(&self) -> bool {
        self.inner.model.borrow()["features"][self.index]["suppressed"]
            .as_bool()
            .unwrap_or(false)
    }

    fn set_suppressed(&self, on: bool) {
        self.inner.model.borrow_mut()["features"][self.index]["suppressed"] = json!(on);
    }
}

fn install_features(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<FeatureRef>("Feature");
    engine.register_get("name", |f: &mut FeatureRef| {
        f.inner.model.borrow()["features"][f.index]["name"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    });
    engine.register_get("type_name", |f: &mut FeatureRef| {
        f.inner.model.borrow()["features"][f.index]["type"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    });
    engine.register_get("suppressed", |f: &mut FeatureRef| f.suppressed());
    // like the old program's, setting it on the feature itself is not noted in what changed
    engine.register_set("suppressed", |f: &mut FeatureRef, on: bool| {
        f.set_suppressed(on)
    });

    engine.register_type_with_name::<Features>("Features");
    engine.register_indexer_get(|f: &mut Features, name: &str| f.find(name));
    engine.register_fn("contains", |f: &mut Features, name: &str| {
        f.find(name).is_ok()
    });
    engine.register_fn("names", |f: &mut Features| -> rhai::Array {
        feature_names(&f.0.model.borrow())
            .into_iter()
            .map(Into::into)
            .collect()
    });
    engine.register_fn("suppress", |f: &mut Features, name: &str| {
        f.suppress(name, true)
    });
    engine.register_fn("suppress", |f: &mut Features, name: &str, on: bool| {
        f.suppress(name, on)
    });
    for name in feature_names(&inner.model.borrow())
        .into_iter()
        .filter(|n| is_identifier(n))
    {
        if matches!(name.as_str(), "names" | "contains" | "suppress") {
            continue;
        }
        let n = name.clone();
        engine.register_get(name, move |f: &mut Features| f.find(&n));
    }
}

// -- properties ---------------------------------------------------------------------------

#[derive(Clone)]
struct Props(Shared);

impl Props {
    fn get(&self, name: &str) -> String {
        match self
            .0
            .model
            .borrow()
            .get("properties")
            .and_then(|p| p.get(name))
        {
            Some(Value::String(s)) => s.clone(),
            Some(other) => sf_core::params::py_str(other),
            None => String::new(),
        }
    }

    fn set(&self, name: &str, text: String) {
        if self.has(name) && self.get(name) == text {
            return;
        }
        let mut model = self.0.model.borrow_mut();
        let held = model
            .entry("properties".to_owned())
            .or_insert_with(|| json!({}));
        if !held.is_object() {
            *held = json!({});
        }
        held[name] = json!(text);
        self.0.changes.borrow_mut().push(format!("property {name}"));
    }

    fn has(&self, name: &str) -> bool {
        self.0
            .model
            .borrow()
            .get("properties")
            .and_then(|p| p.get(name))
            .is_some()
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .0
            .model
            .borrow()
            .get("properties")
            .and_then(Value::as_object)
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn install_props(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<Props>("Props");
    engine.register_indexer_get(|p: &mut Props, name: &str| p.get(name));
    engine.register_indexer_set(|p: &mut Props, name: &str, v: &str| p.set(name, v.to_owned()));
    engine.register_indexer_set(|p: &mut Props, name: &str, v: i64| p.set(name, v.to_string()));
    engine.register_indexer_set(|p: &mut Props, name: &str, v: f64| {
        p.set(name, crate::format::py_float_repr_any(v))
    });
    engine.register_indexer_set(|p: &mut Props, name: &str, v: bool| {
        p.set(name, if v { "True" } else { "False" }.to_owned())
    });
    engine.register_fn("names", |p: &mut Props| -> rhai::Array {
        p.names().into_iter().map(Into::into).collect()
    });
    let mut names: Vec<String> = STANDARD_PROPERTIES
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for n in Props(Rc::clone(inner)).names() {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    for name in names
        .into_iter()
        .filter(|n| is_identifier(n) && n != "names")
    {
        let (g, a, b, c, d) = (name.clone(), name.clone(), name.clone(), name.clone(), name);
        engine.register_get(g.clone(), move |p: &mut Props| p.get(&g));
        engine.register_set(a.clone(), move |p: &mut Props, v: &str| {
            p.set(&a, v.to_owned())
        });
        engine.register_set(b.clone(), move |p: &mut Props, v: i64| {
            p.set(&b, v.to_string())
        });
        engine.register_set(c.clone(), move |p: &mut Props, v: f64| {
            p.set(&c, crate::format::py_float_repr_any(v))
        });
        engine.register_set(d.clone(), move |p: &mut Props, v: bool| {
            p.set(&d, if v { "True" } else { "False" }.to_owned())
        });
    }
}

// -- material, appearance, log ------------------------------------------------------------

fn install_material(engine: &mut Engine, inner: &Shared) {
    let (a, b, c, d) = (
        Rc::clone(inner),
        Rc::clone(inner),
        Rc::clone(inner),
        Rc::clone(inner),
    );
    engine.register_fn("material", move || -> String {
        a.model
            .borrow()
            .get("material")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    });
    engine.register_fn("material", move |name: &str| -> Result<String, Fail> {
        if b.has_material {
            let Some(density) = materials::density_of(name) else {
                return Err(fail(format!("there is no material called {}", quote(name))));
            };
            let mut model = b.model.borrow_mut();
            if model
                .get("material")
                .and_then(Value::as_str)
                .unwrap_or("Generic")
                != name
            {
                model.insert("material".to_owned(), json!(name));
                model.insert("density".to_owned(), json!(density));
                b.changes.borrow_mut().push("material".to_owned());
            }
        }
        Ok(b.model
            .borrow()
            .get("material")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned())
    });
    engine.register_fn("appearance", move || -> String {
        c.model
            .borrow()
            .get("appearance")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    });
    engine.register_fn("appearance", move |name: &str| -> Result<String, Fail> {
        if d.has_material {
            if !name.is_empty() && !materials::is_appearance(name) {
                return Err(fail(format!(
                    "there is no appearance called {}",
                    quote(name)
                )));
            }
            let mut model = d.model.borrow_mut();
            if model
                .get("appearance")
                .and_then(Value::as_str)
                .unwrap_or("")
                != name
            {
                model.insert("appearance".to_owned(), json!(name));
                d.changes.borrow_mut().push("appearance".to_owned());
            }
        }
        Ok(d.model
            .borrow()
            .get("appearance")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned())
    });
}

pub(crate) fn install_log(engine: &mut Engine, log: &Rc<RefCell<Vec<String>>>) {
    macro_rules! log_with {
        ($($arg:ident),+) => {{
            let sink = Rc::clone(log);
            engine.register_fn("log", move |$($arg: Dynamic),+| {
                let parts: Vec<String> = vec![$(pystr::text(&$arg)),+];
                sink.borrow_mut().push(parts.join(" "));
            });
        }};
    }
    log_with!(a);
    log_with!(a, b);
    // Rhai has a `log` of its own for a float or two (the logarithm); a rule's `log` writes to
    // the log, whatever it is given, and the logarithm is `ln` and `log10`
    {
        let one = Rc::clone(log);
        engine.register_fn("log", move |a: f64| {
            one.borrow_mut().push(pystr::text(&Dynamic::from(a)));
        });
        let two = Rc::clone(log);
        engine.register_fn("log", move |a: f64, b: f64| {
            two.borrow_mut().push(format!(
                "{} {}",
                pystr::text(&Dynamic::from(a)),
                pystr::text(&Dynamic::from(b))
            ));
        });
    }
    log_with!(a, b, c);
    log_with!(a, b, c, d);
    log_with!(a, b, c, d, e);
    log_with!(a, b, c, d, e, f);
    log_with!(a, b, c, d, e, f, g);
    log_with!(a, b, c, d, e, f, g, h);
    log_with!(a, b, c, d, e, f, g, h, i);
    log_with!(a, b, c, d, e, f, g, h, i, j);
    log_with!(a, b, c, d, e, f, g, h, i, j, k);
    log_with!(a, b, c, d, e, f, g, h, i, j, k, l);
    {
        let none = Rc::clone(log);
        engine.register_fn("log", move || none.borrow_mut().push(String::new()));
    }
}

// -- components ---------------------------------------------------------------------------

#[derive(Clone)]
struct Components(Shared);

#[derive(Clone)]
struct Comp {
    inner: Shared,
    index: usize,
}

fn number(d: &Dynamic) -> Result<f64, Fail> {
    if let Ok(f) = d.as_float() {
        Ok(f)
    } else if let Ok(i) = d.as_int() {
        Ok(i as f64)
    } else {
        Err(fail(format!(
            "a number was expected, not {}",
            d.type_name()
        )))
    }
}

impl Components {
    fn all(&self) -> Vec<Occurrence> {
        self.0
            .assembly
            .borrow()
            .as_ref()
            .map(|a| a.occurrences.clone())
            .unwrap_or_default()
    }

    fn names(&self) -> Vec<String> {
        self.all().iter().map(|o| o.name.clone()).collect()
    }

    fn find(&self, name: &str) -> Result<Comp, Fail> {
        let all = self.all();
        let index = all
            .iter()
            .position(|o| o.name == name)
            .or_else(|| all.iter().position(|o| label_of(o) == name));
        index
            .map(|index| Comp {
                inner: Rc::clone(&self.0),
                index,
            })
            .ok_or_else(|| {
                let names: Vec<String> = all.iter().take(12).map(|o| o.name.clone()).collect();
                fail(format!(
                    "there is no component called {}.  There are: {}",
                    quote(name),
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ))
            })
    }
}

impl Comp {
    fn read<R>(&self, f: impl FnOnce(&Occurrence) -> R) -> R {
        f(&self
            .inner
            .assembly
            .borrow()
            .as_ref()
            .expect("an assembly")
            .occurrences[self.index])
    }

    fn write<R>(&self, f: impl FnOnce(&mut Occurrence) -> R) -> R {
        self.inner.components_dirty.set(true);
        f(&mut self
            .inner
            .assembly
            .borrow_mut()
            .as_mut()
            .expect("an assembly")
            .occurrences[self.index])
    }

    fn mark(&self, what: &str) {
        let name = self.read(|o| o.name.clone());
        self.inner
            .changes
            .borrow_mut()
            .push(format!("{name} {what}"));
    }

    /// Set a flag, and say so if it was not what it already was. Grounding a component notes
    /// where it stands, as the old program did: the first time only, and un-grounding one that
    /// had no note says it belongs at the origin.
    fn flag(&self, which: &str, value: bool) {
        let was = self.read(|o| match which {
            "suppressed" => o.suppressed,
            "visible" => o.visible,
            _ => o.grounded,
        });
        if was == value {
            return;
        }
        self.write(|o| match which {
            "suppressed" => o.suppressed = value,
            "visible" => o.visible = value,
            _ => {
                if value && o.grounded_placement.is_none() {
                    o.grounded_placement = Some(o.placement.clone());
                } else if !value && o.grounded_placement.is_none() {
                    o.grounded_placement = Some(Placement::default());
                }
                o.grounded = value;
            }
        });
        self.mark(which);
    }

    fn place(&self, position: [f64; 3], rotation: Option<[f64; 3]>) {
        self.write(|o| {
            o.placement.position = position;
            if let Some(r) = rotation {
                o.placement.rotation = r;
            }
        });
        self.mark("placement");
    }
}

/// The rotation vector of turning about X, then Y, then Z, in degrees: `Rz * Ry * Rx`.
fn euler(rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    let (a, b, c) = (rx.to_radians(), ry.to_radians(), rz.to_radians());
    let x = [
        [1.0, 0.0, 0.0],
        [0.0, a.cos(), -a.sin()],
        [0.0, a.sin(), a.cos()],
    ];
    let y = [
        [b.cos(), 0.0, b.sin()],
        [0.0, 1.0, 0.0],
        [-b.sin(), 0.0, b.cos()],
    ];
    let z = [
        [c.cos(), -c.sin(), 0.0],
        [c.sin(), c.cos(), 0.0],
        [0.0, 0.0, 1.0],
    ];
    let mul = |p: &[[f64; 3]; 3], q: &[[f64; 3]; 3]| {
        let mut out = [[0.0; 3]; 3];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| p[i][k] * q[k][j]).sum();
            }
        }
        out
    };
    rotation_vector(&mul(&mul(&z, &y), &x))
}

fn install_components(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<Comp>("Component");
    engine.register_get("name", |c: &mut Comp| c.read(|o| o.name.clone()));
    engine.register_get("label", |c: &mut Comp| c.read(label_of));
    engine.register_get("path", |c: &mut Comp| c.read(|o| o.reference.path.clone()));
    engine.register_get("position", |c: &mut Comp| -> rhai::Array {
        c.read(|o| {
            o.placement
                .position
                .iter()
                .map(|v| Dynamic::from(*v))
                .collect()
        })
    });
    for which in ["suppressed", "visible", "grounded"] {
        engine.register_get(which, move |c: &mut Comp| {
            c.read(|o| match which {
                "suppressed" => o.suppressed,
                "visible" => o.visible,
                _ => o.grounded,
            })
        });
        engine.register_set(which, move |c: &mut Comp, v: bool| c.flag(which, v));
    }
    engine.register_fn(
        "move",
        |c: &mut Comp, x: Dynamic, y: Dynamic, z: Dynamic| -> Result<(), Fail> {
            let p = c.read(|o| o.placement.position);
            c.place(
                [p[0] + number(&x)?, p[1] + number(&y)?, p[2] + number(&z)?],
                None,
            );
            Ok(())
        },
    );
    engine.register_fn(
        "place",
        |c: &mut Comp, x: Dynamic, y: Dynamic, z: Dynamic| -> Result<(), Fail> {
            c.place([number(&x)?, number(&y)?, number(&z)?], None);
            Ok(())
        },
    );
    engine.register_fn(
        "place",
        |c: &mut Comp,
         x: Dynamic,
         y: Dynamic,
         z: Dynamic,
         rx: Dynamic,
         ry: Dynamic,
         rz: Dynamic|
         -> Result<(), Fail> {
            let r = euler(number(&rx)?, number(&ry)?, number(&rz)?);
            c.place([number(&x)?, number(&y)?, number(&z)?], Some(r));
            Ok(())
        },
    );

    engine.register_type_with_name::<Components>("Components");
    engine.register_indexer_get(|c: &mut Components, name: &str| c.find(name));
    engine.register_fn("contains", |c: &mut Components, name: &str| {
        c.find(name).is_ok()
    });
    engine.register_fn("len", |c: &mut Components| c.all().len() as i64);
    engine.register_fn("names", |c: &mut Components| -> rhai::Array {
        c.names().into_iter().map(Into::into).collect()
    });
    engine.register_fn("all", |c: &mut Components| -> rhai::Array {
        (0..c.all().len())
            .map(|index| {
                Dynamic::from(Comp {
                    inner: Rc::clone(&c.0),
                    index,
                })
            })
            .collect()
    });
    engine.register_fn("like", |c: &mut Components, text: &str| -> rhai::Array {
        let low = text.to_lowercase();
        c.all()
            .iter()
            .enumerate()
            .filter(|(_, o)| o.name.to_lowercase().contains(&low))
            .map(|(index, _)| {
                Dynamic::from(Comp {
                    inner: Rc::clone(&c.0),
                    index,
                })
            })
            .collect()
    });
    let _ = inner;
}

// -- forms --------------------------------------------------------------------------------

#[derive(Clone)]
struct Control {
    kind: &'static str,
    param: String,
    label: String,
    low: f64,
    high: f64,
    step: f64,
    options: Vec<String>,
}

impl Control {
    fn to_json(&self, current: Value) -> Value {
        match self.kind {
            "slider" => json!({"kind": "slider", "param": self.param, "label": self.label,
                               "low": self.low, "high": self.high, "step": self.step, "value": current}),
            "choice" => json!({"kind": "choice", "param": self.param, "label": self.label,
                               "options": self.options, "value": current}),
            "number" => {
                json!({"kind": "number", "param": self.param, "label": self.label, "value": current})
            }
            _ => json!({"kind": "note", "label": self.label}),
        }
    }
}

fn controls_of(items: &[Dynamic]) -> Result<Vec<Control>, Fail> {
    items
        .iter()
        .map(|d| {
            d.clone()
                .try_cast::<Control>()
                .ok_or_else(|| fail("a form is made of slider, number, choice and note"))
        })
        .collect()
}

impl Inner {
    fn current(&self, param: &str) -> Value {
        if param == "material" {
            return self
                .model
                .borrow()
                .get("material")
                .cloned()
                .unwrap_or(Value::Null);
        }
        self.table
            .borrow()
            .get(param)
            .map_or(Value::Null, |p| json!(p.value))
    }

    /// Ask a form. Without answers nobody is there; with them the form is "accepted" and the
    /// controls take the values given (a slider within its range and on its step, a choice
    /// from its list).
    fn ask(self: &Rc<Self>, title: &str, controls: &[Control]) -> Result<bool, Fail> {
        let shown: Vec<Value> = controls
            .iter()
            .map(|c| c.to_json(self.current(&c.param)))
            .collect();
        self.forms
            .borrow_mut()
            .asked
            .push(json!({"title": title, "controls": shown}));
        let answers = match &self.forms.borrow().mode {
            FormMode::Answers(a) => a.clone(),
            FormMode::Automatic => {
                self.log.borrow_mut().push(format!(
                    "(form {} not shown: it ran by itself)",
                    pystr::quoted(title)
                ));
                return Ok(false);
            }
            FormMode::Headless => {
                self.log.borrow_mut().push(format!(
                    "(form {} not shown: no interface)",
                    pystr::quoted(title)
                ));
                return Ok(false);
            }
        };
        let params = Params(Rc::clone(self));
        for c in controls.iter().filter(|c| c.kind != "note") {
            let Some(v) = answers.get(&c.param) else {
                continue;
            };
            match c.kind {
                "slider" => {
                    let x = v.as_f64().ok_or_else(|| {
                        fail(format!("the answer for {} is a number", quote(&c.param)))
                    })?;
                    if x < c.low || x > c.high {
                        return Err(fail(format!(
                            "{} is {}, outside {} to {}",
                            quote(&c.param),
                            expression_of(x),
                            expression_of(c.low),
                            expression_of(c.high)
                        )));
                    }
                    let steps = (x - c.low) / c.step;
                    if c.step > 0.0 && (steps - steps.round()).abs() > 1e-9 {
                        return Err(fail(format!(
                            "{} is {}, which is not a step of {} from {}",
                            quote(&c.param),
                            expression_of(x),
                            expression_of(c.step),
                            expression_of(c.low)
                        )));
                    }
                    // the window puts a slider on `low + ticks * step`
                    let snapped = c.low + steps.round_ties_even() * c.step;
                    params.set(
                        &c.param,
                        expression_of(if c.step > 0.0 { snapped } else { x }),
                    )?;
                }
                "number" => {
                    let x = v.as_f64().ok_or_else(|| {
                        fail(format!("the answer for {} is a number", quote(&c.param)))
                    })?;
                    params.set(&c.param, expression_of(x))?;
                }
                _ => {
                    let choice = v
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| v.as_f64().map(expression_of))
                        .ok_or_else(|| {
                            fail(format!(
                                "the answer for {} is one of the options",
                                quote(&c.param)
                            ))
                        })?;
                    if !c.options.contains(&choice) {
                        return Err(fail(format!(
                            "{} is {}, which is not one of {}",
                            quote(&c.param),
                            quote(&choice),
                            c.options.join(", ")
                        )));
                    }
                    if c.param == "material" {
                        self.set_material(&choice)?;
                    } else {
                        // a choice that is not a material is a number, as the window reads it
                        let n = parse_number(&choice).ok_or_else(|| {
                            fail(format!("the options of {} are numbers", quote(&c.param)))
                        })?;
                        params.set(&c.param, expression_of(n))?;
                    }
                }
            }
            self.forms.borrow_mut().used.push(c.param.clone());
        }
        Ok(true)
    }

    fn set_material(&self, name: &str) -> Result<(), Fail> {
        if !self.has_material {
            return Ok(());
        }
        let Some(density) = materials::density_of(name) else {
            return Err(fail(format!("there is no material called {}", quote(name))));
        };
        let mut model = self.model.borrow_mut();
        if model
            .get("material")
            .and_then(Value::as_str)
            .unwrap_or("Generic")
            != name
        {
            model.insert("material".to_owned(), json!(name));
            model.insert("density".to_owned(), json!(density));
            self.changes.borrow_mut().push("material".to_owned());
        }
        Ok(())
    }
}

fn install_forms(engine: &mut Engine, inner: &Shared) {
    engine.register_type_with_name::<Control>("Control");
    let slider = |param: &str,
                  low: &Dynamic,
                  high: &Dynamic,
                  step: f64,
                  label: &str|
     -> Result<Control, Fail> {
        Ok(Control {
            kind: "slider",
            param: param.to_owned(),
            label: if label.is_empty() {
                param.to_owned()
            } else {
                label.to_owned()
            },
            low: number(low)?,
            high: number(high)?,
            step,
            options: vec![],
        })
    };
    engine.register_fn("slider", move |p: &str, lo: Dynamic, hi: Dynamic| {
        slider(p, &lo, &hi, 1.0, "")
    });
    engine.register_fn(
        "slider",
        move |p: &str, lo: Dynamic, hi: Dynamic, step: Dynamic| {
            slider(p, &lo, &hi, number(&step)?, "")
        },
    );
    engine.register_fn(
        "slider",
        move |p: &str, lo: Dynamic, hi: Dynamic, step: Dynamic, label: &str| {
            slider(p, &lo, &hi, number(&step)?, label)
        },
    );
    let plain = |kind: &'static str, param: &str, label: &str, options: Vec<String>| Control {
        kind,
        param: param.to_owned(),
        label: if label.is_empty() {
            param.to_owned()
        } else {
            label.to_owned()
        },
        low: 0.0,
        high: 100.0,
        step: 1.0,
        options,
    };
    engine.register_fn("number", move |p: &str| plain("number", p, "", vec![]));
    engine.register_fn("number", move |p: &str, label: &str| {
        plain("number", p, label, vec![])
    });
    engine.register_fn("choice", move |p: &str, options: rhai::Array| {
        plain("choice", p, "", options.iter().map(pystr::text).collect())
    });
    engine.register_fn(
        "choice",
        move |p: &str, options: rhai::Array, label: &str| {
            plain(
                "choice",
                p,
                label,
                options.iter().map(pystr::text).collect(),
            )
        },
    );
    engine.register_fn("note", |text: &str| Control {
        kind: "note",
        param: String::new(),
        label: text.to_owned(),
        low: 0.0,
        high: 0.0,
        step: 0.0,
        options: vec![],
    });

    let i = Rc::clone(inner);
    engine.register_fn(
        "form",
        move |title: &str, controls: rhai::Array| -> Result<bool, Fail> {
            i.ask(title, &controls_of(&controls)?)
        },
    );
    macro_rules! form_with {
        ($($c:ident),+) => {{
            let i = Rc::clone(inner);
            engine.register_fn("form", move |title: &str, $($c: Control),+| -> Result<bool, Fail> {
                i.ask(title, &[$($c),+])
            });
        }};
    }
    form_with!(a);
    form_with!(a, b);
    form_with!(a, b, c);
    form_with!(a, b, c, d);
    form_with!(a, b, c, d, e);
    form_with!(a, b, c, d, e, f);
    form_with!(a, b, c, d, e, f, g);
    form_with!(a, b, c, d, e, f, g, h);
}

// -- calling commands ---------------------------------------------------------------------

/// How a script reaches the commands: the session (moved into the script's keeping for the
/// run) and the registry, and which document the script belongs to.
#[derive(Clone)]
pub(crate) struct Bridge {
    pub session: Rc<RefCell<Session>>,
    pub registry: Rc<CommandRegistry>,
    pub doc_id: String,
}

impl Bridge {
    /// What the script has done so far goes into the document before a command looks at it.
    fn flush(&self, inner: &Inner) -> Result<(), Fail> {
        let mut model = inner.model.borrow().clone();
        if inner.components_dirty.get()
            && let Some(a) = inner.assembly.borrow().as_ref()
        {
            a.write_into(&mut model);
        }
        let mut s = self.session.borrow_mut();
        let doc = s
            .document_mut(Some(&self.doc_id))
            .map_err(|e| fail(e.to_string()))?;
        doc.model = model;
        if inner.table_dirty.get() {
            doc.set_parameters(&inner.table.borrow());
        }
        Ok(())
    }

    /// And what a command did is read back in.
    fn reload(&self, inner: &Inner) {
        let s = self.session.borrow();
        if let Ok((_, e)) = s.entry(Some(&self.doc_id)) {
            *inner.model.borrow_mut() = e.doc.model.clone();
            *inner.table.borrow_mut() = e.doc.parameters();
            if inner.assembly.borrow().is_some() {
                *inner.assembly.borrow_mut() = Some(Assembly::from_model(&e.doc.model));
            }
        }
    }
}

/// Why a script may not call a command, if it may not.
fn forbidden(
    name: &str,
    kind: CommandKind,
    destructive: bool,
    writes_files: bool,
) -> Option<&'static str> {
    if ["rule.", "script.", "document.", "session."]
        .iter()
        .any(|p| name.starts_with(p))
    {
        Some(
            "rules, scripts, and opening, saving and closing documents are for the person or the agent, not for a script",
        )
    } else if kind == CommandKind::Session {
        Some("it works on the session and not on the document")
    } else if destructive {
        Some("it takes something away that cannot be got back")
    } else if writes_files {
        Some("a script writes no files")
    } else {
        None
    }
}

fn install_call(engine: &mut Engine, inner: &Shared, bridge: &Bridge) {
    let run = {
        let (inner, bridge) = (Rc::clone(inner), bridge.clone());
        move |name: &str, args: Value| -> Result<Dynamic, Fail> {
            let mut args = match args {
                Value::Object(o) => o,
                Value::Null => Map::new(),
                _ => return Err(fail("the arguments of a command are a map")),
            };
            let Some(spec) = bridge.registry.spec(name) else {
                return Err(fail(format!("there is no command {}", quote(name))));
            };
            if let Some(why) = forbidden(name, spec.kind, spec.destructive, spec.writes_files) {
                return Err(fail(format!("a script cannot call {}: {why}", quote(name))));
            }
            // a command a script calls is about the document the script belongs to
            if spec.input_schema["properties"].get("doc").is_some() && !args.contains_key("doc") {
                args.insert("doc".to_owned(), json!(bridge.doc_id));
            }
            bridge.flush(&inner)?;
            let result =
                bridge
                    .registry
                    .run(&mut bridge.session.borrow_mut(), name, Value::Object(args));
            bridge.reload(&inner);
            match result {
                Ok(out) => {
                    for w in out.warnings {
                        inner.log.borrow_mut().push(format!("({name}: {w})"));
                    }
                    Ok(crate::convert::from_json(&out.value))
                }
                Err(e) => {
                    let j = e.to_json();
                    let hint = j["hint"]
                        .as_str()
                        .map(|h| format!(" {h}"))
                        .unwrap_or_default();
                    Err(fail(format!(
                        "{name} failed ({}): {}{hint}",
                        j["code"].as_str().unwrap_or("error"),
                        j["message"].as_str().unwrap_or("")
                    )))
                }
            }
        }
    };
    let (a, b) = (run.clone(), run);
    engine.register_fn("cmd", move |name: &str, args: rhai::Map| {
        a(name, crate::convert::to_json(&Dynamic::from_map(args)))
    });
    engine.register_fn("cmd", move |name: &str| b(name, Value::Null));
}

/// Everything a rule on a part is given.
pub(crate) fn install(
    engine: &mut Engine,
    scope: &mut Scope,
    inner: &Shared,
    units: &str,
    bridge: Option<&Bridge>,
) {
    if let Some(b) = bridge {
        install_call(engine, inner, b);
    }
    install_params(engine, inner);
    install_dims(engine, inner);
    install_features(engine, inner);
    install_props(engine, inner);
    install_material(engine, inner);
    install_components(engine, inner);
    install_forms(engine, inner);
    install_log(engine, &inner.log);
    scope.push("params", Params(Rc::clone(inner)));
    scope.push(
        "dims",
        Dims {
            inner: Rc::clone(inner),
            scope: None,
        },
    );
    scope.push("sketches", Sketches(Rc::clone(inner)));
    scope.push("features", Features(Rc::clone(inner)));
    scope.push("props", Props(Rc::clone(inner)));
    scope.push("components", Components(Rc::clone(inner)));
    scope.push_constant("units", units.to_owned());
}
