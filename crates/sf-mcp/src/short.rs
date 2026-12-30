//! The short tool list: what a client is shown unless it asks for every command.
//!
//! Every command is a tool, and the whole list is over a million characters: more than most models
//! can read before the first question. So a client gets a handful of tools used in nearly every
//! job ([`DIRECT`]) and four that reach the rest: `commands_find` (what is there), `commands_help`
//! (one command's description and input schema), `commands_run` (run it) and `guide` (how a kind of
//! work is done, the sections of [`crate::INSTRUCTIONS`]).
//!
//! `commands_run` is only a way in: the server takes the command out of it and sends that through
//! the same read-only check and the same gate as a call of the tool itself, under its own name.

use std::sync::Arc;

use rmcp::model::{Tool, ToolAnnotations};
use serde_json::{Value, json};

/// The commands shown as tools of their own: small schemas, used in nearly every job.
pub const DIRECT: &[&str] = &[
    "document.list",
    "document.open",
    "document.save",
    "part.new",
    "part.measure",
    "param.set",
    "feature.get",
    "feature.update",
    "commands.batch",
    "session.undo",
    "session.progress",
    "session.cancel",
];

pub const FIND: &str = "commands_find";
pub const HELP: &str = "commands_help";
pub const RUN: &str = "commands_run";
pub const GUIDE: &str = "guide";

/// How many commands one `commands_help` explains at most.
pub const HELP_LIMIT: usize = 10;
const FIND_DEFAULT: usize = 12;
const FIND_LIMIT: usize = 50;

/// What the client is told about how to work, with the short list.
pub const INSTRUCTIONS: &str = "\
Norse ParaCAD is parametric 3D CAD with several hundred commands for parts, sheet metal, assemblies, drawings, machining, stress checks, 3D printing, sculpting, animation and more. This tool list is short on purpose; every command is within reach:

1. `commands_find` finds commands by words, such as \"round edge\", or lists a module.
2. `commands_help` gives the description and input schema of the commands you name. Read it before you use a command for the first time: do not guess at fields.
3. `commands_run` runs a command: `{\"command\": \"feature.add_extrude\", \"args\": {…}}`.
4. `guide` tells how a kind of work is done, step by step. Read the topic you need first: `part`, `assembly`, `drawing`, `machining`, `printing`, `analysis`, `catalogue`, `rules`, `files`, `window` or `updates`.

Every answer is JSON with `ok`, a `result` and `warnings`, or an `error` with a `code`, a `message` and a `hint` that says what to try. The guides write a command as `feature_add_extrude`; `commands_run` takes that and `feature.add_extrude` alike.

Lengths are in millimetres and angles in degrees. A usual part: `part_new`, a sketch (`sketch.new` and the `sketch.add_…` commands), `feature.add_extrude`, then holes and fillets; a length may be an expression over parameters made with `param_set`. Look at what you make: `view.render` and `sketch.render` give pictures, `part_measure` gives volume, mass and box.

When you know several changes in advance, send them as one `commands_batch`: they run in order as one undo step, a step can use an earlier step's result (`{\"$from\": 0, \"path\": \"feature\"}`), and if one fails or a feature does not build, the document is as it was and the error says which step.

Everything that changes a document is one undo step; `session_undo` takes it back. (`session.begin_group` with `session.end_group` makes one step of separate calls, and takes nothing back by itself.) Nothing is saved until `document_save`. If you share the session with a person's window, a change may wait for them to allow it: when one is refused, do not try it again but ask what they want (`guide` with `window`).";

/// The topics of `guide`: name, what it is about, the numbered sections of the full instructions.
const TOPICS: &[(&str, &str, std::ops::RangeInclusive<u32>)] = &[
    (
        "part",
        "sketches, features, pointing at faces and edges, pictures",
        1..=9,
    ),
    (
        "assembly",
        "placing parts from files and holding them together",
        10..=10,
    ),
    (
        "machining",
        "cutting sheet stock, milling and drilling, G-code",
        11..=11,
    ),
    (
        "drawing",
        "sheets, views, dimensions, parts lists, PDF and printing",
        12..=12,
    ),
    ("rules", "scripts in a document and code features", 13..=13),
    (
        "analysis",
        "stress check, natural frequencies, tolerance stack",
        14..=14,
    ),
    (
        "window",
        "working in the session of a person's open window",
        15..=15,
    ),
    (
        "printing",
        "3D printing: plates, supports, filaments, 3MF",
        16..=16,
    ),
    (
        "files",
        "references, packing, revisions, macros, projects",
        17..=17,
    ),
    (
        "catalogue",
        "standard parts, gears, springs, sprockets",
        18..=18,
    ),
    ("updates", "a newer version of the program itself", 19..=19),
];

fn schema(v: Value) -> Arc<serde_json::Map<String, Value>> {
    Arc::new(v.as_object().cloned().unwrap_or_default())
}

