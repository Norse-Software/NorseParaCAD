//! The extra members of a document (`extra/<name>` in the project file): JSON values a document
//! kind keeps apart from its model, such as the sculpts or the log of changes.
//!
//! Every member is shared, not copied: a copy of a document (an undo step, a group's starting
//! point, a preview) shares each member with the original until one side changes it, so taking
//! a copy costs nothing however large a member is, and comparing two copies of a member that
//! nobody changed is a pointer comparison.
//!
//! A member can also be kept as a typed value (the sculpt store keeps its typed form, see
//! `sf-sculpt`): a command that reads and changes it works on the typed value, and the JSON is
//! made from it only when somebody asks for the JSON (a save, a front end that shows it). A
//! member read from a file is JSON until a typed reader asks for it; the typed value is then made
//! once and kept beside the JSON.
//!
//! Each version of a member has a number ([`Extra::rev`]) that no other version has: a change
//! gives the member a new number, a copy keeps it.

use std::any::Any;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use indexmap::IndexMap;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

static NEXT_REV: AtomicU64 = AtomicU64::new(1);

fn next_rev() -> u64 {
    NEXT_REV.fetch_add(1, Ordering::Relaxed)
}

/// A value a member can be kept as. Anything that serialises, compares and clones is one.
pub trait Typed: Any + Send + Sync {
    /// The JSON the member is saved as.
    fn to_json(&self) -> Value;
    /// Whether another typed value is the same (false for one of another type).
    fn same(&self, other: &dyn Typed) -> bool;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn into_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync>;
    /// A copy that can be changed without changing this one.
    fn duplicate(&self) -> Arc<dyn Typed>;
}

impl<T> Typed for T
where
    T: Serialize + PartialEq + Clone + Send + Sync + 'static,
{
    fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn same(&self, other: &dyn Typed) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn into_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }

    fn duplicate(&self) -> Arc<dyn Typed> {
        Arc::new(self.clone())
    }
}

/// One version of a member: its JSON, its typed value, or both (never neither).
struct Slot {
    rev: u64,
    json: OnceLock<Value>,
    typed: OnceLock<Arc<dyn Typed>>,
}

impl Slot {
    fn json(&self) -> &Value {
        self.json.get_or_init(|| {
            self.typed
                .get()
                .map_or(Value::Null, |t| t.as_ref().to_json())
        })
    }
}

/// One member of the extra map: shared between the copies of a document.
#[derive(Clone)]
pub struct Member(Arc<Slot>);

impl Member {
    pub fn from_json(value: Value) -> Member {
        Member(Arc::new(Slot {
            rev: next_rev(),
            json: OnceLock::from(value),
            typed: OnceLock::new(),
        }))
    }

    pub fn from_typed<T: Typed>(value: T) -> Member {
        Member::from_shared(Arc::new(value))
    }

    fn from_shared(value: Arc<dyn Typed>) -> Member {
        Member(Arc::new(Slot {
            rev: next_rev(),
            json: OnceLock::new(),
            typed: OnceLock::from(value),
        }))
    }

    /// The member as JSON (made from the typed value the first time it is asked for).
    pub fn json(&self) -> &Value {
        self.0.json()
    }

    pub fn into_json(self) -> Value {
        match Arc::try_unwrap(self.0) {
            Ok(slot) => {
                slot.json();
                slot.json.into_inner().unwrap_or(Value::Null)
            }
            Err(shared) => shared.json().clone(),
        }
    }

    /// The number of this version of the member.
    pub fn rev(&self) -> u64 {
        self.0.rev
    }

    /// Whether the member is kept as a typed value now (as against only as JSON).
    pub fn is_typed(&self) -> bool {
        self.0.typed.get().is_some()
    }
}

impl PartialEq for Member {
    fn eq(&self, other: &Member) -> bool {
        if Arc::ptr_eq(&self.0, &other.0) || self.0.rev == other.0.rev {
            return true;
        }
        if let (Some(a), Some(b)) = (self.0.typed.get(), other.0.typed.get())
            && a.as_any().type_id() == b.as_any().type_id()
        {
            return a.same(b.as_ref());
        }
        self.json() == other.json()
    }
}

impl fmt::Debug for Member {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.json().fmt(f)
    }
}

