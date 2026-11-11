//! The program's update settings and the commands `update.check` / `update.install` through the
//! command registry (as MCP and the window call them), against a small HTTP server on 127.0.0.1
//! that serves a GitHub-like release. Written for this program, not taken from the updater's own
//! tests: the version of this build, the file name, the feed, the confirmation, and what an
//! install does to a fake AppImage when the release is signed by a key this build does not trust.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(debug_assertions)] // the test feed exists only in debug builds

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use norse_update::sign::SecretKey;
use norse_update::{Config, ErrorKind, Feed, Relation, Target, TrustedKeys, Version, sums};
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry};
use sf_core::session::Session;

/// The overrides are for the whole process: one test at a time touches them.
static ONE: Mutex<()> = Mutex::new(());

fn one() -> MutexGuard<'static, ()> {
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;
/// Each request: the method and path, and its header lines.
type Hits = Arc<Mutex<Vec<(String, Vec<String>)>>>;

struct Server {
    base: String,
    routes: Routes,
    hits: Hits,
    /// While true, the release's SHA256SUMS is not answered (a slow download).
    held: Arc<AtomicBool>,
}

fn answer(conn: TcpStream, routes: &Routes, hits: &Hits, held: &AtomicBool) {
    let mut r = BufReader::new(conn.try_clone().unwrap());
    let mut first = String::new();
    if r.read_line(&mut first).is_err() {
        return;
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let mut headers = Vec::new();
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
            break;
        }
        headers.push(l.trim_end().to_owned());
    }
    hits.lock()
        .unwrap()
        .push((format!("{method} {path}"), headers));
    while path == "/dl/sums" && held.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let body = routes.lock().unwrap().get(&path).cloned();
    let mut w = conn;
    let _ = match body {
        Some(b) => {
            let _ = write!(
                w,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len()
            );
            w.write_all(&b)
        }
        None => {
            w.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        }
    };
}

impl Server {
    fn start() -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let routes: Routes = Arc::default();
        let hits: Hits = Arc::default();
        let held = Arc::new(AtomicBool::new(false));
        let (r2, h2, held2) = (routes.clone(), hits.clone(), held.clone());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                answer(c, &r2, &h2, &held2);
            }
        });
        Server {
            base: format!("http://127.0.0.1:{port}"),
            routes,
            hits,
            held,
        }
    }

    fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), body.into());
    }

    fn feed_url(&self) -> String {
        format!("{}/repos/Norse-Software/NorseParaCAD", self.base)
    }
}

const NEW: &[u8] = b"#!/bin/sh\necho the next alpha\n";

/// Publishes `tag` as a pre-release list (what an alpha build reads), the AppImage named like the
/// real ones, and SHA256SUMS signed by `signer`.
fn publish(s: &Server, tag: &str, signer: &SecretKey) -> String {
    let name = format!(
        "NorseParaCAD-{}-x86_64.AppImage",
        tag.trim_start_matches('v')
    );
    let d = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(d.path(), NEW).unwrap();
    let sums_text = sums::line(&sums::file_sha256(d.path()).unwrap(), &name);
    s.put("/dl/app", NEW);
    s.put("/dl/sums", sums_text.clone());
    s.put("/dl/sig", signer.sign(sums_text.as_bytes()));
    let rel = json!({"tag_name": tag, "name": format!("Norse ParaCAD {tag}"),
        "body": "## What is new\n- **Faster** fillets\n- A [new](https://example.org) catalogue part",
        "html_url": format!("{}/page/{tag}", s.base), "draft": false, "prerelease": true,
        "assets": [
            {"name": name, "browser_download_url": format!("{}/dl/app", s.base), "size": NEW.len()},
            {"name": "SHA256SUMS", "browser_download_url": format!("{}/dl/sums", s.base), "size": sums_text.len()},
            {"name": "SHA256SUMS.sig", "browser_download_url": format!("{}/dl/sig", s.base), "size": 100}]});
    s.put(
        "/repos/Norse-Software/NorseParaCAD/releases?per_page=30",
        json!([rel]).to_string(),
    );
    name
}

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    sf_update::register(&mut r);
    r
}

fn call(name: &str, args: Value) -> Value {
    let r = registry();
    let mut s = Session::new();
    r.call(&mut s, name, args).0
}

