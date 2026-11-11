#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! A session with the part and print commands, and helpers to give commands and read answers.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use std::path::PathBuf;
use std::rc::Rc;

pub struct Rig {
    pub r: Rc<CommandRegistry>,
    pub s: Session,
    pub dir: PathBuf,
}

pub fn scratch(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-print-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Rig {
    pub fn new(label: &str) -> Rig {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_print::commands::register(&mut r);
        let r = Rc::new(r);
        let dir = scratch(label);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(Rc::clone(&r));
        Rig { r, s, dir }
    }

    pub fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    pub fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// The full answer (with warnings) of a command that must work.
    pub fn full(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v
    }

    pub fn err(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        (
            v["error"]["code"].as_str().unwrap().to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }

    /// A new part with one box `a` x `b` x `c` from the origin.
    pub fn boxed(&mut self, a: f64, b: f64, c: f64) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": b, "c": c}),
        );
    }

    /// Another body: a box `a` x `b` x `c` at `origin`, called `name`.
    pub fn add_box(&mut self, name: &str, a: f64, b: f64, c: f64, origin: [f64; 3]) {
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": b, "c": c, "operation": "new", "body_name": name, "origin": origin}),
        );
    }

    /// Another body: a cylinder of radius `r` and height `h` standing at `origin`.
    pub fn add_cylinder(&mut self, name: &str, r: f64, h: f64, origin: [f64; 3]) {
        self.ok(
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": r, "b": h, "operation": "new", "body_name": name, "origin": origin}),
        );
    }

    pub fn body<'a>(v: &'a Value, name: &str) -> &'a Value {
        v["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["body"] == json!(name))
            .unwrap_or_else(|| panic!("no body {name} in {v}"))
    }
}

pub fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

pub fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}