/// The four tools that reach every command. `read_only`: the server refuses what changes something.
pub fn tools(read_only: bool) -> Vec<Tool> {
    let make = |name: &'static str, about: &'static str, input: Value, looks: bool| {
        let mut t = Tool::new(name, about, schema(input));
        t.annotations = Some(ToolAnnotations::new().read_only(looks).destructive(!looks));
        t
    };
    let topics: Vec<&str> = TOPICS.iter().map(|t| t.0).collect();
    vec![
        make(
            FIND,
            "Find commands. Give `query` (words: the best matches come first, with what each does), or `module` (every command of one module), or nothing (the modules and how many commands each has).",
            json!({"type": "object", "additionalProperties": false, "properties": {
                "query": {"type": "string", "description": "Words, such as `round edge` or `parts list`."},
                "module": {"type": "string", "description": "A module, such as `sketch` or `drawing`."},
                "limit": {"type": "integer", "minimum": 1, "maximum": FIND_LIMIT, "description": "How many matches of a query at most (12 when left out)."}}}),
            true,
        ),
        make(
            HELP,
            "The description and input schema of one or more commands (at most 10). Read it before using a command for the first time.",
            json!({"type": "object", "additionalProperties": false, "required": ["commands"], "properties": {
                "commands": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": HELP_LIMIT,
                    "description": "Names, such as `feature.add_extrude`."}}}),
            true,
        ),
        make(
            RUN,
            "Run a command by its name with its own input. The answer is the command's own. What the person or the server does not allow is refused as if the command were called directly.",
            json!({"type": "object", "additionalProperties": false, "required": ["command"], "properties": {
                "command": {"type": "string", "description": "The name, such as `feature.add_extrude`."},
                "args": {"type": "object", "description": "The command's input, as `commands_help` describes it (left out: none)."}}}),
            read_only,
        ),
        make(
            GUIDE,
            "How a kind of work is done, step by step, with the commands to use.",
            json!({"type": "object", "additionalProperties": false, "properties": {
                "topic": {"type": "string", "enum": topics, "description": "Left out: the topics and what each is about."}}}),
            true,
        ),
    ]
}

fn error(code: &str, message: String, hint: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message, "hint": hint}})
}

/// A command's name as the registry has it, from either way of writing it.
pub fn registry_name(name: &str) -> String {
    let name = name.trim();
    if name.contains('.') {
        name.to_owned()
    } else {
        crate::command_name(name)
    }
}

/// The command and its input inside a `commands_run`, or the answer that says what is wrong.
/// (Some clients send an object as its JSON text.)
pub fn unwrap_run(args: &Value) -> Result<(String, Value), Value> {
    let hint = "Give `command` (a name) and `args` (an object, as `commands_help` describes it).";
    let Some(name) = args["command"].as_str().filter(|c| !c.trim().is_empty()) else {
        return Err(error("invalid_input", "`command` is missing.".into(), hint));
    };
    // a field put beside `args` would be lost without a word
    if let Some(extra) = args
        .as_object()
        .and_then(|o| o.keys().find(|k| !matches!(k.as_str(), "command" | "args")))
    {
        let said =
            format!("`{extra}` is not a field of `{RUN}`: the command's input goes in `args`.");
        return Err(error("invalid_input", said, hint));
    }
    let input = match &args["args"] {
        Value::Null => json!({}),
        Value::Object(_) => args["args"].clone(),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(v) if v.is_object() => v,
            _ => {
                return Err(error(
                    "invalid_input",
                    "`args` is not an object.".into(),
                    hint,
                ));
            }
        },
        _ => {
            return Err(error(
                "invalid_input",
                "`args` is not an object.".into(),
                hint,
            ));
        }
    };
    Ok((registry_name(name), input))
}

fn name_of(spec: &Value) -> &str {
    spec["name"].as_str().unwrap_or_default()
}

/// The first sentence of a description, for a list.
fn about(spec: &Value) -> String {
    let d = spec["description"].as_str().unwrap_or_default();
    let end = d.find(". ").map_or(d.len(), |i| i + 1);
    let s = &d[..end];
    if s.chars().count() <= 160 {
        s.to_owned()
    } else {
        format!("{}…", s.chars().take(159).collect::<String>())
    }
}

/// How well a command answers the words: a word that is a part of the name counts most, then one
/// inside the name, then one in the first sentence, then one further on; a command that has every
/// word comes before one that has only some.
fn score(spec: &Value, words: &[String]) -> u32 {
    let name = name_of(spec).to_lowercase();
    let parts: Vec<&str> = name.split(['.', '_']).collect();
    let first = about(spec).to_lowercase();
    let all = spec["description"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase();
    let mut total = 0;
    let mut found = 0;
    for w in words {
        let s = if parts.contains(&w.as_str()) {
            12
        } else if name.contains(w.as_str()) {
            8
        } else if first.contains(w.as_str()) {
            4
        } else if all.contains(w.as_str()) {
            1
        } else {
            0
        };
        total += s;
        found += u32::from(s > 0);
    }
    if found as usize == words.len() {
        total += 20;
    }
    total
}

/// The words of a query, without the plural `s`, so `edges` finds `edge`.
fn words(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !matches!(*w, "a" | "an" | "the" | "of" | "to" | "in" | "and"))
        .map(|w| match w.strip_suffix('s') {
            Some(stem) if stem.len() > 2 && !stem.ends_with('s') => stem.to_owned(),
            _ => w.to_owned(),
        })
        .collect()
}

