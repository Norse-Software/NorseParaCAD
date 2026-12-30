use std::collections::HashMap;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::{CommandError, CommandResult};
use crate::session::Session;

/// What a command does to the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    /// Only looks. Always allowed.
    Read,
    /// Changes a document. One undo step, and atomic.
    Write,
    /// Changes the session or a file (open, close, save, undo) and is not itself
    /// an undo step.
    Session,
}

impl CommandKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CommandKind::Read => "read",
            CommandKind::Write => "write",
            CommandKind::Session => "session",
        }
    }
}

/// Who a command is for. Nothing is taken out of the program: an edition only hides what the
/// people it is made for do not use. Everything an ordinary person makes things with is `Basic`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tier {
    #[default]
    Basic,
    /// Sheet metal, cutting for a machine and the like.
    Industrial,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Basic => "basic",
            Tier::Industrial => "industrial",
        }
    }
}

/// What a program is started as. `Full` shows everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edition {
    #[default]
    Full,
    /// Only what ordinary people use.
    Basic,
}

impl Edition {
    pub fn shows(self, tier: Tier) -> bool {
        self == Edition::Full || tier == Tier::Basic
    }
}

/// A command as it is shown to a caller: enough for a person or an agent to know
/// what it is for and how to call it.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandSpec {
    pub name: String,
    pub module: String,
    pub kind: CommandKind,
    pub description: String,
    /// JSON Schema of the input object.
    pub input_schema: Value,
    /// Takes something away that cannot be got back by looking: front ends may
    /// want the user to confirm it.
    pub destructive: bool,
    /// Writes a file.
    pub writes_files: bool,
    /// Who it is for.
    pub tier: Tier,
}

impl CommandSpec {
    /// What a batch has to know about the command.
    pub fn step_kind(&self) -> crate::batch::StepKind {
        crate::batch::StepKind {
            session: self.kind == CommandKind::Session,
            writes_files: self.writes_files,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name, "module": self.module, "kind": self.kind.as_str(),
            "description": self.description, "input_schema": self.input_schema,
            "destructive": self.destructive, "writes_files": self.writes_files,
            "tier": self.tier.as_str(),
        })
    }
}

/// A command that takes no input.
#[derive(Debug, Default, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

/// A command's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub value: Value,
    pub warnings: Vec<String>,
}

impl Output {
    pub fn new(value: Value) -> Self {
        Output {
            value,
            warnings: Vec::new(),
        }
    }

    pub fn with_warning(mut self, text: impl Into<String>) -> Self {
        self.warnings.push(text.into());
        self
    }
}

/// The answer as JSON, whichever way it went:
/// `{"ok": true, "result": …, "warnings": […]}` or `{"ok": false, "error": {…}}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply(pub Value);

impl Reply {
    pub fn is_ok(&self) -> bool {
        self.0["ok"] == json!(true)
    }
}

type Handler = Box<dyn Fn(&mut Session, Value) -> CommandResult>;

/// Something that wants to know when commands run: a module that acts on a document when it is
/// opened, saved or changed (the scripts in a document, for one). A hook runs as part of the
/// command, inside its undo step, and what it has to say comes back as the command's warnings.
pub trait CommandHooks {
    /// Before a command runs. Nothing it does can stop the command.
    fn before(&self, _session: &mut Session, _name: &str, _args: &Value) -> Vec<String> {
        Vec::new()
    }

    /// After a command worked. `changed` lists the documents whose content it changed.
    fn after(
        &self,
        _session: &mut Session,
        _name: &str,
        _args: &Value,
        _output: &Output,
        _changed: &[String],
    ) -> Vec<String> {
        Vec::new()
    }

    /// A command that ran other commands (`commands.batch`) failed, and everything they did to
    /// the documents was taken back. For a module that noted something about the documents
    /// while they ran: they are as they were at `before`.
    fn taken_back(&self, _session: &mut Session, _name: &str) {}
}

struct Entry {
    spec: CommandSpec,
    handler: Handler,
}

