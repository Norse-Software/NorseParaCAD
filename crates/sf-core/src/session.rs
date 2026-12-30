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
use crate::extra::Extra;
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

/// A change to one extra member of one document that can be taken back and made again on the
/// member as it is, without a copy of the document: what a step of the history keeps instead of
/// the documents as they were, for a command that says what it changed (a sculpt stroke says
/// which points moved and how). The module that keeps the member makes it.
pub trait MemberDelta {
    /// Take the change back: the member is as the change left it. When the change cannot be
    /// taken (the member is not what it expects) it says why and changes nothing.
    fn undo(&self, extra: &mut Extra) -> Result<(), String>;
    /// Make the change again: the member is as it was before the change.
    fn redo(&self, extra: &mut Extra) -> Result<(), String>;
    /// This change followed by `later` (made on what this one left) as one change, when the two
    /// can be put together.
    fn then(&self, later: &dyn MemberDelta) -> Option<Rc<dyn MemberDelta>>;
    /// About how many bytes the change keeps.
    fn bytes(&self) -> usize;
    fn as_any(&self) -> &dyn Any;
}

/// A change a command made and described (see [`Session::offer_delta`]).
#[derive(Clone)]
struct Offer {
    doc: String,
    member: String,
    /// The version of the member the change was made on, and the one it made.
    from: u64,
    to: u64,
    delta: Rc<dyn MemberDelta>,
}

/// The changes the commands that ran so far in the current step described, in order. `broken`
/// once one of them changed something it did not describe.
#[derive(Clone, Default)]
struct Offers {
    list: Vec<Offer>,
    broken: bool,
}

impl Offers {
    fn push(&mut self, o: Offer) {
        if let Some(last) = self.list.last_mut()
            && last.doc == o.doc
            && last.member == o.member
            && last.to == o.from
            && let Some(both) = last.delta.then(o.delta.as_ref())
        {
            last.delta = both;
            last.to = o.to;
            return;
        }
        self.list.push(o);
    }

    fn extend(&mut self, other: Offers) {
        self.broken |= other.broken;
        for o in other.list {
            self.push(o);
        }
    }
}

/// What a step of the history takes the documents back (or forward) to.
enum UndoStep {
    /// The documents as they were.
    Snapshot(State),
    /// A change to one member of one document (a sculpt stroke) from version `from` of the
    /// member to version `to`: taken back on `to` (which then is `from` again, and gets its
    /// number back) or made again on `from`.
    SculptDelta {
        doc: String,
        member: String,
        from: u64,
        to: u64,
        delta: Rc<dyn MemberDelta>,
    },
}

struct Step {
    label: String,
    change: UndoStep,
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
    /// Set while [`Session::all_or_nothing`] runs the steps of a batch.
    in_batch: bool,
    /// What the running command wants its undo step called, instead of its own name.
    step_name: Option<String>,
    origin: Option<String>,
    catalog: (u64, Rc<Vec<CommandSpec>>),
    ext: HashMap<TypeId, Box<dyn Any>>,
    /// The changes described by the commands of the step that is being made (see
    /// [`Session::offer_delta`]).
    offers: Offers,
    /// How deep writing commands are running inside each other.
    running: u32,
    /// Whether described changes are kept as the steps of the history (see
    /// [`Session::set_delta_undo`]).
    delta_undo: bool,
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
            in_batch: false,
            step_name: None,
            origin: None,
            catalog: (0, Rc::new(Vec::new())),
            ext: HashMap::new(),
            offers: Offers::default(),
            running: 0,
            delta_undo: true,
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

