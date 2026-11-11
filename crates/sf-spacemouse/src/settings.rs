//! What the person can tune, and how a frame of the puck is shaped by it.

use serde_json::{Value, json};

use crate::axes::CANON;

/// Speeds and dead zone, which axes are reversed, and whether only the strongest motion counts.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    pub sensitivity: f64,
    pub deadzone: f64,
    pub pan_speed: f64,
    pub zoom_speed: f64,
    pub rotate_speed: f64,
    /// Snap to the single strongest axis.
    pub dominant_axis: bool,
    /// Reversed axes, in `CANON` order.
    pub invert: [bool; 6],
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            sensitivity: 1.0,
            deadzone: 0.06,
            pan_speed: 1.0,
            zoom_speed: 1.0,
            rotate_speed: 1.0,
            dominant_axis: false,
            invert: [false; 6],
        }
    }
}

impl Settings {
    /// Dead zone, inversion, response curve and sensitivity, in that order: a value inside the
    /// dead zone is nothing; past it, motion starts from zero and is squared to keep fine control
    /// near the centre.
    pub fn shaped(&self, state: &[f64; 6]) -> [f64; 6] {
        let mut out = [0.0; 6];
        for i in 0..6 {
            let mut v = state[i].clamp(-1.0, 1.0);
            if v.abs() < self.deadzone {
                v = 0.0;
            } else {
                let span = 1.0 - self.deadzone;
                v = (v.abs() - self.deadzone) / span * if v > 0.0 { 1.0 } else { -1.0 };
                v *= v.abs();
            }
            if self.invert[i] {
                v = -v;
            }
            out[i] = v * self.sensitivity;
        }
        if self.dominant_axis {
            // the first of equals wins
            let mut strongest = 0;
            for i in 1..6 {
                if out[i].abs() > out[strongest].abs() {
                    strongest = i;
                }
            }
            for (i, v) in out.iter_mut().enumerate() {
                if i != strongest {
                    *v = 0.0;
                }
            }
        }
        out
    }

    pub fn to_json(&self) -> Value {
        let invert: serde_json::Map<String, Value> = CANON
            .iter()
            .zip(self.invert)
            .map(|(k, v)| ((*k).to_owned(), Value::Bool(v)))
            .collect();
        json!({
            "enabled": self.enabled,
            "sensitivity": self.sensitivity,
            "deadzone": self.deadzone,
            "pan_speed": self.pan_speed,
            "zoom_speed": self.zoom_speed,
            "rotate_speed": self.rotate_speed,
            "dominant_axis": self.dominant_axis,
            "invert": invert,
        })
    }

    /// Take what is in saved data; what is missing or of the wrong kind stays as it was.
    pub fn load(&mut self, data: &Value) {
        let flag = |k: &str| data.get(k).and_then(truthy);
        if let Some(v) = flag("enabled") {
            self.enabled = v;
        }
        if let Some(v) = flag("dominant_axis") {
            self.dominant_axis = v;
        }
        for (key, slot) in [
            ("sensitivity", &mut self.sensitivity),
            ("deadzone", &mut self.deadzone),
            ("pan_speed", &mut self.pan_speed),
            ("zoom_speed", &mut self.zoom_speed),
            ("rotate_speed", &mut self.rotate_speed),
        ] {
            if let Some(v) = data.get(key).and_then(Value::as_f64) {
                *slot = v;
            }
        }
        if let Some(Value::Object(inv)) = data.get("invert") {
            for (i, axis) in CANON.iter().enumerate() {
                if let Some(v) = inv.get(*axis).and_then(truthy) {
                    self.invert[i] = v;
                }
            }
        }
    }
}

/// Python's `bool()` of a JSON value.
fn truthy(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64().is_some_and(|f| f != 0.0)),
        Value::String(s) => Some(!s.is_empty()),
        Value::Null => Some(false),
        _ => None,
    }
}
