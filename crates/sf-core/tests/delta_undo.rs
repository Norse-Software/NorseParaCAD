#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Steps of the history that keep a described change of one member (`Session::offer_delta`)
//! instead of the documents as they were: they undo and redo to the same documents as copies do,
//! groups of them are one step, and a step that changed more than it described keeps the
//! documents as before.

use std::any::Any;
use std::collections::BTreeMap;
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, Output, register_core};
use sf_core::extra::Extra;
use sf_core::model::{DocKind, Document};
use sf_core::session::{MemberDelta, Session};

const MEMBER: &str = "tally.json";

/// A member kept typed: a number per name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Tally {
    counts: BTreeMap<String, i64>,
}

/// The change `test.add` describes: `by` added to `key`.
struct Add {
    key: String,
    by: i64,
}

impl Add {
    fn apply(&self, extra: &mut Extra, by: i64) -> Result<(), String> {
        let t = extra
            .typed_mut::<Tally>(MEMBER)
            .ok_or("no tally")?
            .map_err(|e| e.to_string())?;
        let v = t.counts.entry(self.key.clone()).or_insert(0);
        *v += by;
        if *v == 0 {
            t.counts.remove(&self.key);
        }
        Ok(())
    }
}

impl MemberDelta for Add {
    fn undo(&self, extra: &mut Extra) -> Result<(), String> {
        self.apply(extra, -self.by)
    }

    fn redo(&self, extra: &mut Extra) -> Result<(), String> {
        self.apply(extra, self.by)
    }

    fn then(&self, later: &dyn MemberDelta) -> Option<Rc<dyn MemberDelta>> {
        let later = later.as_any().downcast_ref::<Add>()?;
        (later.key == self.key).then(|| {
            Rc::new(Add {
                key: self.key.clone(),
                by: self.by + later.by,
            }) as Rc<dyn MemberDelta>
        })
    }

    fn bytes(&self) -> usize {
        self.key.len() + 8
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddInput {
    key: String,
    by: i64,
    /// Say what was changed (as a brush command does).
    #[serde(default)]
    describe: bool,
    /// Also change the model, which the description does not cover.
    #[serde(default)]
    also_model: bool,
    /// Fail after the change.
    #[serde(default)]
    fail: bool,
}

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    r.add(
        "test",
        "test.add",
        CommandKind::Write,
        "Add to a count of the tally.",
        |s: &mut Session, i: AddInput| {
            let id = s.resolve(None)?;
            let from = {
                let d = s.document_mut(None)?;
                if !d.extra.contains_key(MEMBER) {
                    d.extra.insert_typed(MEMBER.to_owned(), Tally::default());
                }
                d.extra.rev(MEMBER).unwrap()
            };
            let d = s.document_mut(None)?;
            let add = Add {
                key: i.key.clone(),
                by: i.by,
            };
            add.redo(&mut d.extra)
                .map_err(|e| CommandError::new("bad", e))?;
            if i.also_model {
                d.model.insert("touched".into(), json!(true));
            }
            if i.describe {
                s.offer_delta(&id, MEMBER, from, Rc::new(add));
            }
            if i.fail {
                return Err(CommandError::new("nope", "failed after the change"));
            }
            Ok(Output::new(json!({})))
        },
    );
    r
}

struct Pair {
    r: CommandRegistry,
    a: Session,
    b: Session,
}

impl Pair {
    fn new() -> Pair {
        let mut a = Session::new();
        let mut b = Session::new();
        b.set_delta_undo(false);
        a.add_document(Document::new(DocKind::Part), None);
        b.add_document(Document::new(DocKind::Part), None);
        Pair {
            r: registry(),
            a,
            b,
        }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        let x = self.r.call(&mut self.a, name, args.clone()).0;
        let y = self.r.call(&mut self.b, name, args).0;
        assert_eq!(x, y, "{name}");
        let (da, db) = (
            &self.a.entry(None).unwrap().1.doc,
            &self.b.entry(None).unwrap().1.doc,
        );
        assert!(da == db, "after {name}: {:?} / {:?}", da.extra, db.extra);
        assert_eq!(self.a.history(), self.b.history());
        x
    }