fn best<'a>(specs: &'a [Value], query: &str) -> Vec<&'a Value> {
    let words = words(query);
    let mut hits: Vec<(u32, &Value)> = specs
        .iter()
        .map(|s| (score(s, &words), s))
        .filter(|(n, _)| *n > 0)
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| name_of(a.1).cmp(name_of(b.1))));
    hits.into_iter().map(|(_, s)| s).collect()
}

fn row(spec: &Value) -> Value {
    json!({"command": name_of(spec), "kind": spec["kind"], "about": about(spec)})
}

/// `commands_find`, over the commands this client may use.
pub fn find(specs: &[Value], args: &Value) -> Value {
    if let Some(query) = args["query"].as_str().filter(|q| !q.trim().is_empty()) {
        let limit = args["limit"]
            .as_u64()
            .map_or(FIND_DEFAULT, |n| (n as usize).clamp(1, FIND_LIMIT));
        let hits = best(specs, query);
        let mut reply = json!({"ok": true, "result": {
            "found": hits.len(),
            "commands": hits.iter().take(limit).map(|s| row(s)).collect::<Vec<_>>()}});
        if hits.is_empty() {
            reply["warnings"] = json!([
                "Nothing matches: try other words, or call it with nothing to see the modules."
            ]);
        }
        return reply;
    }
    let module_of = |s: &Value| name_of(s).split('.').next().unwrap_or_default().to_owned();
    let mut modules: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for s in specs {
        *modules.entry(module_of(s)).or_default() += 1;
    }
    if let Some(m) = args["module"]
        .as_str()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        if !modules.contains_key(m) {
            let names: Vec<&str> = modules.keys().map(String::as_str).collect();
            return error(
                "unknown_module",
                format!("There is no module `{m}`."),
                &format!("The modules are {}.", names.join(", ")),
            );
        }
        let of: Vec<Value> = specs
            .iter()
            .filter(|s| module_of(s) == m)
            .map(row)
            .collect();
        return json!({"ok": true, "result": {"module": m, "commands": of}});
    }
    json!({"ok": true, "result": {"modules": modules}})
}

/// `commands_help`, over the commands this client may use.
pub fn help(specs: &[Value], args: &Value) -> Value {
    let asked: Vec<String> = match &args["commands"] {
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .map(registry_name)
            .collect(),
        Value::String(s) => vec![registry_name(s)],
        _ => Vec::new(),
    };
    if asked.is_empty() || asked.len() > HELP_LIMIT {
        return error(
            "invalid_input",
            format!("`commands` takes 1 to {HELP_LIMIT} names."),
            "Find names with `commands_find`.",
        );
    }
    let mut out = Vec::new();
    let mut unknown = Vec::new();
    for name in &asked {
        match specs.iter().find(|s| name_of(s) == name) {
            Some(s) => out.push(json!({
                "command": name, "kind": s["kind"], "destructive": s["destructive"],
                "description": s["description"], "input_schema": s["input_schema"]})),
            None => {
                let near: Vec<&str> = best(specs, name).into_iter().take(5).map(name_of).collect();
                unknown.push(json!({"command": name, "near": near}));
            }
        }
    }
    if out.is_empty() {
        let mut e = error(
            "unknown_command",
            format!("There is no command `{}` here.", asked.join("`, `")),
            "`near` lists commands with names like it; `commands_find` finds more.",
        );
        e["error"]["near"] = json!(unknown);
        return e;
    }
    let mut reply = json!({"ok": true, "result": {"commands": out}});
    if !unknown.is_empty() {
        reply["result"]["unknown"] = json!(unknown);
    }
    reply
}

/// The numbered section `n` of the full instructions.
fn section(n: u32) -> Option<&'static str> {
    let text = crate::INSTRUCTIONS;
    let start = text.find(&format!("\n{n}. "))? + 1;
    let rest = &text[start..];
    let next = rest.find(&format!("\n{}. ", n + 1));
    let end = next.or_else(|| rest.find("\n\n")).unwrap_or(rest.len());
    Some(rest[..end].trim_end())
}

/// `guide`.
pub fn guide(args: &Value) -> Value {
    let list = || -> Value {
        TOPICS
            .iter()
            .map(|(name, about, _)| ((*name).to_owned(), json!(about)))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    let Some(topic) = args["topic"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    else {
        return json!({"ok": true, "result": {"topics": list()}});
    };
    let Some((_, _, of)) = TOPICS.iter().find(|t| t.0 == topic) else {
        let names: Vec<&str> = TOPICS.iter().map(|t| t.0).collect();
        return error(
            "unknown_topic",
            format!("There is no guide `{topic}`."),
            &format!("The topics are {}.", names.join(", ")),
        );
    };
    let text: Vec<&str> = of.clone().filter_map(section).collect();
    json!({"ok": true, "result": {"topic": topic, "text": text.join("\n")}})
}
