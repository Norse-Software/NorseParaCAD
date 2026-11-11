//! The session: the documents that are open and everything that goes with them
//! (which one is active, what can be undone, what a module has cached).
//!
//! A session lives on one thread (see [`crate::host`]). It is not `Send`: the
//! modeling kernel's shapes are not, and the kernel's file translators are not
//! safe to run from several threads at once.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use indexmap::IndexMap;

use crate::command::{
    CommandError, CommandHooks, CommandKind, CommandRegistry, CommandResult, CommandSpec,
};
use crate::model::Document;

/// How many steps back the history keeps.
const UNDO_DEPTH: usize = 200;

/// A document that is open.
/// What `Session::snapshot` gives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionSnapshot {
    /// Id, generation, unsaved changes.
    pub docs: Vec<(String, u64, bool)>,
    pub active: Option<String>,
    pub history_depth: usize,
    pub redo_depth: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocEntry {
    pub doc: Document,
    pub path: Option<PathBuf>,
    /// Changes whenever the content does, and never takes a value it has had
    /// before, so a module can cache work against it.
    pub generation: u64,
    pub saved_generation: u64,
}

impl DocEntry {
    pub fn dirty(&self) -> bool {
        self.generation != self.saved_generation
    }
}

#[derive(Clone)]
struct State {
    docs: IndexMap<String, DocEntry>,
}

struct Step {
    label: String,
    state: State,
    /// Who made the change: set by a front end that has more than one kind of user.
    origin: Option<String>,
}

/// One step of the history, as a front end shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryItem {
    pub label: String,
    pub origin: Option<String>,
}

struct Group {
    label: String,
    before: State,
    depth: usize,
    /// Who began it: the step it makes is theirs, whoever ends it.
    origin: Option<String>,
}