/// The extra members of a document, in file order.
#[derive(Clone, Default, PartialEq)]
pub struct Extra {
    map: IndexMap<String, Member>,
}

impl Extra {
    pub fn new() -> Extra {
        Extra::default()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }

    /// Every member as JSON, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.map.iter().map(|(k, m)| (k, m.json()))
    }

    /// The member as JSON.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.map.get(key).map(Member::json)
    }

    /// The member as it is kept (shared).
    pub fn member(&self, key: &str) -> Option<&Member> {
        self.map.get(key)
    }

    /// The number of the version of a member (see the module text).
    pub fn rev(&self, key: &str) -> Option<u64> {
        self.map.get(key).map(Member::rev)
    }

    /// Whether the two hold the same members apart from `key` (which may differ, or be missing
    /// on either side).
    pub fn same_except(&self, other: &Extra, key: &str) -> bool {
        let count = |e: &Extra| e.map.len() - usize::from(e.map.contains_key(key));
        count(self) == count(other)
            && self
                .map
                .iter()
                .filter(|(k, _)| *k != key)
                .all(|(k, m)| other.map.get(k) == Some(m))
    }

    /// Give the member the number of an earlier version whose content it has again (the
    /// history does this when it takes a described change back or makes it again, see
    /// `Session::offer_delta`). Only a member no copy shares can be stamped; false otherwise.
    pub fn restamp(&mut self, key: &str, rev: u64) -> bool {
        match self.map.get_mut(key).and_then(|m| Arc::get_mut(&mut m.0)) {
            Some(slot) => {
                slot.rev = rev;
                true
            }
            None => false,
        }
    }

    /// The member as JSON, for changing. A typed value kept for it is dropped (it is made again
    /// from the changed JSON when a typed reader asks).
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        let m = self.map.get_mut(key)?;
        if Arc::get_mut(&mut m.0).is_none() {
            *m = Member::from_json(m.json().clone());
        }
        let slot = Arc::get_mut(&mut m.0)?;
        slot.json();
        slot.typed = OnceLock::new();
        slot.rev = next_rev();
        slot.json.get_mut()
    }

    /// Put a member (as JSON), replacing one of the same name in its place.
    pub fn insert(&mut self, key: String, value: Value) -> Option<Member> {
        self.map.insert(key, Member::from_json(value))
    }

    /// Put a member kept as a typed value.
    pub fn insert_typed<T: Typed>(&mut self, key: String, value: T) -> Option<Member> {
        self.map.insert(key, Member::from_typed(value))
    }

    /// Put a member as it is kept (from another document, say).
    pub fn insert_member(&mut self, key: String, member: Member) -> Option<Member> {
        self.map.insert(key, member)
    }

    /// Remove a member, keeping the order of the others.
    pub fn shift_remove(&mut self, key: &str) -> Option<Member> {
        self.map.shift_remove(key)
    }

    /// The member as a typed value: the one kept, or one read from its JSON (which is then kept
    /// beside the JSON for the next reader). None when there is no such member.
    pub fn typed<T>(&self, key: &str) -> Option<Result<Arc<T>, serde_json::Error>>
    where
        T: Typed + DeserializeOwned,
    {
        let m = self.map.get(key)?;
        if let Some(t) = m.0.typed.get()
            && let Ok(v) = Arc::clone(t).into_any().downcast::<T>()
        {
            return Some(Ok(v));
        }
        let v = match T::deserialize(m.json()) {
            Ok(v) => Arc::new(v),
            Err(e) => return Some(Err(e)),
        };
        if m.0.typed.get().is_none() {
            let _ = m.0.typed.set(Arc::clone(&v) as Arc<dyn Typed>);
        }
        Some(Ok(v))
    }

    /// The member as a typed value, for changing: the change makes a new version of the member
    /// (the copies of the document keep the old one), whose JSON is made from the typed value
    /// when it is asked for.
    pub fn typed_mut<T>(&mut self, key: &str) -> Option<Result<&mut T, serde_json::Error>>
    where
        T: Typed + DeserializeOwned,
    {
        let shared: Arc<dyn Typed> = match self.typed::<T>(key)? {
            Ok(v) => v,
            Err(e) => return Some(Err(e)),
        };
        let m = self.map.get_mut(key)?;
        // the new version takes the typed value; the old one (still held by a copy, or dropped
        // here) keeps its own
        *m = Member::from_shared(shared);
        let slot = Arc::get_mut(&mut m.0)?;
        let value = slot.typed.get_mut()?;
        if Arc::get_mut(value).is_none() {
            *value = value.duplicate();
        }
        Arc::get_mut(value)?
            .as_any_mut()
            .downcast_mut::<T>()
            .map(Ok)
    }
}