/// All the commands, by name. Modules add theirs; a module that is switched off
/// disappears from here and so from every front end.
pub struct CommandRegistry {
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    disabled: Vec<String>,
    tiers: HashMap<String, Tier>,
    edition: Edition,
    version: u64,
    catalog: Rc<Vec<CommandSpec>>,
    hooks: Vec<Rc<dyn CommandHooks>>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRegistry {
    pub fn new() -> Self {
        CommandRegistry {
            entries: Vec::new(),
            index: HashMap::new(),
            disabled: Vec::new(),
            tiers: HashMap::new(),
            edition: Edition::Full,
            version: 1,
            catalog: Rc::new(Vec::new()),
            hooks: Vec::new(),
        }
    }

    /// Add a command whose input is the type `I`; the schema comes from the type.
    ///
    /// # Panics
    /// If the name is already taken: two commands with one name is a bug in the
    /// modules, found the first time the program starts.
    pub fn add<I>(
        &mut self,
        module: &str,
        name: &str,
        kind: CommandKind,
        description: &str,
        handler: impl Fn(&mut Session, I) -> CommandResult + 'static,
    ) where
        I: DeserializeOwned + JsonSchema,
    {
        assert!(
            !self.index.contains_key(name),
            "command {name} is registered twice"
        );
        assert!(
            valid_name(name),
            "command name `{name}` must be `module.verb`, in lower case"
        );
        let schema = serde_json::to_value(schemars::schema_for!(I)).unwrap_or(Value::Null);
        let command = name.to_owned();
        let wrapped: Handler = Box::new(move |session, args| {
            let input: I = serde_json::from_value(args).map_err(|e| {
                CommandError::new("invalid_input", e.to_string())
                    .with_hint(format!("See input_schema of `{command}` in commands.list."))
            })?;
            handler(session, input)
        });
        self.index.insert(name.to_owned(), self.entries.len());
        self.entries.push(Entry {
            spec: CommandSpec {
                name: name.to_owned(),
                module: module.to_owned(),
                kind,
                description: description.to_owned(),
                input_schema: schema,
                destructive: false,
                writes_files: false,
                tier: self.tiers.get(module).copied().unwrap_or_default(),
            },
            handler: wrapped,
        });
        self.refresh();
    }

    /// Say that a command takes something away. Front ends may ask first.
    ///
    /// # Panics
    /// If there is no such command.
    pub fn mark_destructive(&mut self, name: &str) {
        self.entry_mut(name).spec.destructive = true;
        self.refresh();
    }

    /// Say that a command writes a file.
    ///
    /// # Panics
    /// If there is no such command.
    pub fn mark_writes_files(&mut self, name: &str) {
        self.entry_mut(name).spec.writes_files = true;
        self.refresh();
    }

    fn entry_mut(&mut self, name: &str) -> &mut Entry {
        let at = *self
            .index
            .get(name)
            .unwrap_or_else(|| panic!("no command {name}"));
        &mut self.entries[at]
    }

    fn enabled(&self, e: &Entry) -> bool {
        !self.disabled.contains(&e.spec.module) && !self.left_out(e)
    }

    /// Whether the edition leaves a command out.
    fn left_out(&self, e: &Entry) -> bool {
        !self
            .edition
            .shows(self.tiers.get(&e.spec.module).copied().unwrap_or_default())
    }

    /// Say who a module's commands are for. The default is everyone.
    pub fn mark_module_tier(&mut self, module: &str, tier: Tier) {
        self.tiers.insert(module.to_owned(), tier);
        for e in &mut self.entries {
            if e.spec.module == module {
                e.spec.tier = tier;
            }
        }
        self.refresh();
    }

    /// Choose what is shown. A command the edition leaves out is gone from the list and is refused
    /// with `not_in_edition`; nothing is removed, and starting as `Full` brings it back.
    pub fn set_edition(&mut self, edition: Edition) {
        self.edition = edition;
        self.refresh();
    }

    pub fn edition(&self) -> Edition {
        self.edition
    }

    fn refresh(&mut self) {
        self.version += 1;
        self.catalog = Rc::new(
            self.entries
                .iter()
                .filter(|e| self.enabled(e))
                .map(|e| e.spec.clone())
                .collect(),
        );
    }

    /// Switch a module's commands off or on.
    pub fn set_module_enabled(&mut self, module: &str, on: bool) {
        self.disabled.retain(|m| m != module);
        if !on {
            self.disabled.push(module.to_owned());
        }
        self.refresh();
    }

    /// The commands that can be called, in the order they were added.
    pub fn specs(&self) -> &[CommandSpec] {
        &self.catalog
    }

    pub(crate) fn catalog(&self) -> (u64, Rc<Vec<CommandSpec>>) {
        (self.version, Rc::clone(&self.catalog))
    }

    pub fn spec(&self, name: &str) -> Option<&CommandSpec> {
        self.catalog.iter().find(|s| s.name == name)
    }

    /// Have a module told about every command that runs.
    pub fn add_hooks(&mut self, hooks: Rc<dyn CommandHooks>) {
        self.hooks.push(hooks);
    }

    /// The nearest names to one that was not found: same start, or a few edits away.
    fn near(&self, name: &str) -> Vec<String> {
        let mut scored: Vec<(usize, &str)> = self
            .catalog
            .iter()
            .map(|s| {
                let d = edit_distance(name, &s.name);
                let prefix = s.name.starts_with(name) || name.starts_with(&s.name);
                (if prefix { 0 } else { d }, s.name.as_str())
            })
            .filter(|(d, _)| *d <= 3)
            .collect();
        scored.sort();
        scored
            .into_iter()
            .take(3)
            .map(|(_, n)| n.to_owned())
            .collect()
    }

    /// Run a command by name. `Null` input means no input.
    pub fn run(&self, session: &mut Session, name: &str, args: Value) -> CommandResult {
        let Some(&at) = self.index.get(name) else {
            return Err(self.unknown(name));
        };
        let entry = &self.entries[at];
        if self.left_out(entry) && !self.disabled.contains(&entry.spec.module) {
            return Err(CommandError::new(
                "not_in_edition",
                format!("`{name}` is not part of this edition of the program."),
            )
            .with_hint(
                "It belongs to the full edition (sheet metal, cutting for a machine and the like).",
            ));
        }
        if !self.enabled(entry) {
            return Err(self.unknown(name));
        }
        // inside a batch nothing runs that the batch could not take back, whoever asks for it (a
        // step, a command a step calls, a rule a step sets off)
        if session.in_batch()
            && let Some(why) = crate::batch::refusal(name, entry.spec.step_kind())
        {
            return Err(CommandError::new(
                "not_in_batch",
                format!("`{name}` cannot run inside a batch: {why}."),
            )
            .with_hint("Run it by itself, before or after the batch."));
        }
        session.attach_catalog(self);
        let args = if args.is_null() {
            Value::Object(Map::new())
        } else {
            args
        };
        let hooks = &self.hooks;
        let shown = args.clone();
        session.execute(entry.spec.kind, &entry.spec.name, hooks, &shown, |s| {
            (entry.handler)(s, args)
        })
    }

    fn unknown(&self, name: &str) -> CommandError {
        let near = self.near(name);
        let mut e = CommandError::new("unknown_command", format!("There is no command `{name}`."));
        e = if near.is_empty() {
            e.with_hint("Call commands.list to see what is available.")
        } else {
            e.with_hint(format!("Did you mean {}?", near.join(" or ")))
        };
        e
    }

    /// Run a command and give the answer as JSON, for front ends that only pass
    /// text along.
    pub fn call(&self, session: &mut Session, name: &str, args: Value) -> Reply {
        Reply(match self.run(session, name, args) {
            Ok(out) => json!({"ok": true, "result": out.value, "warnings": out.warnings}),
            Err(e) => json!({"ok": false, "error": e.to_json()}),
        })
    }
}

/// `module.verb`: lower case letters, one dot, and underscores only after it. That
/// is what lets a front end that cannot use dots in names swap the dot for an
/// underscore and back without a table.
fn valid_name(name: &str) -> bool {
    let Some((module, verb)) = name.split_once('.') else {
        return false;
    };
    !module.is_empty()
        && !verb.is_empty()
        && module.chars().all(|c| c.is_ascii_lowercase())
        && verb.chars().all(|c| c.is_ascii_lowercase() || c == '_')
}

fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (up + 1).min(row[j] + 1).min(diag + usize::from(ca != cb));
            diag = up;
        }
    }
    row[b.len()]
}
