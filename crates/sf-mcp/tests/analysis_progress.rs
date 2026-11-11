#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A long finite element check through the real server (wave 2B): the client is sent progress
//! notifications when it asks with a progress token, `session_progress` answers while the check
//! runs, and `session_cancel` (or the client cancelling its request) stops the check, which then
//! answers `cancelled` and leaves the part as it was. Skips (with `SKIPPED`) when the mesher
//! library is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use std::time::{Duration, Instant};

use common::Client;
use serde_json::{Value, json};

/// A block 100 x 50 x 50 of S235, held at one end, pushed at the other, meshed at 4 mm: many
/// seconds of meshing and solving.
fn large_block(c: &mut Client) {
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 100, "b": 50, "c": 50}),
    );
    c.ok(
        "analysis_set_options",
        json!({"material": "Steel S235", "method": "fem", "mesh_size": 4}),
    );
    c.ok(
        "analysis_add_support",
        json!({"face": {"near": [0, 25, 25]}}),
    );
    c.ok(
        "analysis_add_load",
        json!({"kind": "force", "face": {"near": [100, 25, 25]}, "magnitude": 1000, "direction": [0, 0, -1]}),
    );
}

/// Whether the mesher is missing (a tiny check says `mesher_unavailable`).
fn mesher_missing() -> bool {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok("analysis_set_options", json!({"material": "Steel S235"}));
    c.ok("analysis_add_support", json!({"face": {"near": [0, 5, 5]}}));
    c.ok(
        "analysis_add_load",
        json!({"kind": "force", "face": {"near": [10, 5, 5]}, "magnitude": 10, "direction": [0, 0, -1]}),
    );
    let (v, is_error) = c.tool("analysis_check", json!({"method": "fem"}));
    assert!(c.finish().success());
    if is_error && v["error"]["code"] == "mesher_unavailable" {
        assert!(
            std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
            "the mesher is required: {v}"
        );
        eprintln!("SKIPPED: {v}");
        return true;
    }
    assert!(!is_error, "{v}");
    false
}

/// Start the check with a progress token; gives its request id.
fn start_check(c: &mut Client) -> u64 {
    c.send_request(
        "tools/call",
        json!({"name": "analysis_check", "arguments": {}, "_meta": {"progressToken": "check-1"}}),
    )
}

/// Read until the answer to `id`, keeping the progress notifications and every other answer
/// (`early`: the check may answer before the cancel's own answer is read).
fn answer_of(c: &mut Client, id: u64, progress: &mut Vec<Value>, early: &mut Vec<Value>) -> Value {
    if let Some(at) = early.iter().position(|m| m["id"] == json!(id)) {
        return early.remove(at);
    }
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let Some(m) = c.next_message(left) else {
            panic!("no answer to {id}; other answers: {early:?}; progress: {progress:?}")
        };
        if m["method"] == "notifications/progress" {
            progress.push(m["params"].clone());
        } else if m["id"] == json!(id) {
            return m;
        } else if m.get("id").is_some() {
            early.push(m);
        }
    }
}

#[test]
fn a_long_check_sends_progress_and_stops_on_session_cancel() {
    if mesher_missing() {
        return;
    }
    let mut c = Client::start(&[]);
    large_block(&mut c);
    let before = c.ok("document_info", json!({}));
    let check = start_check(&mut c);
    // progress notifications until one from inside the meshing: the mesher points the process's
    // standard output at /dev/null while it works, and the protocol must get past that
    let mut progress: Vec<Value> = Vec::new();
    let mut early: Vec<Value> = Vec::new();
    let end = Instant::now() + Duration::from_secs(60);
    let meshing = |p: &Value| {
        p["message"]
            .as_str()
            .is_some_and(|m| m.starts_with("analysis.check: Meshing"))
    };
    while !progress.iter().any(meshing) {
        let left = end.saturating_duration_since(Instant::now());
        let m = c.next_message(left).expect("no progress notification");
        assert_ne!(
            m["id"],
            json!(check),
            "the check ended before a progress notification from the meshing: {m}"
        );
        if m["method"] == "notifications/progress" {
            progress.push(m["params"].clone());
        }
    }
    assert_eq!(progress[0]["progressToken"], "check-1");
    assert_eq!(progress[0]["total"], 100.0);
    assert!(
        progress[0]["message"]
            .as_str()
            .unwrap()
            .starts_with("analysis.check: "),
        "{}",
        progress[0]
    );
    // the session is busy, yet session_progress answers at once
    let asked = Instant::now();
    let p = c.send_request(
        "tools/call",
        json!({"name": "session_progress", "arguments": {}}),
    );
    let p = answer_of(&mut c, p, &mut progress, &mut early);
    assert!(
        asked.elapsed() < Duration::from_secs(2),
        "{:?}",
        asked.elapsed()
    );
    let jobs = &p["result"]["structuredContent"]["result"]["jobs"];
    assert_eq!(jobs[0]["command"], "analysis.check", "{p}");
    assert_eq!(jobs[0]["origin"], "mcp");
    // stop it
    let asked = Instant::now();
    let k = c.send_request(
        "tools/call",
        json!({"name": "session_cancel", "arguments": {}}),
    );
    let k = answer_of(&mut c, k, &mut progress, &mut early);
    assert_eq!(
        k["result"]["structuredContent"]["result"]["cancelled"],
        json!([jobs[0]["job"]])
    );
    let r = answer_of(&mut c, check, &mut progress, &mut early);
    let took = asked.elapsed();
    eprintln!(
        "cancelled after {took:?}; {} progress notifications",
        progress.len()
    );
    assert!(took < Duration::from_millis(1500), "{took:?}");
    let r = &r["result"];
    assert_eq!(r["isError"], true, "{r}");
    assert_eq!(r["structuredContent"]["error"]["code"], "cancelled");
    assert_eq!(r["structuredContent"]["error"]["message"], "Cancelled.");
    // the progress went forward, never back
    let values: Vec<f64> = progress
        .iter()
        .map(|p| p["progress"].as_f64().unwrap())
        .collect();
    assert!(values.windows(2).all(|w| w[1] >= w[0]), "{values:?}");
    // the part is as it was, and nothing is left running
    assert_eq!(c.ok("document_info", json!({})), before);
    assert_eq!(c.ok("session_progress", json!({}))["running"], 0);
    assert!(c.finish().success());
}

#[test]
fn a_client_that_cancels_its_request_stops_the_check() {
    if mesher_missing() {
        return;
    }
    let mut c = Client::start(&[]);
    large_block(&mut c);
    let check = start_check(&mut c);
    // wait until the check is under way, then cancel the request itself
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let m = c.next_message(left).expect("no progress notification");
        if m["method"] == "notifications/progress" {
            break;
        }
    }
    let asked = Instant::now();
    c.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                   "params": {"requestId": check, "reason": "the test gives up"}}),
    );
    // the check stops (the server may or may not answer a cancelled request): the session is
    // free again within about a second
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let p = c.ok("session_progress", json!({}));
        if p["running"] == 0 {
            break;
        }
        assert!(Instant::now() < end, "still running: {p}");
        std::thread::sleep(Duration::from_millis(20));
    }
    let took = asked.elapsed();
    eprintln!("stopped {took:?} after the client cancelled");
    assert!(took < Duration::from_millis(1500), "{took:?}");
    // the session answers commands that need it again
    let info = c.ok("document_info", json!({}));
    assert!(info["features"].is_array(), "{info}");
    assert!(c.finish().success());
}
