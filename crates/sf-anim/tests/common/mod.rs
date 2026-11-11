#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! A session with the commands an animation plays through, and helpers to give commands and
//! read the answers.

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
    let d = std::env::temp_dir().join(format!("sf-anim-{label}-{}", std::process::id()));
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
        sf_assembly::commands::register(&mut r);
        sf_sculpt::commands::register(&mut r);
        sf_anim::commands::register(&mut r);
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

    /// The error of a command that must fail: its code and message.
    pub fn err(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        (
            v["error"]["code"].as_str().unwrap().to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }

    /// A cube of `w` mm whose edge is the parameter `w`.
    pub fn cube(&mut self, w: f64) {
        self.ok("part.new", json!({}));
        self.ok("param.set", json!({"name": "w", "expression": w}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": "w", "b": "w", "c": "w"}),
        );
    }

    pub fn volume(&mut self) -> f64 {
        self.ok("part.measure", json!({}))["total_volume"]
            .as_f64()
            .unwrap()
    }

    pub fn param(&mut self, name: &str) -> f64 {
        let l = self.ok("param.list", json!({}));
        l["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == json!(name))
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    }
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * (1.0 + b.abs())
}

pub fn w_track() -> Value {
    json!({"kind": "parameter", "name": "w"})
}
