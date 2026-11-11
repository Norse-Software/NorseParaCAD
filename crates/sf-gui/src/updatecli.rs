//! `norseparacad update check|install`: the same answers as the MCP tools `update_check` /
//! `update_install` (both run `sf_update::run`, the code of the commands `update.check` /
//! `update.install`). Nothing is checked unless this is run, the tool is called or the button on
//! Home (or in About) is pressed. No window is opened.
//!
//! ```text
//! norseparacad update check            Norse ParaCAD 26.11.1-alpha is up to date (latest release: ...)
//! norseparacad update check --json     the JSON answer of update.check
//! norseparacad update install --yes    only from an AppImage; the new version runs from the next start
//! ```

use serde_json::{Value, json};

/// How to call it.
pub const USAGE: &str = "usage:
  norseparacad update check [--json]
  norseparacad update install --yes [--allow-downgrade] [--json]
check asks GitHub Releases once whether a newer version exists (changes nothing);
install downloads it, checks its signature and checksum and replaces the running AppImage
(the one before is kept as <file>.old). Nothing is ever checked unless you run this.";

/// What a run printed and its exit code (the program prints `out` on standard output and `err`
/// on standard error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub out: String,
    pub err: String,
    pub code: i32,
}

fn fail(v: &Value) -> String {
    format!(
        "{} ({})",
        v["error"].as_str().unwrap_or("the update failed"),
        v["code"].as_str().unwrap_or("error")
    )
}

/// `args` are the words after `update`. `call` runs a command by name (the program passes
/// `sf_update::run`; a test may pass another).
pub fn run_with(args: &[String], call: impl Fn(&str, &Value) -> Result<Value, String>) -> Run {
    let has = |f: &str| args.iter().any(|a| a == f);
    let known = ["--json", "--yes", "--allow-downgrade"];
    let usage = |why: &str| Run {
        out: String::new(),
        err: format!("{why}\n{USAGE}\n"),
        code: 2,
    };
    let Some(what) = args.first() else {
        return usage("norseparacad update: say check or install");
    };
    if let Some(bad) = args.iter().skip(1).find(|a| !known.contains(&a.as_str())) {
        return usage(&format!("norseparacad update: unknown option {bad}"));
    }
    let as_json = has("--json");
    let name = sf_core::APP_NAME;
    let answer = |v: Value, text: String| {
        if as_json {
            let code = if v["ok"] == json!(true) { 0 } else { 1 };
            Run {
                out: format!("{v:#}\n"),
                err: String::new(),
                code,
            }
        } else if v["ok"] != json!(true) {
            Run {
                out: String::new(),
                err: format!("norseparacad update: {}\n", fail(&v)),
                code: 1,
            }
        } else {
            Run {
                out: text,
                err: String::new(),
                code: 0,
            }
        }
    };
    match what.as_str() {
        "check" => {
            if has("--yes") || has("--allow-downgrade") {
                return usage(
                    "norseparacad update check: --yes and --allow-downgrade are for install",
                );
            }
            let v = match call("update.check", &json!({})) {
                Ok(v) => v,
                Err(e) => return usage(&e),
            };
            let (cur, latest) = (
                v["current"].as_str().unwrap_or(""),
                v["latest"].as_str().unwrap_or(""),
            );
            let mut text = String::new();
            if v["update_available"] == true {
                text.push_str(&format!("{name} {latest} is available (you have {cur}).\n"));
                if let Some(n) = v["release"]["notes"].as_str().filter(|n| !n.is_empty()) {
                    text.push_str(&format!("\n{n}\n\n"));
                }
                if v["can_install"] == true {
                    text.push_str("Install it: norseparacad update install --yes\n");
                } else {
                    let page = v["page_url"].as_str().unwrap_or("");
                    text.push_str(&format!("Download it from {page}\n"));
                }
            } else {
                text.push_str(&format!(
                    "{name} {cur} is up to date (latest release: {latest}).\n"
                ));
            }
            answer(v, text)
        }
        "install" => {
            if !has("--yes") {
                return usage(
                    "norseparacad update install replaces the AppImage: add --yes (run `norseparacad update check` first)",
                );
            }
            let req = json!({"confirm": true, "allow_downgrade": has("--allow-downgrade")});
            let v = match call("update.install", &req) {
                Ok(v) => v,
                Err(e) => return usage(&e),
            };
            let (ver, path) = (
                v["version"].as_str().unwrap_or(""),
                v["path"].as_str().unwrap_or(""),
            );
            let text = format!(
                "{name} {ver} is installed in {path}. Start the program again to use it.\n"
            );
            answer(v, text)
        }
        "-h" | "--help" | "help" => Run {
            out: format!("{USAGE}\n"),
            err: String::new(),
            code: 0,
        },
        other => usage(&format!("norseparacad update: unknown command {other:?}")),
    }
}

/// `norseparacad update ...` with the program's own settings.
pub fn run(args: &[String]) -> Run {
    run_with(args, sf_update::run)
}