pub struct Session {
    docs: IndexMap<String, DocEntry>,
    active: Option<String>,
    /// When set, files are only written inside this folder.
    pub project_dir: Option<PathBuf>,
    next_doc: u32,
    tick: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    group: Option<Group>,
    from_disk: std::collections::HashSet<String>,
    /// Documents whose file is read-only on the disk (a file attribute, not a flag in the file).
    locked: std::collections::HashSet<String>,
    registry: Option<Rc<CommandRegistry>>,
    quiet: u32,
    /// Above zero while [`Session::preview`] runs.
    previewing: u32,
    origin: Option<String>,
    catalog: (u64, Rc<Vec<CommandSpec>>),
    ext: HashMap<TypeId, Box<dyn Any>>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Session {
            docs: IndexMap::new(),
            active: None,
            project_dir: None,
            next_doc: 1,
            tick: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            group: None,
            from_disk: std::collections::HashSet::new(),
            locked: std::collections::HashSet::new(),
            registry: None,
            quiet: 0,
            previewing: 0,
            origin: None,
            catalog: (0, Rc::new(Vec::new())),
            ext: HashMap::new(),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    // -- the documents ------------------------------------------------------

    /// Open a document in the session and make it the active one. Returns its id
    /// (`doc1`, `doc2` …), which no later document reuses.
    pub fn add_document(&mut self, doc: Document, path: Option<PathBuf>) -> String {
        let id = format!("doc{}", self.next_doc);
        self.next_doc += 1;
        let generation = self.next_tick();
        let entry = DocEntry {
            doc,
            path,
            generation,
            saved_generation: generation,
        };
        // a document made while a group is open began as it is now: undoing the group
        // takes it back to that, not to a state it never had
        if let Some(g) = &mut self.group {
            g.before.docs.insert(id.clone(), entry.clone());
        }
        // a document that arrives with a file name came from a disk and is not trusted with
        // scripts until somebody says so; one made here was written here
        if entry.path.is_some() {
            self.from_disk.insert(id.clone());
        }
        self.docs.insert(id.clone(), entry);
        self.active = Some(id.clone());
        id
    }

    /// Say that a document came from a file the disk keeps read-only (or that it no longer does).
    pub fn set_locked(&mut self, id: &str, on: bool) {
        if on {
            self.locked.insert(id.to_owned());
        } else {
            self.locked.remove(id);
        }
    }

    /// Whether edits to a document are refused: its file says so (the `read_only` flag kept in the
    /// document) or the disk does (the file was opened read-only).
    pub fn is_read_only(&self, id: &str) -> bool {
        self.locked.contains(id) || self.docs.get(id).is_some_and(|e| e.doc.is_read_only())
    }

    /// Whether the document is read-only only because of the file on the disk.
    pub fn is_locked_on_disk(&self, id: &str) -> bool {
        self.locked.contains(id)
    }

    /// Whether commands are being tried (a preview) or run on behalf of another command (a rule):
    /// what they do is not a step of its own and is not logged.
    pub fn is_quiet(&self) -> bool {
        self.quiet > 0
    }

    /// Who the commands that run now are for (`gui`, `mcp` …), if a front end said.
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    /// The read-only document a writing command changed, if it did: the command is taken back.
    fn changed_read_only(&self, before: &State) -> Option<String> {
        self.docs.iter().find_map(|(id, now)| {
            let was = before.docs.get(id)?;
            let locked = self.locked.contains(id) || was.doc.is_read_only();
            (locked && was.doc != now.doc).then(|| id.clone())
        })
    }

    /// Whether the document was opened from a file (as against made in this session).
    pub fn arrived_from_disk(&self, id: &str) -> bool {
        self.from_disk.contains(id)
    }

    pub fn close_document(&mut self, id: &str) -> bool {
        let removed = self.docs.shift_remove(id).is_some();
        self.from_disk.remove(id);
        self.locked.remove(id);
        if removed && self.active.as_deref() == Some(id) {
            self.active = self.docs.keys().next_back().cloned();
        }
        removed
    }

    pub fn ids(&self) -> Vec<String> {
        self.docs.keys().cloned().collect()
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn set_active(&mut self, id: &str) -> Result<(), CommandError> {
        self.resolve(Some(id))?;
        self.active = Some(id.to_owned());
        Ok(())
    }

    /// The id a command means: the one named, or else the active document.
    pub fn resolve(&self, doc: Option<&str>) -> Result<String, CommandError> {
        match doc {
            Some(id) if self.docs.contains_key(id) => Ok(id.to_owned()),
            Some(id) => Err(CommandError::new(
                "unknown_document",
                format!("No document `{id}` is open."),
            )
            .with_hint(if self.docs.is_empty() {
                "Nothing is open. Open or create a document first.".to_owned()
            } else {
                format!("Open documents: {}.", self.ids().join(", "))
            })),
            None => self.active.clone().ok_or_else(|| {
                CommandError::new("no_document", "No document is open.")
                    .with_hint("Open one with document.open, or create one with part.new.")
            }),
        }
    }

    pub fn entry(&self, doc: Option<&str>) -> Result<(&str, &DocEntry), CommandError> {
        let id = self.resolve(doc)?;
        let (key, entry) = self.docs.get_key_value(&id).expect("resolved ids exist");
        Ok((key.as_str(), entry))
    }

    /// The document for changing. The caller says so by calling this: it is the
    /// session, not the command, that finds out afterwards that the content changed.
    pub fn document_mut(&mut self, doc: Option<&str>) -> Result<&mut Document, CommandError> {
        let id = self.resolve(doc)?;
        Ok(&mut self.docs.get_mut(&id).expect("resolved ids exist").doc)
    }

    pub fn entry_mut(&mut self, doc: Option<&str>) -> Result<&mut DocEntry, CommandError> {
        let id = self.resolve(doc)?;
        Ok(self.docs.get_mut(&id).expect("resolved ids exist"))
    }

    /// Say that the content of a document was changed by a command that is not an undo step
    /// (saving an assembly in another folder rewrites the paths it holds), so nothing cached
    /// against the old content is mistaken for the new.
    pub fn touch(&mut self, id: &str) {
        let t = self.next_tick();
        if let Some(e) = self.docs.get_mut(id) {
            e.generation = t;
        }
    }

    /// Make everything cached against this document forget it, without calling it changed:
    /// for when what a rebuild depends on has changed outside the document (a trust given).
    pub fn refresh(&mut self, id: &str) {
        let t = self.next_tick();
        if let Some(e) = self.docs.get_mut(id) {
            let clean = !e.dirty();
            e.generation = t;
            if clean {
                e.saved_generation = t;
            }
        }
    }

    /// Record that the document in `id` was written to disk as it stands.
    pub fn mark_saved(&mut self, id: &str, path: PathBuf) {
        if let Some(e) = self.docs.get_mut(id) {
            e.saved_generation = e.generation;
            e.path = Some(path);
        }
    }

    // -- what a module keeps -------------------------------------------------

    /// A module's own state, made the first time it is asked for.
    pub fn ext<T: Default + 'static>(&mut self) -> &mut T {
        self.ext
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .expect("the type id matches the type")
    }

    // -- files ----------------------------------------------------------------

    /// A path as a command gave it: relative to the project folder (or the
    /// working folder when there is none). A path that is going to be written must
    /// stay inside the project folder, when there is one.
    pub fn resolve_path(&self, path: &str, for_write: bool) -> Result<PathBuf, CommandError> {
        if path.trim().is_empty() {
            return Err(CommandError::new("invalid_input", "The path is empty."));
        }
        let base = match &self.project_dir {
            Some(p) => p.clone(),
            None => std::env::current_dir().unwrap_or_default(),
        };
        let full = normalise(&base.join(path));
        if for_write && let Some(project) = &self.project_dir {
            let project = project
                .canonicalize()
                .unwrap_or_else(|_| normalise(project));
            let parent = full.parent().unwrap_or(Path::new("/"));
            let parent = parent
                .canonicalize()
                .unwrap_or_else(|_| parent.to_path_buf());
            if !parent.starts_with(&project) {
                return Err(CommandError::new(
                    "outside_project",
                    format!("`{path}` is outside the project folder, so it is not written."),
                )
                .with_hint(format!("Use a path inside {}.", project.display())));
            }
        }
        Ok(full)
    }

    // -- the command catalog ----------------------------------------------------

    pub(crate) fn attach_catalog(&mut self, registry: &CommandRegistry) {
        let (version, catalog) = registry.catalog();
        if self.catalog.0 != version {
            self.catalog = (version, catalog);
        }
    }

    /// Let commands (and scripts) call other commands by name: the front end gives the session
    /// the registry it runs on.
    pub fn attach_registry(&mut self, registry: Rc<CommandRegistry>) {
        self.registry = Some(registry);
    }

    pub fn registry(&self) -> Option<Rc<CommandRegistry>> {
        self.registry.clone()
    }

    /// While set, commands that run make no undo steps of their own: the command that is
    /// running them (a rule that calls others) is the one step. Calls nest.
    pub fn set_quiet(&mut self, on: bool) {
        if on {
            self.quiet += 1;
        } else {
            self.quiet = self.quiet.saturating_sub(1);
        }
    }

    /// Try something and put everything back. `f` runs with the session as it is; whatever it
    /// changes in the documents is taken back afterwards, makes no undo step and clears no redo
    /// steps, and leaves every document with the generation it had (so nothing is marked as
    /// changed, and nothing cached against the real content is lost). For showing what a
    /// command would do before it is given.
    pub fn preview<R>(&mut self, f: impl FnOnce(&mut Session) -> R) -> R {
        let before = self.state();
        let generations: Vec<(String, u64)> = self
            .docs
            .iter()
            .map(|(id, e)| (id.clone(), e.generation))
            .collect();
        self.quiet += 1;
        self.previewing += 1;
        let r = f(self);
        self.previewing = self.previewing.saturating_sub(1);
        self.quiet = self.quiet.saturating_sub(1);
        self.restore(before);
        for (id, g) in generations {
            if let Some(e) = self.docs.get_mut(&id) {
                e.generation = g;
            }
        }
        r
    }

    /// Whether what runs now is a preview (see [`Session::preview`]) that will be taken back: a
    /// command that would write a file can write it somewhere that does not matter instead.
    pub fn previewing(&self) -> bool {
        self.previewing > 0
    }

    /// The commands that can be called now.
    pub fn catalog(&self) -> Rc<Vec<CommandSpec>> {
        Rc::clone(&self.catalog.1)
    }

    // -- running commands, undo --------------------------------------------------

    fn state(&self) -> State {
        State {
            docs: self.docs.clone(),
        }
    }

    /// Put the documents that are open back to what `target` held. Only content
    /// goes back: a document opened since is left open, one closed since is not
    /// opened again, and the active document and file names stay as they are, since
    /// opening, closing and saving are not steps that undo takes back. A document
    /// whose content changes gets a generation nobody has seen, so nothing cached
    /// against the old content is mistaken for the new.
    fn restore(&mut self, target: State) {
        for (id, then) in target.docs {
            let Some(now) = self.docs.get_mut(&id) else {
                continue;
            };
            if now.doc != then.doc {
                now.doc = then.doc;
                self.tick += 1;
                now.generation = self.tick;
            }
        }
    }

    /// Give every document whose content now differs from `before` a new
    /// generation.
    fn stamp_changes(&mut self, before: &State) {
        let changed: Vec<String> = self
            .docs
            .iter()
            .filter(|(id, now)| before.docs.get(*id).is_none_or(|was| was.doc != now.doc))
            .map(|(id, _)| id.clone())
            .collect();
        for id in changed {
            let t = self.next_tick();
            if let Some(e) = self.docs.get_mut(&id) {
                e.generation = t;
            }
        }
    }

    /// Whether the content of any document that was open then and is open now has
    /// changed.
    fn differs(&self, before: &State) -> bool {
        self.docs
            .iter()
            .any(|(id, now)| before.docs.get(id).is_some_and(|was| was.doc != now.doc))
    }

    /// Say who the commands that follow are run for. The steps they make remember it.
    pub fn set_origin(&mut self, origin: Option<String>) {
        self.origin = origin;
    }

    fn push_undo(&mut self, label: String, state: State) {
        let origin = self.origin.clone();
        self.undo.push(Step {
            label,
            state,
            origin,
        });
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Run a command's body with the bookkeeping its kind needs. A writing command
    /// is atomic: if it fails, whatever it had changed is put back. If it works
    /// and changed something, it becomes one undo step, or part of the open group.
    pub(crate) fn execute(
        &mut self,
        kind: CommandKind,
        name: &str,
        hooks: &[Rc<dyn CommandHooks>],
        args: &serde_json::Value,
        run: impl FnOnce(&mut Session) -> CommandResult,
    ) -> CommandResult {
        let before = (kind == CommandKind::Write).then(|| self.state());
        let mut notes: Vec<String> = Vec::new();
        for h in hooks {
            notes.extend(h.before(self, name, args));
        }
        // a command that panics must not take the session with it
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self)))
            .unwrap_or_else(|_| {
                Err(
                    CommandError::new("internal_error", format!("`{name}` crashed.")).with_hint(
                        "This is a bug in Norse ParaCAD. The document is as it was before the command.",
                    ),
                )
            });
        let Some(before) = before else {
            return match outcome {
                Ok(mut out) => {
                    for h in hooks {
                        notes.extend(h.after(self, name, args, &out, &[]));
                    }
                    out.warnings.extend(notes);
                    Ok(out)
                }
                err => err,
            };
        };
        match outcome {
            Err(e) => {
                self.restore(before);
                Err(e)
            }
            Ok(mut out) => {
                if let Some(id) = self.changed_read_only(&before) {
                    self.restore(before);
                    return Err(CommandError::new(
                        "read_only",
                        format!("`{id}` is read-only, so `{name}` did not change it."),
                    )
                    .with_hint("Use Save a copy to keep your work in a new file, or turn read-only off first (document.set_read_only)."));
                }
                self.stamp_changes(&before);
                if !hooks.is_empty() {
                    let changed: Vec<String> = self
                        .docs
                        .iter()
                        .filter(|(id, now)| {
                            before.docs.get(*id).is_none_or(|was| was.doc != now.doc)
                        })
                        .map(|(id, _)| id.clone())
                        .collect();
                    for h in hooks {
                        notes.extend(h.after(self, name, args, &out, &changed));
                    }
                    // what the hooks did is part of the same step
                    self.stamp_changes(&before);
                }
                out.warnings.extend(notes);
                if self.differs(&before) && self.group.is_none() && self.quiet == 0 {
                    self.push_undo(name.to_owned(), before);
                }
                Ok(out)
            }
        }
    }

    /// Start collecting the writing commands that follow into one undo step.
    /// Groups nest: only the outermost one makes a step.
    pub fn begin_group(&mut self, label: &str) {
        match &mut self.group {
            Some(g) => g.depth += 1,
            None => {
                self.group = Some(Group {
                    label: label.to_owned(),
                    before: self.state(),
                    depth: 1,
                    origin: self.origin.clone(),
                });
            }
        }
    }

    /// Finish a group. Returns false when none was open.
    pub fn end_group(&mut self) -> bool {
        let Some(g) = &mut self.group else {
            return false;
        };
        g.depth -= 1;
        if g.depth == 0 {
            let g = self.group.take().expect("checked above");
            if self.differs(&g.before) {
                let own = std::mem::replace(&mut self.origin, g.origin);
                self.push_undo(g.label, g.before);
                self.origin = own;
            }
        }
        true
    }

    pub fn group_open(&self) -> bool {
        self.group.is_some()
    }

    /// Take back the last step. Returns its label.
    pub fn undo(&mut self) -> Result<String, CommandError> {
        self.guard_history()?;
        let step = self
            .undo
            .pop()
            .ok_or_else(|| CommandError::new("nothing_to_undo", "There is nothing to undo."))?;
        let current = self.state();
        self.restore(step.state);
        self.redo.push(Step {
            label: step.label.clone(),
            state: current,
            origin: step.origin,
        });
        Ok(step.label)
    }

    pub fn redo(&mut self) -> Result<String, CommandError> {
        self.guard_history()?;
        let step = self
            .redo
            .pop()
            .ok_or_else(|| CommandError::new("nothing_to_redo", "There is nothing to redo."))?;
        let current = self.state();
        self.restore(step.state);
        self.undo.push(Step {
            label: step.label.clone(),
            state: current,
            origin: step.origin,
        });
        Ok(step.label)
    }

    fn guard_history(&self) -> Result<(), CommandError> {
        if self.group.is_some() {
            return Err(
                CommandError::new("group_open", "A group of steps is still open.")
                    .with_hint("Call session.end_group first."),
            );
        }
        Ok(())
    }

    /// The history with who made each step.
    pub fn history_detailed(&self) -> (Vec<HistoryItem>, Vec<HistoryItem>) {
        let item = |s: &Step| HistoryItem {
            label: s.label.clone(),
            origin: s.origin.clone(),
        };
        (
            self.undo.iter().map(item).collect(),
            self.redo.iter().map(item).collect(),
        )
    }

    /// Every open document with its generation and whether it has unsaved changes, and the
    /// active one: what a front end compares from one command to the next to see what changed.
    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            docs: self
                .docs
                .iter()
                .map(|(id, e)| (id.clone(), e.generation, e.dirty()))
                .collect(),
            active: self.active.clone(),
            history_depth: self.undo.len(),
            redo_depth: self.redo.len(),
        }
    }

    /// Labels of the steps that can be undone (latest last) and redone.
    pub fn history(&self) -> (Vec<String>, Vec<String>) {
        (
            self.undo.iter().map(|s| s.label.clone()).collect(),
            self.redo.iter().map(|s| s.label.clone()).collect(),
        )
    }
}

/// A path with `.` and `..` folded away, without looking at the disk.
fn normalise(path: &Path) -> PathBuf {
    let mut out: Vec<Component> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) => {}
                _ => out.push(c),
            },
            other => out.push(other),
        }
    }
    out.into_iter().collect()
}
