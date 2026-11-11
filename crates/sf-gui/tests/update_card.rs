#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The Check for updates card on the Home page and in the About window, with real pointer
//! events: every state is drawn with its words and buttons (idle, checking, up to date, newer
//! than the release, a newer release that can be installed, the same outside an AppImage,
//! downloading, installed, cancelled and failed), every button has a short and a long tip and a
//! real middle press shows the long one, and the whole way is walked against a small HTTP server
//! on 127.0.0.1 with a release signed by a test key: Check for updates, Update now (the fake
//! AppImage is replaced and the one before kept), Restart now (the program leaves the usual way and
//! names the new file to start; with an unsaved document the save question comes first, and
//! cancelling it keeps the program and forgets the restart). Nothing is started: a test window
//! starts no programs (`Shell::spawns_processes` is false).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use norse_update::sign::SecretKey;
use norse_update::{
    Check, Config, Error, ErrorKind, Feed, Installed, Phase, Relation, Release, Target,
    TrustedKeys, sums,
};
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::tips::{HINT, tip};
use sf_gui::updateui;

/// Where the card is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Home,
    About,
}

fn window(place: Place, dark: bool, scale: f32, size: egui::Vec2) -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.dark = dark;
    shell.ui_scale = scale;
    shell.home = place == Place::Home;
    shell.about_open = place == Place::About;
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(4);
    h
}

fn big(place: Place) -> Harness<'static, App> {
    window(place, true, 1.0, egui::vec2(1400.0, 1000.0))
}

fn release(version: &str, page: &str) -> Release {
    Release {
        version: version.into(),
        tag: version.into(),
        name: format!("Norse ParaCAD {version}"),
        notes: "## What is new\n- **Faster** fillets\n- Better [catalogue](https://example.org)"
            .into(),
        page_url: page.into(),
        prerelease: true,
        asset: Some(norse_update::Asset {
            name: format!("NorseParaCAD-{version}-x86_64.AppImage"),
            url: "https://example.org/a".into(),
            size: 10,
        }),
        sums: None,
        sig: None,
    }
}

fn checked(relation: Relation, latest: &str) -> Phase {
    Phase::Checked(Box::new(Check {
        current: "26.11.1-alpha".into(),
        release: release(
            latest,
            "https://github.com/Norse-Software/NorseParaCAD/releases/tag/x",
        ),
        relation,
    }))
}

/// A config with a test key and a fake AppImage in a temporary folder (so the card can install).
fn installable(h: &Harness<'static, App>, feed: Feed) -> (Config, PathBuf, tempfile::TempDir) {
    let key = SecretKey::from_seed("test-release", &[3; 32]).unwrap();
    let cfg = Config {
        current_version: "26.11.1-alpha".into(),
        feed,
        asset_pattern: sf_update::asset_pattern(),
        keys: TrustedKeys::parse(&key.public_line()).unwrap(),
        prerelease: true,
    };
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("NorseParaCAD-26.11.1-alpha-x86_64.AppImage");
    std::fs::write(&f, b"the running alpha").unwrap();
    updateui::set_for_test(
        &h.ctx,
        cfg.clone(),
        Target::from_env(Some(f.clone().into())),
    );
    (cfg, f, d)
}

/// The states, each with the words it must show and the buttons it must have.
fn states() -> Vec<(&'static str, Phase, Vec<&'static str>, Vec<&'static str>)> {
    vec![
        (
            "idle",
            Phase::Idle,
            vec![Box::leak(
                format!(
                    "You have version {}. Nothing is checked until you press the button.",
                    sf_core::DISPLAY_VERSION
                )
                .into_boxed_str(),
            )],
            vec!["Check for updates"],
        ),
        (
            "checking",
            Phase::Checking,
            vec!["Asking GitHub for the newest release..."],
            vec!["Cancel"],
        ),
        (
            "newer",
            checked(Relation::Newer, "26.12.1-alpha"),
            vec![
                "Version 26.12.1-alpha is available (you have 26.11.1-alpha).",
                "What is new\n• Faster fillets\n• Better catalogue",
            ],
            vec!["Update now", "Not now"],
        ),
        (
            "same",
            checked(Relation::Same, "26.11.1-alpha"),
            vec!["You have the newest version (26.11.1-alpha)."],
            vec!["Check again"],
        ),
        (
            "older",
            checked(Relation::Older, "26.10.1"),
            vec!["This version (26.11.1-alpha) is newer than the newest release (26.10.1)."],
            vec!["Check again"],
        ),
        (
            "downloading",
            Phase::Downloading {
                version: "26.12.1-alpha".into(),
                done: 52_428_800,
                total: 104_857_600,
            },
            vec!["Downloading version 26.12.1-alpha: 50.0 of 100.0 MB."],
            vec!["Cancel"],
        ),
        (
            "installed",
            Phase::Installed(Box::new(Installed {
                path: "/tmp/NorseParaCAD-26.11.1-alpha-x86_64.AppImage".into(),
                old: None,
                version: "26.12.1-alpha".into(),
                key: "test".into(),
            })),
            vec![
                "Version 26.12.1-alpha is installed.",
                "Restart the program to use it. The version before is kept next to it as a .old file.",
            ],
            vec!["Restart now", "Later"],
        ),
        (
            "cancelled",
            Phase::Failed(Error::new(ErrorKind::Cancelled, "cancelled")),
            vec!["Cancelled. Nothing was changed."],
            vec!["Check again"],
        ),
        (
            "network",
            Phase::Failed(Error::new(
                ErrorKind::Network,
                "api.github.com: connection refused",
            )),
            vec![
                "The update did not work.",
                "Could not reach GitHub. Check the internet connection.",
            ],
            vec!["Try again"],
        ),
        (
            "no release",
            Phase::Failed(Error::new(ErrorKind::NoRelease, "not found (404)")),
            vec!["No update was found.", "There is no published release yet."],
            vec!["Try again"],
        ),
        (
            "forged",
            Phase::Failed(Error::new(
                ErrorKind::BadSignature,
                "the signature by key `x` does not match",
            )),
            vec!["The signature of the release is not valid. Nothing was installed."],
            vec!["Try again", "Open release page"],
        ),
    ]
}

