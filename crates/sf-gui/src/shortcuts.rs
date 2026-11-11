//! The keys that do things: what each action is bound to, how the person changes it, and how it is
//! kept between runs. The defaults are the keys the program has always had.

use std::collections::BTreeMap;

use eframe::egui::{Key, Modifiers};
use serde_json::{Value, json};

/// A key with the modifier keys held down with it (`Ctrl` is Command on a Mac).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Combo {
    pub const fn new(command: bool, shift: bool, key: Key) -> Combo {
        Combo {
            command,
            shift,
            alt: false,
            key,
        }
    }

    pub fn modifiers(self) -> Modifiers {
        let mut m = Modifiers::NONE;
        if self.command {
            m |= Modifiers::COMMAND;
        }
        if self.shift {
            m |= Modifiers::SHIFT;
        }
        if self.alt {
            m |= Modifiers::ALT;
        }
        m
    }

    /// How many modifier keys: the more, the earlier it must be asked (Ctrl+Shift+S before Ctrl+S).
    pub fn weight(self) -> usize {
        usize::from(self.command) + usize::from(self.shift) + usize::from(self.alt)
    }

    /// `Ctrl+Shift+S`.
    pub fn text(self) -> String {
        let mut s = String::new();
        if self.command {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        s.push_str(self.key.name());
        s
    }

    pub fn parse(text: &str) -> Option<Combo> {
        let mut c = Combo {
            command: false,
            shift: false,
            alt: false,
            key: Key::A,
        };
        let parts: Vec<&str> = text.split('+').collect();
        let (last, mods) = parts.split_last()?;
        for m in mods {
            match m.trim() {
                "Ctrl" => c.command = true,
                "Shift" => c.shift = true,
                "Alt" => c.alt = true,
                _ => return None,
            }
        }
        c.key = Key::from_name(last.trim())?;
        Some(c)
    }
}

/// The actions that have a key, with what the person reads.
pub const ACTIONS: [(&str, &str); 14] = [
    ("New", "New document"),
    ("Open", "Open a file"),
    ("Save", "Save"),
    ("Save As", "Save as"),
    ("Undo", "Undo"),
    ("Redo", "Redo"),
    ("Theme", "Light or dark theme"),
    ("Fit", "Fit the model in the view"),
    ("Front", "Front view"),
    ("Top", "Top view"),
    ("Right", "Right view"),
    ("Iso", "Isometric view"),
    ("Wireframe", "Shaded, shaded with wire, wire only"),
    ("Quit", "Quit the program"),
];

/// The key an action has to begin with.
pub fn default_for(action: &str) -> Option<Combo> {
    Some(match action {
        "New" => Combo::new(true, false, Key::N),
        "Open" => Combo::new(true, false, Key::O),
        "Save" => Combo::new(true, false, Key::S),
        "Save As" => Combo::new(true, true, Key::S),
        "Undo" => Combo::new(true, false, Key::Z),
        "Redo" => Combo::new(true, true, Key::Z),
        "Theme" => Combo::new(true, false, Key::T),
        "Fit" => Combo::new(false, false, Key::F),
        "Front" => Combo::new(false, false, Key::Num1),
        "Top" => Combo::new(false, false, Key::Num2),
        "Right" => Combo::new(false, false, Key::Num3),
        "Iso" => Combo::new(false, false, Key::Num4),
        "Wireframe" => Combo::new(false, false, Key::Z),
        "Quit" => Combo::new(true, false, Key::Q),
        _ => return None,
    })
}

/// What each action is bound to now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keys {
    /// Only those the person changed.
    changed: BTreeMap<String, Combo>,
}

impl Keys {
    pub fn get(&self, action: &str) -> Option<Combo> {
        self.changed
            .get(action)
            .copied()
            .or_else(|| default_for(action))
    }

    /// The action another has the key of, if one has.
    pub fn taken_by(&self, combo: Combo, except: &str) -> Option<&'static str> {
        ACTIONS
            .iter()
            .map(|(a, _)| *a)
            .find(|a| *a != except && self.get(a) == Some(combo))
    }

    /// Bind an action to a key, unless another action has it. Returns what is in the way.
    pub fn set(&mut self, action: &str, combo: Combo) -> Result<(), &'static str> {
        if let Some(other) = self.taken_by(combo, action) {
            return Err(other);
        }
        if default_for(action) == Some(combo) {
            self.changed.remove(action);
        } else {
            self.changed.insert(action.to_owned(), combo);
        }
        Ok(())
    }

    pub fn reset(&mut self, action: &str) {
        self.changed.remove(action);
    }

    pub fn reset_all(&mut self) {
        self.changed.clear();
    }

    pub fn is_default(&self, action: &str) -> bool {
        !self.changed.contains_key(action)
    }

    /// Every action with its key, the keys with most modifiers first.
    pub fn in_order(&self) -> Vec<(&'static str, Combo)> {
        let mut v: Vec<(&'static str, Combo)> = ACTIONS
            .iter()
            .filter_map(|(a, _)| self.get(a).map(|c| (*a, c)))
            .collect();
        v.sort_by_key(|(_, c)| std::cmp::Reverse(c.weight()));
        v
    }

    pub fn to_json(&self) -> Value {
        Value::Object(
            self.changed
                .iter()
                .map(|(a, c)| (a.clone(), json!(c.text())))
                .collect(),
        )
    }

    /// What the file says; a key that does not parse, an action there is not, or a key two
    /// actions would share is left as it was.
    pub fn load_from(&mut self, v: &Value) {
        let Some(map) = v.as_object() else {
            return;
        };
        for (a, c) in map {
            if !ACTIONS.iter().any(|(x, _)| x == a) {
                continue;
            }
            if let Some(combo) = c.as_str().and_then(Combo::parse) {
                let _ = self.set(a, combo);
            }
        }
    }
}