#[test]
fn this_build_is_an_alpha_named_like_its_appimage_and_asks_the_public_repository() {
    let _g = one();
    sf_update::set_feed_override(None);
    let v = sf_update::version();
    assert!(v.ends_with("-alpha"), "this tree is an alpha: {v}");
    // the same text as the AppImage's file name (tools/version.sh --file)
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = std::process::Command::new("bash")
        .arg(root.join("tools/version.sh"))
        .arg("--file")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), v);
    let name = format!("NorseParaCAD-{v}-x86_64.AppImage");
    assert!(norse_update::release::glob(
        &sf_update::asset_pattern(),
        &name
    ));
    assert!(!norse_update::release::glob(
        &sf_update::asset_pattern(),
        "NorseParaCAD-26.11.1-alpha-aarch64.AppImage"
    ));
    let c = sf_update::config();
    if std::env::var_os(sf_update::FEED_ENV).is_none() {
        assert_eq!(c.feed, Feed::github("Norse-Software", "NorseParaCAD"));
        assert_eq!(
            c.feed.page(),
            "https://github.com/Norse-Software/NorseParaCAD/releases/latest"
        );
    }
    assert!(c.prerelease);
    // the production key is built in
    assert!(c.can_install());
    assert!(c.keys.ids().any(|id| id == "norse-2026-11"));
}

#[test]
fn the_versions_of_this_program_are_ordered_as_releases_are() {
    let p = |s: &str| Version::parse(s).unwrap_or_else(|| panic!("{s}"));
    assert!(p("26.12.1-alpha") > p("26.11.1-alpha"));
    assert!(
        p("26.11.1") > p("26.11.1-alpha"),
        "the final release is newer than its alpha"
    );
    assert!(p("26.11.2-alpha") > p("26.11.1"));
    assert!(p("27.1.1-alpha") > p("26.12.9"));
    assert!(
        p("26.11.10-alpha") > p("26.11.9-alpha"),
        "numbers, not text"
    );
    assert!(
        p("v26.11.1-alpha") == p("26.11.1-alpha"),
        "a tag may start with v"
    );
    assert!(p("26.11.1-beta") > p("26.11.1-alpha"));
    assert!(
        Version::parse("26.11.1 alpha").is_none(),
        "the shown version is not a tag"
    );
}

#[test]
fn the_commands_are_in_the_registry_with_the_right_kinds() {
    let r = registry();
    let check = r.spec("update.check").unwrap();
    assert_eq!(check.kind, CommandKind::Read);
    assert!(!check.destructive && !check.writes_files);
    assert!(check.description.contains("norse-update"));
    let install = r.spec("update.install").unwrap();
    assert_ne!(install.kind, CommandKind::Read);
    assert!(
        install.destructive && install.writes_files,
        "a person beside an agent is asked"
    );
    assert_eq!(install.input_schema["required"], json!(["confirm"]));
}

#[test]
fn update_check_asks_the_feed_once_and_says_what_it_found() {
    let _g = one();
    let s = Server::start();
    let key = SecretKey::from_seed("test-release", &[4; 32]).unwrap();
    publish(&s, "99.12.1-alpha", &key);
    sf_update::set_feed_override(Some(s.feed_url()));
    let v = call("update.check", json!({}));
    sf_update::set_feed_override(None);
    assert_eq!(v["ok"], true, "{v}");
    let r = &v["result"];
    assert_eq!(r["current"], sf_update::version());
    assert_eq!(r["latest"], "99.12.1-alpha");
    assert_eq!(r["relation"], "newer");
    assert_eq!(r["update_available"], true);
    assert_eq!(
        r["release"]["notes"],
        "What is new\n• Faster fillets\n• A new catalogue part"
    );
    assert_eq!(r["release"]["signed"], true);
    let hits = s.hits.lock().unwrap().clone();
    assert_eq!(hits.len(), 1, "one request: {hits:?}");
    assert_eq!(
        hits[0].0,
        "GET /repos/Norse-Software/NorseParaCAD/releases?per_page=30"
    );
    // nothing but Host, User-Agent and Accept (and what HTTP/1.1 itself needs)
    for h in &hits[0].1 {
        let (k, val) = h.split_once(':').unwrap();
        let k = k.trim().to_ascii_lowercase();
        assert!(
            matches!(
                k.as_str(),
                "host" | "user-agent" | "accept" | "accept-encoding" | "connection"
            ),
            "header {h}"
        );
        if k == "user-agent" {
            assert_eq!(val.trim(), "norse-update");
        }
    }
}

#[test]
fn before_the_first_release_github_answers_404_and_the_check_says_so() {
    let _g = one();
    let s = Server::start();
    sf_update::set_feed_override(Some(s.feed_url()));
    let v = call("update.check", json!({}));
    sf_update::set_feed_override(None);
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "no_release", "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("No release"));
    assert_eq!(v["error"]["details"]["current"], sf_update::version());
}

