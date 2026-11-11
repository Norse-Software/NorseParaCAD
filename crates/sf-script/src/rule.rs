//! A rule: a named piece of logic that belongs to a document, and the set of them a document
//! keeps. The stored form is the old program's (`rules` in the model), read and written
//! without loss: keys this version does not know are kept, and a script in the old language is
//! kept as it is and marked, never run.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

/// What can set a rule off, besides somebody asking for it.
pub const TRIGGERS: [&str; 3] = ["on_rebuild", "on_open", "before_save"];

/// The language of a rule written here. A rule without one was written in the old program,
/// in Python.
pub const LANGUAGE: &str = "rhai";

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub id: i64,
    pub name: String,
    pub source: String,
    pub enabled: bool,
    /// After the document rebuilds.
    pub on_rebuild: bool,
    /// Once the document is open and allowed to run.
    pub on_open: bool,
    /// Just before the document is written.
    pub before_save: bool,
    /// Parameters whose change sets this rule off.
    pub watch: Vec<String>,
    /// Shown as a button where there is a screen.
    pub button: bool,
    /// `rhai`, or empty for a rule the old program wrote.
    pub language: String,
    /// Keys this version does not know, as they were.
    pub extra: Map<String, Value>,
}

impl Rule {
    pub fn new(id: i64, name: &str, source: &str) -> Rule {
        Rule {
            id,
            name: name.to_owned(),
            source: source.to_owned(),
            enabled: true,
            on_rebuild: true,
            on_open: false,
            before_save: false,
            watch: vec![],
            button: false,
            language: LANGUAGE.to_owned(),
            extra: Map::new(),
        }
    }

    /// Whether this version can run it.
    pub fn runnable(&self) -> bool {
        self.language == LANGUAGE
    }

    pub fn from_json(v: &Value) -> Option<Rule> {
        let o = v.as_object()?;
        let text = |k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        let flag = |k: &str, d: bool| o.get(k).and_then(Value::as_bool).unwrap_or(d);
        let known = [
            "id",
            "name",
            "source",
            "enabled",
            "on_rebuild",
            "on_open",
            "before_save",
            "watch",
            "button",
            "language",
        ];
        Some(Rule {
            id: o.get("id").and_then(Value::as_i64).unwrap_or(0),
            name: text("name", "Rule"),
            source: text("source", ""),
            enabled: flag("enabled", true),
            // the old program's default, when a file does not say
            on_rebuild: flag("on_rebuild", true),
            on_open: flag("on_open", false),
            before_save: flag("before_save", false),
            watch: o
                .get("watch")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            button: flag("button", false),
            language: text("language", ""),
            extra: o
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("source".into(), json!(self.source));
        m.insert("enabled".into(), json!(self.enabled));
        m.insert("on_rebuild".into(), json!(self.on_rebuild));
        m.insert("on_open".into(), json!(self.on_open));
        m.insert("before_save".into(), json!(self.before_save));
        m.insert("watch".into(), json!(self.watch));
        m.insert("button".into(), json!(self.button));
        if !self.language.is_empty() {
            m.insert("language".into(), json!(self.language));
        }
        for (k, v) in &self.extra {
            m.insert(k.clone(), v.clone());
        }
        Value::Object(m)
    }

    /// What sets it off, in words.
    pub fn triggers(&self) -> Vec<String> {
        let mut out: Vec<String> = TRIGGERS
            .iter()
            .filter(|t| match **t {
                "on_rebuild" => self.on_rebuild,
                "on_open" => self.on_open,
                _ => self.before_save,
            })
            .map(|t| (*t).to_owned())
            .collect();
        if !self.watch.is_empty() {
            out.push(format!("watching {}", self.watch.join(", ")));
        }
        out
    }
}

/// What happened when a rule ran.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RuleResult {
    pub rule: String,
    pub ok: bool,
    pub output: String,
    pub error: String,
    pub line: usize,
    pub changed: Vec<String>,
    /// The forms the rule asked, as the controls on them (and what each stands at).
    pub forms: Vec<Value>,
    /// Answers that were given and no control took.
    pub unused_answers: Vec<String>,
}

impl RuleResult {
    pub fn summary(&self) -> String {
        if !self.ok {
            let at = if self.line > 0 {
                format!(" (line {})", self.line)
            } else {
                String::new()
            };
            format!("{} failed{at}: {}", self.rule, self.error)
        } else if !self.changed.is_empty() {
            format!("{} set {}", self.rule, self.changed.join(", "))
        } else {
            format!("{} ran", self.rule)
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({"rule": self.rule, "ok": self.ok, "output": self.output,
                           "changed": self.changed, "summary": self.summary()});
        if !self.ok {
            v["error"] = json!(self.error);
            v["line"] = json!(self.line);
        }
        if !self.forms.is_empty() {
            v["forms"] = json!(self.forms);
        }
        if !self.unused_answers.is_empty() {
            v["unused_answers"] = json!(self.unused_answers);
        }
        v
    }
}

/// The rules a document keeps, and what the watching ones last saw.
#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    pub rules: Vec<Rule>,
    next_id: i64,
    /// Parameter values as the watching rules last looked. Not stored in the file.
    pub(crate) seen: IndexMap<String, f64>,
    /// Whether the document had a `rules` key (so an empty list is written back as it was).
    had_key: bool,
}

impl RuleSet {
    pub fn from_model(model: &Map<String, Value>) -> RuleSet {
        let list = model.get("rules").and_then(Value::as_array);
        let rules: Vec<Rule> = list
            .map(|a| a.iter().filter_map(Rule::from_json).collect())
            .unwrap_or_default();
        let next_id = rules.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        RuleSet {
            rules,
            next_id,
            seen: IndexMap::new(),
            had_key: list.is_some(),
        }
    }

    /// Write the rules back; the key stays where it was, and is not added to a document that
    /// never had one unless there is a rule to keep.
    pub fn write_into(&self, model: &mut Map<String, Value>) {
        if self.had_key || !self.rules.is_empty() {
            model.insert(
                "rules".to_owned(),
                Value::Array(self.rules.iter().map(Rule::to_json).collect()),
            );
        }
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn get(&self, id: i64) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    pub fn get_mut(&mut self, id: i64) -> Option<&mut Rule> {
        self.rules.iter_mut().find(|r| r.id == id)
    }

    pub fn find(&self, name_or_id: &str) -> Option<&Rule> {
        self.rules
            .iter()
            .find(|r| r.name == name_or_id || r.id.to_string() == name_or_id)
    }

    pub fn unique_name(&self, base: &str) -> String {
        let mut i = 0;
        loop {
            let name = format!("{base}{i}");
            if !self.rules.iter().any(|r| r.name == name) {
                return name;
            }
            i += 1;
        }
    }

    /// A new rule in this language.
    pub fn add(&mut self, name: &str, source: &str) -> &mut Rule {
        let name = if name.is_empty() {
            self.unique_name("Rule")
        } else {
            name.to_owned()
        };
        let rule = Rule::new(self.next_id, &name, source);
        self.next_id += 1;
        self.rules.push(rule);
        self.rules.last_mut().expect("just pushed")
    }

    pub fn remove(&mut self, id: i64) -> bool {
        let before = self.rules.len();
        self.rules.retain(|r| r.id != id);
        self.rules.len() != before
    }

    pub fn buttons(&self) -> Vec<&Rule> {
        self.rules
            .iter()
            .filter(|r| r.button && r.enabled)
            .collect()
    }
}
