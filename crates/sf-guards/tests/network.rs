//! Network guard.
//!
//! Decision (Tux, 10 Nov 2026): the program touches the network only when the person presses
//! Check for updates (or runs `norseparacad update`, or an agent calls `update_check` /
//! `update_install`). So the one crate allowed to make a network request is `norse-update`, and in
//! it the one file `src/net.rs`; only `sf-update` and the window (`sf-gui`) may depend on it, and
//! the signing tool (feature `sign`) is never part of the program. Everything else stays
//! strict: no HTTP or TLS crate in any other manifest (also not as a dev-dependency), no TCP or
//! UDP socket in any other source file outside the tests, the test feed of `sf-update` exists in
//! debug builds only, and only the window's update card starts a background check.
//!
//! Never loosen this to get green: move the network code to `norse-update/src/net.rs` instead,
//! or ask Tux.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// Crates that speak to the network (HTTP clients and servers, TLS, WebSocket, DNS, QUIC).
const NETWORK_CRATES: [&str; 26] = [
    "ureq",
    "ureq-proto",
    "reqwest",
    "hyper",
    "hyper-util",
    "h2",
    "h3",
    "isahc",
    "curl",
    "curl-sys",
    "attohttpc",
    "minreq",
    "surf",
    "ehttp",
    "rustls",
    "native-tls",
    "openssl",
    "webpki-roots",
    "rustls-native-certs",
    "tungstenite",
    "tokio-tungstenite",
    "websocket",
    "trust-dns-resolver",
    "hickory-resolver",
    "quinn",
    "axum",
];

/// The only crate that may name one of them.
const NETWORK_CRATE_HOME: &str = "norse-update";

/// The crates that may depend on the updater.
const MAY_USE_THE_UPDATER: [&str; 2] = ["sf-update", "sf-gui"];

/// What in a source file opens a socket or makes a request.
const SOCKET_WORDS: [&str; 7] = [
    "std::net::",
    "TcpStream",
    "TcpListener",
    "UdpSocket",
    "ureq::",
    "reqwest::",
    "tokio::net::Tcp",
];

/// The one source file allowed to hold them.
const NETWORK_FILE: &str = "crates/norse-update/src/net.rs";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// `(section, dependency name, the whole line)` of a manifest, for the dependency tables.
fn dependencies(manifest: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut section = String::new();
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']).to_owned();
            continue;
        }
        if !section.ends_with("dependencies") {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches('"');
        // `name = { package = "other" }` names `other`
        let name = line
            .split("package")
            .nth(1)
            .and_then(|r| r.split('"').nth(1))
            .unwrap_or(key);
        out.push((section.clone(), name.to_owned(), line.to_owned()));
    }
    out
}

fn manifests(root: &Path) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let Ok(dir) = fs::read_dir(root.join("crates")) else {
        return v;
    };
    for e in dir.flatten() {
        let m = e.path().join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&m) {
            let name = text
                .lines()
                .find_map(|l| l.trim().strip_prefix("name = "))
                .unwrap_or("")
                .trim_matches('"')
                .to_owned();
            v.push((name, text));
        }
    }
    v.sort();
    v
}

