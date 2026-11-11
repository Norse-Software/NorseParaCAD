//! Where the analysis setup of a part is kept: one extra member of the document,
//! `extra/analysis.json` (as the sculpts and the animations are). It holds the material chosen
//! for the check, the supports and the loads (each face by a stable reference that follows the
//! face when the part changes) and the options. Results are not kept: they are worked out again
//! by `analysis.check`. Because the member is in the document, undo and redo carry it and a save
//! writes it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sf_core::command::CommandError;
use sf_core::model::Document as Doc;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "analysis.json";

/// The newest layout this build reads and writes.
pub const STORE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SupportKind {
    /// Clamped: the face cannot move or turn.
    Fixed,
    /// Held in place but free to turn (a simple support, a pin or a roller).
    Pinned,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Support {
    pub id: String,
    pub kind: SupportKind,
    /// The stable reference to the face.
    pub face: Value,
    /// A point on the face when it was picked (to say where a lost one was).
    pub near: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LoadKind {
    /// A force (N), on a face (at its centroid) or at a point.
    Force,
    /// A pressure (MPa) on a face, pushing into it.
    Pressure,
    /// A couple (N mm), on a face or at a point.
    Moment,
    /// The part's own weight.
    Gravity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Load {
    pub id: String,
    pub kind: LoadKind,
    /// The stable reference to the face, for a load on a face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Value>,
    /// Where a load at a point acts, or a point on its face when it was picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<[f64; 3]>,
    /// Force (N) or couple (N mm) as a vector; for gravity the direction it pulls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<[f64; 3]>,
    /// MPa, for a pressure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f64>,
    /// m/s^2, for gravity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Options {
    /// The beam axis, when not the part's long axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
    /// The buckling end factor K, when not the default (2 cantilever, 1 two supports).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buckling_k: Option<f64>,
    /// Walls thinner than this (mm) are listed. 1.2 for printed plastics, 1.0 otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wall: Option<f64>,
    /// The radius (mm) a corner modelled sharp is taken to have. 0.5 when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notch_radius: Option<f64>,
    /// How many stations along the axis. 80 when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stations: Option<u32>,
    /// How a beam on two supports is held: simply supported (the default, on the safe side) or
    /// clamped at both ends (both supports must be `fixed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two_supports: Option<TwoSupports>,
    /// How the check is worked out: `auto` when not given (see [`Method`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<Method>,
    /// The global element size of the finite element mesh (mm), when not the size rule's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_size: Option<f64>,
    /// The most nodes the finite element mesh may have, when not the default 100 000 (up to
    /// 300 000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_limit: Option<usize>,
    /// How touching bodies are joined when all the bodies are checked together (`bonded` when
    /// not given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<Contact>,
    /// The largest gap (mm) between bodies that a frictionless contact may close under the load
    /// (F17.6): faces this close count as a contact that starts open. None: only faces that
    /// touch count, and they start closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_gap: Option<f64>,
    /// Weak springs along the faces of a frictionless contact, so a body held only through it
    /// does not slide or turn freely. None: off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_stabilise: Option<bool>,
    /// The Coulomb friction coefficient of a friction contact (F17.6, third part). None:
    /// `DEFAULT_FRICTION`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_friction: Option<f64>,
}

/// The friction coefficient of a friction contact when the setup gives none (dry steel on steel
/// is about 0.15 to 0.6; this is a middle value, not a property of the materials).
pub const DEFAULT_FRICTION: f64 = 0.3;

/// How touching bodies are joined when a part's bodies are checked together by finite elements
/// (F17.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Contact {
    /// Glued where they touch: no gap, no sliding (a tied contact). The default.
    Bonded,
    /// They may slide along each other without friction and come apart, but not go into each
    /// other.
    Frictionless,
    /// As frictionless, with Coulomb friction along the faces (coefficient `contact_friction`):
    /// a place sticks while the force along the faces is at most `mu` times the force pressing
    /// them together, and slips with that force otherwise.
    Friction,
}

impl Contact {
    pub fn name(self) -> &'static str {
        match self {
            Contact::Bonded => "bonded",
            Contact::Frictionless => "frictionless",
            Contact::Friction => "friction",
        }
    }

    /// Whether the faces may come apart (frictionless and friction): the gap that closes and
    /// the weak stabilising springs are for these.
    pub fn may_open(self) -> bool {
        matches!(self, Contact::Frictionless | Contact::Friction)
    }

    /// The solver's kind.
    pub fn kind(self) -> sf_fem::ContactKind {
        match self {
            Contact::Bonded => sf_fem::ContactKind::Bonded,
            Contact::Frictionless => sf_fem::ContactKind::Frictionless,
            Contact::Friction => sf_fem::ContactKind::Friction,
        }
    }
}

/// How the stress check is worked out (F17.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// The beam check for a slender body (length more than 4 times its section), and the finite
    /// element analysis for any other body when the mesher is available (else the beam check,
    /// with a warning). The default.
    Auto,
    /// The quick hand-book check: the body as a beam (F17.2).
    Beam,
    /// Linear static finite element analysis on 10-node tetrahedra (needs the mesher).
    Fem,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Auto => "auto",
            Method::Beam => "beam",
            Method::Fem => "fem",
        }
    }
}

