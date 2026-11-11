#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The old program's stair railing, written again in Rhai (`examples/railing/*.rhai`), builds
//! what the old program's own scripts built: for eighteen sizes, the same bodies (volume, area,
//! centre, box, and the number of solids, faces and edges), and its rule writes the same words.
//! The old program's run is `oracle/stair.json` (`oracle/export_stair.py`), with its code allowed
//! to run.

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

pub struct Bench {
    pub registry: Rc<CommandRegistry>,
    pub session: Session,
}

pub fn bench(dir: &std::path::Path) -> Bench {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    register(&mut r);
    let registry = Rc::new(r);
    let mut session = Session::new();
    session.project_dir = Some(dir.to_path_buf());
    session.attach_registry(Rc::clone(&registry));
    state(&mut session).trust = Trust::load(None);
    Bench { registry, session }
}

impl Bench {
    pub fn run(&mut self, name: &str, args: Value) -> CommandResult {
        self.registry.run(&mut self.session, name, args)
    }

    pub fn ok(&mut self, name: &str, args: Value) -> sf_core::command::Output {
        self.run(name, args)
            .unwrap_or_else(|e| panic!("{name}: {}", e.to_json()))
    }
}

/// The stair railing as the example ships it.
pub fn make(b: &mut Bench) -> String {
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

fn fixture() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/stair.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn close(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= abs.max(rel * a.abs().max(b.abs()))
}

#[test]
fn the_stair_railing_written_again_in_rhai_builds_what_the_old_scripts_built() {
    let dir = std::env::temp_dir().join(format!("sf-script-stair-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut b = bench(&dir);
    let id = make(&mut b);
    let mut wrong = Vec::new();
    let mut now = serde_json::Map::new();
    for c in fixture() {
        let size = &c["params"];
        // only what changes from the size before is set (each is a rebuild)
        for (name, value) in size.as_object().unwrap() {
            if now.get(name) != Some(value) {
                b.ok("param.set", json!({"name": name, "expression": value}));
                now.insert(name.clone(), value.clone());
            }
        }
        let measured = b.ok("part.measure", json!({"doc": id}));
        let errors = b.ok("part.rebuild", json!({"doc": id}));
        assert_eq!(errors.value["errors"], json!([]), "{size}");
        let got = measured.value["bodies"].as_array().unwrap();
        let want = c["facts"]["bodies"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{size}: bodies");
        for w in want {
            let name = w["name"].as_str().unwrap();
            let Some(g) = got.iter().find(|g| g["name"] == w["name"]) else {
                wrong.push(format!("{size}: no body {name}"));
                continue;
            };
            let f = |v: &Value| v.as_f64().unwrap();
            if !close(f(&g["volume"]), f(&w["volume"]), 1e-6, 1e-6) {
                wrong.push(format!(
                    "{size} {name}: volume {} against {}",
                    g["volume"], w["volume"]
                ));
            }
            if !close(f(&g["area"]), f(&w["area"]), 1e-6, 1e-6) {
                wrong.push(format!(
                    "{size} {name}: area {} against {}",
                    g["area"], w["area"]
                ));
            }
            for k in 0..3 {
                if !close(f(&g["centre_of_mass"][k]), f(&w["centre"][k]), 1e-6, 1e-4) {
                    wrong.push(format!(
                        "{size} {name}: centre {} against {}",
                        g["centre_of_mass"], w["centre"]
                    ));
                    break;
                }
            }
            if g["faces"] != w["faces"] || g["edges"] != w["edges"] {
                wrong.push(format!(
                    "{size} {name}: faces {} edges {} against {} {}",
                    g["faces"], g["edges"], w["faces"], w["edges"]
                ));
            }
            if g["solids"] != w["solids"] {
                wrong.push(format!(
                    "{size} {name}: solids {} against {}",
                    g["solids"], w["solids"]
                ));
            }
            for k in 0..3 {
                if !close(f(&g["bbox"]["min"][k]), f(&w["bbox_min"][k]), 1e-9, 1e-4)
                    || !close(f(&g["bbox"]["max"][k]), f(&w["bbox_max"][k]), 1e-9, 1e-4)
                {
                    wrong.push(format!(
                        "{size} {name}: box {} {} against {} {}",
                        g["bbox"]["min"], g["bbox"]["max"], w["bbox_min"], w["bbox_max"]
                    ));
                    break;
                }
            }
        }
        // the rule that keeps it comfortable writes the same words
        let ran = b.ok(
            "rule.run",
            json!({"doc": id, "rule": "Keep it comfortable"}),
        );
        let r = &ran.value["results"][0];
        if r["output"] != c["rule"]["output"] {
            wrong.push(format!(
                "{size}: the rule logged {} against {}",
                r["output"], c["rule"]["output"]
            ));
        }
        let description =
            b.session.entry(Some(&id)).unwrap().1.doc.model["properties"]["Description"].clone();
        if description != c["rule"]["description"] {
            wrong.push(format!(
                "{size}: the description is {description} against {}",
                c["rule"]["description"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
