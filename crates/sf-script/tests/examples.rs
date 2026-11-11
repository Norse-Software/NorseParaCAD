#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The example documents that ship (`examples/`): a stair railing that is almost all code, and
//! a bracket that keeps its proportions. They are made from the scripts beside them
//! (`SF_WRITE_EXAMPLES=1 cargo test -p sf-script --test examples` makes them again), and these
//! tests keep the files and the scripts from drifting apart and the examples from not working.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, CommandResult, register_core};
use sf_core::session::Session;
use sf_script::{Trust, register, state};

const STAIR: &str = include_str!("../../../examples/railing/stair.rhai");
const RAILING: &str = include_str!("../../../examples/railing/railing.rhai");
const SIZE: &str = include_str!("../../../examples/railing/size.rhai");
const COMFORTABLE: &str = include_str!("../../../examples/railing/comfortable.rhai");
const BRACKET: &str = include_str!("../../../examples/bracket/bracket.rhai");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

struct Bench {
    registry: Rc<CommandRegistry>,
    session: Session,
}

fn bench(project: PathBuf) -> Bench {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    register(&mut r);
    let registry = Rc::new(r);
    let mut session = Session::new();
    session.project_dir = Some(project);
    session.attach_registry(Rc::clone(&registry));
    state(&mut session).trust = Trust::load(None);
    Bench { registry, session }
}

impl Bench {
    fn run(&mut self, name: &str, args: Value) -> CommandResult {
        self.registry.run(&mut self.session, name, args)
    }

    fn ok(&mut self, name: &str, args: Value) -> sf_core::command::Output {
        self.run(name, args)
            .unwrap_or_else(|e| panic!("{name}: {}", e.to_json()))
    }
}

fn make_stair(b: &mut Bench) -> String {
    let id = b.ok("part.new", json!({"title": "Stair Railing"})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (name, value, comment) in [
        ("steps", 12, "how many treads"),
        ("rise", 175, "height of one step"),
        ("going", 250, "depth of one step, nosing to nosing"),
        ("width", 900, "clear width of the stair"),
        ("tread", 40, "tread thickness"),
        ("rail_height", 900, "handrail height above the nosing line"),
        ("baluster_gap", 100, "most space allowed between balusters"),
        ("sides", 1, "railing on one side or both"),
    ] {
        b.ok(
            "param.set",
            json!({"name": name, "expression": value, "comment": comment}),
        );
    }
    b.ok(
        "feature.add_code",
        json!({"name": "Stair", "source": STAIR, "body_name": "Stair"}),
    );
    b.ok(
        "feature.add_code",
        json!({"name": "Railing", "source": RAILING, "body_name": "Railing"}),
    );
    b.ok(
        "rule.add",
        json!({"name": "Size", "source": SIZE, "button": true}),
    );
    b.ok("rule.add", json!({"name": "Keep it comfortable", "source": COMFORTABLE, "watch": ["rise", "going", "steps"]}));
    id
}

fn make_bracket(b: &mut Bench) -> String {
    let id = b.ok("part.new", json!({"title": "Bracket"})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    b.ok(
        "param.set",
        json!({"name": "length", "expression": 120, "comment": "how far it reaches"}),
    );
    b.ok(
        "param.set",
        json!({"name": "thickness", "expression": 6, "comment": "plate thickness"}),
    );
    b.ok("param.set", json!({"name": "height", "expression": "length * 0.6", "comment": "kept in proportion by the rule"}));
    b.ok("param.set", json!({"name": "hole", "expression": "thickness * 1.5", "comment": "kept in proportion by the rule"}));
    b.ok(
        "feature.add_primitive",
        json!({"name": "Plate", "a": "length", "b": 40, "c": "thickness"}),
    );
    b.ok(
        "feature.add_primitive",
        json!({"name": "Gusset", "a": "thickness", "b": 40, "c": "height"}),
    );
    b.ok(
        "rule.add",
        json!({"name": "Bracket", "source": BRACKET, "button": true}),
    );
    id
}

#[test]
fn make_the_examples_again_when_asked_to() {
    if std::env::var_os("SF_WRITE_EXAMPLES").is_none() {
        return;
    }
    let mut b = bench(root());
    let id = make_stair(&mut b);
    b.ok(
        "document.save",
        json!({"doc": id, "path": "examples/railing/Stair Railing", "overwrite": true}),
    );
    let id = make_bracket(&mut b);
    b.ok(
        "document.save",
        json!({"doc": id, "path": "examples/bracket/Bracket", "overwrite": true}),
    );
}

/// A saved example: its model.
fn model_of(path: &str) -> serde_json::Map<String, Value> {
    sf_io::sforge::read(&root().join(path), None).unwrap().model
}

#[test]
fn the_shipped_examples_are_made_from_the_scripts_beside_them() {
    let stair = model_of("examples/railing/Stair Railing.sforge");
    let features = stair["features"].as_array().unwrap();
    assert_eq!(features[0]["source"], STAIR);
    assert_eq!(features[1]["source"], RAILING);
    assert!(
        features
            .iter()
            .all(|f| f["type"] == "code" && f["language"] == "rhai")
    );
    let rules = stair["rules"].as_array().unwrap();
    assert_eq!(rules[0]["source"], SIZE);
    assert_eq!(rules[0]["button"], true);
    assert_eq!(rules[1]["source"], COMFORTABLE);
    assert_eq!(rules[1]["watch"], json!(["rise", "going", "steps"]));
    assert!(rules.iter().all(|r| r["language"] == "rhai"));
    let bracket = model_of("examples/bracket/Bracket.sforge");
    assert_eq!(bracket["rules"][0]["source"], BRACKET);
}

#[test]
fn the_examples_open_and_work_once_they_are_allowed() {
    let mut b = bench(root());
    state(&mut b.session).trust.allow_all = true;
    let opened = b.ok(
        "document.open",
        json!({"path": "examples/railing/Stair Railing.sforge"}),
    );
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    let r = b.ok("part.rebuild", json!({"doc": id}));
    assert_eq!(r.value["errors"], json!([]));
    let m = b.ok("part.measure", json!({"doc": id}));
    let names: Vec<&str> = m.value["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Stair", "Railing"]);
    // the stair is twelve rises high, and the rule that keeps it comfortable follows the sizes
    let top = m.value["bodies"][0]["bbox"]["max"][2].as_f64().unwrap();
    assert!(
        top > 12.0 * 175.0 - 1.0 && top < 12.0 * 175.0 + 300.0,
        "{top}"
    );
    let out = b.ok(
        "param.set",
        json!({"doc": id, "name": "rise", "expression": 150}),
    );
    assert!(
        out.warnings.iter().any(|w| w.contains("stride is 550.0")),
        "{:?}",
        out.warnings
    );

    let opened = b.ok(
        "document.open",
        json!({"path": "examples/bracket/Bracket.sforge"}),
    );
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    let ran = b.ok(
        "rule.run",
        json!({"doc": id, "answers": {"length": 90, "thickness": 4, "material": "Steel, Mild"}}),
    );
    assert_eq!(ran.value["results"][0]["ok"], true, "{}", ran.value);
    assert_eq!(ran.value["results"][0]["output"], "90 x 54, 4 thick");
    // a short bracket has no use for its gusset
    let model = &b.session.entry(Some(&id)).unwrap().1.doc.model;
    assert_eq!(model["features"][1]["suppressed"], true);
    assert_eq!(model["properties"]["PartNumber"], "BR-90-4");
}
