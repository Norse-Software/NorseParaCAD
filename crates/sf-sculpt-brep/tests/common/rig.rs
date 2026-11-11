#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! A session with the part and sculpt commands, for tests that drive bodies and skins the way an
//! agent does.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

pub struct Rig {
    pub r: CommandRegistry,
    pub s: Session,
}

impl Rig {
    pub fn new() -> Rig {
        super::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_sculpt::commands::register(&mut r);
        sf_sculpt_brep::install();
        sf_sculpt_brep::register_hooks(&mut r);
        Rig {
            r,
            s: Session::new(),
        }
    }

    pub fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    pub fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    pub fn err(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should have failed: {v}");
        v["error"].clone()
    }

    /// A new part with nothing in it.
    pub fn empty() -> Rig {
        let mut rig = Rig::new();
        rig.ok("part.new", json!({"title": "Part"}));
        rig
    }

    /// A box `a` x `b` x `c` as a new body at `origin`.
    pub fn add_box(&mut self, a: f64, b: f64, c: f64, origin: [f64; 3]) {
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": b, "c": c, "operation": "new", "origin": origin}),
        );
    }
}
