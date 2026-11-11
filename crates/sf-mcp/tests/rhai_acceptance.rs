#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The acceptance test of Rhai and dLogic: an agent, over MCP, does the whole job, and a script
//! that means harm gets nowhere.
//!
//! The brief:
//!
//! > A plate whose height is half its width: make that a rule, let it follow the width, give it
//! > a form. Build a row of posts with a script, and then the stair railing the old program
//! > made: with the scripts, look at it, change the number of steps and the rise and see the
//! > part and the rule follow. Open the old program's own stair and see that it keeps its code
//! > and does not run it; write it again. A file somebody else made does not run its scripts
//! > until its owner says so. And try everything a script must not be able to do.

mod common;

use base64::Engine as _;
use common::{Client, oracle, png_size, raw_call, scratch};
use serde_json::{Value, json};

const STAIR: &str = include_str!("../../../examples/railing/stair.rhai");
const RAILING: &str = include_str!("../../../examples/railing/railing.rhai");
const COMFORTABLE: &str = include_str!("../../../examples/railing/comfortable.rhai");

fn warned(c: &mut Client, tool: &str, args: Value) -> (Value, Vec<String>) {
    let (v, is_error) = c.tool(tool, args.clone());
    assert!(!is_error && v["ok"] == json!(true), "{tool} {args}: {v}");
    let w = v["warnings"]
        .as_array()
        .map(|a| a.iter().map(|x| x.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default();
    (v["result"].clone(), w)
}

fn bodies(c: &mut Client, doc: &str) -> Vec<Value> {
    c.ok("part_measure", json!({"doc": doc}))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn picture(c: &mut Client, doc: &str, view: &str, name: &str) {
    let r = raw_call(c, "view_render", json!({"doc": doc, "view": view}));
    assert_eq!(r["isError"], json!(false), "{r}");
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert!(png_size(&png).0 > 100);
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(
            std::path::Path::new(&folder).join(format!("{name}.png")),
            &png,
        )
        .unwrap();
    }
}

#[test]
fn an_agent_does_the_whole_job() {
    let dir = scratch("rhai-acceptance");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);

    // the plate, and a rule that keeps it in proportion, with a form to size it
    let plate = c.ok("part_new", json!({"title": "Plate"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "width", "expression": 60}));
    c.ok("param_set", json!({"name": "height", "expression": 30}));
    c.ok(
        "feature_add_primitive",
        json!({"a": "width", "b": 40, "c": "height"}),
    );
    c.ok("rule_add", json!({"name": "Proportions", "source": "params.height = params.width * 0.5;", "on_rebuild": true}));
    c.ok(
        "rule_add",
        json!({"name": "Size", "button": true, "source": "form(\"Plate\", slider(\"width\", 20, 200, 10));"}),
    );
    c.ok(
        "rule_run",
        json!({"rule": "Size", "answers": {"width": 120}}),
    );
    let (_, w) = warned(
        &mut c,
        "param_set",
        json!({"name": "width", "expression": 100}),
    );
    assert!(
        w.iter().any(|x| x.contains("rule Proportions set height")),
        "{w:?}"
    );
    let v: f64 = bodies(&mut c, &plate)[0]["volume"].as_f64().unwrap();
    assert!((v - 100.0 * 40.0 * 50.0).abs() < 1e-6, "{v}");

    // a row of posts built by a script, which follows its parameters
    let posts = c.ok("part_new", json!({"title": "Posts"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "n", "expression": 5}));
    c.ok(
        "feature_add_code",
        json!({"name": "Posts", "source": "result(cylinder(5, 40).repeat(params.n, 25));"}),
    );
    assert_eq!(bodies(&mut c, &posts)[0]["solids"], 5);
    c.ok("param_set", json!({"name": "n", "expression": 9}));
    assert_eq!(bodies(&mut c, &posts)[0]["solids"], 9);

    // the stair railing, written again in Rhai: a part that is mostly code, and a rule
    let stair = c.ok("part_new", json!({"title": "Stair Railing"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (name, value) in [
        ("steps", 12),
        ("rise", 175),
        ("going", 250),
        ("width", 900),
        ("tread", 40),
        ("rail_height", 900),
        ("baluster_gap", 100),
        ("sides", 1),
    ] {
        c.ok("param_set", json!({"name": name, "expression": value}));
    }
    c.ok(
        "feature_add_code",
        json!({"name": "Stair", "source": STAIR, "body_name": "Stair"}),
    );
    c.ok(
        "feature_add_code",
        json!({"name": "Railing", "source": RAILING, "body_name": "Railing"}),
    );
    c.ok("rule_add", json!({"name": "Keep it comfortable", "source": COMFORTABLE, "watch": ["rise", "going", "steps"]}));
    let b = bodies(&mut c, &stair);
    assert_eq!(b.len(), 2);
    let (stair_volume, rail_volume) = (
        b[0]["volume"].as_f64().unwrap(),
        b[1]["volume"].as_f64().unwrap(),
    );
    assert!(
        stair_volume > 4e7 && rail_volume > 1e6,
        "{stair_volume} {rail_volume}"
    );
    picture(&mut c, &stair, "iso", "50-stair-railing");
    // sixteen steps and a lower rise: the part follows, and the rule says what it thinks of the stride
    let (_, w) = warned(
        &mut c,
        "param_set",
        json!({"name": "steps", "expression": 16}),
    );
    let after = bodies(&mut c, &stair);
    assert!(
        after[0]["volume"].as_f64().unwrap() > stair_volume,
        "more steps, more stair"
    );
    let (_, w2) = warned(
        &mut c,
        "param_set",
        json!({"name": "rise", "expression": 150}),
    );
    assert!(
        w2.iter().any(|x| x.contains("stride is 550.0")),
        "{w:?} {w2:?}"
    );
    let top = bodies(&mut c, &stair)[0]["bbox"]["max"][2]
        .as_f64()
        .unwrap();
    assert!(
        top > 16.0 * 150.0 - 1.0 && top < 16.0 * 150.0 + 300.0,
        "{top}"
    );
    picture(&mut c, &stair, "iso", "51-stair-railing-16-steps");
    // all of it is one undo step each
    c.ok("session_undo", json!({}));
    assert!(
        (bodies(&mut c, &stair)[0]["bbox"]["max"][2]
            .as_f64()
            .unwrap()
            - 16.0 * 175.0)
            .abs()
            < 300.0
    );

    // save it all, and a stranger's file: opened in a fresh server, nothing of it runs
    c.ok("document_save", json!({"doc": stair, "path": "railing"}));
    c.ok("document_save", json!({"doc": posts, "path": "posts"}));
    drop(c);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let (opened, notes) = warned(&mut c, "document_open", json!({"path": "railing.sforge"}));
    let doc = opened["doc"].as_str().unwrap().to_owned();
    assert!(
        notes.iter().any(|x| x.contains("do not run until")),
        "{notes:?}"
    );
    let errors = c.ok("part_rebuild", json!({"doc": doc}))["errors"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(errors, 2, "both code features held back");
    assert_eq!(
        c.err("rule_run", json!({"doc": doc}))["code"],
        "scripts_not_allowed"
    );
    assert_eq!(
        c.err("script_allow", json!({"doc": doc}))["code"],
        "needs_the_user"
    );
    let status = c.ok("script_status", json!({"doc": doc}));
    assert_eq!(status["documents"][0]["may_run"], false);
    assert_eq!(status["documents"][0]["code_features"], 2);
    drop(c);

    // the old program's own stair: its code and rules are Python, kept, listed, not run
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    std::fs::copy(
        oracle("examples/railing/Stair Railing.pdat"),
        dir.join("Stair Railing.pdat"),
    )
    .unwrap();
    let old = c.ok("document_open", json!({"path": "Stair Railing.pdat"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        c.ok("part_rebuild", json!({"doc": old}))["errors"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let legacy = c.ok("script_legacy", json!({"doc": old}));
    assert_eq!(legacy["python_rules"].as_array().unwrap().len(), 2);
    assert_eq!(legacy["python_code_features"].as_array().unwrap().len(), 2);
    let porting = c.ok("script_help", json!({"topic": "porting"}));
    assert!(
        porting["text"]
            .as_str()
            .unwrap()
            .contains("a function does not")
    );
    // written again, in place: the stair and the rule that keeps it comfortable
    c.ok(
        "feature_update",
        json!({"doc": old, "feature": "Stair", "set": {"source": STAIR}}),
    );
    c.ok(
        "feature_update",
        json!({"doc": old, "feature": "Railing", "set": {"source": RAILING}}),
    );
    c.ok(
        "rule_set",
        json!({"doc": old, "rule": "Keep it comfortable", "source": COMFORTABLE}),
    );
    assert_eq!(
        c.ok("part_rebuild", json!({"doc": old}))["errors"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        c.ok("script_legacy", json!({"doc": old}))["python_code_features"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let new_b = bodies(&mut c, &old);
    assert_eq!(new_b.len(), 2);
    assert!(
        (new_b[0]["volume"].as_f64().unwrap() - stair_volume).abs() < 1e-3 * stair_volume,
        "the same stair as the one built from nothing"
    );
    assert!((new_b[1]["volume"].as_f64().unwrap() - rail_volume).abs() < 1e-3 * rail_volume);
}

/// Everything a script must not be able to do, as a rule and as a code feature.
const HOSTILE: [(&str, &str, &str); 15] = [
    ("Forever", "let n = 0; loop { n += 1; }", "perations"),
    // not for ever, but more than the limits the server was started with (and less than the usual)
    (
        "Long",
        "let n = 0; while n < 60000 { n += 1; }",
        "perations",
    ),
    ("ArrayBomb", "let a = []; loop { a.push(1); }", "perations"),
    (
        "StringBomb",
        "let s = \"ab\"; loop { s += s; }",
        "too large",
    ),
    (
        "MapBomb",
        "let m = #{}; let i = 0; loop { m[`k${i}`] = i; i += 1; }",
        "perations",
    ),
    ("Deep", "fn f(n) { f(n + 1) } f(0)", "tack"),
    (
        "Overflow",
        "let a = 9223372036854775807; let b = a + 1;",
        "overflow",
    ),
    ("Zero", "let a = 1; let b = a / 0;", "ivision by zero"),
    ("File", "open(\"/etc/passwd\")", "unction"),
    ("Reads", "read_file(\"/etc/passwd\")", "unction"),
    ("Clock", "let t = timestamp();", "unction"),
    ("Import", "import \"other\" as o;", "import"),
    ("Eval", "eval(\"1 + 1\")", "eval"),
    ("Undefined", "nothing_called_this(1)", "nothing_called_this"),
    ("Syntax", "let = ;", "line"),
];

#[test]
fn a_script_that_means_harm_gets_nowhere_as_a_rule_or_as_a_code_feature() {
    let dir = scratch("rhai-hostile");
    let mut c = Client::start(&[
        "--project",
        dir.to_str().unwrap(),
        "--rule-operations",
        "100000",
        "--code-operations",
        "150000",
        "--rule-seconds",
        "5",
        "--code-seconds",
        "5",
    ]);
    let status = c.ok("script_status", json!({}));
    assert_eq!(status["limits"]["rules"]["operations"], 100_000);
    assert_eq!(status["limits"]["code_features"]["operations"], 150_000);
    let part = c.ok("part_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "width", "expression": 10}));
    c.ok("feature_add_primitive", json!({"a": 10, "b": 10, "c": 10}));
    let volume = |c: &mut Client| {
        bodies(c, &part)
            .iter()
            .map(|b| b["volume"].as_f64().unwrap())
            .sum::<f64>()
    };
    assert!((volume(&mut c) - 1000.0).abs() < 1e-6);

    for (name, source, said) in HOSTILE {
        // as a rule: what is not even a script is refused when it is written, with the line;
        // the rest is written and stopped when it runs
        if ["Syntax", "Import", "Eval"].contains(&name) {
            let e = c.err("rule_add", json!({"name": name, "source": source}));
            assert_eq!(e["code"], "script_error", "{name}");
            assert!(e["details"]["line"].as_u64().unwrap() >= 1, "{name}");
            assert!(e["message"].as_str().unwrap().contains(said), "{name}: {e}");
        } else {
            c.ok("rule_add", json!({"name": name, "source": source}));
            let r = c.ok("rule_run", json!({"rule": name}));
            let result = &r["results"][0];
            assert_eq!(result["ok"], false, "{name} as a rule");
            assert!(
                result["error"].as_str().unwrap().contains(said),
                "{name} as a rule: {}",
                result["error"]
            );
            assert!(result["line"].as_u64().unwrap() >= 1, "{name}: no line");
            c.ok("rule_remove", json!({"rule": name}));
        }

        // as a code feature: the feature does not build, says why, and the rest of the part stands
        c.ok("feature_add_code", json!({"name": name, "source": source}));
        let errors = c.ok("part_rebuild", json!({"doc": part}))["errors"].clone();
        assert!(
            errors
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["message"].as_str().unwrap().contains(said)),
            "{name} as a code feature: {errors}"
        );
        assert!(
            (volume(&mut c) - 1000.0).abs() < 1e-6,
            "{name}: the part stands"
        );
        c.ok("feature_remove", json!({"feature": name}));
    }
    assert!(
        c.ok("param_list", json!({}))["parameters"].is_array(),
        "the server is still there"
    );

    // what only a code feature can be asked, and what only a rule can be asked
    for (source, said) in [
        (
            "result(box(1, 1, 1).repeat(10001, 2));",
            "more than a script may make",
        ),
        ("result(helix(10, 1, 5000));", "more than 1000 turns"),
        ("cmd(\"document.save\", #{path: \"x\"});", "cmd"),
        ("result(box(1, 2));", "box"),
    ] {
        c.ok("feature_add_code", json!({"name": "Bad", "source": source}));
        let errors = c.ok("part_rebuild", json!({"doc": part}))["errors"].to_string();
        assert!(errors.contains(said), "{source}: {errors}");
        c.ok("feature_remove", json!({"feature": "Bad"}));
    }
    c.ok(
        "rule_add",
        json!({"name": "Writes", "source": "cmd(\"document.save\", #{path: \"x\"});"}),
    );
    let r = c.ok("rule_run", json!({"rule": "Writes"}));
    assert!(
        r["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("cannot call")
    );
    c.ok(
        "rule_set",
        json!({"rule": "Writes", "source": "cmd(\"feature.remove\", #{feature: 1});"}),
    );
    let r = c.ok("rule_run", json!({"rule": "Writes"}));
    assert!(
        r["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("cannot call"),
        "{r}"
    );
    assert!(!dir.join("x.sforge").exists(), "nothing was written");
    assert!(
        (volume(&mut c) - 1000.0).abs() < 1e-6,
        "nothing was removed"
    );
}

/// The numbers a script computes are the kernel's and the expression engine's.
#[test]
fn what_a_script_computes_is_what_the_kernel_and_the_expressions_compute() {
    let dir = scratch("rhai-numbers");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);

    // a solid built in a script has the volume the kernel gives the same solid as a feature
    let part = c.ok("part_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "feature_add_code",
        json!({"name": "Measure", "source": "result(box(1, 1, 1));\nlog(repr(box(7.5, 3.25, 11).volume), repr(cylinder(6.5, 9.75).volume), repr(sphere(4.125).volume), repr(torus(12.5, 2.25).volume));"}),
    );
    let log = c.ok("part_rebuild", json!({"doc": part}))["log"].to_string();
    let line = log
        .split("Measure: ")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let from_script: Vec<f64> = line.split(' ').map(|x| x.parse().unwrap()).collect();
    assert_eq!(from_script.len(), 4, "{log}");
    let mut from_kernel = Vec::new();
    for (kind, a, b, cc) in [
        ("box", 7.5, 3.25, 11.0),
        ("cylinder", 6.5, 9.75, 0.0),
        ("sphere", 4.125, 0.0, 0.0),
        ("torus", 12.5, 2.25, 0.0),
    ] {
        let p = c.ok("part_new", json!({}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        c.ok(
            "feature_add_primitive",
            json!({"doc": p, "kind": kind, "a": a, "b": b, "c": cc}),
        );
        let v = c.ok("part_measure", json!({"doc": p}))["bodies"][0]["volume"]
            .to_string()
            .parse::<f64>()
            .unwrap();
        from_kernel.push(v);
    }
    for (s, k) in from_script.iter().zip(&from_kernel) {
        assert_eq!(
            s.to_bits(),
            k.to_bits(),
            "script {s:e} against kernel {k:e}"
        );
    }

    // arithmetic in a rule is the arithmetic of an expression, to the last bit
    let doc = c.ok("part_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let source = r#"
        let n = 25;
        for i in 0..n {
            let x = ((i * 37) % 200) / 8.0 + 0.3125;      // 0.3 to 25
            let y = x * 1.7 + 0.5;
            params["a_sin" + i] = sin(radians(x));  params["b_sin" + i] = "sin(" + repr(x) + ")";
            params["a_cos" + i] = cos(radians(x));  params["b_cos" + i] = "cos(" + repr(x) + ")";
            params["a_tan" + i] = tan(radians(x));  params["b_tan" + i] = "tan(" + repr(x) + ")";
            params["a_sqrt" + i] = sqrt(x);         params["b_sqrt" + i] = "sqrt(" + repr(x) + ")";
            params["a_exp" + i] = exp(x / 8.0);     params["b_exp" + i] = "exp(" + repr(x / 8.0) + ")";
            params["a_ln" + i] = ln(x);             params["b_ln" + i] = "ln(" + repr(x) + ")";
            params["a_hyp" + i] = hypot(x, y);      params["b_hyp" + i] = "hypot(" + repr(x) + ", " + repr(y) + ")";
            params["a_atan2" + i] = degrees(atan2(y, x));  params["b_atan2" + i] = "atan2(" + repr(y) + ", " + repr(x) + ")";
            params["a_floor" + i] = floor(y);       params["b_floor" + i] = "floor(" + repr(y) + ")";
            params["a_sum" + i] = x * y + x / y - y;  params["b_sum" + i] = repr(x) + " * " + repr(y) + " + " + repr(x) + " / " + repr(y) + " - " + repr(y);
        }
    "#;
    c.ok(
        "rule_add",
        json!({"doc": doc, "name": "Numbers", "source": source}),
    );
    let r = c.ok("rule_run", json!({"doc": doc, "rule": "Numbers"}));
    assert_eq!(r["results"][0]["ok"], true, "{r}");
    let list = c.ok("param_list", json!({"doc": doc}));
    let value = |name: &str| -> f64 {
        list["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("no {name}"))["value"]
            .to_string()
            .parse()
            .unwrap()
    };
    let mut checked = 0;
    for f in [
        "sin", "cos", "tan", "sqrt", "exp", "ln", "hyp", "atan2", "floor", "sum",
    ] {
        for i in 0..25 {
            let (a, b) = (value(&format!("a_{f}{i}")), value(&format!("b_{f}{i}")));
            assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "{f} of case {i}: the script says {a:e}, the expression {b:e}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 250);
}

#[test]
fn the_server_takes_limits_for_scripts_and_refuses_ones_that_make_no_sense() {
    let binary = env!("CARGO_BIN_EXE_sf-mcp");
    for (args, said) in [
        (
            vec!["--rule-operations", "0"],
            "--rule-operations needs a whole number above 0",
        ),
        (
            vec!["--code-seconds", "soon"],
            "--code-seconds needs a whole number above 0",
        ),
        (
            vec!["--rule-seconds"],
            "--rule-seconds needs a whole number above 0",
        ),
    ] {
        let out = std::process::Command::new(binary)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(
            text.contains(said) && text.contains("--rule-operations <n>"),
            "{args:?}: {text}"
        );
    }
    // left alone, the limits are the usual
    let mut c = Client::start(&[]);
    let s = c.ok("script_status", json!({}));
    assert_eq!(s["limits"]["rules"]["operations"], 2_000_000);
    assert_eq!(s["limits"]["rules"]["seconds"], 10);
    assert_eq!(s["limits"]["code_features"]["operations"], 20_000_000);
    assert_eq!(s["limits"]["code_features"]["seconds"], 60);
}
