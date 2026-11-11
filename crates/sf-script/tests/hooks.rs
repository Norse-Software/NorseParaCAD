#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rules in a running session: they run as part of the command that set them off, in its undo
//! step; they wait for a document that arrived from a file to be allowed; they can call
//! commands, but not the ones that open, save, delete or write; and nothing they do sets them
//! off again.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, CommandResult, register_core};
use sf_core::session::Session;
use sf_script::{Trust, register, state};

struct Bench {
    registry: Rc<CommandRegistry>,
    session: Session,
    dir: PathBuf,
}

fn bench(name: &str) -> Bench {
    let dir = std::env::temp_dir().join(format!("sf-script-hooks-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    register(&mut r);
    let registry = Rc::new(r);
    let mut session = Session::new();
    session.project_dir = Some(dir.clone());
    session.attach_registry(Rc::clone(&registry));
    // nobody's own settings are read, and nothing is allowed that the test does not allow
    state(&mut session).trust = Trust::load(None);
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

    fn ok(&mut self, name: &str, args: Value) -> sf_core::command::Output {
        self.run(name, args)
            .unwrap_or_else(|e| panic!("{name}: {}", e.to_json()))
    }

    /// A part with these rules (as a file keeps them), made here.
    fn part_with(&mut self, rules: Value) -> String {
        let id = self.ok("part.new", json!({"title": "P"})).value["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        self.ok("param.set", json!({"name": "width", "expression": 10}));
        let doc = self.session.document_mut(Some(&id)).unwrap();
        doc.model.insert("rules".to_owned(), rules);
        id
    }

    fn param(&self, id: &str, name: &str) -> Option<f64> {
        self.session
            .entry(Some(id))
            .unwrap()
            .1
            .doc
            .parameters()
            .get(name)
            .map(|p| p.value)
    }
}

fn rule(id: i64, name: &str, source: &str, extra: Value) -> Value {
    let mut r = json!({"id": id, "name": name, "source": source, "enabled": true, "on_rebuild": true,
                       "on_open": false, "before_save": false, "watch": [], "button": false,
                       "language": "rhai"});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    r
}

#[test]
fn a_rule_runs_after_the_command_that_changed_the_document_and_is_one_undo_step() {
    let mut b = bench("rebuild");
    let id = b.part_with(json!([rule(
        1,
        "Tall",
        "params[\"height\"] = params.width * 2.0;",
        json!({})
    )]));
    let out = b.ok("param.set", json!({"name": "width", "expression": 12}));
    assert_eq!(b.param(&id, "height"), Some(24.0));
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("rule Tall set height")),
        "{:?}",
        out.warnings
    );
    // a command that changes nothing sets nothing off
    let again = b.ok("param.set", json!({"name": "width", "expression": 12}));
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);
    // one step takes back the change and what the rule did to follow it
    b.session.undo().unwrap();
    assert_eq!(b.param(&id, "width"), Some(10.0));
    assert_eq!(b.param(&id, "height"), None);
}

#[test]
fn a_rule_that_logs_or_fails_says_so_in_the_warnings_and_the_command_still_works() {
    let mut b = bench("notes");
    let id = b.part_with(json!([
        rule(1, "Says", "log(\"width\", params.width);", json!({})),
        rule(
            2,
            "Breaks",
            "params[\"seen\"] = 1;\nlet x = 1 / 0;",
            json!({})
        )
    ]));
    let out = b.ok("param.set", json!({"name": "width", "expression": 11}));
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("rule Says ran | width 11.0")),
        "{:?}",
        out.warnings
    );
    assert!(
        out.warnings
            .iter()
            .any(|w| w.contains("rule Breaks failed (line 2)")),
        "{:?}",
        out.warnings
    );
    // what it had done before it failed stays
    assert_eq!(b.param(&id, "seen"), Some(1.0));
    assert_eq!(b.param(&id, "width"), Some(11.0));
}

