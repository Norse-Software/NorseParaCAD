#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Code features: a solid built by a script in the part's own feature tree, rebuilt with the
//! parameters, in the part's undo steps, held back in a document that came from a file until
//! it is allowed, and refused when it is the old program's Python.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, CommandResult, Output, register_core};
use sf_core::session::Session;
use sf_script::{Limits, Trust, register, set_code_limits, state};

struct Bench {
    registry: Rc<CommandRegistry>,
    session: Session,
    dir: PathBuf,
}

fn bench(name: &str) -> Bench {
    let dir = std::env::temp_dir().join(format!("sf-script-code-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    register(&mut r);
    let registry = Rc::new(r);
    let mut session = Session::new();
    session.project_dir = Some(dir.clone());
    session.attach_registry(Rc::clone(&registry));
    state(&mut session).trust = Trust::load(None);
    set_code_limits(None);
    Bench {
        registry,
        session,
        dir,
    }
}

impl Bench {
    fn run(&mut self, name: &str, args: Value) -> CommandResult {
        self.registry.run(&mut self.session, name, args)
    }

    fn ok(&mut self, name: &str, args: Value) -> Output {
        self.run(name, args)
            .unwrap_or_else(|e| panic!("{name}: {}", e.to_json()))
    }

    fn volume(&mut self) -> f64 {
        let m = self.ok("part.measure", json!({}));
        m.value["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["volume"].as_f64().unwrap())
            .sum()
    }

    /// How many separate solids the part holds, in all its bodies.
    fn solids(&mut self) -> usize {
        self.ok("part.measure", json!({})).value["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["solids"].as_u64().unwrap() as usize)
            .sum()
    }

    fn bodies(&mut self) -> usize {
        self.ok("part.measure", json!({})).value["bodies"]
            .as_array()
            .unwrap()
            .len()
    }

    fn errors(&mut self) -> Vec<String> {
        let r = self.ok("part.rebuild", json!({}));
        r.value["errors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| e["message"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn a_code_feature_builds_a_solid_and_the_part_follows_the_parameters() {
    let mut b = bench("follows");
    b.ok("part.new", json!({"title": "Row"}));
    b.ok("param.set", json!({"name": "n", "expression": 4}));
    b.ok("param.set", json!({"name": "gap", "expression": 20}));
    let added = b.ok(
        "feature.add_code",
        json!({"name": "Posts", "source": "// a row of posts\nresult(cylinder(5, 30).repeat(params.n, params.gap));"}),
    );
    assert_eq!(added.value["type"], "code");
    assert!(added.warnings.is_empty(), "{:?}", added.warnings);
    assert!(near(b.volume(), 4.0 * std::f64::consts::PI * 25.0 * 30.0));
    assert_eq!(b.solids(), 4);
    // a parameter moves, and the row follows
    b.ok("param.set", json!({"name": "n", "expression": 7}));
    assert_eq!(b.solids(), 7);
    assert!(near(b.volume(), 7.0 * std::f64::consts::PI * 25.0 * 30.0));
    // one step: adding the feature
    b.session.undo().unwrap();
    assert_eq!(b.solids(), 4);
}

#[test]
fn the_solid_joins_cuts_or_stands_beside_what_is_there_as_the_feature_says() {
    let mut b = bench("operations");
    b.ok("part.new", json!({}));
    b.ok("feature.add_primitive", json!({"a": 40, "b": 40, "c": 10}));
    // new by default: a second body
    b.ok(
        "feature.add_code",
        json!({"source": "result(box(5, 5, 5).move(100, 0, 0));"}),
    );
    assert_eq!(b.bodies(), 2);
    b.ok("feature.add_code", json!({"name": "Hole", "source": "result(cylinder(5, 50).move(20, 20, -5));", "operation": "cut"}));
    assert!(near(
        b.volume(),
        40.0 * 40.0 * 10.0 - std::f64::consts::PI * 25.0 * 10.0 + 125.0
    ));
    b.ok(
        "feature.add_code",
        json!({"source": "result(box(10, 10, 10).move(35, 0, 0));", "operation": "join"}),
    );
    assert_eq!(b.bodies(), 2, "joined to the plate it touches");
    // the name of a body
    b.ok(
        "feature.add_code",
        json!({"source": "result(sphere(3).move(0, 100, 0));", "body_name": "Ball"}),
    );
    let m = b.ok("part.measure", json!({}));
    assert!(
        m.value["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == "Ball")
    );
}

#[test]
fn a_script_that_goes_wrong_is_a_feature_that_does_not_build_with_the_line_and_the_rest_builds() {
    let mut b = bench("errors");
    b.ok("part.new", json!({}));
    b.ok("param.set", json!({"name": "n", "expression": 3}));
    let bad = b.ok(
        "feature.add_code",
        json!({"name": "Bad", "source": "let a = 1;\nparams.n = 5;\nresult(box(1, 1, 1));"}),
    );
    assert!(
        bad.warnings.iter().any(|w| w.contains("does not build")),
        "{:?}",
        bad.warnings
    );
    let errors = b.errors();
    assert!(
        errors.iter().any(|e| e
            .contains("Bad: line 2: a code feature reads parameters; set 'n' from a rule instead")),
        "{errors:?}"
    );
    // the part still builds what follows
    b.ok("feature.add_primitive", json!({"a": 10, "b": 10, "c": 10}));
    assert!(near(b.volume(), 1000.0));
    // each way of failing says what it is
    for (source, said) in [
        ("result(box(1, 1, 1)", "line"),
        (
            "result(params.depth);",
            "there is no parameter called 'depth'",
        ),
        ("let a = 1;", "built nothing"),
        (
            "result(circle(0).extrude(1));",
            "a circle needs a positive radius",
        ),
        ("loop { }", "perations"),
    ] {
        b.ok(
            "feature.update",
            json!({"feature": "Bad", "set": {"source": source}}),
        );
        set_code_limits(Some(Limits {
            operations: 50_000,
            ..Limits::code_feature()
        }));
        let errors = b.errors();
        set_code_limits(None);
        assert!(
            errors.iter().any(|e| e.contains(said)),
            "{source}: {errors:?}"
        );
    }
}

#[test]
fn what_a_script_prints_goes_to_the_rebuild_log() {
    let mut b = bench("log");
    b.ok("part.new", json!({}));
    b.ok("feature.add_code", json!({"name": "Talk", "source": "print(\"hello\");\nlog(\"width\", 3);\nresult(box(1, 1, 1));"}));
    let r = b.ok("part.rebuild", json!({}));
    let log = r.value["log"].to_string();
    assert!(
        log.contains("Talk: hello") && log.contains("Talk: width 3"),
        "{log}"
    );
}

#[test]
fn a_code_feature_can_hand_back_what_it_made_in_body_and_a_rule_can_move_what_it_reads() {
    let mut b = bench("rule");
    b.ok("part.new", json!({}));
    b.ok("param.set", json!({"name": "n", "expression": 2}));
    b.ok(
        "feature.add_code",
        json!({"source": "let body = box(10, 10, 10).repeat(params.n, 30);"}),
    );
    assert_eq!(b.solids(), 2);
    b.ok(
        "rule.add",
        json!({"name": "Grow", "source": "params.n = params.n + 1.0;", "watch": ["gap"]}),
    );
    b.ok("param.set", json!({"name": "gap", "expression": 1}));
    // a new parameter is a change to watch, and the part follows what the rule set
    assert_eq!(b.solids(), 3);
    b.ok("param.set", json!({"name": "gap", "expression": 2}));
    assert_eq!(b.solids(), 4);
}

#[test]
fn old_code_in_python_is_kept_and_does_not_build_until_it_is_written_again() {
    let mut b = bench("python");
    b.ok("part.new", json!({}));
    let id = b.session.active().unwrap().to_owned();
    // a feature as the old program wrote it: no language
    let doc = b.session.document_mut(Some(&id)).unwrap();
    doc.model.insert(
        "features".to_owned(),
        json!([
            {"id": 1, "name": "Stair", "type": "code", "suppressed": false,
             "source": "result(box(10, 10, 10))\n", "operation": "new", "body_name": ""}
        ]),
    );
    let errors = b.errors();
    assert!(
        errors
            .iter()
            .any(|e| e.contains("code written in Python, which Norse ParaCAD does not run")),
        "{errors:?}"
    );
    let legacy = b.ok("script.legacy", json!({}));
    assert_eq!(legacy.value["python_code_features"][0]["name"], "Stair");
    assert_eq!(
        legacy.value["python_code_features"][0]["source"],
        "result(box(10, 10, 10))\n"
    );
    let status = b.ok("script.status", json!({}));
    assert_eq!(status.value["documents"][0]["python_code_features"], 1);
    // written again: it builds, and the rest of the feature is as it was
    b.ok(
        "feature.update",
        json!({"feature": "Stair", "set": {"source": "result(box(10, 10, 10));"}}),
    );
    assert!(near(b.volume(), 1000.0));
    let f = &b.session.entry(Some(&id)).unwrap().1.doc.model["features"][0];
    assert_eq!(f["language"], "rhai");
    assert_eq!(f["operation"], "new");
    assert_eq!(
        b.ok("script.legacy", json!({})).value["python_code_features"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    // the language cannot be asked to be anything else
    let e = b
        .run(
            "feature.add_code",
            json!({"source": "1", "language": "python"}),
        )
        .unwrap_err()
        .to_json();
    assert!(e["message"].as_str().unwrap().contains("rhai"), "{e}");
    let e = b
        .run(
            "feature.update",
            json!({"feature": "Stair", "set": {"language": "python"}}),
        )
        .unwrap_err()
        .to_json();
    assert!(e["message"].as_str().unwrap().contains("`rhai`"), "{e}");
}

#[test]
fn a_part_from_a_file_does_not_run_its_code_until_it_is_allowed() {
    let mut b = bench("trust");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_code",
        json!({"name": "Posts", "source": "result(box(10, 10, 10));"}),
    );
    let id = b.session.active().unwrap().to_owned();
    b.ok("document.save", json!({"doc": id, "path": "posts"}));
    b.session.close_document(&id);
    let opened = b.ok("document.open", json!({"path": "posts.sforge"}));
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    let errors = b.errors();
    assert!(
        errors
            .iter()
            .any(|e| e.contains("code does not run until this document is allowed")),
        "{errors:?}"
    );
    assert_eq!(
        b.run("script.allow", json!({})).unwrap_err().to_json()["code"],
        "needs_the_user"
    );
    // a person allows it: what was built under the old answer is built again
    state(&mut b.session).can_allow = true;
    b.ok("script.allow", json!({"doc": id}));
    assert!(b.errors().is_empty());
    assert!(near(b.volume(), 1000.0));
}

#[test]
fn an_allowed_assembly_allows_the_parts_it_places_and_a_server_that_runs_everything_runs_all() {
    let mut b = bench("assembly");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_code",
        json!({"source": "result(box(10, 10, 10));"}),
    );
    let part = b.session.active().unwrap().to_owned();
    b.ok("document.save", json!({"doc": part, "path": "post"}));
    let asm = b.ok("assembly.new", json!({})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    b.ok("assembly.place", json!({"doc": asm, "path": "post.sforge"}));
    b.ok("document.save", json!({"doc": asm, "path": "frame"}));
    b.session.close_document(&part);
    b.session.close_document(&asm);
    let asm = b.ok("document.open", json!({"path": "frame.sforge"})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let volume = |b: &mut Bench, asm: &str| {
        b.run("assembly.measure", json!({"doc": asm}))
            .map_or(0.0, |m| m.value["volume"].as_f64().unwrap_or(0.0))
    };
    assert!(volume(&mut b, &asm) < 1.0, "the part's code did not run");
    state(&mut b.session).can_allow = true;
    b.ok("script.allow", json!({"doc": asm}));
    let m = b.run("assembly.measure", json!({"doc": asm}));
    assert!(
        near(volume(&mut b, &asm), 1000.0),
        "the assembly was allowed and so was its part: {m:?}"
    );
    // everything, for a server started to run everything
    let mut c = bench("assembly-all");
    c.ok("part.new", json!({}));
    c.ok(
        "feature.add_code",
        json!({"source": "result(box(10, 10, 10));"}),
    );
    let p = c.session.active().unwrap().to_owned();
    c.ok("document.save", json!({"doc": p, "path": "p"}));
    c.session.close_document(&p);
    state(&mut c.session).trust.allow_all = true;
    c.ok("document.open", json!({"path": "p.sforge"}));
    assert!(near(c.volume(), 1000.0));
    let _ = c.dir;
}

#[test]
fn a_code_feature_the_file_says_no_operation_for_makes_a_new_body() {
    let mut b = bench("default-operation");
    b.ok("part.new", json!({}));
    b.ok("feature.add_primitive", json!({"a": 10, "b": 10, "c": 10}));
    let id = b.session.active().unwrap().to_owned();
    let doc = b.session.document_mut(Some(&id)).unwrap();
    let list = doc.model["features"].as_array_mut().unwrap();
    list.push(
        json!({"id": 9, "name": "Code", "type": "code", "suppressed": false, "language": "rhai",
                     "source": "result(box(5, 5, 5).move(5, 0, 0));"}),
    );
    assert_eq!(
        b.bodies(),
        2,
        "a new body, not joined to the box it touches"
    );
}

#[test]
fn what_a_person_allows_without_a_command_is_seen_by_the_next_rebuild() {
    let mut b = bench("epoch");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_code",
        json!({"source": "result(box(10, 10, 10));"}),
    );
    let id = b.session.active().unwrap().to_owned();
    b.ok("document.save", json!({"doc": id, "path": "e"}));
    b.session.close_document(&id);
    b.ok("document.open", json!({"path": "e.sforge"}));
    assert_eq!(b.errors().len(), 1, "held back");
    assert_eq!(
        b.errors().len(),
        1,
        "and held back again from what was built"
    );
    state(&mut b.session).trust.allow_all = true;
    assert!(
        b.errors().is_empty(),
        "the answer changed, so what was built is built again"
    );
}

#[test]
fn parameters_cannot_be_set_by_a_code_feature_by_any_way_of_writing_it() {
    let mut b = bench("readonly");
    b.ok("part.new", json!({}));
    b.ok("param.set", json!({"name": "n", "expression": 3}));
    for source in [
        "params.n = 5.0; result(box(1, 1, 1));",
        "params.n = 5; result(box(1, 1, 1));",
        "params.n = \"7\"; result(box(1, 1, 1));",
        "params[\"n\"] = 5.0; result(box(1, 1, 1));",
        "params[\"m\"] = 5; result(box(1, 1, 1));",
        "params[\"n\"] = \"7\"; result(box(1, 1, 1));",
    ] {
        b.ok("feature.add_code", json!({"name": "Try", "source": source}));
        let errors = b.errors();
        assert!(
            errors
                .iter()
                .any(|e| e.contains("a code feature reads parameters")),
            "{source}: {errors:?}"
        );
        b.ok("feature.remove", json!({"feature": "Try"}));
    }
    // reading is by dot, by index, with a default, and by name
    b.ok(
        "feature.add_code",
        json!({"source": "let a = params.n; let b = params[\"n\"]; let c = params.get(\"zz\", 2); let d = params.get(\"n\", 9); if \"n\" in params && params.names().len() == 1 { result(box(a, b, c + d)); }"}),
    );
    assert!(b.errors().is_empty(), "{:?}", b.errors());
    assert!(near(b.volume(), 3.0 * 3.0 * 5.0));
}

#[test]
fn what_is_allowed_changes_what_a_rebuild_is_told() {
    let mut t = Trust::load(None);
    let before = t.fingerprint();
    t.allow_document("doc1");
    let docs = t.fingerprint();
    assert_ne!(before, docs);
    t.allow_path(std::path::Path::new("/tmp/x.sforge"));
    let paths = t.fingerprint();
    assert_ne!(docs, paths);
    t.allow_all = true;
    let all = t.fingerprint();
    assert_ne!(paths, all);
    assert_eq!(all, t.clone().fingerprint());
}

#[test]
fn a_script_that_never_ends_is_stopped_under_the_limits_the_host_was_given() {
    let mut b = bench("limits");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_code",
        json!({"name": "Loop", "source": "let n = 0;\nloop { n += 1; }"}),
    );
    set_code_limits(Some(Limits {
        operations: 20_000,
        ..Limits::code_feature()
    }));
    let errors = b.errors();
    set_code_limits(None);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("Loop: line") && e.contains("perations")),
        "{errors:?}"
    );
    // the limits are the host's: a script that needs 5000 steps is fine by default and not under 2000
    // (what was built is remembered, so each is a feature just written)
    let steps = "let n = 0;\nwhile n < 5000 { n += 1; }\nresult(box(1, 1, 1));";
    set_code_limits(Some(Limits {
        operations: 2_000,
        ..Limits::code_feature()
    }));
    b.ok(
        "feature.update",
        json!({"feature": "Loop", "set": {"source": steps}}),
    );
    let errors = b.errors();
    set_code_limits(None);
    assert!(errors.iter().any(|e| e.contains("perations")), "{errors:?}");
    b.ok(
        "feature.update",
        json!({"feature": "Loop", "set": {"source": format!("{steps} ")}}),
    );
    assert!(b.errors().is_empty());
    // and the part is a part still
    b.ok("feature.remove", json!({"feature": "Loop"}));
    b.ok("feature.add_primitive", json!({"a": 2, "b": 2, "c": 2}));
    assert!(near(b.volume(), 8.0));
}
