#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bridge tells a window which documents are open: when the bridge starts, and after every
//! command that opens, closes, saves, changes or switches one: with the file, whether there are
//! changes not saved, and which is active.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use sf_bridge::{Bridge, DocInfo, Update};
use sf_core::model::DocKind;
use sf_mcp::start_session;

/// The newest list of documents the bridge has sent, after waiting for `ok` to hold of one.
fn docs_until(b: &Bridge, ok: impl Fn(&[DocInfo]) -> bool) -> Vec<DocInfo> {
    let t = Instant::now();
    loop {
        let left = Duration::from_secs(15).saturating_sub(t.elapsed());
        assert!(!left.is_zero(), "waited for the right list of documents");
        if let Ok(Update::Docs(d)) = b.updates.recv_timeout(left)
            && ok(&d)
        {
            return d;
        }
    }
}

#[test]
fn the_list_of_documents_follows_what_commands_do() {
    let project = std::env::temp_dir().join(format!("sf-bridge-docs-{}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let host = Arc::new(start_session(Some(project.clone())));
    assert_eq!(host.call("part.new", json!({}))["ok"], json!(true));
    let b = Bridge::start(Arc::clone(&host), || {});
    // what is open when the bridge starts
    let d = docs_until(&b, |d| d.len() == 1);
    assert_eq!(
        (d[0].kind, d[0].active, d[0].dirty, d[0].path.clone()),
        (DocKind::Part, true, false, None)
    );
    let first = d[0].id.clone();
    // a second document of another kind is opened and active
    assert_eq!(host.call("assembly.new", json!({}))["ok"], json!(true));
    let d = docs_until(&b, |d| d.len() == 2 && d[1].active);
    assert_eq!(
        (d[0].id.clone(), d[0].active, d[1].kind),
        (first.clone(), false, DocKind::Assembly)
    );
    // going back to the first
    host.call("document.activate", json!({"doc": first}));
    let d = docs_until(&b, |d| d.len() == 2 && d[0].active);
    assert!(!d[1].active);
    // a change makes it dirty; saving makes it a file and clean
    host.call("feature.add_primitive", json!({"kind": "box"}));
    let d = docs_until(&b, |d| d[0].dirty);
    assert!(!d[1].dirty);
    let r = host.call("document.save", json!({"doc": first, "path": "kept"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let d = docs_until(&b, |d| !d[0].dirty && d[0].path.is_some());
    assert!(d[0].path.as_deref().unwrap().ends_with("kept.sforge"));
    // closing one leaves the other, which is active
    host.call("document.close", json!({"doc": first}));
    let d = docs_until(&b, |d| d.len() == 1);
    assert_eq!(d[0].kind, DocKind::Assembly);
    assert!(d[0].active);
    drop(b);
}
