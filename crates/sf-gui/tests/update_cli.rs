#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(debug_assertions)] // the test feed exists only in debug builds
//! `norseparacad update check|install`, the real program with no window, against a local server
//! that plays GitHub (`NORSE_PARACAD_UPDATE_FEED`, read by debug builds only): the words and the
//! JSON of a check, the 404 before the first release, `install` without `--yes`, outside an
//! AppImage, and from a (fake) AppImage with a release signed by a key this build does not
//! trust: refused, the file untouched.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use norse_update::sign::SecretKey;
use norse_update::sums;
use serde_json::{Value, json};

type Routes = Arc<Mutex<HashMap<String, Vec<u8>>>>;

fn serve(routes: Routes) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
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
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let body = routes.lock().unwrap().get(&path).cloned();
            let mut w = c;
            let _ = match body {
                Some(b) => {
                    let _ = write!(
                        w,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    );
                    w.write_all(&b)
                }
                None => w.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                ),
            };
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A feed with release 99.1.1-alpha signed by a key no build trusts.
fn feed_with_release() -> String {
    let routes: Routes = Arc::default();
    let base = serve(routes.clone());
    let key = SecretKey::from_seed("norse-2026-11", &[8; 32]).unwrap();
    let name = "NorseParaCAD-99.1.1-alpha-x86_64.AppImage";
    let d = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(d.path(), b"new").unwrap();
    let s = sums::line(&sums::file_sha256(d.path()).unwrap(), name);
    let mut r = routes.lock().unwrap();
    r.insert("/dl/app".into(), b"new".to_vec());
    r.insert("/dl/sums".into(), s.clone().into_bytes());
    r.insert("/dl/sig".into(), key.sign(s.as_bytes()).into_bytes());
    let rel = json!({"tag_name": "99.1.1-alpha", "body": "- **Faster** fillets", "html_url": format!("{base}/page"),
        "draft": false, "prerelease": true, "assets": [
            {"name": name, "browser_download_url": format!("{base}/dl/app"), "size": 3},
            {"name": "SHA256SUMS", "browser_download_url": format!("{base}/dl/sums"), "size": s.len()},
            {"name": "SHA256SUMS.sig", "browser_download_url": format!("{base}/dl/sig"), "size": 100}]});
    r.insert(
        "/repos/o/r/releases?per_page=30".into(),
        json!([rel]).to_string().into_bytes(),
    );
    format!("{base}/repos/o/r")
}

fn run(args: &[&str], feed: &str, appimage: Option<&Path>) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_norseparacad"));
    c.args(args)
        .env("NORSE_PARACAD_UPDATE_FEED", feed)
        .env_remove("APPIMAGE")
        .env_remove("APPDIR");
    if let Some(p) = appimage {
        c.env("APPIMAGE", p);
    }
    c.output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn check_says_what_it_found_in_words_and_in_json() {
    let feed = feed_with_release();
    let o = run(&["update", "check"], &feed, None);
    assert!(o.status.success(), "{}", err(&o));
    let text = out(&o);
    assert!(
        text.contains("Norse ParaCAD 99.1.1-alpha is available (you have 26.11.1-alpha)."),
        "{text}"
    );
    assert!(text.contains("• Faster fillets"), "{text}");
    // not an AppImage: the page, not the install command
    assert!(
        text.contains("Download it from http://127.0.0.1:"),
        "{text}"
    );
    let o = run(&["update", "check", "--json"], &feed, None);
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["latest"], "99.1.1-alpha");
    assert_eq!(v["update_available"], true);
    assert_eq!(v["can_install"], false);
    assert_eq!(v["target"]["code"], "not_appimage");
}

#[test]
fn before_the_first_release_the_check_says_there_is_none() {
    let empty = format!("{}/repos/o/r", serve(Arc::default()));
    let o = run(&["update", "check"], &empty, None);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("(no_release)"), "{}", err(&o));
    let o = run(&["update", "check", "--json"], &empty, None);
    assert_eq!(o.status.code(), Some(1));
    let v: Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["code"], "no_release");
}

#[test]
fn install_needs_yes_an_appimage_and_a_trusted_signature() {
    let feed = feed_with_release();
    let o = run(&["update", "install"], &feed, None);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("add --yes"), "{}", err(&o));
    let o = run(&["update", "install", "--yes"], &feed, None);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("(not_appimage)"), "{}", err(&o));
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    let o = run(&["update", "install", "--yes"], &feed, Some(&f));
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("(bad_signature)"), "{}", err(&o));
    assert_eq!(std::fs::read(&f).unwrap(), b"the running alpha");
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn unknown_words_and_options_are_refused_with_the_usage() {
    let feed = "http://127.0.0.1:9/repos/o/r";
    for args in [
        &["update"][..],
        &["update", "fetch"],
        &["update", "check", "--force"],
        &["update", "check", "--yes"],
    ] {
        let o = run(args, feed, None);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(err(&o).contains("usage:"), "{args:?}");
    }
    let o = run(&["update", "--help"], feed, None);
    assert!(o.status.success() && out(&o).contains("norseparacad update check"));
}
