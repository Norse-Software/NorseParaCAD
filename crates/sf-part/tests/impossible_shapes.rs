#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Through the features: what cannot be built is listed as an error and leaves the body as it
//! was, and a shell with no face picked is a wall round a closed hollow.

mod common;

use common::near;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const BLOCK: f64 = 40.0 * 30.0 * 20.0;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    ok(&r.call(&mut s, "part.new", json!({})).0);
    ok(&r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"a": 40, "b": 30, "c": 20}),
        )
        .0);
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

/// The messages of everything that does not build.
fn errors(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["message"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_shell_with_no_face_picked_is_a_closed_wall_and_survives_undo_save_and_reopen() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"thickness": 2}),
    ));
    let want = BLOCK - 36.0 * 26.0 * 16.0;
    assert!(errors(&r, &mut s).is_empty());
    assert!(near(volume(&r, &mut s), want), "{}", volume(&r, &mut s));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), BLOCK));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), want));

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("closed-shell-{}.sforge", std::process::id()));
    ok(&run(&r, &mut s, "document.save", json!({"path": path})));
    let mut again = Session::new();
    ok(&run(&r, &mut again, "document.open", json!({"path": path})));
    assert!(near(volume(&r, &mut again), want));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn what_cannot_be_built_is_an_error_and_the_body_stays() {
    for (command, args, part_of_message) in [
        (
            "feature.add_shell",
            json!({"faces": [{"where": {"facing": "top"}}], "thickness": 16}),
            "too thick",
        ),
        ("feature.add_shell", json!({"thickness": 10.5}), "too thick"),
        (
            "feature.add_fillet",
            json!({"all_edges": true, "radius": 10.5}),
            "no solid is left",
        ),
        (
            "feature.add_draft",
            json!({"faces": [{"where": {"facing": "right"}}], "angle_deg": 0.001}),
            "changes nothing",
        ),
    ] {
        let (r, mut s) = setup();
        let added = run(&r, &mut s, command, args.clone());
        let message = if added["ok"] == json!(true) {
            errors(&r, &mut s).join(" ")
        } else {
            added["error"]["message"].as_str().unwrap().to_owned()
        };
        assert!(
            message.contains(part_of_message),
            "{command} {args}: {message}"
        );
        assert!(
            near(volume(&r, &mut s), BLOCK),
            "{command} {args}: {}",
            volume(&r, &mut s)
        );
    }
}

/// The opening was picked on a rounded edge. With the rounding gone there is no such face:
/// the shell says so instead of quietly building a closed hollow.
#[test]
fn a_shell_whose_opening_is_gone_is_an_error_and_not_a_closed_hollow() {
    let (r, mut s) = setup();
    let fillet = ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 6}),
    ))["feature"]
        .clone();
    let on_the_round = 6.0 - 6.0 / 2f64.sqrt();
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [{"near": [20, on_the_round, 20.0 - on_the_round]}], "thickness": 1}),
    ));
    assert!(errors(&r, &mut s).is_empty(), "{:?}", errors(&r, &mut s));
    // by hand: the inner planes run on to the round face, 502.773 mm2 of hollow over 38 mm
    let v = volume(&r, &mut s);
    assert!((v - 4585.6).abs() < 0.1, "{v}");
    ok(&run(
        &r,
        &mut s,
        "feature.suppress",
        json!({"feature": fillet, "suppressed": true}),
    ));
    let e = errors(&r, &mut s);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("open faces no longer exist"), "{e:?}");
    assert!(near(volume(&r, &mut s), BLOCK), "{}", volume(&r, &mut s));
    // and it builds again when the rounding is back
    ok(&run(
        &r,
        &mut s,
        "feature.suppress",
        json!({"feature": fillet, "suppressed": false}),
    ));
    assert!(errors(&r, &mut s).is_empty());
}

/// Outwards from a rounded edge the builder gives the body back as it was. That is an error,
/// not a shell.
#[test]
fn a_shell_that_changes_nothing_is_an_error() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 6}),
    ));
    let q = 6.0 - 6.0 / 2f64.sqrt();
    let args =
        json!({"faces": [{"near": [20, q, 20.0 - q]}], "thickness": 2, "direction": "outward"});
    ok(&run(&r, &mut s, "feature.add_shell", args));
    let e = errors(&r, &mut s);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("came back unchanged"), "{e:?}");
}
