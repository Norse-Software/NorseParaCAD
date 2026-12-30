//! The command search: one list of what can be run, found by words. The window's own actions (its
//! ribbon buttons, with their tab, group, tip and key) come first, then the commands of the
//! registry that no button stands for (the same list `commands.list` gives). The window searches it
//! as the person types (the floating layout's top bar, Ctrl K); `commands.search` gives an agent the
//! very same list for the same words, because both call [`search`] on [`entries`].
//!
//! The session has no window of its own: the window hands it its actions once ([`install`], kept in
//! a [`WindowActions`] in `Session::ext`). Without a window the search has the registry only.

use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::command::{CommandKind, CommandRegistry, CommandSpec, Output};
use crate::session::Session;

const MODULE: &str = "core";

/// How many results a search gives when it is not told.
pub const DEFAULT_LIMIT: usize = 12;

/// One thing the search can find.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// What the person reads: the button's label, or the registry name of a command.
    pub label: String,
    /// Where it is: `3D Model > Modify` for a button, `Command (part)` for a registry command.
    pub place: String,
    /// The short tip of the button, or the first sentence of the command's description.
    pub tip: String,
    /// The key that runs it, as the window writes it (`Ctrl+S`), if it has one.
    pub key: Option<String>,
    /// The registry command the button sends, or the command itself.
    pub registry: Option<String>,
    /// A button or action of the window (`true`), or a command of the registry only.
    pub window: bool,
    /// The ribbon tab the button is in (empty for a registry command).
    pub tab: String,
    /// A registry command that cannot run without being told more (its input has required
    /// fields), or that takes something away or writes a file: the search does not run it.
    pub needs_more: bool,
}

/// The window's actions, given to the session (`Session::ext`).
#[derive(Debug, Clone, Default)]
pub struct WindowActions(pub Arc<Mutex<Option<Vec<Entry>>>>);

impl WindowActions {
    pub fn get(&self) -> Option<Vec<Entry>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set(&self, list: Vec<Entry>) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(list);
    }
}

/// Give the session the window's actions (on the session's thread).
pub fn install(session: &mut Session, actions: Vec<Entry>) {
    session.ext::<WindowActions>().set(actions);
}

/// The first sentence of a description.
fn first_sentence(text: &str) -> String {
    match text.find(". ") {
        Some(i) => text[..=i].to_owned(),
        None => text.to_owned(),
    }
}

/// Whether the input schema of a command has fields it cannot do without.
fn has_required(schema: &Value) -> bool {
    schema
        .get("required")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
}

/// The whole list: the window's actions as given, then each registry command that none of them
/// sends.
pub fn entries(window: &[Entry], specs: &[CommandSpec]) -> Vec<Entry> {
    let mut out: Vec<Entry> = window.to_vec();
    for s in specs {
        if window
            .iter()
            .any(|w| w.registry.as_deref() == Some(s.name.as_str()))
        {
            continue;
        }
        out.push(Entry {
            label: s.name.clone(),
            place: format!("Command ({})", s.module),
            tip: first_sentence(&s.description),
            key: None,
            registry: Some(s.name.clone()),
            window: false,
            tab: String::new(),
            needs_more: has_required(&s.input_schema) || s.destructive || s.writes_files,
        });
    }
    out
}

/// The words of a text, in lower case.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// How well an entry answers the words (`None`: not at all). Every word of the query must be found
/// somewhere (label, registry name, tip or place); the label counts most.
pub fn score(e: &Entry, query: &str) -> Option<u32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let label = e.label.to_lowercase();
    let reg = e.registry.as_deref().unwrap_or("").to_lowercase();
    let tip = e.tip.to_lowercase();
    let place = e.place.to_lowercase();
    let label_words = words(&e.label);
    let qw = words(&q);
    if qw.is_empty() {
        return None;
    }
    let mut total = 0u32;
    for w in &qw {
        let s = if label_words.iter().any(|l| l == w) {
            60
        } else if label_words.iter().any(|l| l.starts_with(w.as_str())) {
            45
        } else if label.contains(w.as_str()) {
            30
        } else if reg.contains(w.as_str()) {
            20
        } else if words(&tip).iter().any(|t| t.starts_with(w.as_str())) {
            8
        } else if place.contains(w.as_str()) {
            4
        } else {
            return None;
        };
        total += s;
    }
    // the whole query as the label, or its start, comes first
    if label == q {
        total += 400;
    } else if label.starts_with(&q) {
        total += 200;
    } else if reg == q {
        total += 150;
    }
    if e.window {
        total += 5;
    }
    Some(total)
}

