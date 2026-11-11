#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The SpaceMouse support against the old program's own behaviour (`oracle/spacemouse.json`,
//! made by `oracle/export_spacemouse.py` from its `SpaceMouse` class): the shaping of a frame, the
//! axis maps and how they are measured, the daemon's byte stream, the raw reports, where the
//! socket may be, which devices are wanted, and whole polling sessions driven by pretend devices.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;
use sf_spacemouse::axes::{self, AxisMap};
use sf_spacemouse::io::{HidEntry, describe, is_multi_axis};
use sf_spacemouse::parse::{HidState, SpnavEvent, SpnavParser, spnav_socket_paths};
use sf_spacemouse::poll::{Backend, Event, PollInput, Poller};
use sf_spacemouse::settings::Settings;

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/spacemouse.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn six(v: &Value) -> [f64; 6] {
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 6, "{v}");
    [0, 1, 2, 3, 4, 5].map(|i| a[i].as_f64().unwrap())
}

fn near(a: &[f64; 6], b: &[f64; 6], what: &str) {
    for i in 0..6 {
        assert!((a[i] - b[i]).abs() < 1e-12, "{what}: {a:?} vs {b:?}");
    }
}

fn settings_of(v: &Value) -> Settings {
    let mut s = Settings::default();
    s.load(v);
    s
}