#[test]
fn update_install_needs_confirm_and_an_appimage_and_a_trusted_signature() {
    let _g = one();
    let s = Server::start();
    // a key this build does not trust (the production key is the only one built in)
    let stranger = SecretKey::from_seed("norse-2026-11", &[9; 32]).unwrap();
    publish(&s, "99.12.1-alpha", &stranger);
    sf_update::set_feed_override(Some(s.feed_url()));
    // no confirm: refused before anything is asked
    let before = s.hits.lock().unwrap().len();
    let v = call("update.install", json!({"confirm": false}));
    assert_eq!(v["error"]["code"], "confirm_required", "{v}");
    let v = call("update.install", json!({}));
    assert_eq!(v["error"]["code"], "invalid_input", "{v}");
    assert_eq!(s.hits.lock().unwrap().len(), before, "nothing was fetched");
    // not an AppImage (APPIMAGE is not set in a test)
    sf_update::set_target_override(None);
    let v = call("update.install", json!({"confirm": true}));
    assert_eq!(v["error"]["code"], "not_appimage", "{v}");
    // a fake AppImage: the forged signature is refused and the file stays as it was
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    sf_update::set_target_override(Some(f.clone()));
    let v = call("update.install", json!({"confirm": true}));
    // (the download runs in the background: the forged signature is found there, and said by
    // update.status)
    assert_eq!(v["result"]["started"], true, "{v}");
    let v = finished();
    sf_update::set_target_override(None);
    sf_update::set_feed_override(None);
    assert_eq!(v["state"], "failed", "{v}");
    assert_eq!(v["code"], "bad_signature", "{v}");
    assert!(v["hint"].as_str().unwrap().contains("Do not install"));
    assert_eq!(std::fs::read(&f).unwrap(), b"the running alpha");
    let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "no .new or .old is left");
}

/// `update.status` once the update job is no longer busy.
fn finished() -> Value {
    let t = std::time::Instant::now();
    loop {
        let v = call("update.status", json!({}));
        assert_eq!(v["ok"], true, "{v}");
        if v["result"]["busy"] == false {
            return v["result"].clone();
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(60),
            "the update did not end: {v}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn update_install_answers_at_once_and_the_session_keeps_working_while_it_downloads() {
    // (an agent attached over MCP installs an update: its other commands must not wait for the
    // download, which runs on the session's thread no more)
    let _g = one();
    let s = Server::start();
    let stranger = SecretKey::from_seed("norse-2026-11", &[9; 32]).unwrap();
    publish(&s, "99.12.1-alpha", &stranger);
    s.held.store(true, Ordering::SeqCst);
    sf_update::set_feed_override(Some(s.feed_url()));
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    sf_update::set_target_override(Some(f.clone()));
    let host = sf_core::host::SessionHost::spawn(|| {
        let mut r = CommandRegistry::new();
        sf_core::command::register_core(&mut r);
        sf_update::register(&mut r);
        (r, Session::new())
    });
    let v = host.call("update.install", json!({"confirm": true}));
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["result"]["started"], true, "{v}");
    assert_eq!(v["result"]["poll"], "update.status");
    // the download is held by the server, and the session answers other commands meanwhile
    let t = std::time::Instant::now();
    while !s.hits.lock().unwrap().iter().any(|h| h.0 == "GET /dl/sums") {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(30),
            "the download never began"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let listed = host.call("commands.list", json!({"module": "update"}));
    assert_eq!(listed["ok"], true, "{listed}");
    let st = host.call("update.status", json!({}));
    assert_eq!(st["result"]["busy"], true, "{st}");
    assert_eq!(st["result"]["state"], "downloading", "{st}");
    assert_eq!(st["result"]["version"], "99.12.1-alpha", "{st}");
    // a second install while one runs is refused
    let again = host.call("update.install", json!({"confirm": true}));
    assert_eq!(again["error"]["code"], "busy", "{again}");
    // the server lets the download go on: it ends in the background, the file untouched
    s.held.store(false, Ordering::SeqCst);
    let v = finished();
    sf_update::set_target_override(None);
    sf_update::set_feed_override(None);
    assert_eq!(v["code"], "bad_signature", "{v}");
    assert_eq!(std::fs::read(&f).unwrap(), b"the running alpha");
}

#[test]
fn update_cancel_stops_a_download_and_leaves_the_program_as_it_was() {
    let _g = one();
    let s = Server::start();
    let stranger = SecretKey::from_seed("norse-2026-11", &[9; 32]).unwrap();
    publish(&s, "99.12.1-alpha", &stranger);
    s.held.store(true, Ordering::SeqCst);
    sf_update::set_feed_override(Some(s.feed_url()));
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    sf_update::set_target_override(Some(f.clone()));
    let v = call("update.install", json!({"confirm": true}));
    assert_eq!(v["result"]["started"], true, "{v}");
    let v = call("update.cancel", json!({}));
    assert_eq!(v["result"]["cancelled"], true, "{v}");
    assert_eq!(v["result"]["state"], "failed");
    assert_eq!(v["result"]["code"], "cancelled");
    s.held.store(false, Ordering::SeqCst);
    let v = finished();
    assert_eq!(v["code"], "cancelled", "{v}");
    // nothing more is said by the stopped download, and nothing is left beside the file
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(finished()["code"], "cancelled");
    sf_update::set_target_override(None);
    sf_update::set_feed_override(None);
    assert_eq!(std::fs::read(&f).unwrap(), b"the running alpha");
    let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "no .new or .old is left");
    // nothing runs any more: cancel again says so
    assert_eq!(
        call("update.cancel", json!({}))["result"]["cancelled"],
        false
    );
}

fn test_config(s: &Server, key: &SecretKey) -> Config {
    Config {
        current_version: "26.11.1-alpha".into(),
        feed: Feed::Url(s.feed_url()),
        asset_pattern: sf_update::asset_pattern(),
        keys: TrustedKeys::parse(&key.public_line()).unwrap(),
        prerelease: true,
    }
}

#[test]
fn a_release_signed_by_a_trusted_key_replaces_the_appimage_and_keeps_the_old_one() {
    let s = Server::start();
    let key = SecretKey::from_seed("test-release", &[5; 32]).unwrap();
    publish(&s, "26.12.1-alpha", &key);
    let cfg = test_config(&s, &key);
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    let t = Target::from_env(Some(f.clone().into()));
    let v = sf_update::install_json(&cfg, &t, true, false).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["version"], "26.12.1-alpha");
    assert_eq!(v["restart_needed"], true);
    assert_eq!(std::fs::read(&f).unwrap(), NEW);
    assert_eq!(
        std::fs::read(
            d.path()
                .join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage.old")
        )
        .unwrap(),
        b"the running alpha"
    );
    // the same version again is not newer
    let cfg = Config {
        current_version: "26.12.1-alpha".into(),
        ..cfg
    };
    let c = norse_update::check(&cfg).unwrap();
    assert_eq!(c.relation, Relation::Same);
    let e = norse_update::install(
        &cfg,
        &c.release,
        &t,
        false,
        &|_, _| {},
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotNewer);
}

