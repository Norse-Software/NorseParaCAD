#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! A session with the part commands and the stress check, and helpers to give commands.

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
    let d = std::env::temp_dir().join(format!("sf-analysis-{label}-{}", std::process::id()));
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
        sf_analysis::commands::register(&mut r);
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

    pub fn err(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        (
            v["error"]["code"].as_str().unwrap().to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }

    /// A new part with a box from the origin to (a, b, c).
    pub fn bar(&mut self, a: f64, b: f64, c: f64) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": b, "c": c}),
        );
    }

    pub fn material(&mut self, name: &str) {
        self.ok("analysis.set_options", json!({"material": name}));
    }

    pub fn support(&mut self, near: [f64; 3], kind: &str) -> String {
        let v = self.ok(
            "analysis.add_support",
            json!({"face": {"near": near}, "kind": kind}),
        );
        v["id"].as_str().unwrap().to_owned()
    }

    pub fn force(&mut self, near: [f64; 3], magnitude: f64, direction: [f64; 3]) -> String {
        let v = self.ok(
            "analysis.add_load",
            json!({"kind": "force", "face": {"near": near}, "magnitude": magnitude,
                   "direction": direction}),
        );
        v["id"].as_str().unwrap().to_owned()
    }

    pub fn check(&mut self) -> Value {
        self.ok("analysis.check", json!({}))
    }
}

/// `got` is within `rel` (a fraction) of `want`.
pub fn near(got: f64, want: f64, rel: f64) -> bool {
    (got - want).abs() <= rel * want.abs().max(1e-300)
}

pub fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}