/// How a beam on two supports is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TwoSupports {
    /// Free to turn at both supports: M = F L / 4 for a central load.
    Simple,
    /// Clamped at both ends (statically indeterminate): M = F L / 8 at the ends and in the
    /// middle for a central load, deflection F L^3 / (192 E I).
    Clamped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub version: u32,
    /// The structural material chosen for the check; the part's own material when None.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// A structural material per body, for the bodies that are not made of the check's material
    /// (F17.6), by the body's name. Files from before the bodies had a stable identity keep their
    /// materials here; they are matched by name and move to `body_materials_by_origin` the next
    /// time a body material is set.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub body_materials: std::collections::BTreeMap<String, String>,
    /// A structural material per body by the body's stable identity ([`BodyId::key`]): the feature
    /// that made the body, so a renamed body keeps its material.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub body_materials_by_origin: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub supports: Vec<Support>,
    #[serde(default)]
    pub loads: Vec<Load>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            version: STORE_VERSION,
            material: None,
            body_materials: Default::default(),
            body_materials_by_origin: Default::default(),
            options: Options::default(),
            supports: Vec::new(),
            loads: Vec::new(),
        }
    }
}

/// One body of the part as the setup knows it: its name now and, when the part says which feature
/// made it, a key that stays the same when the body is renamed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyId {
    pub name: String,
    /// `"<feature id>:<k>"`, the k-th (from 0) body made by that feature; None when unknown.
    pub key: Option<String>,
}

/// The ids of the bodies, in their order.
pub fn body_ids(bodies: &[&sf_part::Body]) -> Vec<BodyId> {
    let mut seen: std::collections::BTreeMap<i64, usize> = Default::default();
    bodies
        .iter()
        .map(|b| {
            let key = (b.origin != 0).then(|| {
                let k = seen.entry(b.origin).or_insert(0);
                let key = format!("{}:{}", b.origin, k);
                *k += 1;
                key
            });
            BodyId {
                name: b.name.clone(),
                key,
            }
        })
        .collect()
}

fn bad_data(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_analysis_data",
        format!("The analysis setup of this document cannot be read: {detail}"),
    )
    .with_hint(
        "The member `extra/analysis.json` of the file is damaged or was written by a newer version. analysis.clear starts again.",
    )
}

impl Setup {
    /// The setup a document holds (an empty one when it has none).
    pub fn read(doc: &Doc) -> Result<Setup, CommandError> {
        let Some(value) = doc.extra.get(MEMBER) else {
            return Ok(Setup::default());
        };
        let s: Setup = serde_json::from_value(value.clone()).map_err(bad_data)?;
        if s.version > STORE_VERSION {
            return Err(bad_data(format!(
                "version {} is newer than {STORE_VERSION}",
                s.version
            )));
        }
        Ok(s)
    }

    /// The material set for this body: by its key first, else (old files) by its name.
    pub fn own_material(&self, b: &BodyId) -> Option<&String> {
        b.key
            .as_ref()
            .and_then(|k| self.body_materials_by_origin.get(k))
            .or_else(|| self.body_materials.get(&b.name))
    }

    /// Give a body a material, or (None) take its own material away. A body with a key is kept
    /// by the key; entries by name that belonged to the same body are dropped.
    pub fn set_own_material(&mut self, b: &BodyId, material: Option<&str>) {
        self.body_materials.remove(&b.name);
        match (&b.key, material) {
            (Some(k), Some(m)) => {
                self.body_materials_by_origin
                    .insert(k.clone(), m.to_owned());
            }
            (Some(k), None) => {
                self.body_materials_by_origin.remove(k);
            }
            (None, Some(m)) => {
                self.body_materials.insert(b.name.clone(), m.to_owned());
            }
            (None, None) => {}
        }
    }

    /// Move the entries by name of bodies that have a key to the keys (old files).
    pub fn adopt_names(&mut self, ids: &[BodyId]) {
        for b in ids {
            if let Some(k) = &b.key
                && let Some(m) = self.body_materials.remove(&b.name)
            {
                self.body_materials_by_origin.entry(k.clone()).or_insert(m);
            }
        }
    }

    /// The materials set per body as `name: material` for the bodies there are now (what the
    /// setup shows), then the entries by name that no body has.
    pub fn materials_by_name(&self, ids: &[BodyId]) -> std::collections::BTreeMap<String, String> {
        let mut out = self.body_materials.clone();
        for b in ids {
            if let Some(m) = b
                .key
                .as_ref()
                .and_then(|k| self.body_materials_by_origin.get(k))
            {
                out.insert(b.name.clone(), m.clone());
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.material.is_none()
            && self.body_materials.is_empty()
            && self.body_materials_by_origin.is_empty()
            && self.options == Options::default()
            && self.supports.is_empty()
            && self.loads.is_empty()
    }

    /// Put the setup back; an empty setup leaves no member.
    pub fn write(&self, doc: &mut Doc) -> Result<(), CommandError> {
        if self.is_empty() {
            doc.extra.shift_remove(MEMBER);
            return Ok(());
        }
        let value = serde_json::to_value(self).map_err(|e| {
            CommandError::new(
                "internal_error",
                format!("The analysis setup cannot be stored: {e}"),
            )
        })?;
        doc.extra.insert(MEMBER.to_owned(), value);
        Ok(())
    }

    /// A new id with this letter (`S` for supports, `L` for loads): one more than the largest.
    pub fn next_id(&self, letter: char) -> String {
        let ids = self
            .supports
            .iter()
            .map(|s| s.id.as_str())
            .chain(self.loads.iter().map(|l| l.id.as_str()));
        let top = ids
            .filter_map(|id| id.strip_prefix(letter)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        format!("{letter}{}", top + 1)
    }
}