/// The entries that answer the words, best first (ties keep the list's order), at most `limit`.
pub fn search(list: &[Entry], query: &str, limit: usize) -> Vec<Entry> {
    let mut found: Vec<(u32, usize)> = list
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score(e, query).map(|s| (s, i)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found
        .into_iter()
        .take(limit)
        .map(|(_, i)| list[i].clone())
        .collect()
}

/// An entry as the command gives it.
pub fn to_json(e: &Entry) -> Value {
    json!({
        "label": e.label,
        "place": e.place,
        "tip": e.tip,
        "key": e.key,
        "registry": e.registry,
        "window": e.window,
        "tab": e.tab,
        "needs_more": e.needs_more,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    /// The words to look for, as typed in the window's command search: they are found in the
    /// labels, the registry names, the tips and the places.
    query: String,
    /// How many results at most (12 when left out).
    limit: Option<usize>,
}

/// Add `commands.search`.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "commands.search",
        CommandKind::Read,
        "Find commands by words, as the command search of the window does: its buttons (label, tab and group, short tip, key, the registry command each sends) and then the registry commands no button stands for. Gives the same list in the same order as the window.",
        |s: &mut Session, i: SearchInput| {
            let window = s.ext::<WindowActions>().get();
            let list = entries(window.as_deref().unwrap_or(&[]), &s.catalog());
            let found = search(&list, &i.query, i.limit.unwrap_or(DEFAULT_LIMIT));
            let mut out = Output::new(json!({
                "results": found.iter().map(to_json).collect::<Vec<_>>(),
            }));
            if window.is_none() {
                out = out.with_warning(
                    "No window has given its buttons: only the registry's commands are searched.",
                );
            }
            Ok(out)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(label: &str, tab: &str, tip: &str, registry: Option<&str>) -> Entry {
        Entry {
            label: label.into(),
            place: format!("{tab} > Group"),
            tip: tip.into(),
            key: None,
            registry: registry.map(str::to_owned),
            window: true,
            tab: tab.into(),
            needs_more: false,
        }
    }

    #[test]
    fn every_word_must_be_found_and_the_label_counts_most() {
        let list = vec![
            button("Fillet", "3D Model", "Round off an edge.", None),
            button(
                "Mass Properties",
                "Inspect",
                "Volume, mass and centre.",
                Some("part.measure"),
            ),
            button("Chamfer", "3D Model", "Cut an edge at an angle.", None),
        ];
        let got = search(&list, "fil", 5);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].label, "Fillet");
        // the tip and the registry name are searched too
        assert_eq!(search(&list, "edge", 5).len(), 2);
        assert_eq!(search(&list, "measure", 5)[0].label, "Mass Properties");
        // two words, both needed
        assert!(search(&list, "edge volume", 5).is_empty());
        assert!(search(&list, "   ", 5).is_empty());
        // the label first: "Chamfer" before "Fillet" whose tip has no "chamfer"
        let got = search(&list, "angle", 5);
        assert_eq!(got[0].label, "Chamfer");
    }

    #[test]
    fn the_exact_label_comes_first_and_a_button_before_a_command_of_the_same_score() {
        let list = vec![
            button("Fillet edges", "3D Model", "Round off edges.", None),
            button("Fillet", "3D Model", "Round off an edge.", None),
        ];
        let got = search(&list, "fillet", 5);
        assert_eq!(got[0].label, "Fillet", "the whole query as the label wins");
        assert_eq!(got[1].label, "Fillet edges");
        // the same words found in a registry command and a button: the button first, even when
        // the command comes first in the list
        let mut cmd = button("look", "", "Frost or Navy.", Some("settings.look"));
        cmd.window = false;
        let list = vec![cmd, button("look", "View", "Frost or Navy.", None)];
        let got = search(&list, "look", 5);
        assert!(got[0].window, "{got:?}");
    }

    #[test]
    fn registry_commands_a_button_sends_are_not_listed_twice() {
        let mut r = CommandRegistry::new();
        register(&mut r);
        crate::look::register(&mut r);
        let specs = r.specs().to_vec();
        let window = vec![button(
            "Settings",
            "View",
            "Open the settings.",
            Some("settings.get"),
        )];
        let all = entries(&window, &specs);
        assert_eq!(
            all.iter()
                .filter(|e| e.registry.as_deref() == Some("settings.get"))
                .count(),
            1
        );
        let set = all.iter().find(|e| e.label == "settings.set_look").unwrap();
        assert!(!set.window);
        assert_eq!(set.place, "Command (settings)");
        // the search itself needs a query: it cannot run without being told
        let me = all.iter().find(|e| e.label == "commands.search").unwrap();
        assert!(me.needs_more);
    }

    #[test]
    fn the_command_gives_the_list_of_the_window() {
        let mut r = CommandRegistry::new();
        register(&mut r);
        crate::look::register(&mut r);
        let mut s = Session::new();
        let got = r
            .call(&mut s, "commands.search", json!({"query": "look"}))
            .0;
        assert_eq!(got["ok"], true, "{got}");
        assert!(got["warnings"].to_string().contains("No window"), "{got}");
        let names: Vec<&str> = got["result"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["label"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"settings.set_look"), "{names:?}");
        install(&mut s, vec![button("Look", "View", "Frost or Navy.", None)]);
        let got = r
            .call(
                &mut s,
                "commands.search",
                json!({"query": "look", "limit": 1}),
            )
            .0;
        let res = got["result"]["results"].as_array().unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0]["label"], "Look");
        assert_eq!(res[0]["window"], true);
        assert!(
            got.get("warnings")
                .is_none_or(|w| !w.to_string().contains("No window"))
        );
        let bad = r.call(&mut s, "commands.search", json!({})).0;
        assert_eq!(bad["ok"], false);
    }
}
