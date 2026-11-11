#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rules over MCP: an agent writes a rule, runs it, lets it follow the part, answers its form,
//! gets a hostile script stopped, finds the old program's Python rules kept and not run and
//! writes them again, and meets the gate that keeps a stranger's file from running scripts.
//!
//! The brief:
//!
//! > A plate 40 deep whose height is half its width. Make that a rule, so that changing the
//! > width moves the height, and check the volume follows. Give it a form to size the plate with.
//! > Try a script that never ends. Then open the old stair railing, see what its rules were,
//! > and write the one that keeps it comfortable again. A file somebody else made does not
//! > run its rules until its owner says so.

mod common;

use common::{Client, oracle, scratch};
use serde_json::{Value, json};

/// The answer of a tool with its warnings.
fn warned(c: &mut Client, tool: &str, args: Value) -> (Value, Vec<String>) {
    let (v, is_error) = c.tool(tool, args.clone());
    assert!(!is_error && v["ok"] == json!(true), "{tool} {args}: {v}");
    let warnings = v["warnings"]
        .as_array()
        .map(|a| a.iter().map(|w| w.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default();
    (v["result"].clone(), warnings)
}

fn volume(c: &mut Client) -> f64 {
    c.ok("part_measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn an_agent_writes_runs_and_trusts_rules() {
    let dir = scratch("rules");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);

    // the language is described, and a script can be checked without running
    let help = c.ok("script_help", json!({}));
    assert!(
        help["text"]
            .as_str()
            .unwrap()
            .contains("# Rules in Norse ParaCAD")
    );
    assert_eq!(
        c.ok("script_check", json!({"source": "let a = 1 + 2; a"}))["ok"],
        true
    );
    let bad = c.ok(
        "script_check",
        json!({"source": "let a = 1;\nlet b = (;\n"}),
    );
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["line"], 2);

    // the plate
    let part = c.ok("part_new", json!({"title": "Plate"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "width", "expression": 60}));
    c.ok("param_set", json!({"name": "height", "expression": 30}));
    c.ok(
        "feature_add_primitive",
        json!({"a": "width", "b": 40, "c": "height"}),
    );
    assert!((volume(&mut c) - 60.0 * 40.0 * 30.0).abs() < 1e-6);

    // a script with a mistake is refused, with the line
    let e = c.err("rule_add", json!({"source": "params.height = ;"}));
    assert_eq!(e["code"], "script_error");
    assert_eq!(e["details"]["line"], 1);

    // the rule: new rules run only when asked unless they say when
    let added = c.ok(
        "rule_add",
        json!({"name": "Proportions", "source": "params.height = params.width * 0.5;", "on_rebuild": true}),
    );
    assert_eq!(added["rule"]["triggers"], json!(["on_rebuild"]));
    assert_eq!(added["rule"]["language"], "rhai");
    let quiet = c.ok(
        "rule_add",
        json!({"name": "Quiet", "source": "log(\"asked\", params.width);"}),
    );
    assert_eq!(quiet["rule"]["triggers"], json!([]));

    // changing the width moves the height, as part of the command, and the answer says so
    let (_, warnings) = warned(
        &mut c,
        "param_set",
        json!({"name": "width", "expression": 80}),
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("rule Proportions set height")),
        "{warnings:?}"
    );
    let params = c.ok("param_list", json!({}));
    let height = params["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "height")
        .unwrap();
    assert_eq!(height["value"], 40.0);
    assert!(
        (volume(&mut c) - 80.0 * 40.0 * 40.0).abs() < 1e-6,
        "the part follows the rule"
    );
    // one undo step takes back the width and what the rule did
    c.ok("session_undo", json!({}));
    assert!((volume(&mut c) - 60.0 * 40.0 * 30.0).abs() < 1e-6);

    // the list says what sets each off, and the Quiet rule runs when asked
    let listed = c.ok("rule_list", json!({}));
    assert_eq!(listed["rules"].as_array().unwrap().len(), 2);
    assert_eq!(listed["may_run"], true);
    let ran = c.ok("rule_run", json!({"rule": "Quiet"}));
    assert_eq!(ran["results"][0]["output"], "asked 60.0");
    assert_eq!(
        c.err("rule_run", json!({"rule": "Nothing"}))["code"],
        "unknown_rule"
    );

    // a form: what it asks, and then answered
    c.ok(
        "rule_add",
        json!({"name": "Size", "source": "let ok = form(\"Plate\", [note(\"Size it.\"), slider(\"width\", 20, 200, 10)]);\nlog(ok);"}),
    );
    let asked = c.ok("rule_run", json!({"rule": "Size"}));
    let form = &asked["results"][0]["forms"][0];
    assert_eq!(form["title"], "Plate");
    assert_eq!(form["controls"][1]["high"], 200.0);
    assert_eq!(form["controls"][1]["value"], 60.0);
    let answered = c.ok(
        "rule_run",
        json!({"rule": "Size", "answers": {"width": 120}}),
    );
    assert_eq!(answered["results"][0]["output"], "True");
    assert!(
        answered["results"][0]["changed"]
            .as_array()
            .unwrap()
            .contains(&json!("width"))
    );
    let bad = c.ok(
        "rule_run",
        json!({"rule": "Size", "answers": {"width": 15}}),
    );
    assert_eq!(bad["results"][0]["ok"], false);
    assert!(
        bad["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("outside")
    );

    // a script that never ends, one that reads a file, one that breaks out: stopped, said
    // so, and the server goes on
    for (name, source, said) in [
        ("Forever", "let n = 0; loop { n += 1; }", "perations"),
        ("Reads", "open(\"/etc/passwd\")", "unction"),
        (
            "Writes",
            "cmd(\"document.save\", #{path: \"x\"});",
            "cannot call",
        ),
        ("Deep", "fn f(n) { f(n + 1) } f(0)", "tack"),
    ] {
        c.ok("rule_add", json!({"name": name, "source": source}));
        let r = c.ok("rule_run", json!({"rule": name}));
        assert_eq!(r["results"][0]["ok"], false, "{name}");
        assert!(
            r["results"][0]["error"].as_str().unwrap().contains(said),
            "{name}: {}",
            r["results"][0]["error"]
        );
        assert!(r["results"][0]["line"].as_u64().unwrap() >= 1);
    }
    assert!(!dir.join("x.sforge").exists());
    assert!(
        c.ok("param_list", json!({}))["parameters"].is_array(),
        "still there"
    );
    let _ = part;
}

#[test]
fn the_old_programs_rules_are_kept_and_written_again_and_a_strangers_file_waits() {
    let dir = scratch("rules-old");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    std::fs::copy(
        oracle("examples/railing/Stair Railing.pdat"),
        dir.join("Stair Railing.pdat"),
    )
    .unwrap();
    let (opened, warnings) = warned(
        &mut c,
        "document_open",
        json!({"path": "Stair Railing.pdat"}),
    );
    let doc = opened["doc"].as_str().unwrap().to_owned();
    assert!(
        warnings.iter().any(|w| w.contains("written in Python")),
        "{warnings:?}"
    );

    // what they were
    let listed = c.ok("rule_list", json!({}));
    let rules = listed["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 2);
    assert!(
        rules
            .iter()
            .all(|r| r["runs"] == false && r["language"] == "python")
    );
    let legacy = c.ok("script_legacy", json!({}));
    let old = legacy["python_rules"].as_array().unwrap();
    assert!(old[1]["source"].as_str().unwrap().contains("stride"));
    assert_eq!(old[1]["watch"], json!(["rise", "going", "steps"]));
    // running one says what is wrong, and changes nothing
    let r = c.ok("rule_run", json!({"rule": 2}));
    assert_eq!(r["results"][0]["ok"], false);
    assert!(
        r["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("Python")
    );

    // written again in Rhai, over the old one, and it runs
    let source = "let stride = params.going + 2.0 * params.rise;\nif stride < 600.0 || stride > 650.0 {\n    log(\"stride is\", stride, \"mm; 600 to 650 is comfortable\");\n}\nprops.Description = \"Stair, %d steps, %d rise, %d going\" % [params.steps, params.rise, params.going];";
    let set = c.ok("rule_set", json!({"rule": 2, "source": source}));
    assert_eq!(set["rule"]["language"], "rhai");
    assert_eq!(
        set["rule"]["watch"],
        json!(["rise", "going", "steps"]),
        "it keeps its triggers"
    );
    let r = c.ok("rule_run", json!({"rule": 2}));
    assert_eq!(r["results"][0]["ok"], true, "{r}");
    // a stride of 600 is comfortable, so it says nothing, and it writes the description
    assert_eq!(r["results"][0]["output"], "");
    assert_eq!(r["results"][0]["changed"], json!(["property Description"]));
    c.ok("param_set", json!({"name": "rise", "expression": 150}));
    let r = c.ok("rule_run", json!({"rule": 2}));
    assert_eq!(
        r["results"][0]["output"],
        "stride is 550.0 mm; 600 to 650 is comfortable"
    );
    let _ = doc;

    // a file made here and opened again is from a file: its rules wait
    c.ok("document_save", json!({"path": "stair"}));
    let (reopened, notes) = warned(&mut c, "document_open", json!({"path": "stair.sforge"}));
    let again = reopened["doc"].as_str().unwrap().to_owned();
    assert!(
        notes.iter().any(|w| w.contains("do not run until")),
        "{notes:?}"
    );
    let status = c.ok("script_status", json!({"doc": again}));
    assert_eq!(status["documents"][0]["may_run"], false);
    assert_eq!(status["documents"][0]["from_file"], true);
    assert_eq!(status["documents"][0]["rules"], 1);
    assert_eq!(
        c.err("rule_run", json!({"doc": again}))["code"],
        "scripts_not_allowed"
    );
    // an agent cannot allow it itself
    assert_eq!(
        c.err("script_allow", json!({"doc": again}))["code"],
        "needs_the_user"
    );
    // and a changed parameter runs nothing there
    let (_, warnings) = warned(
        &mut c,
        "param_set",
        json!({"doc": again, "name": "steps", "expression": 10}),
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    drop(c);

    // started with --allow-scripts, the same file runs its rules
    let mut open = Client::start(&["--project", dir.to_str().unwrap(), "--allow-scripts"]);
    let (_, notes) = warned(&mut open, "document_open", json!({"path": "stair.sforge"}));
    assert!(
        !notes.iter().any(|w| w.contains("do not run until")),
        "{notes:?}"
    );
    let (_, warnings) = warned(
        &mut open,
        "param_set",
        json!({"name": "steps", "expression": 9}),
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("rule Keep it comfortable")),
        "{warnings:?}"
    );
    assert_eq!(open.ok("script_status", json!({}))["allow_all"], true);
}

#[test]
fn a_read_only_server_writes_no_rules() {
    let dir = scratch("rules-readonly");
    let mut c = Client::start(&["--project", dir.to_str().unwrap(), "--read-only"]);
    c.ok("part_new", json!({}));
    assert_eq!(
        c.err("rule_add", json!({"source": "log(1);"}))["code"],
        "read_only"
    );
    assert!(
        c.ok("rule_list", json!({}))["rules"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(c.ok("script_help", json!({}))["text"].is_string());
}
