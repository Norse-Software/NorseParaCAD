//! `norseparacad --selftest`: the program checks itself with no window and no GPU, and says what it
//! found. Used after an install, on a new machine, and by the release checklist. Each check makes
//! its own small thing and looks at the result; nothing is left behind.

use serde_json::{Value, json};

use crate::settings::Settings;
use crate::shortcuts::{ACTIONS, Keys, default_for};
use crate::tips::tip;

/// One thing looked at.
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// The start of the `detail` of a check that could not run here because an optional part is
/// not installed: it counts as green, and the report gives the reason as `"skipped"`.
pub const SKIPPED: &str = "skipped: ";

fn check(name: &'static str, r: Result<String, String>) -> Check {
    match r {
        Ok(detail) => Check {
            name,
            ok: true,
            detail,
        },
        Err(detail) => Check {
            name,
            ok: false,
            detail,
        },
    }
}

fn result(r: &Value) -> Result<&Value, String> {
    if r["ok"] == json!(true) {
        Ok(&r["result"])
    } else {
        Err(format!("{r}"))
    }
}

fn volume(r: &Value) -> f64 {
    r["bodies"][0]["volume"].as_f64().unwrap_or(0.0)
}

/// Every check, in order. Takes a few seconds.
pub fn run() -> Vec<Check> {
    let mut out = Vec::new();
    // one folder per call: two runs in one process (the tests) must not remove each other's files
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("sf-selftest-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let made = std::fs::create_dir_all(&dir);
    out.push(check(
        "a folder to work in",
        made.map(|()| dir.display().to_string())
            .map_err(|e| e.to_string()),
    ));
    let host = sf_mcp::start_session(Some(dir.clone()));
    let call = |name: &str, args: Value| host.call_as("selftest", name, args);

    out.push(check("a part with a box has the volume it should", {
        (|| {
            result(&call("part.new", json!({"title": "Selftest"})))?;
            result(&call(
                "feature.add_primitive",
                json!({"a": 60, "b": 40, "c": 30}),
            ))?;
            let m = call("part.measure", json!({}));
            let v = volume(result(&m)?);
            if (v - 72000.0).abs() < 1e-3 {
                Ok(format!("volume {v}"))
            } else {
                Err(format!("volume {v}, wanted 72000"))
            }
        })()
    }));

    out.push(check("a change is undone and done again", {
        (|| {
            result(&call(
                "feature.add_primitive",
                json!({"a": 100, "b": 100, "c": 100}),
            ))?;
            let two = volume(result(&call("part.measure", json!({})))?);
            result(&call("session.undo", json!({})))?;
            let one = volume(result(&call("part.measure", json!({})))?);
            result(&call("session.redo", json!({})))?;
            let again = volume(result(&call("part.measure", json!({})))?);
            result(&call("session.undo", json!({})))?;
            if (one - 72000.0).abs() < 1e-3 && two > one && (again - two).abs() < 1e-3 {
                Ok(format!("{two} -> {one} -> {again}"))
            } else {
                Err(format!(
                    "volumes {two}, {one} after the undo, {again} after the redo"
                ))
            }
        })()
    }));

    out.push(check("a document is saved, closed and opened again", {
        (|| {
            let path = dir.join("selftest.sforge");
            let saved = call("document.save", json!({"path": path.to_str()}));
            result(&saved)?;
            if !path.exists() {
                return Err("no file was written".into());
            }
            let id = call("document.list", json!({}));
            let id = result(&id)?["active"].as_str().unwrap_or("").to_owned();
            result(&call("document.close", json!({"doc": id, "discard": true})))?;
            result(&call("document.open", json!({"path": path.to_str()})))?;
            let v = volume(result(&call("part.measure", json!({})))?);
            if (v - 72000.0).abs() < 1e-3 {
                Ok(format!(
                    "{} bytes",
                    std::fs::metadata(&path).map_or(0, |m| m.len())
                ))
            } else {
                Err(format!("volume {v} after opening"))
            }
        })()
    }));

    out.push(check("a rule can be written and is listed", {
        (|| {
            result(&call(
                "rule.add",
                json!({"name": "Hello", "source": "log(\"hello\");\n"}),
            ))?;
            let list = call("rule.list", json!({}));
            let n = result(&list)?["rules"].as_array().map_or(0, Vec::len);
            if n == 1 {
                Ok("one rule".into())
            } else {
                Err(format!("{n} rules"))
            }
        })()
    }));

    out.push(check("a STEP file is written", {
        (|| {
            let path = dir.join("selftest.step");
            result(&call("part.export_step", json!({"path": path.to_str()})))?;
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            if size > 100 {
                Ok(format!("{size} bytes"))
            } else {
                Err("the file is empty".into())
            }
        })()
    }));

    out.push(check(
        "every key has a default and the settings read back",
        {
            let mut keys = Keys::default();
            let missing: Vec<&str> = ACTIONS
                .iter()
                .filter(|(a, _)| default_for(a).is_none())
                .map(|(a, _)| *a)
                .collect();
            if !missing.is_empty() {
                Err(format!("no default for {missing:?}"))
            } else {
                keys.load_from(&json!({}));
                let s = Settings::default();
                let mut back = Settings::default();
                back.load_from(&s.to_json());
                if back.keys == s.keys {
                    Ok(format!("{} actions", ACTIONS.len()))
                } else {
                    Err("the settings do not read back".into())
                }
            }
        },
    ));

    out.push(check("the buttons have their tooltips", {
        if tip("Extrude").is_some() && tip("Revolve").is_some() {
            Ok(format!("{} tips", crate::tips::TIPS.len()))
        } else {
            Err("tips are missing".into())
        }
    }));

    out.push(check("the credit line is there", {
        if sf_core::credits::ORIGIN_CREDIT.starts_with("Based on ") {
            Ok(sf_core::credits::ORIGIN_CREDIT.to_owned())
        } else {
            Err("the credit line is wrong".into())
        }
    }));

    // the optional mesher (F17.5): not installed is not a failure
    out.push(match sf_netgen::selftest() {
        sf_netgen::SelfTest::Passed(d) => check("mesh a cube with Netgen", Ok(d)),
        sf_netgen::SelfTest::Skipped(why) => {
            check("mesh a cube with Netgen", Ok(format!("{SKIPPED}{why}")))
        }
        sf_netgen::SelfTest::Failed(d) => check("mesh a cube with Netgen", Err(d)),
    });

    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The report as lines of JSON, and whether everything is well.
pub fn report(checks: &[Check]) -> (String, bool) {
    let mut s = String::new();
    for c in checks {
        let mut line =
            json!({"event": "selftest", "check": c.name, "ok": c.ok, "detail": c.detail});
        if let Some(why) = c.detail.strip_prefix(SKIPPED) {
            line["skipped"] = json!(why);
        }
        s.push_str(&format!("{line}\n"));
    }
    let ok = checks.iter().all(|c| c.ok);
    s.push_str(&format!(
        "{}\n",
        json!({"event": "selftest_done", "ok": ok, "checks": checks.len(),
               "version": env!("CARGO_PKG_VERSION")})
    ));
    (s, ok)
}

/// What the program leaves with: nothing wrong is 0.
pub fn exit_code(ok: bool) -> i32 {
    i32::from(!ok)
}
