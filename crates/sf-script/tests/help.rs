#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The help text is run: every example in it works on a small part (or an assembly), so the
//! text cannot say what is no longer true.

use serde_json::json;
use sf_core::model::{DocKind, Document};
use sf_script::{HELP, Limits, RhaiHost, Rule, run_rule};

fn part() -> Document {
    let mut doc = Document::new(DocKind::Part);
    doc.model = json!({
        "units": "mm", "properties": {}, "material": "Generic", "density": 1.0,
        "parameters": [
            {"name": "width", "expression": "60", "unit": "mm", "comment": ""},
            {"name": "height", "expression": "30", "unit": "mm", "comment": ""},
            {"name": "thickness", "expression": "6", "unit": "mm", "comment": ""}],
        "features": [
            {"id": 1, "name": "Boss", "type": "extrude", "suppressed": false},
            {"id": 2, "name": "Gusset", "type": "extrude", "suppressed": false}]
    })
    .as_object()
    .unwrap()
    .clone();
    doc
}

fn assembly() -> Document {
    let mut doc = Document::new(DocKind::Assembly);
    let one = |id: i64, name: &str| {
        json!({"id": id, "name": name, "ref": {"path": "p.sforge", "name": "p.sforge", "label": "p"},
               "placement": {"position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 0.0]},
               "grounded": false, "suppressed": false, "visible": true})
    };
    doc.model = json!({"units": "mm", "next_id": 4, "parameters": [], "constraints": [],
                       "occurrences": [one(1, "Base:1"), one(2, "Side Panel:1")]})
    .as_object()
    .unwrap()
    .clone();
    doc
}

/// The examples: (what they run on, the script).
fn examples() -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut lines = HELP.lines();
    while let Some(l) = lines.next() {
        let Some(tag) = l.strip_prefix("```") else {
            continue;
        };
        let mut body = String::new();
        for l in lines.by_ref() {
            if l.starts_with("```") {
                break;
            }
            body.push_str(l);
            body.push('\n');
        }
        match tag {
            "rhai" => out.push(("part", body)),
            "rhai assembly" => out.push(("assembly", body)),
            "rhai session" => out.push(("session", body)),
            "rhai code" => out.push(("code", body)),
            _ => {}
        }
    }
    out
}

/// A part in a session that can run commands, with the example as its rule.
fn run_in_session(source: &str) -> sf_script::RuleResult {
    let mut r = sf_core::command::CommandRegistry::new();
    sf_core::command::register_core(&mut r);
    sf_part::commands::register(&mut r);
    sf_script::register(&mut r);
    let registry = std::rc::Rc::new(r);
    let mut session = sf_core::session::Session::new();
    session.attach_registry(std::rc::Rc::clone(&registry));
    let id = registry
        .run(&mut session, "part.new", json!({}))
        .unwrap()
        .value["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    registry
        .run(
            &mut session,
            "param.set",
            json!({"name": "width", "expression": 10}),
        )
        .unwrap();
    registry
        .run(&mut session, "rule.add", json!({"source": source}))
        .unwrap_or_else(|e| panic!("{}", e.to_json()));
    let out = registry
        .run(&mut session, "rule.run", json!({"doc": id}))
        .unwrap();
    let r = &out.value["results"][0];
    sf_script::RuleResult {
        ok: r["ok"].as_bool().unwrap(),
        error: r["error"].as_str().unwrap_or("").to_owned(),
        line: r["line"].as_u64().unwrap_or(0) as usize,
        ..Default::default()
    }
}

#[test]
fn every_example_in_the_help_runs() {
    let all = examples();
    assert!(all.len() >= 9, "{} examples", all.len());
    for (on, source) in all {
        let r = match on {
            "session" => run_in_session(&source),
            "code" => {
                sf_kernel::init();
                let params = sf_script::ReadParams::new([
                    ("width".to_owned(), 60.0),
                    ("height".to_owned(), 30.0),
                    ("thickness".to_owned(), 6.0),
                ]);
                match RhaiHost::new(Limits::code_feature()).build_solid_with(
                    &source,
                    &[],
                    Some(&params),
                ) {
                    Ok(b) if b.solid.is_some() => continue,
                    Ok(_) => panic!("this example makes nothing:\n{source}"),
                    Err(e) => panic!("this example does not run: {e}\n{source}"),
                }
            }
            "assembly" => run_rule(
                &Rule::new(1, "Example", &source),
                &mut assembly(),
                Limits::rule(),
            ),
            _ => run_rule(
                &Rule::new(1, "Example", &source),
                &mut part(),
                Limits::rule(),
            ),
        };
        assert!(
            r.ok,
            "this example does not run: line {}: {}\n{source}",
            r.line, r.error
        );
    }
}

#[test]
fn what_the_help_says_the_examples_print_is_what_they_print() {
    let mut doc = part();
    let r = run_rule(
        &Rule::new(
            1,
            "x",
            "log(7 / 2, floor_div(-7, 2), round_even(2.5), \"%5.2f|%-4d|\" % [3.14159, 42], repr(0.1 + 0.2));",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(r.output, "3 -4 2  3.14|42  | 0.30000000000000004");
    for needle in [
        "script_allow",
        "--allow-scripts",
        "script_legacy",
        "rule_run",
        "session_undo",
        "cmd(name",
    ] {
        assert!(HELP.contains(needle), "the help does not mention {needle}");
    }
}