#[test]
fn a_document_from_a_file_waits_to_be_allowed() {
    let mut b = bench("trust");
    let id = b.part_with(json!([rule(
        1,
        "Tall",
        "params[\"height\"] = params.width * 2.0;",
        json!({})
    )]));
    b.ok("document.save", json!({"doc": id, "path": "p"}));
    b.session.close_document(&id);
    let opened = b.ok("document.open", json!({"path": "p.sforge"}));
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    assert!(
        opened
            .warnings
            .iter()
            .any(|w| w.contains("do not run until")),
        "{:?}",
        opened.warnings
    );
    let out = b.ok("param.set", json!({"name": "width", "expression": 20}));
    assert_eq!(b.param(&id, "height"), None, "not allowed, so nothing ran");
    assert!(out.warnings.is_empty());
    // allowed for the session: the next change runs it
    state(&mut b.session).trust.allow_document(&id);
    b.ok("param.set", json!({"name": "width", "expression": 21}));
    assert_eq!(b.param(&id, "height"), Some(42.0));
}

#[test]
fn rules_run_when_a_document_is_opened_and_before_it_is_saved() {
    let mut b = bench("openclose");
    let id = b.part_with(json!([
        rule(
            1,
            "Stamp",
            "props.Revision = \"B\";",
            json!({"on_rebuild": false, "before_save": true})
        ),
        rule(
            2,
            "Greet",
            "log(\"hello\", params.width);",
            json!({"on_rebuild": false, "on_open": true})
        )
    ]));
    b.ok("document.save", json!({"doc": id, "path": "p"}));
    // the stamp is in the file that was written
    b.session.close_document(&id);
    state(&mut b.session).trust.allow_all = true;
    let opened = b.ok("document.open", json!({"path": "p.sforge"}));
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    assert!(
        opened
            .warnings
            .iter()
            .any(|w| w.contains("rule Greet ran | hello 10.0")),
        "{:?}",
        opened.warnings
    );
    let props = &b.session.entry(Some(&id)).unwrap().1.doc.model["properties"];
    assert_eq!(props["Revision"], "B");
}

#[test]
fn a_rule_that_calls_a_command_sees_what_it_did_and_the_rest_is_in_the_same_step() {
    let mut b = bench("call");
    let id = b.part_with(json!([rule(
        1,
        "Calls",
        "let r = cmd(\"param.set\", #{name: \"depth\", expression: 7});\nparams[\"twice\"] = params.depth * 2.0;\nlog(r.parameters.len());",
        json!({"on_rebuild": false})
    )]));
    let ran = sf_script::run_rules(
        &mut b.session,
        &id,
        sf_script::Which::All,
        &sf_script::FormMode::Headless,
        sf_script::Limits::rule(),
    );
    assert_eq!(ran.len(), 1);
    assert!(ran[0].ok, "{}", ran[0].error);
    assert_eq!(b.param(&id, "depth"), Some(7.0));
    assert_eq!(
        b.param(&id, "twice"),
        Some(14.0),
        "the rule read what the command had done"
    );
    assert_eq!(ran[0].output, "2");
}

