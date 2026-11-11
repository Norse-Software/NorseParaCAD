//! Running rules: one rule against one document, and the events that set rules off.
//!
//! A rule that fails is a failed rule and not a failed program: the message and the line come
//! back in its result. What it had changed before it failed stays changed, as it did in the old
//! program (a command that runs rules decides whether that is kept).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use sf_assembly::Assembly;
use sf_core::model::{DocKind, Document};

use crate::engine::{Limits, RhaiHost};
use crate::env::{Bridge, FormMode, FormState, Inner, install};
use crate::rule::{Rule, RuleResult, RuleSet};

/// What sets rules off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Rebuild,
    Open,
    BeforeSave,
}

impl Event {
    pub fn as_str(self) -> &'static str {
        match self {
            Event::Rebuild => "on_rebuild",
            Event::Open => "on_open",
            Event::BeforeSave => "before_save",
        }
    }
}

pub const NOT_RUNNABLE: &str = "This rule was written in Python, which Norse ParaCAD does not run. \
Write it again in Rhai (script.legacy lists it with its source).";

/// Run one rule against a document. A form it asks is not shown to anyone.
pub fn run_rule(rule: &Rule, doc: &mut Document, limits: Limits) -> RuleResult {
    run_rule_with(rule, doc, limits, FormMode::Headless)
}

/// Run one rule, with the forms it asks answered as `forms` says.
pub fn run_rule_with(
    rule: &Rule,
    doc: &mut Document,
    limits: Limits,
    forms: FormMode,
) -> RuleResult {
    run_rule_bridged(rule, doc, limits, forms, None)
}

/// Run one rule that may also call commands (when it has the way to).
pub(crate) fn run_rule_bridged(
    rule: &Rule,
    doc: &mut Document,
    limits: Limits,
    forms: FormMode,
    bridge: Option<&Bridge>,
) -> RuleResult {
    let mut result = RuleResult {
        rule: rule.name.clone(),
        ok: true,
        ..RuleResult::default()
    };
    if !rule.runnable() {
        result.ok = false;
        result.error = NOT_RUNNABLE.to_owned();
        return result;
    }
    let log = Rc::new(RefCell::new(Vec::new()));
    let assembly = (doc.kind == DocKind::Assembly).then(|| Assembly::from_model(&doc.model));
    let inner = Rc::new(Inner {
        table: RefCell::new(doc.parameters()),
        model: RefCell::new(std::mem::take(&mut doc.model)),
        table_dirty: Cell::new(false),
        changes: RefCell::new(Vec::new()),
        log: Rc::clone(&log),
        has_material: matches!(doc.kind, DocKind::Part | DocKind::Assembly),
        assembly: RefCell::new(assembly),
        components_dirty: Cell::new(false),
        forms: RefCell::new(FormState {
            mode: forms,
            ..FormState::default()
        }),
    });
    let units = doc.units.clone();
    let (outcome, _) =
        RhaiHost::new(limits).run_script(&rule.source, &[], &log, |engine, scope| {
            install(engine, scope, &inner, &units, bridge);
        });
    if let Err(e) = outcome {
        result.ok = false;
        result.error = e.message;
        result.line = e.line;
    }
    result.output = log.borrow().join("\n");
    result.changed = inner.changes.borrow().clone();
    // the document gets back what the rule made of it, also when the rule failed half way
    doc.model = inner.model.take();
    if inner.components_dirty.get()
        && let Some(a) = inner.assembly.borrow().as_ref()
    {
        a.write_into(&mut doc.model);
    }
    let forms = inner.forms.take();
    result.forms = forms.asked;
    if let FormMode::Answers(given) = &forms.mode {
        result.unused_answers = given
            .keys()
            .filter(|k| !forms.used.contains(k))
            .cloned()
            .collect();
    }
    if inner.table_dirty.get() {
        doc.set_parameters(&inner.table.borrow());
    }
    result
}

impl RuleSet {
    /// Parameters whose values changed since the watching rules last looked.
    fn moved(&mut self, doc: &Document) -> Vec<String> {
        let table = doc.parameters();
        let now: indexmap::IndexMap<String, f64> =
            table.iter().map(|p| (p.name.clone(), p.value)).collect();
        let mut moved: Vec<String> = now
            .iter()
            .filter(|(n, v)| {
                self.seen
                    .get(*n)
                    .is_some_and(|old| (old - **v).abs() > 1e-12)
            })
            .map(|(n, _)| n.clone())
            .collect();
        if !self.seen.is_empty() {
            moved.extend(now.keys().filter(|n| !self.seen.contains_key(*n)).cloned());
        }
        self.seen = now;
        moved
    }

    /// Run what an event sets off: a rebuild, the document opening, or its being saved.
    /// Nothing runs unless `trusted`.
    pub fn run_event(
        &mut self,
        doc: &mut Document,
        event: Event,
        trusted: bool,
        limits: Limits,
    ) -> Vec<RuleResult> {
        self.run_event_bridged(doc, event, trusted, limits, None)
    }

    pub(crate) fn run_event_bridged(
        &mut self,
        doc: &mut Document,
        event: Event,
        trusted: bool,
        limits: Limits,
        bridge: Option<&Bridge>,
    ) -> Vec<RuleResult> {
        if !trusted {
            return vec![];
        }
        let moved = if event == Event::Rebuild {
            self.moved(doc)
        } else {
            vec![]
        };
        let mut out = Vec::new();
        for rule in self.rules.clone() {
            if !rule.enabled || !rule.runnable() {
                continue;
            }
            let mut fires = match event {
                Event::Rebuild => rule.on_rebuild,
                Event::Open => rule.on_open,
                Event::BeforeSave => rule.before_save,
            };
            if event == Event::Rebuild && !rule.watch.is_empty() {
                fires = fires || rule.watch.iter().any(|w| moved.contains(w));
            }
            if fires {
                // a rule that ran because something happened never stops to ask
                out.push(run_rule_bridged(
                    &rule,
                    doc,
                    limits,
                    FormMode::Automatic,
                    bridge,
                ));
            }
        }
        if event == Event::Rebuild && out.iter().any(|r| !r.changed.is_empty()) {
            // the rules just moved things, so what they moved is the new baseline rather than
            // a change for them to react to again
            self.moved(doc);
        }
        out
    }

    /// Run every enabled rule, as when somebody asks for them all.
    pub fn run_all(
        &mut self,
        doc: &mut Document,
        trusted: bool,
        limits: Limits,
    ) -> Vec<RuleResult> {
        if !trusted {
            return vec![];
        }
        self.rules
            .clone()
            .iter()
            .filter(|r| r.enabled)
            .map(|r| run_rule(r, doc, limits))
            .collect()
    }
}
