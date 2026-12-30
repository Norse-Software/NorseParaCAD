//! A ribbon the person can change: commands hidden from their tab, and a "Quick access" group at
//! the left of every tab (not the Sketch tab) with the commands the person put there. What was
//! chosen is kept in the settings file (`ribbon`), and "Restore the ribbon" puts it all back.
//!
//! The ribbon is drawn by functions that know only the tab and the edition, so the choice is
//! published here once per frame ([`publish`]) and [`apply`] reads it when the groups of a tab
//! are made (`ribbon::edition_groups`). The command search does not use it: a hidden command can
//! still be found and run from there.

use std::collections::BTreeSet;
use std::sync::{OnceLock, RwLock};

use serde_json::{Value, json};

use crate::ribbon::{Group, Item, Tier};

/// The name of the group at the left of the ribbon.
pub const QUICK_GROUP: &str = "Quick access";

/// The most commands the Quick access group holds (more would push the tab's own groups off).
pub const MAX_QUICK: usize = 12;

/// Commands that cannot be hidden: the way back to the settings (and with it to "Restore the
/// ribbon") must stay in reach.
pub const PROTECTED: [&str; 2] = ["Settings", "Keyboard shortcuts"];

/// One command of the ribbon, as the Customize window lists it.
#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub tab: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
}

/// Every command of the tabs of a part and of an assembly (each once, with the tab and group it
/// first stands in). The Sketch tab is left out: its tools depend on the sketch that is open.
pub fn commands() -> &'static [Command] {
    static ALL: OnceLock<Vec<Command>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<Command> = Vec::new();
        for assembly in [false, true] {
            for tab in crate::ribbon::tabs_for(assembly) {
                for g in crate::ribbon::groups(tab) {
                    for it in &g.items {
                        if !out.iter().any(|c| c.label == it.label) {
                            out.push(Command {
                                tab,
                                group: g.name,
                                label: it.label,
                                icon: it.icon,
                            });
                        }
                    }
                }
            }
        }
        out
    })
}

/// The command of that name, if the ribbon has one.
pub fn command(label: &str) -> Option<&'static Command> {
    commands().iter().find(|c| c.label == label)
}

/// Whether the ribbon has a command of that name.
pub fn is_command(label: &str) -> bool {
    command(label).is_some()
}

/// What the person chose for the ribbon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RibbonCustom {
    hidden: BTreeSet<String>,
    quick: Vec<String>,
}

impl RibbonCustom {
    pub fn is_hidden(&self, label: &str) -> bool {
        self.hidden.contains(label)
    }

    /// Take a command off its tab. Refused for the protected ones and for what is no command.
    pub fn hide(&mut self, label: &str) -> Result<(), &'static str> {
        if PROTECTED.contains(&label) {
            return Err("This one stays, so you can always find your way back to the settings.");
        }
        if !is_command(label) {
            return Err("There is no such command.");
        }
        self.hidden.insert(label.to_owned());
        Ok(())
    }

    pub fn show(&mut self, label: &str) {
        self.hidden.remove(label);
    }

    pub fn hidden_count(&self) -> usize {
        self.hidden.len()
    }

    pub fn in_quick(&self, label: &str) -> bool {
        self.quick.iter().any(|q| q == label)
    }

    pub fn quick(&self) -> &[String] {
        &self.quick
    }

    /// Put a command in the Quick access group (at the end). Refused when it is full, when the
    /// command is already there and for what is no command.
    pub fn add_quick(&mut self, label: &str) -> Result<(), &'static str> {
        if !is_command(label) {
            return Err("There is no such command.");
        }
        if self.in_quick(label) {
            return Err("It is in Quick access already.");
        }
        if self.quick.len() >= MAX_QUICK {
            return Err("Quick access is full: take one out first.");
        }
        self.quick.push(label.to_owned());
        Ok(())
    }

    pub fn remove_quick(&mut self, label: &str) {
        self.quick.retain(|q| q != label);
    }

    /// Move a command of the Quick access group one place left (`-1`) or right (`1`).
    pub fn move_quick(&mut self, label: &str, by: i32) {
        let Some(i) = self.quick.iter().position(|q| q == label) else {
            return;
        };
        let j = i as i64 + i64::from(by);
        if j >= 0 && (j as usize) < self.quick.len() {
            self.quick.swap(i, j as usize);
        }
    }

    /// The ribbon as it came.
    pub fn reset(&mut self) {
        *self = RibbonCustom::default();
    }

    pub fn is_default(&self) -> bool {
        *self == RibbonCustom::default()
    }

    pub fn to_json(&self) -> Value {
        json!({"hidden": self.hidden, "quick": self.quick})
    }

    /// What the file says; a name that is no command, a protected one that is hidden, a repeat
    /// and what does not fit in the Quick access group are left out.
    pub fn load_from(&mut self, v: &Value) {
        let names = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        self.reset();
        for l in names("hidden") {
            let _ = self.hide(&l);
        }
        for l in names("quick") {
            let _ = self.add_quick(&l);
        }
    }
}

fn store() -> &'static RwLock<RibbonCustom> {
    static STORE: OnceLock<RwLock<RibbonCustom>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(RibbonCustom::default()))
}

/// Make the window's choice the one the ribbon is drawn from. Called once a frame.
pub fn publish(c: &RibbonCustom) {
    let same = store().read().is_ok_and(|s| *s == *c);
    if !same && let Ok(mut s) = store().write() {
        *s = c.clone();
    }
}

/// The choice the ribbon is drawn from now.
pub fn current() -> RibbonCustom {
    store().read().map(|s| s.clone()).unwrap_or_default()
}

/// The groups of a tab as the person arranged them: hidden commands left out (and a group with
/// nothing left with them), the Quick access group first. The Sketch tab is not changed.
pub fn apply(tab: &str, groups: Vec<Group>, c: &RibbonCustom) -> Vec<Group> {
    if tab == "Sketch" || c.is_default() {
        return groups;
    }
    let mut out: Vec<Group> = Vec::new();
    let quick: Vec<Item> = c
        .quick
        .iter()
        .filter_map(|l| command(l))
        .map(|cmd| Item {
            label: cmd.label,
            icon: cmd.icon,
            large: false,
            key: cmd.label,
        })
        .collect();
    if !quick.is_empty() {
        out.push(Group {
            name: QUICK_GROUP,
            tier: Tier::Basic,
            items: quick,
        });
    }
    for mut g in groups {
        g.items.retain(|i| !c.is_hidden(i.label));
        if !g.items.is_empty() {
            out.push(g);
        }
    }
    out
}