#[test]
fn a_call_is_about_the_rules_own_document_whichever_is_active() {
    let mut b = bench("callactive");
    let id = b.part_with(json!([rule(
        1,
        "Calls",
        "cmd(\"param.set\", #{name: \"mine\", expression: 1});",
        json!({"on_rebuild": false})
    )]));
    let other = b.ok("part.new", json!({"title": "Other"})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(b.session.active(), Some(other.as_str()));
    let ran = sf_script::run_rules(
        &mut b.session,
        &id,
        sf_script::Which::All,
        &sf_script::FormMode::Headless,
        sf_script::Limits::rule(),
    );
    assert!(ran[0].ok, "{}", ran[0].error);
    assert_eq!(b.param(&id, "mine"), Some(1.0));
    assert_eq!(b.param(&other, "mine"), None);
}

#[test]
fn a_script_cannot_call_what_opens_saves_deletes_or_writes() {
    let mut b = bench("forbidden");
    let id = b.part_with(json!([rule(
        1,
        "Bad",
        "cmd(\"document.save\", #{path: \"x\"});",
        json!({"on_rebuild": false})
    )]));
    for source in [
        "cmd(\"document.save\", #{path: \"x\"});",
        "cmd(\"document.open\", #{path: \"x\"});",
        "cmd(\"session.undo\");",
        "cmd(\"param.remove\", #{name: \"width\"});",
        "cmd(\"rule.run\");",
        "cmd(\"nothing.here\");",
    ] {
        let doc = b.session.document_mut(Some(&id)).unwrap();
        doc.model.insert(
            "rules".to_owned(),
            json!([rule(1, "Bad", source, json!({"on_rebuild": false}))]),
        );
        let ran = sf_script::run_rules(
            &mut b.session,
            &id,
            sf_script::Which::All,
            &sf_script::FormMode::Headless,
            sf_script::Limits::rule(),
        );
        assert!(!ran[0].ok, "{source} was allowed");
        assert!(
            ran[0].error.contains("cannot call") || ran[0].error.contains("no command"),
            "{source}: {}",
            ran[0].error
        );
    }
    assert!(!b.dir.join("x.sforge").exists());
}

#[test]
fn what_a_rule_does_does_not_set_rules_off_again() {
    let mut b = bench("loop");
    let id = b.part_with(json!([rule(
        1,
        "Counts",
        "let n = if \"runs\" in params { params.runs } else { 0.0 };\nparams[\"runs\"] = n + 1.0;\ncmd(\"param.set\", #{name: \"other\", expression: params.runs});",
        json!({})
    )]));
    b.ok("param.set", json!({"name": "width", "expression": 33}));
    assert_eq!(
        b.param(&id, "runs"),
        Some(1.0),
        "once, not once for each thing it changed"
    );
    assert_eq!(b.param(&id, "other"), Some(1.0));
    b.ok("param.set", json!({"name": "width", "expression": 34}));
    assert_eq!(b.param(&id, "runs"), Some(2.0));
    // the change, the rule and the command it called are one step
    b.session.undo().unwrap();
    assert_eq!(b.param(&id, "width"), Some(33.0));
    assert_eq!(b.param(&id, "runs"), Some(1.0));
    assert_eq!(b.param(&id, "other"), Some(1.0));
    b.session.undo().unwrap();
    assert_eq!(b.param(&id, "width"), Some(10.0));
    assert_eq!(b.param(&id, "runs"), None);
    assert_eq!(b.param(&id, "other"), None);
}

#[test]
fn an_old_rule_in_a_file_is_noted_when_it_opens_and_never_run() {
    let mut b = bench("old");
    let id = b.part_with(json!([{"id": 1, "name": "Old", "source": "params.width = 1\n", "enabled": true,
                                 "on_rebuild": true, "on_open": false, "before_save": false, "watch": [], "button": false}]));
    b.ok("document.save", json!({"doc": id, "path": "p"}));
    b.session.close_document(&id);
    state(&mut b.session).trust.allow_all = true;
    let opened = b.ok("document.open", json!({"path": "p.sforge"}));
    assert!(
        opened
            .warnings
            .iter()
            .any(|w| w.contains("written in Python")),
        "{:?}",
        opened.warnings
    );
    let id = opened.value["doc"].as_str().unwrap().to_owned();
    b.ok("param.set", json!({"name": "width", "expression": 5}));
    assert_eq!(b.param(&id, "width"), Some(5.0), "the old rule did not run");
}

#[test]
fn a_script_cannot_call_commands_that_work_on_the_session_or_write_a_file() {
    let mut b = bench("kinds");
    let id = b.part_with(json!([]));
    {
        let (source, said) = ("cmd(\"part.new\", #{title: \"X\"});", "not on the document");
        let doc = b.session.document_mut(Some(&id)).unwrap();
        doc.model.insert(
            "rules".to_owned(),
            json!([rule(1, "Bad", source, json!({"on_rebuild": false}))]),
        );
        let ran = sf_script::run_rules(
            &mut b.session,
            &id,
            sf_script::Which::All,
            &sf_script::FormMode::Headless,
            sf_script::Limits::rule(),
        );
        assert!(!ran[0].ok, "{source} was allowed");
        assert!(ran[0].error.contains(said), "{source}: {}", ran[0].error);
    }
}

#[test]
fn a_watching_rule_remembers_between_commands_what_it_saw() {
    let mut b = bench("watch");
    let id = b.part_with(json!([rule(
        1,
        "Watch",
        "log(\"width is\", params.width);",
        json!({"on_rebuild": false, "watch": ["width"]})
    )]));
    // the first look only sets what later changes are measured from
    let first = b.ok("param.set", json!({"name": "other", "expression": 1}));
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let w = b.ok("param.set", json!({"name": "width", "expression": 11}));
    assert!(
        w.warnings.iter().any(|x| x.contains("width is 11.0")),
        "{:?}",
        w.warnings
    );
    let o = b.ok("param.set", json!({"name": "other", "expression": 2}));
    assert!(
        o.warnings.is_empty(),
        "something else changed: {:?}",
        o.warnings
    );
    let _ = id;
}

#[test]
fn what_a_rule_changes_without_a_command_is_seen_by_the_next_thing_that_asks() {
    let mut b = bench("generation");
    let id = b.part_with(json!([]));
    b.ok("param.set", json!({"name": "height", "expression": 5}));
    b.ok(
        "feature.add_primitive",
        json!({"a": "width", "b": 10, "c": "height"}),
    );
    let v = |b: &mut Bench| {
        b.ok("part.measure", json!({"doc": id})).value["bodies"][0]["volume"]
            .as_f64()
            .unwrap()
    };
    assert!((v(&mut b) - 10.0 * 10.0 * 5.0).abs() < 1e-6);
    // from now on a rule asks for the measure (so the part is built), then changes what it is
    // built from without a command
    let doc = b.session.document_mut(Some(&id)).unwrap();
    doc.model.insert(
        "rules".to_owned(),
        json!([rule(
            1,
            "Tall",
            "let m = cmd(\"part.measure\");\nparams[\"height\"] = 50.0;",
            json!({})
        )]),
    );
    b.ok("param.set", json!({"name": "width", "expression": 20}));
    assert_eq!(b.param(&id, "height"), Some(50.0));
    assert!(
        (v(&mut b) - 20.0 * 10.0 * 50.0).abs() < 1e-6,
        "the part follows what the rule did"
    );
}

#[test]
fn a_watching_rule_fires_on_the_first_change_after_it_was_written() {
    let mut b = bench("firstchange");
    let id = b.part_with(json!([]));
    b.ok(
        "rule.add",
        json!({"name": "Watch", "source": "log(\"saw\", params.width);", "watch": ["width"]}),
    );
    let out = b.ok("param.set", json!({"name": "width", "expression": 12}));
    assert!(
        out.warnings.iter().any(|w| w.contains("saw 12.0")),
        "{:?}",
        out.warnings
    );
    let _ = id;
}

#[test]
fn the_rule_commands_write_list_change_and_run_rules_and_refuse_what_makes_no_sense() {
    let mut b = bench("commands");
    let id = b.ok("part.new", json!({})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        b.run("rule.run", json!({})).unwrap_err().to_json()["code"],
        "no_rules"
    );
    let added = b.ok("rule.add", json!({"name": "A", "source": "log(1);"}));
    assert_eq!(added.value["rule"]["id"], 1);
    assert_eq!(
        b.run("rule.add", json!({"name": "A", "source": "log(2);"}))
            .unwrap_err()
            .to_json()["code"],
        "name_taken"
    );
    assert_eq!(
        b.run("rule.add", json!({"source": "let = ;"}))
            .unwrap_err()
            .to_json()["code"],
        "script_error"
    );
    b.ok("rule.add", json!({"name": "B", "source": "log(2);"}));
    // renaming over another, and an unknown rule
    assert_eq!(
        b.run("rule.set", json!({"rule": "B", "name": "A"}))
            .unwrap_err()
            .to_json()["code"],
        "name_taken"
    );
    let e = b
        .run("rule.set", json!({"rule": 9, "name": "Z"}))
        .unwrap_err()
        .to_json();
    assert_eq!(e["code"], "unknown_rule");
    assert!(e["hint"].as_str().unwrap().contains("1 (A)"), "{e}");
    // a rule switched off runs when asked for by name, and not with the others
    b.ok("rule.set", json!({"rule": "B", "enabled": false}));
    let all = b.ok("rule.run", json!({}));
    assert_eq!(all.value["results"].as_array().unwrap().len(), 1);
    let one = b.ok("rule.run", json!({"rule": "B"}));
    assert_eq!(one.value["results"][0]["output"], "2");
    b.ok("rule.set", json!({"rule": "A", "enabled": false}));
    let none = b.ok("rule.run", json!({}));
    assert!(
        none.warnings.iter().any(|w| w.contains("none is enabled")),
        "{:?}",
        none.warnings
    );
    // taking one away
    let removed = b.ok("rule.remove", json!({"rule": "A"}));
    assert_eq!(removed.value["rules"].as_array().unwrap().len(), 1);
    assert_eq!(
        b.run("rule.remove", json!({"rule": "A"}))
            .unwrap_err()
            .to_json()["code"],
        "unknown_rule"
    );
    // each of them is one undo step
    b.session.undo().unwrap();
    assert_eq!(
        b.ok("rule.list", json!({"doc": id})).value["rules"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn allowing_scripts_is_for_a_person_and_can_be_for_a_whole_folder() {
    let mut b = bench("allow");
    let id = b.part_with(json!([rule(
        1,
        "R",
        "log(1);",
        json!({"on_rebuild": false})
    )]));
    b.ok("document.save", json!({"doc": id, "path": "p"}));
    b.session.close_document(&id);
    let id = b.ok("document.open", json!({"path": "p.sforge"})).value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        b.run("rule.run", json!({})).unwrap_err().to_json()["code"],
        "scripts_not_allowed"
    );
    assert_eq!(
        b.run("script.allow", json!({})).unwrap_err().to_json()["code"],
        "needs_the_user"
    );
    // a front end with a person at it can
    state(&mut b.session).can_allow = true;
    let store = b.dir.join("trusted.json");
    state(&mut b.session).trust = Trust::load(Some(store.clone()));
    let out = b.ok("script.allow", json!({"folder": true}));
    assert_eq!(out.value["may_run"], true);
    let ran = b.ok("rule.run", json!({}));
    assert_eq!(ran.value["results"][0]["output"], "1");
    let status = b.ok("script.status", json!({"doc": id}));
    assert_eq!(status.value["documents"][0]["may_run"], true);
    assert_eq!(status.value["trusted_folders"].as_array().unwrap().len(), 1);
    assert!(
        store.exists(),
        "the folder is kept in the person's own settings"
    );
}

#[test]
fn old_rules_are_listed_counted_and_written_again_over_their_own_place() {
    let mut b = bench("legacy");
    let old = json!({"id": 1, "name": "Old", "source": "params.width = 1\n", "enabled": true, "on_rebuild": false,
                     "on_open": false, "before_save": false, "watch": ["width"], "button": false});
    let id = b.part_with(json!([
        old,
        rule(2, "New", "log(1);", json!({"on_rebuild": false}))
    ]));
    let legacy = b.ok("script.legacy", json!({}));
    let python = legacy.value["python_rules"].as_array().unwrap();
    assert_eq!(python.len(), 1, "only the old one");
    assert_eq!(python[0]["name"], "Old");
    assert_eq!(python[0]["source"], "params.width = 1\n");
    let status = b.ok("script.status", json!({"doc": id}));
    assert_eq!(status.value["documents"][0]["rules"], 1);
    assert_eq!(status.value["documents"][0]["python_rules"], 1);
    let listed = b.ok("rule.list", json!({}));
    assert_eq!(listed.value["rules"][0]["runs"], false);
    assert_eq!(listed.value["rules"][0]["language"], "python");
    // written again: Rhai, and the triggers stay
    let set = b.ok(
        "rule.set",
        json!({"rule": 1, "source": "params.width = 3.0;"}),
    );
    assert_eq!(set.value["rule"]["language"], "rhai");
    assert_eq!(set.value["rule"]["watch"], json!(["width"]));
    assert_eq!(
        b.ok("script.legacy", json!({})).value["python_rules"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn run_answers_forms_and_says_when_a_rule_failed() {
    let mut b = bench("runforms");
    let id = b.part_with(json!([]));
    b.ok(
        "rule.add",
        json!({"name": "Ask", "source": "form(\"F\", slider(\"width\", 10, 100, 10));"}),
    );
    b.ok(
        "rule.add",
        json!({"name": "Break", "source": "let x = 1 / 0;"}),
    );
    let r = b.ok("rule.run", json!({"rule": "Ask", "answers": {"width": 50}}));
    assert_eq!(b.param(&id, "width"), Some(50.0));
    assert_eq!(r.value["results"][0]["changed"], json!(["width"]));
    assert!(r.warnings.is_empty());
    let r = b.ok("rule.run", json!({"rule": "Break"}));
    assert!(
        r.warnings.iter().any(|w| w.contains("A rule failed")),
        "{:?}",
        r.warnings
    );
    assert_eq!(r.value["results"][0]["ok"], false);
    // without answers nobody answers
    b.ok("rule.run", json!({"rule": "Ask"}));
    assert_eq!(b.param(&id, "width"), Some(50.0));
}

#[test]
fn a_watching_rule_in_an_opened_document_fires_on_the_first_change() {
    let mut b = bench("openwatch");
    let id = b.part_with(json!([rule(
        1,
        "Watch",
        "log(\"saw\", params.width);",
        json!({"on_rebuild": false, "watch": ["width"]})
    )]));
    b.ok("document.save", json!({"doc": id, "path": "p"}));
    b.session.close_document(&id);
    state(&mut b.session).trust.allow_all = true;
    b.ok("document.open", json!({"path": "p.sforge"}));
    let out = b.ok("param.set", json!({"name": "width", "expression": 77}));
    assert!(
        out.warnings.iter().any(|w| w.contains("saw 77.0")),
        "{:?}",
        out.warnings
    );
}

#[test]
fn the_help_has_two_topics_and_refuses_a_third() {
    let mut b = bench("help");
    let text = |v: &sf_core::command::Output| v.value["text"].as_str().unwrap().to_owned();
    let language = b.ok("script.help", json!({}));
    assert_eq!(language.value["topic"], "language");
    assert!(text(&language).starts_with("# Rules in Norse ParaCAD"));
    let porting = b.ok("script.help", json!({"topic": "porting"}));
    assert_eq!(porting.value["topic"], "porting");
    assert!(text(&porting).contains("Writing a Python rule or code feature again in Rhai"));
    assert!(text(&porting).contains("floor_div"));
    let e = b
        .run("script.help", json!({"topic": "poetry"}))
        .unwrap_err()
        .to_json();
    assert_eq!(e["code"], "invalid_input");
    assert!(e["hint"].as_str().unwrap().contains("porting"));
}
