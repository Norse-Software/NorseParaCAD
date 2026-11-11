#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rules as a document keeps them, who may run them, and what a run does that the old
//! program's rules did not have to prove: numbers that go through an expression and back
//! unchanged, scripts that are stopped, and old scripts that are kept and not run.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_script::{Event, LANGUAGE, Limits, NOT_RUNNABLE, Rule, RuleSet, Trust, run_rule};

fn part(model: Value) -> Document {
    let mut doc = Document::new(DocKind::Part);
    doc.model = model.as_object().unwrap().clone();
    doc
}

fn simple() -> Document {
    part(
        json!({"parameters": [{"name": "width", "expression": "60", "unit": "mm", "comment": ""}],
                "features": [], "properties": {}}),
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-script-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// -- what a document keeps ------------------------------------------------------------------

fn old_rules() -> Value {
    json!([
        {"id": 1, "name": "Size", "source": "params.width = 5\n", "enabled": true,
         "on_rebuild": false, "on_open": false, "before_save": false, "watch": [], "button": true},
        {"id": 4, "name": "Keep", "source": "log(1)\n", "enabled": true, "on_rebuild": false,
         "on_open": false, "before_save": false, "watch": ["rise", "going"], "button": false,
         "note": "a key this version does not know"}
    ])
}

#[test]
fn the_old_programs_rules_are_read_and_written_back_as_they_were() {
    let model = json!({"units": "mm", "rules": old_rules(), "parameters": []});
    let model = model.as_object().unwrap();
    let set = RuleSet::from_model(model);
    assert_eq!(set.len(), 2);
    assert_eq!(set.rules[1].watch, ["rise", "going"]);
    assert!(set.rules[0].button);
    assert!(
        !set.rules[0].runnable(),
        "a rule of the old program is Python"
    );
    let mut out = model.clone();
    out.remove("rules");
    set.write_into(&mut out);
    assert_eq!(out["rules"], old_rules());
    // the key stays where the file had it
    let mut again = model.clone();
    set.write_into(&mut again);
    let keys: Vec<&String> = again.keys().collect();
    assert_eq!(keys, ["units", "rules", "parameters"]);
}

#[test]
fn a_document_without_rules_stays_without_the_key() {
    let model = json!({"units": "mm"});
    let mut model = model.as_object().unwrap().clone();
    let set = RuleSet::from_model(&model);
    assert!(set.is_empty());
    set.write_into(&mut model);
    assert!(model.get("rules").is_none());
    let mut set = set;
    set.add("", "log(1);");
    set.write_into(&mut model);
    assert_eq!(model["rules"].as_array().unwrap().len(), 1);
}

#[test]
fn a_rule_the_file_does_not_say_about_runs_on_rebuild_as_in_the_old_program() {
    let r = Rule::from_json(&json!({"id": 3, "name": "X", "source": ""})).unwrap();
    assert!(r.on_rebuild && r.enabled && !r.on_open && !r.before_save && !r.button);
    assert_eq!(r.triggers(), ["on_rebuild"]);
    let r = Rule::from_json(&json!({"watch": ["a", "b"], "on_rebuild": false, "on_open": true}))
        .unwrap();
    assert_eq!(r.triggers(), ["on_open", "watching a, b"]);
    assert_eq!(r.name, "Rule");
}

#[test]
fn rules_are_numbered_and_named_in_order_and_taken_away_by_number() {
    let mut set = RuleSet::from_model(json!({"rules": old_rules()}).as_object().unwrap());
    let a = set.add("", "1").id;
    let b = set.add("", "2").id;
    assert_eq!((a, b), (5, 6), "after the highest number there is");
    assert_eq!(set.rules[2].name, "Rule0");
    assert_eq!(set.rules[3].name, "Rule1");
    assert_eq!(set.rules[2].language, LANGUAGE);
    assert_eq!(set.rules[2].to_json()["language"], "rhai");
    assert_eq!(set.find("Keep").unwrap().id, 4);
    assert_eq!(set.find("5").unwrap().name, "Rule0");
    assert_eq!(set.buttons().len(), 1);
    assert!(set.remove(5));
    assert!(!set.remove(5));
    assert_eq!(set.len(), 3);
    assert_eq!(
        set.add("", "").name,
        "Rule0",
        "a name taken away is free again"
    );
}

#[test]
fn a_rule_in_the_old_language_is_kept_and_never_run() {
    let mut doc = simple();
    let rules = RuleSet::from_model(json!({"rules": old_rules()}).as_object().unwrap());
    let r = run_rule(&rules.rules[0], &mut doc, Limits::rule());
    assert!(!r.ok);
    assert_eq!(r.error, NOT_RUNNABLE);
    assert_eq!(
        doc.parameters().get("width").unwrap().expression,
        "60",
        "nothing was done"
    );
    // events pass it by, and say nothing
    let mut set = rules;
    set.rules[0].on_rebuild = true;
    assert!(
        set.run_event(&mut doc, Event::Rebuild, true, Limits::rule())
            .is_empty()
    );
}

// -- who may run them -----------------------------------------------------------------------

#[test]
fn a_document_from_a_disk_is_trusted_only_when_somebody_says_so() {
    let dir = scratch("trust");
    let store = dir.join("trusted.json");
    let mut trust = Trust::load(Some(store.clone()));
    let file = dir.join("work").join("part.sforge");
    // made here: it was written here
    assert!(trust.allows("doc1", None, false));
    // opened: not until allowed
    assert!(!trust.allows("doc2", Some(&file), true));
    trust.allow_document("doc2");
    assert!(trust.allows("doc2", Some(&file), true));
    assert!(
        !trust.allows("doc3", Some(&file), true),
        "one document, not all"
    );
    trust.forget_document("doc2");
    assert!(!trust.allows("doc2", Some(&file), true));
    // the server was told to run everything
    trust.allow_all = true;
    assert!(trust.allows("doc3", Some(&file), true));
    trust.allow_all = false;
    // a folder, for good, and kept in the user's own settings, not in a file of the document
    std::fs::create_dir_all(dir.join("work")).unwrap();
    trust.allow_folder(&dir.join("work")).unwrap();
    assert!(trust.allows("doc3", Some(&file), true));
    assert!(trust.allows(
        "doc4",
        Some(&dir.join("work").join("sub").join("deep.sforge")),
        true
    ));
    assert!(!trust.allows("doc5", Some(&dir.join("other").join("x.sforge")), true));
    let again = Trust::load(Some(store));
    assert!(
        again.allows("docX", Some(&file), true),
        "it is still trusted next time"
    );
    assert_eq!(again.folders().len(), 1);
}

#[test]
fn trusting_a_folder_with_nowhere_to_keep_it_says_so() {
    let mut trust = Trust::load(None);
    let e = trust.allow_folder(Path::new("/tmp")).unwrap_err();
    assert!(e.contains("nowhere"), "{e}");
}

#[test]
fn the_session_knows_which_documents_came_from_a_file() {
    let mut s = Session::new();
    let made = s.add_document(Document::new(DocKind::Part), None);
    let opened = s.add_document(
        Document::new(DocKind::Part),
        Some(PathBuf::from("/tmp/a.sforge")),
    );
    assert!(!s.arrived_from_disk(&made));
    assert!(s.arrived_from_disk(&opened));
    // saving a document made here does not make it a stranger
    s.mark_saved(&made, PathBuf::from("/tmp/b.sforge"));
    assert!(!s.arrived_from_disk(&made));
    s.close_document(&opened);
    assert!(!s.arrived_from_disk(&opened));
}

// -- numbers --------------------------------------------------------------------------------

/// A number set in a rule is kept as an expression and read back: the same 64 bits.
#[test]
fn a_number_a_rule_sets_comes_back_as_the_same_64_bits() {
    let mut doc = simple();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut values: Vec<f64> = vec![
        0.1,
        0.2,
        0.1 + 0.2,
        1.0 / 3.0,
        1e-5,
        1e16,
        123_456_789.123_456_79,
        2.5e-300,
        1e300,
        0.5,
        100.0,
        4.35,
    ];
    while values.len() < 3000 {
        let x = f64::from_bits(next());
        // any finite number that is not absurdly large or small, from the raw bits
        if x.is_finite() && x.abs() > 1e-290 && x.abs() < 1e290 {
            values.push(x);
        }
        values.push((next() % 2_000_000) as f64 / 1000.0 - 1000.0);
    }
    for (i, x) in values.iter().enumerate() {
        let source = format!("params[\"p\"] = x{i};\nlet back = params.p;\nback");
        // the number goes in as a variable of the script, as a script would compute it
        let rule = Rule::new(
            1,
            "Round trip",
            &format!(
                "let x{i} = {};\n{source}",
                sf_core::params::py_float_repr(*x)
            ),
        );
        let r = run_rule(&rule, &mut doc, Limits::rule());
        assert!(r.ok, "{x:e}: {}", r.error);
        let value = doc.parameters().get("p").unwrap().value;
        assert_eq!(value.to_bits(), x.to_bits(), "{x:e} came back as {value:e}");
    }
}

#[test]
fn a_whole_number_is_set_as_a_float_and_a_text_is_the_expression() {
    let mut doc = simple();
    let r = run_rule(
        &Rule::new(1, "n", "params.width = 3;\nparams[\"b\"] = \"width * 2\";"),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok, "{}", r.error);
    let t = doc.parameters();
    assert_eq!(t.get("width").unwrap().expression, "3.0");
    assert_eq!(t.get("b").unwrap().expression, "width * 2");
    assert_eq!(t.get("b").unwrap().value, 6.0);
}

#[test]
fn a_number_that_is_not_one_is_kept_as_text_the_expression_can_read_back_or_refuse() {
    let mut doc = simple();
    let r = run_rule(
        &Rule::new(1, "inf", "params.width = 1.0 / 0.0;"),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok, "{}", r.error);
    assert_eq!(doc.parameters().get("width").unwrap().expression, "inf");
}

// -- what a run does to a document ------------------------------------------------------------

#[test]
fn a_rule_that_never_ends_fails_and_leaves_what_it_had_done() {
    let mut doc = simple();
    let r = run_rule(
        &Rule::new(1, "Forever", "params.width = 9;\nloop { }\n"),
        &mut doc,
        Limits {
            operations: 10_000,
            ..Limits::rule()
        },
    );
    assert!(!r.ok);
    assert!(r.error.contains("perations"), "{}", r.error);
    assert_eq!(r.changed, ["width"]);
    assert_eq!(doc.parameters().get("width").unwrap().expression, "9.0");
    // and the document is a document still: it can be read, and the next rule runs
    let r = run_rule(
        &Rule::new(1, "Next", "params.width = params.width + 1.0;"),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok);
    assert_eq!(doc.parameters().get("width").unwrap().value, 10.0);
}

#[test]
fn a_rule_leaves_the_rest_of_the_model_as_it_was() {
    let mut doc = part(json!({
        "units": "mm", "unknown_key": [1, 2, {"a": null}],
        "parameters": [{"name": "width", "expression": "60", "unit": "mm", "comment": "wide", "extra": 7}],
        "features": [{"id": 1, "name": "Boss", "type": "extrude", "suppressed": false, "future": "kept"}],
        "properties": {"Title": "T"}
    }));
    let before = doc.model.clone();
    let r = run_rule(
        &Rule::new(
            1,
            "Look",
            "log(params.width, features.names(), props.Title);",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok);
    assert_eq!(r.output, "60.0 ['Boss'] T");
    assert_eq!(
        doc.model, before,
        "looking changes nothing, not even the order of keys"
    );
    run_rule(
        &Rule::new(1, "Set", "params.width = 61;"),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(doc.model["unknown_key"], before["unknown_key"]);
    assert_eq!(doc.model["features"], before["features"]);
    assert_eq!(
        doc.model["parameters"][0]["extra"], 7,
        "a key of a parameter this version does not know is kept"
    );
    assert_eq!(doc.model["parameters"][0]["comment"], "wide");
    let keys: Vec<&String> = doc.model.keys().collect();
    assert_eq!(
        keys,
        [
            "units",
            "unknown_key",
            "parameters",
            "features",
            "properties"
        ]
    );
}

#[test]
fn material_and_appearance_are_the_parts_and_a_drawing_has_none_to_set() {
    let mut doc = simple();
    let r = run_rule(
        &Rule::new(1, "m", "material(\"Steel, Mild\"); log(material());"),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok, "{}", r.error);
    assert_eq!(doc.model["material"], "Steel, Mild");
    assert_eq!(doc.model["density"].as_f64(), Some(7.85));
    let mut other = Document::new(DocKind::Cam);
    other.model.insert("parameters".into(), json!([]));
    let r = run_rule(
        &Rule::new(
            1,
            "m",
            "params[\"a\"] = 2; log(material(\"Steel, Mild\"), params.a);",
        ),
        &mut other,
        Limits::rule(),
    );
    assert!(r.ok, "{}", r.error);
    assert_eq!(
        r.output, " 2.0",
        "a sheet takes parameters, and has no material to set"
    );
    assert!(other.model.get("material").is_none());
}

#[test]
fn the_results_say_what_happened() {
    let mut doc = simple();
    let ok = run_rule(
        &Rule::new(1, "Ok", "params.width = 7;"),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(ok.summary(), "Ok set width");
    let quiet = run_rule(&Rule::new(1, "Quiet", "log(1);"), &mut doc, Limits::rule());
    assert_eq!(quiet.summary(), "Quiet ran");
    let bad = run_rule(
        &Rule::new(1, "Bad", "let a = 1;\nlet b = a / 0;"),
        &mut doc,
        Limits::rule(),
    );
    assert!(
        bad.summary().starts_with("Bad failed (line 2): "),
        "{}",
        bad.summary()
    );
    assert_eq!(bad.to_json()["ok"], false);
    assert_eq!(bad.to_json()["line"], 2);
    assert_eq!(ok.to_json()["changed"], json!(["width"]));
}

#[test]
fn a_watching_rule_sees_a_change_of_a_millionth_and_not_one_below_a_trillionth() {
    let mut doc = part(
        json!({"parameters": [{"name": "a", "expression": "10", "unit": "mm", "comment": ""}],
                              "features": [], "properties": {}}),
    );
    let mut set = RuleSet::default();
    let rule = set.add("Watch", "log(\"saw\", params.a);");
    rule.on_rebuild = false;
    rule.watch = vec!["a".to_owned()];
    let nudge = |doc: &mut Document, text: &str| {
        let mut t = doc.parameters();
        t.set_expression("a", text).unwrap();
        doc.set_parameters(&t);
    };
    let limits = Limits::rule();
    assert!(
        set.run_event(&mut doc, Event::Rebuild, true, limits)
            .is_empty(),
        "the first look sets the baseline"
    );
    nudge(&mut doc, "10.000001");
    assert_eq!(
        set.run_event(&mut doc, Event::Rebuild, true, limits).len(),
        1
    );
    nudge(&mut doc, "10.0000010000001");
    assert!(
        set.run_event(&mut doc, Event::Rebuild, true, limits)
            .is_empty(),
        "1e-13 is not a change"
    );
    nudge(&mut doc, "10.00001");
    assert_eq!(
        set.run_event(&mut doc, Event::Rebuild, true, limits).len(),
        1
    );
}

// -- forms ------------------------------------------------------------------------------------

fn asked(doc: &mut Document, source: &str, answers: Value) -> sf_script::RuleResult {
    let mode = match answers {
        Value::Null => sf_script::FormMode::Headless,
        a => sf_script::FormMode::Answers(a.as_object().unwrap().clone()),
    };
    sf_script::run_rule_with(&Rule::new(1, "Asks", source), doc, Limits::rule(), mode)
}

const FORM: &str = r#"
let ok = form("Size", [note("Say how big."), slider("width", 20, 200, 5), number("depth"),
                       choice("sides", ["1", "2"]), choice("material", ["Steel, Mild", "Aluminium 6061"])]);
log(ok);
"#;

#[test]
fn a_form_nobody_answers_says_what_it_asks_so_an_agent_can_answer_it() {
    let mut doc = simple();
    let r = asked(&mut doc, FORM, Value::Null);
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.output, "(form 'Size' not shown: no interface)\nFalse");
    assert_eq!(r.forms.len(), 1);
    let controls = r.forms[0]["controls"].as_array().unwrap();
    assert_eq!(r.forms[0]["title"], "Size");
    assert_eq!(
        controls
            .iter()
            .map(|c| c["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["note", "slider", "number", "choice", "choice"]
    );
    assert_eq!(controls[1]["low"], 20.0);
    assert_eq!(controls[1]["high"], 200.0);
    assert_eq!(controls[1]["step"], 5.0);
    assert_eq!(controls[1]["value"], 60.0, "where it stands now");
    assert_eq!(controls[3]["options"], json!(["1", "2"]));
    assert_eq!(r.to_json()["forms"][0]["title"], "Size");
}

#[test]
fn an_answered_form_takes_the_values_and_says_which_answers_nothing_asked_for() {
    let mut doc = simple();
    let r = asked(
        &mut doc,
        FORM,
        json!({"width": 100, "depth": 4.5, "sides": "2", "material": "Aluminium 6061", "colour": "red"}),
    );
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.output, "True");
    let t = doc.parameters();
    assert_eq!(t.get("width").unwrap().value, 100.0);
    assert_eq!(
        t.get("depth").unwrap().value,
        4.5,
        "a parameter the form names is made"
    );
    assert_eq!(
        t.get("sides").unwrap().expression,
        "2.0",
        "a choice that is a number is read as one"
    );
    assert_eq!(doc.model["material"], "Aluminium 6061");
    assert_eq!(r.unused_answers, ["colour"]);
    assert!(
        r.changed.contains(&"width".to_owned()) && r.changed.contains(&"material".to_owned()),
        "{:?}",
        r.changed
    );
    // what was not answered is where it was
    let mut again = simple();
    let r = asked(&mut again, FORM, json!({"depth": 1}));
    assert_eq!(again.parameters().get("width").unwrap().value, 60.0);
    assert!(r.unused_answers.is_empty());
}

#[test]
fn an_answer_a_control_cannot_take_is_an_error_that_says_why() {
    for (answers, said) in [
        (json!({"width": 500}), "outside 20.0 to 200.0"),
        (json!({"width": 19}), "outside 20.0 to 200.0"),
        (json!({"width": 102.5}), "not a step of 5.0 from 20.0"),
        (json!({"width": "wide"}), "is a number"),
        (json!({"sides": "3"}), "not one of 1, 2"),
        (
            json!({"material": "Unobtainium"}),
            "not one of Steel, Mild, Aluminium 6061",
        ),
        (json!({"depth": "deep"}), "is a number"),
    ] {
        let mut doc = simple();
        let r = asked(&mut doc, FORM, answers.clone());
        assert!(!r.ok, "{answers} was taken");
        assert!(r.error.contains(said), "{answers}: {}", r.error);
        assert_eq!(r.line, 2, "the line of the form");
    }
    // a choice that is not a number cannot set a parameter
    let mut doc = simple();
    let r = asked(
        &mut doc,
        "form(\"F\", choice(\"width\", [\"wide\", \"narrow\"]));",
        json!({"width": "wide"}),
    );
    assert!(r.error.contains("are numbers"), "{}", r.error);
}

#[test]
fn a_rule_that_ran_by_itself_never_asks() {
    let mut doc = simple();
    let rule = Rule::new(
        1,
        "Asks",
        "let ok = form(\"F\", slider(\"width\", 1, 100)); log(ok);",
    );
    let r = sf_script::run_rule_with(
        &rule,
        &mut doc,
        Limits::rule(),
        sf_script::FormMode::Automatic,
    );
    assert_eq!(r.output, "(form 'F' not shown: it ran by itself)\nFalse");
    assert_eq!(r.forms.len(), 1);
}

// -- components ---------------------------------------------------------------------------------

fn assembly() -> Document {
    let mut doc = Document::new(DocKind::Assembly);
    doc.model = json!({
        "units": "mm", "next_id": 3, "parameters": [], "constraints": [],
        "occurrences": [
            {"id": 1, "name": "Bolt:1", "ref": {"path": "bolt.sforge", "name": "bolt.sforge", "label": "bolt"},
             "placement": {"position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 0.0]},
             "grounded": false, "suppressed": false, "visible": true},
            {"id": 2, "name": "Bolt:2", "ref": {"path": "bolt.sforge", "name": "bolt.sforge", "label": "bolt"},
             "placement": {"position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0]},
             "grounded": true, "suppressed": false, "visible": true}
        ]
    })
    .as_object()
    .unwrap()
    .clone();
    doc
}

#[test]
fn a_quarter_turn_about_z_is_a_rotation_vector_of_a_quarter_turn_about_z() {
    let mut doc = assembly();
    let r = run_rule(
        &Rule::new(
            1,
            "Turn",
            "components[\"Bolt:1\"].place(5, 6, 7, 0, 0, 90);",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok, "{}", r.error);
    assert_eq!(r.changed, ["Bolt:1 placement"]);
    let o = &doc.model["occurrences"][0]["placement"];
    assert_eq!(o["position"], json!([5.0, 6.0, 7.0]));
    let w: Vec<f64> = o["rotation"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        w[0].abs() < 1e-12
            && w[1].abs() < 1e-12
            && (w[2] - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
        "{w:?}"
    );
    // left out, the rotation it had is kept
    let r = run_rule(
        &Rule::new(1, "Move", "components[\"Bolt:1\"].place(0, 0, 0);"),
        &mut doc,
        Limits::rule(),
    );
    assert!(r.ok);
    let w2 = doc.model["occurrences"][0]["placement"]["rotation"]
        .as_array()
        .unwrap()[2]
        .as_f64()
        .unwrap();
    assert!((w2 - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
}

#[test]
fn moving_by_nothing_still_says_it_was_placed_and_the_assembly_is_written_only_when_touched() {
    let mut doc = assembly();
    let before = doc.model.clone();
    let r = run_rule(
        &Rule::new(
            1,
            "Look",
            "log(components.len(), components[\"Bolt:2\"].grounded);",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(r.output, "2 True");
    assert_eq!(doc.model, before, "looking writes nothing");
    let r = run_rule(
        &Rule::new(1, "Nudge", "components[\"Bolt:1\"].move(0, 0, 0);"),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(r.changed, ["Bolt:1 placement"]);
    // a number that is not a number is an error with the line
    let r = run_rule(
        &Rule::new(
            1,
            "Bad",
            "let a = 1;\ncomponents[\"Bolt:1\"].move(\"far\", 0, 0);",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert!(!r.ok);
    assert_eq!(r.line, 2);
    assert!(r.error.contains("number"), "{}", r.error);
}

#[test]
fn like_finds_components_whatever_the_case_of_the_name_or_of_what_is_asked() {
    let mut doc = assembly();
    let r = run_rule(
        &Rule::new(
            1,
            "Find",
            "log(components.like(\"Bolt\").len(), components.like(\"BOLT:2\").len(), components.like(\"bolt\").len(), components.like(\"nut\").len());",
        ),
        &mut doc,
        Limits::rule(),
    );
    assert_eq!(r.output, "2 1 2 0");
}
