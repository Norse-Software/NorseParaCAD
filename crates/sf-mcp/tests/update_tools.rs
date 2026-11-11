#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `update_check` and `update_install` through the real server: listed with the right hints
//! (the check only reads; the install is destructive and left out of a read-only server), named
//! in the instructions, and answering against a local server that plays GitHub (a debug build
//! reads `NORSE_PARACAD_UPDATE_FEED`). Starting the server asks nothing of the feed.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use common::Client;
use serde_json::json;

/// A feed that answers 404 to everything and counts what it was asked.
fn empty_feed() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut first = String::new();
            let _ = r.read_line(&mut first);
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                    break;
                }
            }
            s2.lock().unwrap().push(first.trim().to_owned());
            let mut w = c;
            let _ = w.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (format!("http://127.0.0.1:{port}/repos/o/r"), seen)
}

#[test]
fn the_tools_are_listed_and_said_in_the_instructions() {
    for must in [
        "`update_check`",
        "`update_install`",
        "`confirm: true`",
        "norse-update",
    ] {
        assert!(sf_mcp::INSTRUCTIONS.contains(must), "{must}");
    }
    assert!(sf_mcp::INSTRUCTIONS.contains("nothing is checked by itself"));
    let mut c = Client::start(&[]);
    let v = c.request("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap();
    let find = |n: &str| tools.iter().find(|t| t["name"] == n).cloned();
    let check = find("update_check").expect("update_check");
    assert_eq!(check["annotations"]["readOnlyHint"], true);
    let install = find("update_install").expect("update_install");
    assert_eq!(install["annotations"]["readOnlyHint"], false);
    assert_eq!(install["annotations"]["destructiveHint"], true);
    assert_eq!(install["inputSchema"]["required"], json!(["confirm"]));
    c.finish();
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"update_check".to_owned()));
    assert!(
        !names.contains(&"update_install".to_owned()),
        "a read-only server installs nothing"
    );
    r.finish();
}

// (a release build has no test feed and would ask GitHub)
#[cfg(debug_assertions)]
#[test]
fn the_server_asks_the_feed_only_when_the_tool_is_called() {
    let (feed, seen) = empty_feed();
    let mut c = Client::start_env(&[], &[("NORSE_PARACAD_UPDATE_FEED", &feed)]);
    // starting, listing the tools and an ordinary command ask nothing of the feed
    let _ = c.request("tools/list", json!({}));
    let _ = c.ok("commands_list", json!({"module": "update"}));
    std::thread::sleep(std::time::Duration::from_millis(200));
    let asked = seen.lock().unwrap().clone();
    assert!(asked.is_empty(), "{asked:?}");
    // the check: one GET, and the 404 of a repository with no release yet is said plainly
    let e = c.err("update_check", json!({}));
    assert_eq!(e["code"], "no_release", "{e}");
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["GET /repos/o/r/releases?per_page=30 HTTP/1.1".to_owned()]
    );
    // the install wants confirm, and outside an AppImage it is refused
    let e = c.err("update_install", json!({"confirm": false}));
    assert_eq!(e["code"], "confirm_required", "{e}");
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "a refused install asks nothing"
    );
    c.finish();
}