fn manifest_violations(root: &Path) -> Vec<String> {
    let mut bad = Vec::new();
    for (krate, text) in manifests(root) {
        for (section, dep, line) in dependencies(&text) {
            if NETWORK_CRATES.contains(&dep.as_str()) && krate != NETWORK_CRATE_HOME {
                bad.push(format!(
                    "{krate}: [{section}] {dep} (network crates belong in {NETWORK_CRATE_HOME} only)"
                ));
            }
            if dep == NETWORK_CRATE_HOME && krate != NETWORK_CRATE_HOME {
                if !MAY_USE_THE_UPDATER.contains(&krate.as_str()) {
                    bad.push(format!(
                        "{krate}: [{section}] depends on {NETWORK_CRATE_HOME} (only {MAY_USE_THE_UPDATER:?} may)"
                    ));
                }
                if line.contains("sign") && !section.starts_with("dev-") {
                    bad.push(format!(
                        "{krate}: [{section}] turns on the signing tool of {NETWORK_CRATE_HOME}"
                    ));
                }
            }
        }
    }
    bad
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            // tests may run a local server; build output is not ours
            if !matches!(name.as_str(), "tests" | "target" | "benches") {
                walk(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// The text of a source file without its `#[cfg(test)] mod tests { ... }` (from that line on: the
/// modules of tests are kept at the end of a file in this repository).
fn without_test_module(text: &str) -> &str {
    match text.find("#[cfg(test)]\nmod tests") {
        Some(i) => &text[..i],
        None => text,
    }
}

fn source_violations(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    walk(&root.join("crates"), &mut files);
    files.sort();
    let mut bad = Vec::new();
    for f in files {
        let shown = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        if shown == NETWORK_FILE {
            continue;
        }
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        let body = without_test_module(&text);
        for (n, line) in body.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for w in SOCKET_WORDS {
                if code.contains(w) {
                    bad.push(format!("{shown}:{}: {w}", n + 1));
                }
            }
        }
    }
    bad
}

/// The test feed and target of `sf-update` are under `#[cfg(debug_assertions)]`, and a release
/// build's `feed_override` is `None`.
fn release_build_violations(root: &Path) -> Vec<String> {
    let mut bad = Vec::new();
    let Ok(text) = fs::read_to_string(root.join("crates/sf-update/src/lib.rs")) else {
        return vec!["crates/sf-update/src/lib.rs is missing".into()];
    };
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        let mut gated = |what: &str| {
            let above = i
                .checked_sub(1)
                .and_then(|j| lines.get(j))
                .map(|s| s.trim());
            if above != Some("#[cfg(debug_assertions)]") {
                bad.push(format!(
                    "sf-update lib.rs:{}: {what} is not under #[cfg(debug_assertions)]",
                    i + 1
                ));
            }
        };
        if t.starts_with("static FEED_OVERRIDE") || t.starts_with("static TARGET_OVERRIDE") {
            gated("an override");
        }
        if t.starts_with("pub fn set_feed_override") || t.starts_with("pub fn set_target_override")
        {
            gated("an override setter");
        }
        if t.starts_with("fn feed_override") {
            let above = i
                .checked_sub(1)
                .and_then(|j| lines.get(j))
                .map(|s| s.trim());
            let next = lines.get(i + 1).map(|s| s.trim());
            let release = above == Some("#[cfg(not(debug_assertions))]") && next == Some("None");
            if above != Some("#[cfg(debug_assertions)]") && !release {
                bad.push(format!(
                    "sf-update lib.rs:{}: feed_override must be debug-only, or None in a release build",
                    i + 1
                ));
            }
        }
    }
    let reads = text.matches("std::env::var(FEED_ENV)").count();
    let release_none = text.contains(
        "#[cfg(not(debug_assertions))]\nfn feed_override() -> Option<String> {\n    None\n}",
    );
    if reads != 1 || !release_none {
        bad.push(format!(
            "sf-update lib.rs: the feed variable is read {reads} times, and a release build's feed_override is {}",
            if release_none { "None" } else { "not None" }
        ));
    }
    bad
}

/// Only the update card of the window starts a background check, and only from its buttons.
fn start_violations(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    walk(&root.join("crates"), &mut files);
    let mut bad = Vec::new();
    for f in files {
        let shown = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        if shown.starts_with("crates/norse-update/") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        let body = without_test_module(&text);
        let starts = body.matches(".start_check(").count();
        let allowed = usize::from(shown == "crates/sf-gui/src/updateui.rs");
        if starts != allowed {
            bad.push(format!("{shown}: start_check is called {starts} times"));
        }
        // the download for an agent: only the command `update.install` starts it
        let updates = body.matches(".start_update(").count();
        let allowed = usize::from(shown == "crates/sf-update/src/lib.rs");
        if updates != allowed {
            bad.push(format!("{shown}: start_update is called {updates} times"));
        }
        if shown == "crates/sf-gui/src/updateui.rs" {
            // called from the buttons only: Check for updates, Check again, Try again
            let calls = body.matches("self.start_update_check(&ctx)").count();
            if calls != 4 {
                bad.push(format!(
                    "{shown}: start_update_check is called {calls} times (the four buttons that check)"
                ));
            }
            let lines: Vec<&str> = body.lines().collect();
            for (i, l) in lines.iter().enumerate() {
                if !l.contains("self.start_update_check(&ctx)") {
                    continue;
                }
                let above = i
                    .checked_sub(1)
                    .and_then(|j| lines.get(j))
                    .copied()
                    .unwrap_or("");
                if !l.trim_start().starts_with("self.start_update_check")
                    || !above.trim_start().starts_with("if button(ui, ")
                {
                    bad.push(format!("{shown}: start_update_check outside a button: {l}"));
                }
            }
        }
    }
    bad
}

#[test]
fn only_the_updater_may_speak_to_the_network() {
    let root = workspace_root();
    let mut bad = manifest_violations(&root);
    bad.extend(source_violations(&root));
    bad.extend(release_build_violations(&root));
    bad.extend(start_violations(&root));
    assert!(
        bad.is_empty(),
        "network outside the updater:\n{}",
        bad.join("\n")
    );
    // and the updater is really there, with its one network file and its built-in public key
    assert!(root.join(NETWORK_FILE).is_file());
    let keys = fs::read_to_string(root.join("crates/norse-update/release-keys.txt")).unwrap();
    assert!(
        keys.lines()
            .any(|l| l.starts_with("release norse-2026-11 ")),
        "the production public key"
    );
    assert!(
        !keys.to_lowercase().contains("secret "),
        "only public keys belong in release-keys.txt"
    );
}

/// Mutation check: the guard goes red for a network crate in another manifest, the signing tool
/// in the program, a crate that may not use the updater, a socket in another source file, a feed
/// override in a release build and a check started outside the card.
#[test]
fn the_guard_catches_planted_network_code() {
    let dir = std::env::temp_dir().join(format!("sf-network-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for c in ["sf-part", "sf-gui", "sf-cam", "sf-update"] {
        fs::create_dir_all(dir.join("crates").join(c).join("src")).unwrap();
        fs::create_dir_all(dir.join("crates").join(c).join("tests")).unwrap();
    }
    fs::write(
        dir.join("crates/sf-part/Cargo.toml"),
        "[package]\nname = \"sf-part\"\n\n[dependencies]\nreqwest = \"0.12\"\n\n[dev-dependencies]\nhttp = { package = \"hyper\", version = \"1\" }\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-gui/Cargo.toml"),
        "[package]\nname = \"sf-gui\"\n\n[dependencies]\nnorse-update = { path = \"../norse-update\", features = [\"sign\"] }\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-cam/Cargo.toml"),
        "[package]\nname = \"sf-cam\"\n\n[dependencies]\nnorse-update = { path = \"../norse-update\" }\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-cam/src/lib.rs"),
        "use std::net::TcpStream; // fine in a comment: TcpListener\nfn f() { let _ = TcpStream::connect(\"x:1\"); }\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-cam/tests/server.rs"),
        "use std::net::TcpListener;\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-part/src/lib.rs"),
        "fn f() {}\n#[cfg(test)]\nmod tests {\n    use std::net::TcpListener;\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-gui/src/home.rs"),
        "fn start(job: &Job) { job.start_check(cfg, || {}); }\n",
    )
    .unwrap();
    fs::write(
        dir.join("crates/sf-update/src/lib.rs"),
        "static FEED_OVERRIDE: X = X;\nfn feed_override() -> Option<String> {\n    std::env::var(FEED_ENV).ok()\n}\n",
    )
    .unwrap();
    let m = manifest_violations(&dir);
    assert!(
        m.iter()
            .any(|v| v.contains("sf-part: [dependencies] reqwest")),
        "{m:?}"
    );
    assert!(
        m.iter()
            .any(|v| v.contains("sf-part: [dev-dependencies] hyper")),
        "{m:?}"
    );
    assert!(
        m.iter()
            .any(|v| v.contains("sf-gui") && v.contains("signing tool")),
        "{m:?}"
    );
    assert!(
        m.iter().any(|v| v.contains("sf-cam") && v.contains("only")),
        "{m:?}"
    );
    let s = source_violations(&dir);
    assert_eq!(
        s,
        vec![
            "crates/sf-cam/src/lib.rs:1: std::net::".to_owned(),
            "crates/sf-cam/src/lib.rs:1: TcpStream".to_owned(),
            "crates/sf-cam/src/lib.rs:2: TcpStream".to_owned(),
        ],
        "tests and test modules may run a local server; comments do not count"
    );
    let r = release_build_violations(&dir);
    assert!(r.iter().any(|v| v.contains("an override")), "{r:?}");
    assert!(
        r.iter()
            .any(|v| v.contains("feed_override must be debug-only")),
        "{r:?}"
    );
    assert!(r.iter().any(|v| v.contains("not None")), "{r:?}");
    let st = start_violations(&dir);
    assert!(
        st.iter().any(|v| v.contains("crates/sf-gui/src/home.rs")),
        "{st:?}"
    );
    // the dependency reader
    let deps = dependencies(
        "[dependencies]\na = \"1\" # b = 2\nc = { package = \"d\" }\n[features]\ne = []\n",
    );
    let names: Vec<&str> = deps.iter().map(|(_, n, _)| n.as_str()).collect();
    assert_eq!(names, ["a", "d"]);
    let _ = fs::remove_dir_all(&dir);
}
