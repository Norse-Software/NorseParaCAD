//! `sf-mcp`: the Norse ParaCAD MCP server on standard input and output.
//!
//! ```text
//! sf-mcp [--project <folder>] [--read-only] [--allow-scripts]
//! sf-mcp [--all-tools] --attach [<folder>]
//! ```
//!
//! Standard output carries the protocol and nothing else; messages for people go
//! to standard error.

use std::path::PathBuf;
use std::sync::Arc;

use rmcp::ServiceExt;
use sf_mcp::{ForgeServer, Policy, ScriptLimits, start_session_edition};

const USAGE: &str = "\
sf-mcp: the Norse ParaCAD MCP server (standard input and output)

usage: sf-mcp [--project <folder>] [--read-only] [--allow-scripts]
               [--rule-operations <n>] [--rule-seconds <n>] [--code-operations <n>] [--code-seconds <n>]

  --project <folder>  files are written only inside this folder; relative paths are
                      relative to it (default: the working folder, with no limit)
  --read-only         refuse every command that changes a document or writes a file
  --allow-scripts     run the rules of every document, also of files you did not write
                      (without it a document from a file keeps its rules to itself)
  --rule-operations <n>, --rule-seconds <n>
                      how much a rule may take before it is stopped (2000000 operations, 10 s)
  --code-operations <n>, --code-seconds <n>
                      the same for a code feature (20000000 operations, 60 s)
  --attach [<folder>] work in the session of a Norse ParaCAD window that is already open, instead
                      of a session of its own: connects to its socket (the folder defaults to
                      $SF_RUN_DIR, or $XDG_RUNTIME_DIR/norseparacad). What you change shows in the
                      window, in its undo stack, and the person decides how much you may change.
  --all-tools         list every command as a tool of its own (over a million characters); without
                      it the client gets a short list that finds, explains and runs them all.
                      With --attach, give it first
  --edition <name>    `full` (the default) or `basic`: basic leaves out what only industry uses
                      (cutting sheet stock on a machine); nothing is removed from the program
  -V, --version       say the program and its version
  -h, --help          show this text";

#[tokio::main]
async fn main() {
    let mut project: Option<PathBuf> = None;
    let mut policy = Policy::default();
    let mut allow_scripts = false;
    let mut all_tools = false;
    let mut limits = ScriptLimits::default();
    let mut edition = sf_core::command::Edition::Full;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--project" => match args.next() {
                Some(p) => project = Some(PathBuf::from(p)),
                None => return usage_error("--project needs a folder"),
            },
            "--attach" => {
                let dir = match args.next() {
                    Some(d) if !d.starts_with("--") => PathBuf::from(d),
                    Some(other) => {
                        return usage_error(&format!(
                            "--attach takes a folder or nothing, not {other}"
                        ));
                    }
                    None => sf_mcp::local::default_dir(),
                };
                if let Err(e) = sf_mcp::local::attach_with(&dir, all_tools).await {
                    eprintln!("sf-mcp: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--edition" => {
                edition = match args.next().as_deref() {
                    Some("full") => sf_core::command::Edition::Full,
                    Some("basic") => sf_core::command::Edition::Basic,
                    _ => return usage_error("--edition is `full` or `basic`"),
                };
            }
            "--read-only" => policy.read_only = true,
            "--all-tools" => all_tools = true,
            "--allow-scripts" => allow_scripts = true,
            flag @ ("--rule-operations" | "--rule-seconds" | "--code-operations"
            | "--code-seconds") => {
                let Some(n) = args
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|n| *n > 0)
                else {
                    return usage_error(&format!("{flag} needs a whole number above 0"));
                };
                match flag {
                    "--rule-operations" => limits.rule_operations = Some(n),
                    "--rule-seconds" => limits.rule_seconds = Some(n),
                    "--code-operations" => limits.code_operations = Some(n),
                    _ => limits.code_seconds = Some(n),
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!(
                    "sf-mcp ({} {}, {})",
                    sf_core::APP_NAME,
                    sf_core::DISPLAY_VERSION,
                    sf_core::PUBLISHER
                );
                return;
            }
            other => return usage_error(&format!("unknown option {other}")),
        }
    }
    if let Some(p) = &project
        && !p.is_dir()
    {
        return usage_error(&format!("{} is not a folder", p.display()));
    }

    let host = Arc::new(start_session_edition(
        project,
        allow_scripts,
        limits,
        edition,
    ));
    eprintln!("sf-mcp {} ready", sf_core::DISPLAY_VERSION);
    let server = ForgeServer::new(host, policy).with_all_tools(all_tools);
    match server.serve((tokio::io::stdin(), client_out())).await {
        Ok(running) => {
            let _ = running.waiting().await;
        }
        Err(e) => {
            eprintln!("sf-mcp: could not start: {e}");
            std::process::exit(1);
        }
    }
}

/// Where the protocol goes: a copy of standard output taken at the start. While the mesher works
/// (a finite element check), the process's standard output points at `/dev/null` so that Netgen's
/// printing cannot get into the protocol; answers and progress notifications sent in that moment
/// go through this copy and still reach the client.
#[cfg(unix)]
fn client_out() -> tokio::fs::File {
    use std::os::fd::AsFd;
    match std::io::stdout().as_fd().try_clone_to_owned() {
        Ok(fd) => tokio::fs::File::from_std(std::fs::File::from(fd)),
        Err(e) => {
            eprintln!("sf-mcp: could not copy standard output: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(unix))]
fn client_out() -> tokio::io::Stdout {
    tokio::io::stdout()
}

fn usage_error(text: &str) {
    eprintln!("sf-mcp: {text}\n\n{USAGE}");
    std::process::exit(2);
}