    fn tally(&self) -> Value {
        self.a.entry(None).unwrap().1.doc.extra[MEMBER].clone()
    }
}

fn add(key: &str, by: i64) -> Value {
    json!({"key": key, "by": by, "describe": true})
}

#[test]
fn described_steps_undo_and_redo_like_copies() {
    let mut p = Pair::new();
    p.run("test.add", json!({"key": "x", "by": 1})); // the member is made: a copy
    for k in 1..=5 {
        p.run("test.add", add("x", k));
    }
    p.run("test.add", add("y", 7));
    assert!(p.a.history_delta_bytes() > 0);
    assert_eq!(p.b.history_delta_bytes(), 0);
    assert_eq!(p.tally(), json!({"counts": {"x": 16, "y": 7}}));
    for _ in 0..7 {
        p.run("session.undo", json!({}));
    }
    assert!(p.a.entry(None).unwrap().1.doc.extra.get(MEMBER).is_none());
    for _ in 0..7 {
        p.run("session.redo", json!({}));
    }
    assert_eq!(p.tally(), json!({"counts": {"x": 16, "y": 7}}));
    p.run("session.undo", json!({}));
    p.run("session.undo", json!({}));
    p.run("test.add", add("z", 2));
    assert!(p.a.history().1.is_empty());
}

#[test]
fn a_step_that_changed_more_than_it_described_keeps_the_documents() {
    let mut p = Pair::new();
    p.run("test.add", json!({"key": "x", "by": 1}));
    p.run("test.add", add("x", 1));
    let described = p.a.history_delta_bytes();
    p.run(
        "test.add",
        json!({"key": "x", "by": 1, "describe": true, "also_model": true}),
    );
    assert_eq!(p.a.history_delta_bytes(), described);
    p.run("session.undo", json!({}));
    assert!(!p.a.entry(None).unwrap().1.doc.model.contains_key("touched"));
    p.run("session.undo", json!({}));
    p.run("session.redo", json!({}));
    p.run("session.redo", json!({}));
    assert!(p.a.entry(None).unwrap().1.doc.model.contains_key("touched"));
}

#[test]
fn a_group_of_described_steps_is_one_step_with_one_change() {
    let mut p = Pair::new();
    p.run("test.add", json!({"key": "x", "by": 1}));
    p.run("session.begin_group", json!({"label": "drag"}));
    for _ in 0..10 {
        p.run("test.add", add("x", 1));
    }
    p.run("session.end_group", json!({}));
    assert_eq!(p.a.history().0.last().unwrap(), "drag");
    // the ten changes were put together into one
    assert_eq!(p.a.history_delta_bytes(), "x".len() + 8);
    p.run("session.undo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 1}}));
    p.run("session.redo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 11}}));
    // a group with an undescribed change in it keeps the documents
    p.run("session.begin_group", json!({"label": "mixed"}));
    p.run("test.add", add("x", 1));
    p.run("test.add", json!({"key": "x", "by": 1}));
    p.run("test.add", add("x", 1));
    p.run("session.end_group", json!({}));
    p.run("session.undo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 11}}));
    p.run("session.undo", json!({}));
    p.run("session.redo", json!({}));
    p.run("session.redo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 14}}));
}

#[test]
fn a_failed_command_leaves_no_step_and_the_history_still_fits() {
    let mut p = Pair::new();
    p.run("test.add", json!({"key": "x", "by": 1}));
    p.run("test.add", add("x", 2));
    p.run(
        "test.add",
        json!({"key": "x", "by": 5, "describe": true, "fail": true}),
    );
    assert_eq!(p.tally(), json!({"counts": {"x": 3}}));
    p.run("session.undo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 1}}));
    p.run("session.redo", json!({}));
    assert_eq!(p.tally(), json!({"counts": {"x": 3}}));
}

#[test]
fn a_described_step_of_a_closed_document_is_taken_without_effect() {
    let r = registry();
    let mut s = Session::new();
    s.add_document(Document::new(DocKind::Part), None);
    r.call(&mut s, "test.add", json!({"key": "x", "by": 1}));
    r.call(&mut s, "test.add", add("x", 1));
    let first = s.ids()[0].clone();
    s.add_document(Document::new(DocKind::Part), None);
    assert!(s.close_document(&first));
    assert_eq!(s.undo().unwrap(), "test.add");
    assert_eq!(s.redo().unwrap(), "test.add");
}