fn put(h: &mut Harness<'static, App>, p: Phase) {
    updateui::job(&h.ctx).set_phase(p);
    h.run_steps(3);
}

fn button_at(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_by_role_and_label(Role::Button, label).rect().center()
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    let at = button_at(h, label);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn key_of(label: &str) -> String {
    format!("update:{label}")
}

/// A real middle press on the button shows its long tip; the hover alone shows the short one.
fn long_tip_shows(h: &mut Harness<'static, App>, label: &str) -> Result<(), String> {
    let (short, long) = tip(&key_of(label)).ok_or_else(|| format!("{label}: no tip"))?;
    let at = button_at(h, label);
    if !h.ctx.content_rect().contains(at) {
        return Err(format!("{label} is off the screen at {at:?}"));
    }
    h.hover_at(at);
    h.run_steps(3);
    if h.query_by_label(short).is_none() || h.query_by_label(HINT).is_none() {
        return Err(format!("{label}: the hover shows no short tip"));
    }
    middle(h, at);
    h.run_steps(3);
    if h.query_by_label(long).is_none() {
        return Err(format!("{label}: the middle press shows no long tip"));
    }
    // away, so the next one starts clean
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(3);
    Ok(())
}

#[test]
fn every_state_is_drawn_with_its_words_and_buttons_and_every_button_has_a_long_tip() {
    let mut bad = Vec::new();
    for place in [Place::Home, Place::About] {
        let mut h = big(place);
        // the card can install in this window: a test key and a fake AppImage
        let (_cfg, _f, _d) = installable(&h, Feed::Url("http://127.0.0.1:9/repos/o/r".into()));
        h.get_by_label(updateui::TITLE);
        for (name, phase, words, buttons) in states() {
            put(&mut h, phase);
            for w in &words {
                if h.query_by_label(w).is_none() {
                    bad.push(format!("{place:?} {name}: no {w:?}"));
                }
            }
            for b in &buttons {
                if h.query_by_role_and_label(Role::Button, b).is_none() {
                    bad.push(format!("{place:?} {name}: no button {b:?}"));
                    continue;
                }
                if let Err(e) = long_tip_shows(&mut h, b) {
                    bad.push(format!("{place:?} {name}: {e}"));
                }
            }
            // and no button of another state
            for other in updateui::TIP_KEYS
                .iter()
                .map(|k| k.trim_start_matches("update:"))
            {
                if !buttons.contains(&other)
                    && h.query_by_role_and_label(Role::Button, other).is_some()
                {
                    bad.push(format!("{place:?} {name}: unexpected button {other:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_tip_key_of_the_card_has_both_lines() {
    for k in updateui::TIP_KEYS {
        let (short, long) = tip(k).unwrap_or_else(|| panic!("{k}"));
        assert!(
            short.len() <= 60 && long.len() <= 330 && long.ends_with('.'),
            "{k}"
        );
    }
}

#[test]
fn outside_an_appimage_a_newer_release_offers_only_the_release_page() {
    let mut h = big(Place::Home);
    let cfg = sf_update::config();
    updateui::set_for_test(&h.ctx, cfg, Target::from_env(None));
    put(&mut h, checked(Relation::Newer, "26.12.1-alpha"));
    h.get_by_label("This copy does not run from an AppImage, so it cannot update itself. Download the new version from the release page.");
    assert!(
        h.query_by_role_and_label(Role::Button, "Update now")
            .is_none()
    );
    click(&mut h, "Open release page");
    assert_eq!(
        updateui::opened_url(&h.ctx).as_deref(),
        Some("https://github.com/Norse-Software/NorseParaCAD/releases/tag/x")
    );
    // and a build that trusts no key says so, also from an AppImage
    let (cfg, f, _d) = installable(&h, Feed::Url("http://127.0.0.1:9/repos/o/r".into()));
    updateui::set_for_test(
        &h.ctx,
        Config {
            keys: TrustedKeys::new(),
            ..cfg
        },
        Target::from_env(Some(f.into())),
    );
    put(&mut h, checked(Relation::Newer, "26.12.1-alpha"));
    h.get_by_label("This copy trusts no release key, so it cannot install the update. Download it from the release page.");
    assert!(
        h.query_by_role_and_label(Role::Button, "Update now")
            .is_none()
    );
    h.get_by_role_and_label(Role::Button, "Open release page");
}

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

const NEW: &[u8] = b"#!/bin/sh\necho the next alpha\n";

/// A release of `99.1.1-alpha` signed by the test key of [`installable`].
fn publish() -> Feed {
    let routes: Routes = Arc::default();
    let base = serve(routes.clone());
    let key = SecretKey::from_seed("test-release", &[3; 32]).unwrap();
    let name = "NorseParaCAD-99.1.1-alpha-x86_64.AppImage";
    let d = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(d.path(), NEW).unwrap();
    let sums_text = sums::line(&sums::file_sha256(d.path()).unwrap(), name);
    let mut r = routes.lock().unwrap();
    r.insert("/dl/app".into(), NEW.to_vec());
    r.insert(
        "/dl/sig".into(),
        key.sign(sums_text.as_bytes()).into_bytes(),
    );
    r.insert("/dl/sums".into(), sums_text.clone().into_bytes());
    let rel = json!({"tag_name": "v99.1.1-alpha", "name": "Next", "body": "- **Faster** fillets", "html_url": format!("{base}/page"),
        "draft": false, "prerelease": true, "assets": [
            {"name": name, "browser_download_url": format!("{base}/dl/app"), "size": NEW.len()},
            {"name": "SHA256SUMS", "browser_download_url": format!("{base}/dl/sums"), "size": sums_text.len()},
            {"name": "SHA256SUMS.sig", "browser_download_url": format!("{base}/dl/sig"), "size": 100}]});
    r.insert(
        "/repos/o/r/releases?per_page=30".into(),
        json!([rel]).to_string().into_bytes(),
    );
    Feed::Url(format!("{base}/repos/o/r"))
}

fn wait(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Phase) -> bool) {
    let t = Instant::now();
    while !ok(&updateui::job(&h.ctx).phase()) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{what}: {:?}",
            updateui::job(&h.ctx).phase()
        );
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    h.run_steps(3);
}

#[test]
fn check_update_and_restart_with_the_mouse_against_a_local_server() {
    let mut h = big(Place::About);
    let (_cfg, f, d) = installable(&h, publish());
    click(&mut h, "Check for updates");
    wait(&mut h, "check", |p| !p.busy());
    h.get_by_label("Version 99.1.1-alpha is available (you have 26.11.1-alpha).");
    h.get_by_label("• Faster fillets");
    click(&mut h, "Update now");
    wait(&mut h, "install", |p| !p.busy());
    h.get_by_label("Version 99.1.1-alpha is installed.");
    assert_eq!(
        std::fs::read(&f).unwrap(),
        NEW,
        "the AppImage is the new one"
    );
    let mut old = f.clone().into_os_string();
    old.push(".old");
    assert_eq!(
        std::fs::read(&old).unwrap(),
        b"the running alpha",
        "the one before is kept"
    );
    assert_eq!(
        std::fs::read_dir(d.path()).unwrap().count(),
        2,
        "nothing else is left"
    );
    // Restart now: nothing unsaved, so the program leaves and names the file to start
    click(&mut h, "Restart now");
    h.run_steps(2);
    assert!(h.state().shell.quit, "the program leaves");
    assert_eq!(h.state().shell.update_restarted.as_ref(), Some(&f));
}

#[test]
fn restart_now_asks_about_unsaved_documents_and_cancel_keeps_the_program() {
    let mut h = big(Place::About);
    {
        let d = &mut h.state_mut().shell.docs[0];
        d.session = true;
        d.modified = true;
        d.id = Some("doc1".into());
    }
    put(
        &mut h,
        Phase::Installed(Box::new(Installed {
            path: "/tmp/x/NorseParaCAD-99.1.1-alpha-x86_64.AppImage".into(),
            old: None,
            version: "99.1.1-alpha".into(),
            key: "k".into(),
        })),
    );
    click(&mut h, "Restart now");
    h.run_steps(3);
    assert!(!h.state().shell.quit, "the save question comes first");
    h.get_by_label("Save changes to Part1.sforge?");
    assert!(h.state().shell.update_restart.is_some());
    click(&mut h, sf_gui::quitprompt::CANCEL);
    h.run_steps(3);
    assert!(!h.state().shell.quit);
    assert!(
        h.state().shell.update_restart.is_none(),
        "the restart is forgotten"
    );
    assert!(
        h.state().shell.update_restarted.is_none(),
        "nothing was started"
    );
    assert_eq!(
        h.state().shell.status,
        "Restart cancelled: the new version starts the next time."
    );
}

#[test]
fn cancel_stops_a_check_at_once() {
    let mut h = big(Place::Home);
    put(&mut h, Phase::Checking);
    click(&mut h, "Cancel");
    h.get_by_label("Cancelled. Nothing was changed.");
}
