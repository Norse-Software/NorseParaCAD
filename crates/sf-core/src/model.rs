//! The document as it sits in memory after a file is read.
//!
//! F1 keeps the model as the JSON it was stored as. Nothing is dropped or
//! reordered, so a save writes back every key the file had, including ones
//! this version does not understand. Typed views (parameters, the feature
//! list) read from it; typed editing arrives with the features in F4.

use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::extra::Extra;
use crate::params::ParameterTable;

/// The four kinds of document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Part,
    Assembly,
    Drawing,
    Cam,
}

impl DocKind {
    pub const ALL: [DocKind; 4] = [
        DocKind::Part,
        DocKind::Assembly,
        DocKind::Drawing,
        DocKind::Cam,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Part => "part",
            DocKind::Assembly => "assembly",
            DocKind::Drawing => "drawing",
            DocKind::Cam => "cam",
        }
    }

    pub fn parse(text: &str) -> Option<DocKind> {
        Self::ALL.into_iter().find(|k| k.as_str() == text)
    }

    /// Human name for messages.
    pub fn label(self) -> &'static str {
        match self {
            DocKind::Part => "Part",
            DocKind::Assembly => "Assembly",
            DocKind::Drawing => "Drawing",
            DocKind::Cam => "CAM Sheet",
        }
    }
}

/// The manifest key that makes a document read-only.
pub const READ_ONLY_KEY: &str = "read_only";

/// The lifecycle states a document moves through, and the property that keeps it.
pub const LIFECYCLE_STATES: [&str; 3] = ["Draft", "In review", "Released"];
pub const LIFECYCLE_PROPERTY: &str = "Lifecycle";

/// One feature as listed in a part's model. Unknown types are listed too;
/// they are kept as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct FeatureView {
    pub id: Option<i64>,
    pub type_name: String,
    pub name: String,
    pub suppressed: bool,
}

/// An open document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub kind: DocKind,
    pub units: String,
    pub created: String,
    pub modified: String,
    /// Which program wrote the file, as text.
    pub application: String,
    /// Files this document depends on (an assembly's parts), as stored.
    pub references: Vec<Value>,
    /// The model itself, every key in file order.
    pub model: Map<String, Value>,
    /// Further JSON members a document kind keeps apart from its model (shared between the
    /// copies of the document, see `extra`).
    pub extra: Extra,
    /// Members found in the archive that this version does not know, as bytes.
    pub unknown_members: IndexMap<String, Vec<u8>>,
    /// Manifest keys this version does not know.
    pub manifest_extra: Map<String, Value>,
    pub thumbnail: Option<Vec<u8>>,
}

impl Document {
    pub fn new(kind: DocKind) -> Self {
        let stamp = now_iso();
        Self {
            kind,
            units: crate::units::default_system().key(),
            created: stamp.clone(),
            modified: stamp,
            application: crate::application_id(),
            references: Vec::new(),
            model: Map::new(),
            extra: Extra::new(),
            unknown_members: IndexMap::new(),
            manifest_extra: Map::new(),
            thumbnail: None,
        }
    }

    /// The parameter table, evaluated.
    pub fn parameters(&self) -> ParameterTable {
        let list = self
            .model
            .get("parameters")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        ParameterTable::from_json(list)
    }

    /// Write a table back into the model, keeping the key where it was.
    pub fn set_parameters(&mut self, table: &ParameterTable) {
        self.model
            .insert("parameters".to_owned(), Value::Array(table.to_json()));
    }

    /// The feature list of a part, in order.
    pub fn features(&self) -> Vec<FeatureView> {
        let Some(list) = self.model.get("features").and_then(Value::as_array) else {
            return vec![];
        };
        list.iter()
            .filter_map(Value::as_object)
            .map(|f| FeatureView {
                id: f.get("id").and_then(Value::as_i64),
                type_name: f
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                name: f
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                suppressed: f
                    .get("suppressed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
            .collect()
    }

    /// The features of a part as the JSON objects a file keeps, in order.
    pub fn features_json(&self) -> Vec<Value> {
        self.model
            .get("features")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter(|f| f.is_object()).cloned().collect())
            .unwrap_or_default()
    }

    /// Whether the file says edits are refused.
    pub fn is_read_only(&self) -> bool {
        self.manifest_extra
            .get(READ_ONLY_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn set_read_only(&mut self, on: bool) {
        if on {
            self.manifest_extra
                .insert(READ_ONLY_KEY.to_owned(), Value::Bool(true));
        } else {
            self.manifest_extra.remove(READ_ONLY_KEY);
        }
    }

    /// Where the document is in its life: `Draft` until somebody says otherwise.
    pub fn lifecycle(&self) -> String {
        self.model
            .get("properties")
            .and_then(|p| p.get(LIFECYCLE_PROPERTY))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(LIFECYCLE_STATES[0])
            .to_owned()
    }

    pub fn set_lifecycle(&mut self, state: &str) {
        let props = self
            .model
            .entry("properties".to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(o) = props.as_object_mut() {
            o.insert(
                LIFECYCLE_PROPERTY.to_owned(),
                Value::String(state.to_owned()),
            );
        }
    }

    /// Whether the two are the same document apart from the extra member `member` (which may
    /// differ, or be missing on either side).
    pub fn same_except(&self, other: &Document, member: &str) -> bool {
        // every field is named, so a new one cannot be forgotten here
        let Document {
            kind,
            units,
            created,
            modified,
            application,
            references,
            model,
            extra,
            unknown_members,
            manifest_extra,
            thumbnail,
        } = self;
        *kind == other.kind
            && *units == other.units
            && *created == other.created
            && *modified == other.modified
            && *application == other.application
            && *references == other.references
            && *model == other.model
            && extra.same_except(&other.extra, member)
            && *unknown_members == other.unknown_members
            && *manifest_extra == other.manifest_extra
            && *thumbnail == other.thumbnail
    }

    /// Stamp the document as written by this program, now.
    pub fn stamp_saved(&mut self) {
        self.application = crate::application_id();
        self.modified = now_iso();
    }
}

/// UTC time as `2026-10-09T18:30:00+00:00`, without any dependency.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    iso_from_unix(secs)
}

/// Seconds since the Unix epoch as an ISO 8601 UTC string.
pub fn iso_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // civil-from-days (proleptic Gregorian), after Howard Hinnant
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_time_is_right_for_known_dates() {
        assert_eq!(iso_from_unix(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(iso_from_unix(951_782_400), "2000-02-29T00:00:00+00:00"); // leap day
        assert_eq!(iso_from_unix(1_791_570_600), "2026-10-09T18:30:00+00:00");
        assert_eq!(iso_from_unix(4_102_444_799), "2099-12-31T23:59:59+00:00");
    }

    #[test]
    fn kinds_round_trip_through_their_names() {
        for kind in DocKind::ALL {
            assert_eq!(DocKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(DocKind::parse("sheet"), None);
    }
}