#[test]
fn the_constants_are_the_old_ones() {
    let o = oracle();
    let c = &o["constants"];
    assert_eq!(c["full_scale"].as_f64().unwrap(), sf_spacemouse::FULL_SCALE);
    assert_eq!(c["poll_ms"].as_u64().unwrap(), sf_spacemouse::POLL_MS);
    assert_eq!(c["rescan_ms"].as_u64().unwrap(), sf_spacemouse::RESCAN_MS);
    assert_eq!(
        c["daemon_deaf_polls"].as_u64().unwrap(),
        u64::from(sf_spacemouse::poll::DAEMON_DEAF_POLLS)
    );
    assert_eq!(c["dominance"].as_f64().unwrap(), axes::DOMINANCE);
    assert_eq!(c["min_peak"].as_f64().unwrap(), axes::MIN_PEAK);
    let vendors: Vec<u64> = c["vendor_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(vendors, sf_spacemouse::io::VENDOR_IDS.map(u64::from));
    let mut pids: Vec<u64> = sf_spacemouse::io::KNOWN_3D_PIDS
        .iter()
        .map(|p| u64::from(*p))
        .collect();
    pids.sort_unstable();
    let want: Vec<u64> = c["known_pids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(pids, want);
    for b in axes::BACKENDS {
        assert_eq!(axes::default_map(b).to_json(), c["default_maps"][b], "{b}");
    }
    let g: Vec<&str> = c["gestures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(g, axes::GESTURES);
}

#[test]
fn a_frame_is_shaped_as_the_old_program_shapes_it() {
    let o = oracle();
    let cases = o["shaping"].as_array().unwrap();
    assert_eq!(cases.len(), 310);
    for c in cases {
        let s = settings_of(&c["settings"]);
        near(
            &s.shaped(&six(&c["state"])),
            &six(&c["out"]),
            &format!("{}", c["settings"]),
        );
    }
}

#[test]
fn the_axis_maps_are_measured_and_refused_as_the_old_ones_are() {
    let o = oracle();
    let cases = o["derive_map"].as_array().unwrap();
    assert_eq!(cases.len(), 120);
    let (mut made, mut refused) = (0, 0);
    for c in cases {
        let measured: Vec<[f64; 6]> = c["measured"].as_array().unwrap().iter().map(six).collect();
        let (m, problems) = axes::derive_map(&measured);
        let want_problems: Vec<&str> = c["problems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        assert_eq!(problems, want_problems);
        match (&c["map"], m) {
            (Value::Null, None) => refused += 1,
            (w, Some(m)) => {
                assert_eq!(&m.to_json(), w);
                made += 1;
            }
            (w, m) => panic!("{w} vs {m:?}"),
        }
    }
    assert!(
        made > 20 && refused > 20,
        "{made} made, {refused} refused: both kinds are in the set"
    );
    for c in o["peak_vector"].as_array().unwrap() {
        let frames: Vec<[f64; 6]> = c["frames"].as_array().unwrap().iter().map(six).collect();
        assert_eq!(axes::peak_vector(&frames), six(&c["peak"]));
    }
    for c in o["axis_map"]["applies"].as_array().unwrap() {
        let m = AxisMap::from_json(&c["pairs"]).unwrap();
        near(&m.apply(&six(&c["raw"])), &six(&c["out"]), "apply");
    }
    for c in o["axis_map"]["bad"].as_array().unwrap() {
        assert_eq!(
            AxisMap::from_json(&c["data"]).is_some(),
            c["ok"].as_bool().unwrap(),
            "{}",
            c["data"]
        );
    }
}

#[test]
fn measured_maps_are_kept_per_device_and_found_again_the_way_the_old_program_does() {
    let o = oracle();
    let p = &o["profiles"];
    let dir = std::env::temp_dir().join(format!("sf-sm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.json");
    let _ = std::fs::remove_file(&file);
    let a = AxisMap::new([(1, 1), (0, -1), (2, 1), (3, 1), (4, -1), (5, 1)]).unwrap();
    let b = AxisMap::new([(0, -1), (1, 1), (2, 1), (3, 1), (4, 1), (5, 1)]).unwrap();
    assert!(axes::save_profile(
        &file,
        &axes::profile_key("hid", "Space Navigator"),
        &a
    ));
    assert!(axes::save_profile(
        &file,
        &axes::profile_key("spnav", ""),
        &b
    ));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved, p["file"]);
    let loaded = axes::load_profiles(&file);
    for r in p["resolve"].as_array().unwrap() {
        let got = axes::resolve(
            r["backend"].as_str().unwrap(),
            r["product"].as_str().unwrap(),
            &loaded,
        );
        assert_eq!(got.to_json(), r["map"], "{r}");
    }
    let keys: Vec<String> = vec![
        axes::profile_key("hid", ""),
        axes::profile_key("hid", "  Navigator "),
        axes::profile_key("spnav", ""),
    ];
    let want: Vec<&str> = p["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    assert_eq!(keys, want);
    // malformed data is ignored, not trusted
    let junk = dir.join("junk.json");
    std::fs::write(
        &junk,
        r#"{"hid": [[0,1],[0,1],[0,1],[0,1],[0,1],[0,1]], "spnav": [[1,1],[0,1],[2,1],[3,1],[4,1],[5,1]], "3": 4}"#,
    )
    .unwrap();
    let got: BTreeMap<String, Value> = axes::load_profiles(&junk)
        .into_iter()
        .map(|(k, v)| (k, v.to_json()))
        .collect();
    let want: BTreeMap<String, Value> = p["junk_loaded"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    assert_eq!(got, want);
    std::fs::write(&junk, "not json").unwrap();
    assert_eq!(
        axes::load_profiles(&junk).len() as u64,
        p["bad_file_loaded"].as_u64().unwrap()
    );
    assert_eq!(
        axes::load_profiles(&dir.join("none.json")).len() as u64,
        p["missing_file_loaded"].as_u64().unwrap()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_daemons_byte_stream_gives_the_old_programs_events_however_it_is_cut() {
    let o = oracle();
    let cases = o["spnav_stream"].as_array().unwrap();
    assert!(cases.len() >= 60);
    let hex = |s: &str| -> Vec<u8> {
        (0..s.len() / 2)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    };
    for c in cases {
        let mut p = SpnavParser::default();
        let mut got: Vec<Value> = Vec::new();
        let chunks = c["chunks"].as_array().unwrap();
        let mut reset_case = false;
        for (i, ch) in chunks.iter().enumerate() {
            let ch = ch.as_str().unwrap();
            if ch == "reset-then" {
                // a half record, forgotten, then a whole one
                p.feed(&[1, 2, 3]);
                p.reset();
                reset_case = true;
                continue;
            }
            let _ = i;
            for e in p.feed(&hex(ch)) {
                got.push(match e {
                    SpnavEvent::Motion(m) => serde_json::json!(["motion", m]),
                    SpnavEvent::Button { pressed, number } => {
                        serde_json::json!(["button", pressed, number])
                    }
                });
            }
        }
        let _ = reset_case;
        let want = c["events"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{c}");
        for (g, w) in got.iter().zip(want) {
            assert_eq!(g[0], w[0]);
            if g[0] == "motion" {
                for k in 0..6 {
                    assert_eq!(g[1][k].as_f64(), w[1][k].as_f64());
                }
            } else {
                assert_eq!(&g.as_array().unwrap()[1..], &w.as_array().unwrap()[1..]);
            }
        }
    }
}

#[test]
fn the_daemons_socket_is_looked_for_where_the_old_program_looks() {
    let o = oracle();
    for c in o["socket_paths"].as_array().unwrap() {
        let env: BTreeMap<String, String> = c["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        let get = |k: &str| env.get(k).cloned();
        let rc = c["rc_text"].as_str();
        let got = spnav_socket_paths(&get, rc);
        let want: Vec<&str> = c["paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        assert_eq!(got, want, "{c}");
    }
}

#[test]
fn raw_reports_are_read_as_the_old_program_reads_them() {
    let o = oracle();
    let runs = o["hid_reports"].as_array().unwrap();
    assert!(runs.len() >= 20);
    for run in runs {
        let mut s = HidState::default();
        let mut events: Vec<Value> = Vec::new();
        let mut state = [0.0; 6];
        for r in run["reports"].as_array().unwrap() {
            let bytes: Vec<u8> = r
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b.as_u64().unwrap() as u8)
                .collect();
            let d = s.consume(&bytes);
            for b in d.pressed {
                events.push(serde_json::json!(["button", b]));
            }
            if d.touched {
                events.push(serde_json::json!(["raw", "hid", s.raw]));
                state = axes::default_map("hid").apply(&s.raw);
            }
        }
        let want = run["events"].as_array().unwrap();
        assert_eq!(events.len(), want.len(), "{run}");
        for (g, w) in events.iter().zip(want) {
            assert_eq!(g[0], w[0]);
            if g[0] == "raw" {
                near(&six(&g[2]), &six(&w[2]), "raw frame");
            } else {
                assert_eq!(g, w);
            }
        }
        near(&state, &six(&run["state"]), "state");
        near(&s.raw, &six(&run["hid_raw"]), "hid_raw");
        let unknown: BTreeMap<String, u64> = s
            .unknown
            .iter()
            .map(|(k, v)| (k.to_string(), u64::from(*v)))
            .collect();
        let want_unknown: BTreeMap<String, u64> = run["unknown"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_u64().unwrap()))
            .collect();
        assert_eq!(unknown, want_unknown);
        assert_eq!(u64::from(s.buttons), run["buttons"].as_u64().unwrap());
        match (&run["last_frame"], &s.last_frame) {
            (Value::Null, None) => {}
            (w, Some((rep, payload))) => {
                assert_eq!(w[0].as_u64().unwrap(), u64::from(*rep));
                let p: Vec<u64> = w[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| b.as_u64().unwrap())
                    .collect();
                assert_eq!(p, payload.iter().map(|b| u64::from(*b)).collect::<Vec<_>>());
            }
            (w, g) => panic!("{w} vs {g:?}"),
        }
    }
}

#[test]
fn the_devices_wanted_and_their_names_are_the_old_programs() {
    let o = oracle();
    let f = &o["find_devices"];
    let entries: Vec<HidEntry> = f["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| HidEntry {
            path: PathBuf::new(),
            vendor_id: e["vendor_id"].as_u64().unwrap() as u16,
            product_id: e["product_id"].as_u64().unwrap() as u16,
            product: e["product_string"].as_str().unwrap().to_owned(),
            usage_page: e["usage_page"].as_u64().unwrap() as u32,
            usage: e["usage"].as_u64().unwrap() as u32,
            interface: e["interface_number"].as_i64().map(|n| n as i32),
        })
        .collect();
    let kept: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| is_multi_axis(e))
        .map(|(i, _)| i)
        .collect();
    let want: Vec<usize> = f["kept"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as usize)
        .collect();
    assert_eq!(kept, want);
    assert!(!kept.is_empty() && kept.len() < entries.len());
    for (e, d) in entries.iter().zip(f["describe"].as_array().unwrap()) {
        assert_eq!(describe(e), d.as_str().unwrap());
    }
}

/// A pretend raw interface: reports wait in a queue, and a poll drains at most 64.
struct Pretend {
    queues: Vec<Vec<Vec<u8>>>,
    spnav_frame: Option<[f64; 6]>,
    tdx_frame: Option<[f64; 6]>,
}

#[test]
fn whole_polling_sessions_come_out_as_the_old_machine_gives_them() {
    let o = oracle();
    let sessions = o["sessions"].as_array().unwrap();
    assert!(sessions.len() >= 40);
    let (mut moved_polls, mut deaf_sessions, mut buttons) = (0, 0, 0);
    for (n, sess) in sessions.iter().enumerate() {
        let mut settings = settings_of(&sess["settings"]);
        let interfaces = sess["interfaces"].as_u64().unwrap() as usize;
        let mut spnav_open = sess["spnav_open"].as_bool().unwrap();
        let tdx_open = sess["tdx_open"].as_bool().unwrap();
        let mut poller = Poller::new();
        poller.hid_product = "Space Navigator".into();
        if let Some(p) = sess["profile"].as_object() {
            for (k, v) in p {
                poller
                    .profiles
                    .insert(k.clone(), AxisMap::from_json(v).unwrap());
            }
        }
        let mut pretend = Pretend {
            queues: vec![Vec::new(); interfaces],
            spnav_frame: None,
            tdx_frame: None,
        };
        for (k, (step, want)) in sess["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(sess["log"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("session {n} step {k}");
            if let Some(h) = step.get("hid") {
                for (i, list) in h.as_array().unwrap().iter().enumerate() {
                    if i < interfaces {
                        for r in list.as_array().unwrap() {
                            pretend.queues[i].push(
                                r.as_array()
                                    .unwrap()
                                    .iter()
                                    .map(|b| b.as_u64().unwrap() as u8)
                                    .collect(),
                            );
                        }
                    }
                }
            }
            if let Some(v) = step.get("spnav_open") {
                spnav_open = v.as_bool().unwrap();
            }
            if let Some(v) = step.get("spnav") {
                pretend.spnav_frame =
                    (!v.is_null()).then(|| six(v).map(|x| x / sf_spacemouse::FULL_SCALE));
            }
            let mut spnav_buttons: Vec<u32> = step
                .get("spnav_buttons")
                .map(|b| {
                    b.as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_u64().unwrap() as u32)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(v) = step.get("tdx") {
                pretend.tdx_frame = (!v.is_null()).then(|| six(v));
            }
            if let Some(v) = step.get("enabled") {
                settings.enabled = v.as_bool().unwrap();
            }
            // what a poll finds: the driver is always asked, the daemon only when the driver said
            // nothing, and a raw interface gives up to 64 reports
            let tdx = pretend.tdx_frame.take();
            let mut input = PollInput {
                hid_open: interfaces > 0,
                spnav_open,
                tdx_open,
                tdx,
                ..PollInput::default()
            };
            // the daemon's news is offered every time; only a poll that asks the daemon uses it up
            input.spnav = pretend.spnav_frame;
            input.spnav_buttons.clone_from(&spnav_buttons);
            if tdx.is_none() && spnav_open {
                pretend.spnav_frame = None;
                spnav_buttons.clear();
            }
            // a disabled or unconnected poll returns before it reads anything
            if settings.enabled && (interfaces > 0 || spnav_open || tdx_open) {
                for q in &mut pretend.queues {
                    let take = q.len().min(64);
                    input.hid_reports.extend(q.drain(..take));
                }
            }
            let out = poller.poll(&settings, &input);
            match (&want["moved"], out.moved) {
                (Value::Null, None) => {}
                (w, Some(m)) => {
                    near(&m, &six(w), &at);
                    moved_polls += 1;
                }
                (w, m) => panic!("{at}: {w} vs {m:?}"),
            }
            let want_events = want["events"].as_array().unwrap();
            assert_eq!(
                out.events.len(),
                want_events.len(),
                "{at}: {:?} vs {want_events:?}",
                out.events
            );
            for (g, w) in out.events.iter().zip(want_events) {
                match g {
                    Event::Button(b) => {
                        assert_eq!(w[0], "button", "{at}");
                        assert_eq!(w[1].as_u64().unwrap(), u64::from(*b), "{at}");
                        buttons += 1;
                    }
                    Event::Raw(be, r) => {
                        assert_eq!(w[0], "raw", "{at}");
                        assert_eq!(w[1].as_str().unwrap(), be.key(), "{at}");
                        near(r, &six(&w[2]), &at);
                    }
                }
            }
            let c = want["counters"].as_array().unwrap();
            let got = [
                poller.frames,
                poller.tdx_frames,
                poller.spnav_frames,
                u64::from(poller.idle_frames),
                u64::from(poller.hid_only_polls),
                u64::from(poller.daemon_deaf),
            ];
            let want_c: Vec<u64> = c.iter().map(|v| v.as_u64().unwrap()).collect();
            assert_eq!(got.to_vec(), want_c, "{at}");
            near(&poller.state, &six(&want["state"]), &at);
        }
        deaf_sessions += u32::from(poller.daemon_deaf);
    }
    assert!(
        moved_polls > 100 && buttons > 5 && deaf_sessions >= 1,
        "{moved_polls} {buttons} {deaf_sessions}"
    );
    let _ = Backend::Hid;
}
