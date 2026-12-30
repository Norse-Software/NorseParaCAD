#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A session kept to a project folder (the check run, `--live`) still lets the person's own
//! window write where the person chose in its file dialog: Save, Save as, Save a copy, an export.
//! What an agent may write is not widened: an agent (over the socket or over stdio) and a caller
//! nobody named are still kept to the project folder.

mod common;

use common::scratch;
use serde_json::{Value, json};
use sf_mcp::start_session;

fn ok(r: &Value) -> &Value {
    assert_eq!(r["ok"], json!(true), "{r}");
    &r["result"]
}

fn refused(r: &Value) -> String {
    assert_eq!(r["ok"], json!(false), "{r}");
    r["error"]["code"].as_str().unwrap_or("").to_owned()
}

#[test]
fn the_person_writes_where_they_chose_and_an_agent_stays_in_the_project_folder() {
    let project = scratch("person-writes-project");
    let elsewhere = scratch("person-writes-elsewhere");
    let host = start_session(Some(project.clone()));
    ok(&host.call_as("gui", "part.new", json!({"title": "Pole"})));
    ok(&host.call_as(
        "gui",
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    ));

    // Save as, chosen in the window, outside the project folder: written
    let save_as = elsewhere.join("Moss_Pole.sforge");
    let r = host.call_as(
        "gui",
        "document.save",
        json!({"path": save_as.to_str().unwrap()}),
    );
    ok(&r);
    assert!(save_as.is_file(), "Save as wrote the file the person chose");
    // Save (the document now has that file): written again
    ok(&host.call_as("gui", "document.save", json!({})));
    // Save a copy and an export, also chosen in the window
    let copy = elsewhere.join("copy.sforge");
    ok(&host.call_as(
        "gui",
        "document.save_copy",
        json!({"path": copy.to_str().unwrap()}),
    ));
    assert!(copy.is_file());
    let step = elsewhere.join("pole.step");
    ok(&host.call_as(
        "gui",
        "part.export_step",
        json!({"path": step.to_str().unwrap()}),
    ));
    assert!(step.is_file());

    // an agent over the socket ("agent#N"), over stdio ("mcp"), and a caller nobody named
    // ("local") are kept to the project folder, as before
    for who in ["agent#1", "mcp", "local"] {
        let target = elsewhere.join(format!("{}.sforge", who.replace('#', "_")));
        let r = host.call_as(
            who,
            "document.save_copy",
            json!({"path": target.to_str().unwrap()}),
        );
        assert_eq!(refused(&r), "outside_project", "{who}: {r}");
        assert!(!target.exists(), "{who} wrote outside the project folder");
        let target = elsewhere.join(format!("{}.step", who.replace('#', "_")));
        let r = host.call_as(
            who,
            "part.export_step",
            json!({"path": target.to_str().unwrap()}),
        );
        assert_eq!(refused(&r), "outside_project", "{who}: {r}");
        assert!(!target.exists());
        let r = host.call_as(
            who,
            "document.save",
            json!({"path": elsewhere.join("taken.sforge").to_str().unwrap()}),
        );
        assert_eq!(refused(&r), "outside_project", "{who}: {r}");
        // inside the project folder an agent still writes
        ok(&host.call_as(
            who,
            "document.save_copy",
            json!({"path": format!("inside-{}.sforge", who.replace('#', "_"))}),
        ));
    }
    assert!(!elsewhere.join("taken.sforge").exists());
}
