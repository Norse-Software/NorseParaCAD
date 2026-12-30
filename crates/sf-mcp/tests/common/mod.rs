#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! A client of the real `sf-mcp` program, speaking raw JSON-RPC over its standard
//! input and output. Nothing here uses the MCP library, so what the tests check is
//! the protocol on the wire.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

pub const WAIT: Duration = Duration::from_secs(60);

pub struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-mcp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

impl Client {
    pub fn start(args: &[&str]) -> Client {
        Client::start_env(args, &[])
    }

    /// As `start`, with these environment variables set for the program.
    ///
    /// Every command is listed as a tool (`--all-tools`): the tests ask for the commands by name.
    /// The short list a client gets without it is `start_short`.
    pub fn start_env(args: &[&str], env: &[(&str, &str)]) -> Client {
        let mut all = vec!["--all-tools"];
        all.extend_from_slice(args);
        Client::spawn(&all, env)
    }

    /// The server as a client gets it with no option for the tool list.
    pub fn start_short(args: &[&str]) -> Client {
        Client::spawn(args, &[])
    }

    fn spawn(args: &[&str], env: &[(&str, &str)]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
            .args(args)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start sf-mcp");
        let stdin = child.stdin.take();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut c = Client {
            child,
            stdin,
            lines,
            next: 1,
        };
        let init = c.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "test-client", "version": "0"}}),
        );
        assert!(init["result"].is_object(), "initialize: {init}");
        c.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c
    }

    pub fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    /// Send a request and wait for its answer. Every line the server writes must be
    /// JSON: anything else on standard output would break the protocol.
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(WAIT)
                .unwrap_or_else(|_| panic!("no answer to {method}"));
            let v: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("not JSON on stdout: {line:?}: {e}"));
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// The next line the server writes (an answer or a notification), as JSON, or None after
    /// `wait`.
    pub fn next_message(&mut self, wait: Duration) -> Option<Value> {
        let line = self.lines.recv_timeout(wait).ok()?;
        Some(
            serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("not JSON on stdout: {line:?}: {e}")),
        )
    }

    /// Send a request without waiting for its answer; gives its id.
    pub fn send_request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    pub fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))
    }

    /// The answer of a tool: the structured result, and whether it was marked an error.
    pub fn tool(&mut self, tool: &str, args: Value) -> (Value, bool) {
        let v = self.call(tool, args);
        let r = &v["result"];
        assert!(r.is_object(), "{tool}: {v}");
        // the same JSON must also be in the text, for clients that only show text
        let text: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            text, r["structuredContent"],
            "{tool}: text and structure differ"
        );
        (r["structuredContent"].clone(), r["isError"] == json!(true))
    }

    pub fn ok(&mut self, tool: &str, args: Value) -> Value {
        let (v, is_error) = self.tool(tool, args);
        assert!(!is_error && v["ok"] == json!(true), "{tool}: {v}");
        v["result"].clone()
    }

    pub fn err(&mut self, tool: &str, args: Value) -> Value {
        let (v, is_error) = self.tool(tool, args);
        assert!(
            is_error && v["ok"] == json!(false),
            "{tool} should have failed: {v}"
        );
        v["error"].clone()
    }

    pub fn tool_names(&mut self) -> Vec<String> {
        let v = self.request("tools/list", json!({}));
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub fn finish(mut self) -> std::process::ExitStatus {
        self.stdin = None; // end of input
        let (tx, rx) = channel();
        let mut child = self.child;
        std::thread::spawn(move || {
            let _ = tx.send(child.wait());
        });
        rx.recv_timeout(WAIT)
            .expect("the server did not stop when input ended")
            .unwrap()
    }
}

/// What the server sent for a call: the content blocks, the structured result and the error flag.
pub fn raw_call(c: &mut Client, tool: &str, args: Value) -> Value {
    c.call(tool, args)["result"].clone()
}

pub fn png_size(png: &[u8]) -> (u32, u32) {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let be = |i: usize| u32::from_be_bytes(png[i..i + 4].try_into().unwrap());
    (be(16), be(20))
}

/// A file or folder under `oracle/`, where the reference's examples and answers are kept.
pub fn oracle(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle")
        .join(path)
}
