#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! Helpers for the command tests: a registry with the core and sculpt commands (and the file
//! commands), a session with one empty part document, and calls that give the JSON back.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

pub struct Rig {
    pub r: CommandRegistry,
    pub s: Session,
}

impl Rig {
    pub fn new() -> Rig {
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_sculpt::commands::register(&mut r);
        let mut s = Session::new();
        s.add_document(Document::new(DocKind::Part), None);
        Rig { r, s }
    }

    /// Run a command; the whole answer envelope.
    pub fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    /// Run a command that must work; its result.
    pub fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// Run a command that must fail; its error.
    pub fn err(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should have failed: {v}");
        v["error"].clone()
    }

    pub fn undo(&mut self) -> String {
        self.s.undo().unwrap()
    }

    pub fn redo(&mut self) -> String {
        self.s.redo().unwrap()
    }

    pub fn volume(&mut self) -> f64 {
        self.ok("sculpt.list", json!({}))["sculpts"][0]["volume"]
            .as_f64()
            .unwrap()
    }
}

pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

pub fn close(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} is not {b} within {tol}");
}

/// A scratch folder with a name of its own.
pub fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-sculpt-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