#[test]
fn an_empty_key_list_still_checks_but_never_installs() {
    let s = Server::start();
    let key = SecretKey::from_seed("test-release", &[6; 32]).unwrap();
    publish(&s, "26.12.1-alpha", &key);
    let cfg = Config {
        keys: TrustedKeys::new(),
        ..test_config(&s, &key)
    };
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    let t = Target::from_env(Some(f.clone().into()));
    let v = sf_update::check_json(&cfg, &t);
    assert_eq!(v["ok"], true);
    assert_eq!(v["update_available"], true);
    assert_eq!(v["can_install"], false);
    let v = sf_update::install_json(&cfg, &t, true, false).unwrap();
    assert_eq!(v["code"], "no_trusted_keys", "{v}");
    assert_eq!(std::fs::read(&f).unwrap(), b"the running alpha");
}

#[test]
fn a_started_install_with_a_trusted_key_swaps_the_file_and_is_not_done_twice() {
    let s = Server::start();
    let key = SecretKey::from_seed("test-release", &[7; 32]).unwrap();
    publish(&s, "26.12.1-alpha", &key);
    let cfg = test_config(&s, &key);
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    let t = Target::from_env(Some(f.clone().into()));
    let job = norse_update::Job::new();
    let v = sf_update::start_install_json(&job, cfg.clone(), t.clone(), true, false).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["started"], true, "{v}");
    let started = std::time::Instant::now();
    while job.phase().busy() {
        assert!(started.elapsed() < std::time::Duration::from_secs(60));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let done = sf_update::phase_json(&job.phase());
    assert_eq!(done["state"], "installed", "{done}");
    assert_eq!(done["version"], "26.12.1-alpha");
    assert_eq!(done["restart_needed"], true);
    assert_eq!(std::fs::read(&f).unwrap(), NEW);
    // asked again in the same run of the program: what was installed is said, nothing is fetched
    let asked = s.hits.lock().unwrap().len();
    let again = sf_update::start_install_json(&job, cfg, t, true, false).unwrap();
    assert_eq!(again["state"], "installed", "{again}");
    assert!(again.get("started").is_none(), "{again}");
    assert_eq!(s.hits.lock().unwrap().len(), asked);
}