    /// Say that a document with no file of its own came from one (a copy of an example), so its
    /// scripts are trusted no more than those of a file that was opened.
    pub fn mark_from_disk(&mut self, id: &str) {
        self.from_disk.insert(id.to_owned());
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

    /// Whether the commands that run now are the person's own, given in the program's window
    /// (origin [`crate::host::PERSON`]), not an agent's or a caller nobody named.
    pub fn from_person(&self) -> bool {
        self.origin.as_deref() == Some(crate::host::PERSON)
    }

    /// A path as a command gave it: relative to the project folder (or the
    /// working folder when there is none). A path that is going to be written must
    /// stay inside the project folder, when there is one, unless the person's own window
    /// gave it: a file the person chose in the window is written where they chose.
    pub fn resolve_path(&self, path: &str, for_write: bool) -> Result<PathBuf, CommandError> {
        if path.trim().is_empty() {
            return Err(CommandError::new("invalid_input", "The path is empty."));
        }
        let base = match &self.project_dir {
            Some(p) => p.clone(),
            None => std::env::current_dir().unwrap_or_default(),
        };
        let full = normalise(&base.join(path));
        if for_write
            && !self.from_person()
            && let Some(project) = &self.project_dir
        {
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
        let offers = std::mem::take(&mut self.offers);
        self.quiet += 1;
        self.previewing += 1;
        let r = f(self);
        self.previewing = self.previewing.saturating_sub(1);
        self.quiet = self.quiet.saturating_sub(1);
        self.restore(before);
        self.offers = offers;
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

    /// Run the steps of a batch for the command that is running: the commands `f` runs make no
    /// undo steps of their own, and none runs that could not be taken back
    /// ([`crate::batch::refusal`]). When `f` fails, a document opened meanwhile is closed and the
    /// active document is the one it was; the running command, failing with it, puts back what
    /// is in the documents.
    pub(crate) fn all_or_nothing<R>(
        &mut self,
        f: impl FnOnce(&mut Session) -> Result<R, CommandError>,
    ) -> Result<R, CommandError> {
        let (open, active, quiet) = (self.ids(), self.active.clone(), self.quiet);
        self.quiet = quiet + 1;
        self.in_batch = true;
        let r = f(self);
        self.in_batch = false;
        // (not one less: a command that crashed may have left it raised)
        self.quiet = quiet;
        if r.is_err() {
            for id in self.ids() {
                if !open.contains(&id) {
                    self.close_document(&id);
                    crate::track::forget(self, &id);
                }
            }
            self.active = active.filter(|id| self.docs.contains_key(id));
        }
        r
    }

    /// Whether the commands that run now are the steps of a batch.
    pub fn in_batch(&self) -> bool {
        self.in_batch
    }

    /// Give the undo step of the running command a name of its own.
    pub(crate) fn name_step(&mut self, name: &str) {
        self.step_name = Some(name.to_owned());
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

    /// Take back what a command that failed did: as `restore`, and a document that had nothing
    /// unsaved before has nothing unsaved now.
    fn take_back(&mut self, before: State) {
        let clean: Vec<String> = before
            .docs
            .iter()
            .filter(|(_, e)| !e.dirty())
            .map(|(id, _)| id.clone())
            .collect();
        self.restore(before);
        for id in clean {
            if let Some(e) = self.docs.get_mut(&id) {
                e.saved_generation = e.generation;
            }
        }
    }

    /// The documents whose content now differs from `before` (or that were not open then),
    /// each with whether it was open then.
    fn changed_since(&self, before: &State) -> Vec<(String, bool)> {
        self.docs
            .iter()
            .filter_map(|(id, now)| match before.docs.get(id) {
                None => Some((id.clone(), false)),
                Some(was) => (was.doc != now.doc).then(|| (id.clone(), true)),
            })
            .collect()
    }

    /// As `changed_since`, after putting back every extra member whose content a command did not
    /// change but that it took a new version of (a command that looked at a member for changing
    /// and changed nothing): its version stays the one the history knows.
    fn settle(&mut self, before: &State) -> Vec<(String, bool)> {
        for (id, now) in self.docs.iter_mut() {
            let Some(was) = before.docs.get(id) else {
                continue;
            };
            let same: Vec<String> = now
                .doc
                .extra
                .keys()
                .filter(|k| {
                    let (a, b) = (now.doc.extra.member(k), was.doc.extra.member(k));
                    a.zip(b).is_some_and(|(a, b)| a.rev() != b.rev() && a == b)
                })
                .cloned()
                .collect();
            for k in same {
                if let Some(m) = was.doc.extra.member(&k) {
                    now.doc.extra.insert_member(k, m.clone());
                }
            }
        }
        self.changed_since(before)
    }

    /// Give each of these documents a new generation.
    fn stamp(&mut self, changed: &[(String, bool)]) {
        for (id, _) in changed {
            let t = self.next_tick();
            if let Some(e) = self.docs.get_mut(id) {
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

    /// Say what the running command changed in an extra member of a document, so the step of
    /// the history can keep that instead of a copy of the documents. `from` is the version of the
    /// member ([`Extra::rev`]) the change was made on; the member must now be the version the
    /// change made. The step uses it only when it covers everything the step changed (otherwise
    /// it keeps the documents as before, as for any command).
    pub fn offer_delta(&mut self, doc: &str, member: &str, from: u64, delta: Rc<dyn MemberDelta>) {
        if !self.delta_undo {
            return;
        }
        let Some(to) = self.docs.get(doc).and_then(|e| e.doc.extra.rev(member)) else {
            return;
        };
        self.offers.push(Offer {
            doc: doc.to_owned(),
            member: member.to_owned(),
            from,
            to,
            delta,
        });
    }

    /// Whether the history keeps described changes (the default) or, for every step, the
    /// documents as they were. The two give the same documents on undo and redo; the second
    /// keeps more memory. For tests that compare the two, and as a way out should a described
    /// change ever be wrong.
    pub fn set_delta_undo(&mut self, on: bool) {
        self.delta_undo = on;
    }

    /// The step for what changed since `before`, when the described changes cover it: one
    /// member of one document, every link of the chain of versions accounted for.
    fn delta_step(
        &self,
        before: &State,
        changed: &[(String, bool)],
        offers: &Offers,
    ) -> Option<UndoStep> {
        if offers.broken || offers.list.len() != 1 {
            return None;
        }
        let o = &offers.list[0];
        let [(id, true)] = changed else {
            return None;
        };
        let was = &before.docs.get(id)?.doc;
        let now = &self.docs.get(id)?.doc;
        if *id != o.doc
            || was.extra.rev(&o.member) != Some(o.from)
            || now.extra.rev(&o.member) != Some(o.to)
            || !was.same_except(now, &o.member)
        {
            return None;
        }
        // in a debug build, prove the step: taken back it gives the member as it was, made
        // again the member as it is
        #[cfg(debug_assertions)]
        {
            let mut back = now.extra.clone();
            let undone = o.delta.undo(&mut back);
            let same = undone.is_ok() && back.member(&o.member) == was.extra.member(&o.member);
            let redone = o.delta.redo(&mut back);
            let again = redone.is_ok() && back.member(&o.member) == now.extra.member(&o.member);
            debug_assert!(
                same && again,
                "the change described for `{}` does not undo and redo to the same member",
                o.member
            );
            if !(same && again) {
                return None;
            }
        }
        Some(UndoStep::SculptDelta {
            doc: o.doc.clone(),
            member: o.member.clone(),
            from: o.from,
            to: o.to,
            delta: Rc::clone(&o.delta),
        })
    }

    fn push_undo(&mut self, label: String, change: UndoStep) {
        let origin = self.origin.clone();
        self.undo.push(Step {
            label,
            change,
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
        // the changes this command describes are its own; those of the commands before it in the
        // same step wait outside
        let outer = before.is_some().then(|| std::mem::take(&mut self.offers));
        if before.is_some() {
            self.running += 1;
        }
        let mut notes: Vec<String> = Vec::new();
        for h in hooks {
            notes.extend(h.before(self, name, args));
        }
        // a command that panics must not take the session with it
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self)))
            .unwrap_or_else(|payload| {
                // what the panic said, for a report the person can copy (`internal.crash`)
                let said = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Err(
                    CommandError::new("internal_error", format!("`{name}` crashed.")).with_hint(
                        "This is a bug in Norse ParaCAD. The document is as it was before the command.",
                    )
                    .with_details(serde_json::json!({
                        "command": name,
                        "args": args,
                        "panic": said,
                    })),
                )
            });
        let (Some(before), Some(outer)) = (before, outer) else {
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
        self.running -= 1;
        let label = self.step_name.take().unwrap_or_else(|| name.to_owned());
        let mine = std::mem::replace(&mut self.offers, outer);
        match outcome {
            Err(e) => {
                self.take_back(before);
                for h in hooks {
                    h.taken_back(self, name);
                }
                Err(e)
            }
            Ok(mut out) => {
                if let Some(id) = self.changed_read_only(&before) {
                    self.take_back(before);
                    return Err(CommandError::new(
                        "read_only",
                        format!("`{id}` is read-only, so `{name}` did not change it."),
                    )
                    .with_hint("Use Save a copy to keep your work in a new file, or turn read-only off first (document.set_read_only)."));
                }
                // the documents are compared with `before` once here and once after the hooks
                // (a comparison of a member nobody changed is a pointer comparison)
                let mut changed = self.settle(&before);
                self.stamp(&changed);
                if !hooks.is_empty() {
                    let ids: Vec<String> = changed.iter().map(|(id, _)| id.clone()).collect();
                    for h in hooks {
                        notes.extend(h.after(self, name, args, &out, &ids));
                    }
                    // what the hooks did is part of the same step
                    changed = self.settle(&before);
                    self.stamp(&changed);
                }
                out.warnings.extend(notes);
                let differs = changed.iter().any(|(_, was_open)| *was_open);
                let mut mine = mine;
                if !changed.is_empty() && mine.list.is_empty() {
                    // changed something without saying what
                    mine.broken = true;
                }
                if differs && self.group.is_none() && self.quiet == 0 {
                    let step = self
                        .delta_step(&before, &changed, &mine)
                        .unwrap_or(UndoStep::Snapshot(before));
                    self.push_undo(label, step);
                } else if self.running > 0 || self.group.is_some() {
                    // part of a bigger step (a rule, a group): it decides
                    self.offers.extend(mine);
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
                self.offers = Offers::default();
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
            let offers = std::mem::take(&mut self.offers);
            if self.differs(&g.before) {
                let changed = self.changed_since(&g.before);
                let step = self
                    .delta_step(&g.before, &changed, &offers)
                    .unwrap_or(UndoStep::Snapshot(g.before));
                let own = std::mem::replace(&mut self.origin, g.origin);
                self.push_undo(g.label, step);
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
        match self.take_step(step, false) {
            Ok(back) => {
                let label = back.label.clone();
                self.redo.push(back);
                Ok(label)
            }
            Err((step, e)) => {
                self.undo.push(step);
                Err(e)
            }
        }
    }

    pub fn redo(&mut self) -> Result<String, CommandError> {
        self.guard_history()?;
        let step = self
            .redo
            .pop()
            .ok_or_else(|| CommandError::new("nothing_to_redo", "There is nothing to redo."))?;
        match self.take_step(step, true) {
            Ok(back) => {
                let label = back.label.clone();
                self.undo.push(back);
                Ok(label)
            }
            Err((step, e)) => {
                self.redo.push(step);
                Err(e)
            }
        }
    }

    /// Go to what a step of the history holds, and give the step that comes back (for the
    /// other list). A step that cannot be taken is given back with the error, and nothing has
    /// changed.
    #[allow(clippy::result_large_err)]
    fn take_step(&mut self, step: Step, forward: bool) -> Result<Step, (Step, CommandError)> {
        let Step {
            label,
            change,
            origin,
        } = step;
        let back = match change {
            UndoStep::Snapshot(state) => {
                let current = self.state();
                self.restore(state);
                UndoStep::Snapshot(current)
            }
            UndoStep::SculptDelta {
                doc,
                member,
                from,
                to,
                delta,
            } => {
                let (expect, then) = if forward { (from, to) } else { (to, from) };
                let problem = match self.docs.get_mut(&doc) {
                    // a document closed since has nothing to take back
                    None => None,
                    Some(entry) if entry.doc.extra.rev(&member) != Some(expect) => {
                        Some(format!("`{member}` was changed outside the history"))
                    }
                    Some(entry) => {
                        // changed where it is (a delta checks before it changes anything, so
                        // one that fails leaves the member as it was)
                        let done = if forward {
                            delta.redo(&mut entry.doc.extra)
                        } else {
                            delta.undo(&mut entry.doc.extra)
                        };
                        match done {
                            Err(why) => Some(why),
                            Ok(()) => {
                                // the content is that version again: it gets its number back,
                                // so the steps below find the version they were made on
                                let stamped = entry.doc.extra.restamp(&member, then);
                                debug_assert!(stamped, "a member just changed is shared");
                                self.tick += 1;
                                entry.generation = self.tick;
                                None
                            }
                        }
                    }
                };
                let change = UndoStep::SculptDelta {
                    doc,
                    member,
                    from,
                    to,
                    delta,
                };
                if let Some(why) = problem {
                    let e = CommandError::new(
                        "history_out_of_step",
                        format!("The step `{label}` cannot be taken: {why}."),
                    )
                    .with_hint("This is a bug in Norse ParaCAD. The document is as it was before.");
                    return Err((
                        Step {
                            label,
                            change,
                            origin,
                        },
                        e,
                    ));
                }
                change
            }
        };
        Ok(Step {
            label,
            change: back,
            origin,
        })
    }

    /// About how many bytes the steps of the history keep apart from the documents they share
    /// (the described changes; a step that keeps the documents as they were counts nothing here,
    /// what it holds is shared with the documents until they change).
    pub fn history_delta_bytes(&self) -> usize {
        self.undo
            .iter()
            .chain(&self.redo)
            .map(|s| match &s.change {
                UndoStep::SculptDelta { delta, .. } => delta.bytes(),
                UndoStep::Snapshot(_) => 0,
            })
            .sum()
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