impl fmt::Debug for Extra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl std::ops::Index<&str> for Extra {
    type Output = Value;

    fn index(&self, key: &str) -> &Value {
        self.get(key).expect("no such extra member")
    }
}

impl FromIterator<(String, Value)> for Extra {
    fn from_iter<I: IntoIterator<Item = (String, Value)>>(iter: I) -> Extra {
        Extra {
            map: iter
                .into_iter()
                .map(|(k, v)| (k, Member::from_json(v)))
                .collect(),
        }
    }
}

impl From<IndexMap<String, Value>> for Extra {
    fn from(map: IndexMap<String, Value>) -> Extra {
        map.into_iter().collect()
    }
}

impl<'a> IntoIterator for &'a Extra {
    type Item = (&'a String, &'a Value);
    type IntoIter = Box<dyn Iterator<Item = (&'a String, &'a Value)> + 'a>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Thing {
        n: u32,
        list: Vec<f64>,
    }

    #[test]
    fn a_copy_shares_its_members_and_keeps_its_version() {
        let mut a = Extra::new();
        a.insert("x.json".into(), json!({"n": 1, "list": [1.5]}));
        let b = a.clone();
        assert_eq!(a, b);
        assert_eq!(a.rev("x.json"), b.rev("x.json"));
        assert!(Arc::ptr_eq(
            &a.member("x.json").unwrap().0,
            &b.member("x.json").unwrap().0
        ));
    }

    #[test]
    fn changing_one_copy_leaves_the_other() {
        let mut a = Extra::new();
        a.insert("x.json".into(), json!({"n": 1, "list": [1.5]}));
        let b = a.clone();
        a.get_mut("x.json").unwrap()["n"] = json!(2);
        assert_eq!(b["x.json"]["n"], json!(1));
        assert_eq!(a["x.json"]["n"], json!(2));
        assert_ne!(a, b);
        assert_ne!(a.rev("x.json"), b.rev("x.json"));
    }

    #[test]
    fn a_typed_member_reads_and_writes_without_json() {
        let mut a = Extra::new();
        a.insert("x.json".into(), json!({"n": 1, "list": [1.5]}));
        let before = a.clone();
        let t: Arc<Thing> = a.typed("x.json").unwrap().unwrap();
        assert_eq!(
            *t,
            Thing {
                n: 1,
                list: vec![1.5]
            }
        );
        {
            let m = a.typed_mut::<Thing>("x.json").unwrap().unwrap();
            m.n = 7;
            m.list.push(2.0);
        }
        assert!(!a.member("x.json").unwrap().0.json.get().is_some());
        assert_eq!(a["x.json"], json!({"n": 7, "list": [1.5, 2.0]}));
        assert_eq!(before["x.json"], json!({"n": 1, "list": [1.5]}));
        assert_eq!(before.typed::<Thing>("x.json").unwrap().unwrap().n, 1);
        assert_ne!(a, before);
        // the same typed content is the same member, whatever its version
        let mut c = before.clone();
        c.typed_mut::<Thing>("x.json").unwrap().unwrap();
        assert_ne!(c.rev("x.json"), before.rev("x.json"));
        assert_eq!(c, before);
    }

    #[test]
    fn json_and_typed_compare_by_content() {
        let mut a = Extra::new();
        a.insert("x.json".into(), json!({"n": 1, "list": []}));
        let mut b = Extra::new();
        b.insert_typed("x.json".into(), Thing { n: 1, list: vec![] });
        assert_eq!(a, b);
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }

    #[test]
    fn bad_json_is_an_error_for_a_typed_reader() {
        let mut a = Extra::new();
        a.insert("x.json".into(), json!({"n": "one"}));
        assert!(a.typed::<Thing>("x.json").unwrap().is_err());
        assert!(a.typed::<Thing>("y.json").is_none());
        assert_eq!(a["x.json"], json!({"n": "one"}));
    }
}
