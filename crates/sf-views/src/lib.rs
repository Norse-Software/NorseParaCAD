//! Saved views and user cameras: named cameras kept in the document's file under `views`, beside
//! what the document is. A saved view is the camera as it was (the point it looks at, how far
//! away, which way it looks from, which way is up, the projection and the field of view); a user
//! camera is the same thing made from numbers (where the eye is, where it looks, the field of
//! view) and is marked `user_camera`. Both are restored the same way. The home view is one more
//! camera under `views.home`; when there is none, Home is the standard isometric view.
//!
//! The file gains one key (`views`) and only when there is something in it; a file without it
//! is read as having no saved views, so old files load as before.
//!
//! The commands answer with the camera in the same words the front end's camera has
//! (`target`, `distance`, `towards`, `up`, `perspective`, `fov_deg`) and also the `eye`, so an
//! agent can read where it stands. Z is up.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

pub type V3 = [f64; 3];

/// A camera: what the 3D view looks at and from where. The front end's own camera
/// (`sf_viewport::Cam`) has exactly these fields; this one is here so the commands need
/// no graphics library.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cam {
    /// The point the eye looks at.
    pub target: V3,
    /// Distance from target to eye.
    pub distance: f64,
    /// The unit vector from the target to the eye.
    pub towards: V3,
    /// Which way is up on the screen: a unit vector square to `towards`.
    pub up: V3,
    pub perspective: bool,
    pub fov_deg: f64,
}

impl Cam {
    /// Where the eye is.
    pub fn eye(&self) -> V3 {
        [0, 1, 2].map(|i| self.target[i] + self.towards[i] * self.distance)
    }

    /// Looking from the direction `dir` with that direction's own up (Z, or Y when looking along
    /// Z), the target, distance and projection kept.
    pub fn looking_along(&self, dir: V3) -> Cam {
        let towards = unit(dir);
        let up = if towards[0].abs() < 1e-9 && towards[1].abs() < 1e-9 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        Cam {
            towards,
            up: square(up, towards),
            ..*self
        }
    }
}

impl Default for Cam {
    fn default() -> Self {
        Cam {
            target: [0.0; 3],
            distance: 10.0,
            towards: [0.0; 3],
            up: [0.0, 0.0, 1.0],
            perspective: true,
            fov_deg: DEFAULT_FOV,
        }
        .looking_along(HOME_DIRECTION)
    }
}

const MODULE: &str = "view";
/// The key of the document's model that holds the saved views.
pub const KEY: &str = "views";
/// The longest name a view may have.
pub const MAX_NAME: usize = 80;
/// The field of view (degrees) a user camera has when none is given.
pub const DEFAULT_FOV: f64 = 35.0;
/// The narrowest and widest field of view a camera may have.
pub const FOV_RANGE: (f64, f64) = (5.0, 120.0);

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    let n = len(a);
    a.map(|c| c / n)
}

/// `up` made square to the unit `towards`; when it lies along it, the Y axis (or X) in its place.
fn square(up: V3, towards: V3) -> V3 {
    let a = dot(up, towards);
    let sq = [0, 1, 2].map(|i| up[i] - a * towards[i]);
    if dot(sq, sq) > 1e-18 {
        return unit(sq);
    }
    let alt = if towards[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let b = dot(alt, towards);
    unit([0, 1, 2].map(|i| alt[i] - b * towards[i]))
}

fn finite3(v: V3) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// A named camera.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedView {
    pub name: String,
    /// Made from numbers (position, target, field of view) and not from the view on the screen.
    pub user_camera: bool,
    pub camera: Cam,
}

impl SavedView {
    /// The camera as it is now, under a name.
    pub fn from_camera(name: &str, camera: &Cam) -> SavedView {
        SavedView {
            name: name.to_owned(),
            user_camera: false,
            camera: *camera,
        }
    }

    /// A camera made from where the eye stands and what it looks at. `up` is made square to the
    /// line of sight (Z up when none is given, Y when the line of sight is along Z).
    pub fn user_camera(
        name: &str,
        eye: V3,
        target: V3,
        up: Option<V3>,
        fov_deg: f64,
        perspective: bool,
    ) -> Result<SavedView, CommandError> {
        if !finite3(eye) || !finite3(target) {
            return Err(bad("The eye and the target must be numbers."));
        }
        let d = sub(eye, target);
        let distance = len(d);
        if distance < 1e-9 {
            return Err(bad(
                "The eye is at the target: move one of them so there is a line of sight.",
            ));
        }
        let towards = unit(d);
        let up = up.unwrap_or([0.0, 0.0, 1.0]);
        if !finite3(up) {
            return Err(bad("Up must be numbers."));
        }
        let fov = check_fov(fov_deg)?;
        Ok(SavedView {
            name: name.to_owned(),
            user_camera: true,
            camera: Cam {
                target,
                distance,
                towards,
                up: square(up, towards),
                perspective,
                fov_deg: fov,
            },
        })
    }

    /// Where the eye is.
    pub fn eye(&self) -> V3 {
        self.camera.eye()
    }

    pub fn to_json(&self) -> Value {
        let mut v = camera_json(&self.camera);
        v["name"] = json!(self.name);
        v["user_camera"] = json!(self.user_camera);
        v
    }

    fn from_json(v: &Value) -> Option<SavedView> {
        let name = v.get("name")?.as_str()?.to_owned();
        let camera = camera_of(v)?;
        Some(SavedView {
            name,
            user_camera: v.get("user_camera").and_then(Value::as_bool) == Some(true),
            camera,
        })
    }
}

fn bad(msg: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", msg)
}

fn check_fov(f: f64) -> Result<f64, CommandError> {
    if f.is_finite() && (FOV_RANGE.0..=FOV_RANGE.1).contains(&f) {
        Ok(f)
    } else {
        Err(bad(format!(
            "The field of view is {f} degrees; it must be between {} and {}.",
            FOV_RANGE.0, FOV_RANGE.1
        )))
    }
}

/// A camera as the stored and answered JSON has it, with the eye.
pub fn camera_json(c: &Cam) -> Value {
    json!({
        "target": c.target,
        "distance": c.distance,
        "towards": c.towards,
        "up": c.up,
        "perspective": c.perspective,
        "fov_deg": c.fov_deg,
        "eye": c.eye(),
    })
}

fn v3_of(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let out = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
    finite3(out).then_some(out)
}

/// The camera in stored JSON; `None` when a number is missing or the camera cannot look
/// anywhere (a stored view that is damaged is left out rather than trusted).
pub fn camera_of(v: &Value) -> Option<Cam> {
    let towards = v3_of(v.get("towards")?)?;
    if len(towards) < 1e-9 {
        return None;
    }
    let towards = unit(towards);
    let distance = v.get("distance")?.as_f64()?;
    if !(distance.is_finite() && distance > 0.0) {
        return None;
    }
    let fov = v
        .get("fov_deg")
        .and_then(Value::as_f64)
        .unwrap_or(DEFAULT_FOV);
    Some(Cam {
        target: v3_of(v.get("target")?)?,
        distance,
        towards,
        up: square(v3_of(v.get("up")?)?, towards),
        perspective: v
            .get("perspective")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        fov_deg: fov.clamp(FOV_RANGE.0, FOV_RANGE.1),
    })
}

/// What a document keeps: its saved views in order and its home view, if it set one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Store {
    pub views: Vec<SavedView>,
    pub home: Option<Cam>,
}

impl Store {
    /// Read from a document's model. A model without `views` gives an empty store.
    pub fn read(model: &Map<String, Value>) -> Store {
        let Some(v) = model.get(KEY) else {
            return Store::default();
        };
        Store {
            views: v
                .get("items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(SavedView::from_json).collect())
                .unwrap_or_default(),
            home: v.get("home").and_then(camera_of),
        }
    }

    /// Write into a document's model; the key goes away when the store is empty.
    pub fn write(&self, model: &mut Map<String, Value>) {
        if self.views.is_empty() && self.home.is_none() {
            model.remove(KEY);
            return;
        }
        let mut o = Map::new();
        o.insert(
            "items".into(),
            Value::Array(self.views.iter().map(SavedView::to_json).collect()),
        );
        if let Some(h) = &self.home {
            o.insert("home".into(), camera_json(h));
        }
        model.insert(KEY.into(), Value::Object(o));
    }

    pub fn find(&self, name: &str) -> Option<&SavedView> {
        self.views.iter().find(|v| v.name == name)
    }

    /// Put a view in: one with the same name is replaced where it stands, a new one goes last.
    pub fn put(&mut self, view: SavedView) {
        match self.views.iter_mut().find(|v| v.name == view.name) {
            Some(slot) => *slot = view,
            None => self.views.push(view),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "views": self.views.iter().map(SavedView::to_json).collect::<Vec<_>>(),
            "home": self.home.as_ref().map(camera_json),
        })
    }
}

/// The camera Home goes to in a document: its own home view, or the standard isometric view
/// (from +X, -Y and +Z, Z up) with the projection and field of view of `now`.
pub fn home_camera(store: &Store, now: &Cam) -> Cam {
    store
        .home
        .unwrap_or_else(|| now.looking_along(HOME_DIRECTION))
}

/// The way the standard Home view looks from: the front, right and above corner of the cube.
pub const HOME_DIRECTION: V3 = [1.0, -1.0, 1.0];

/// What a standard view is called, and the cube facet it is: `[x, y, z]` each -1, 0 or 1.
pub const STANDARD: [(&str, [i8; 3]); 7] = [
    ("front", [0, -1, 0]),
    ("back", [0, 1, 0]),
    ("left", [-1, 0, 0]),
    ("right", [1, 0, 0]),
    ("top", [0, 0, 1]),
    ("bottom", [0, 0, -1]),
    ("iso", [1, -1, 1]),
];

/// A name for a saved view: trimmed, not empty, not too long.
pub fn clean_name(name: &str) -> Result<String, CommandError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(bad("A view needs a name."));
    }
    if n.chars().count() > MAX_NAME {
        return Err(bad(format!(
            "A view's name can be at most {MAX_NAME} letters."
        )));
    }
    Ok(n.to_owned())
}

// ------------------------------------------------------------------ commands

fn store_of(session: &Session, doc: Option<&str>) -> Result<(String, Store), CommandError> {
    let (id, entry) = session.entry(doc)?;
    Ok((id.to_owned(), Store::read(&entry.doc.model)))
}

fn put_store(session: &mut Session, doc: &str, s: &Store) -> Result<(), CommandError> {
    s.write(&mut session.document_mut(Some(doc))?.model);
    Ok(())
}

fn unknown(name: &str, s: &Store) -> CommandError {
    CommandError::new("unknown_view", format!("There is no saved view `{name}`.")).with_hint(
        if s.views.is_empty() {
            "No views are saved. Make one with view.save or view.camera_create.".to_owned()
        } else {
            format!(
                "Saved views: {}.",
                s.views
                    .iter()
                    .map(|v| v.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
    )
}

/// A camera as the commands take it.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CameraIn {
    /// The point the camera looks at, [x, y, z] in mm.
    target: [f64; 3],
    /// How far the eye is from the target, mm (more than 0).
    distance: f64,
    /// Which way the eye is from the target, [x, y, z] (any length except 0).
    towards: [f64; 3],
    /// Which way is up on the screen (made square to the line of sight). Z when left out.
    up: Option<[f64; 3]>,
    /// Perspective (true) or orthographic (false). Perspective when left out.
    perspective: Option<bool>,
    /// The field of view in degrees, 5 to 120. 35 when left out.
    fov_deg: Option<f64>,
}

impl CameraIn {
    fn camera(&self) -> Result<Cam, CommandError> {
        let mut j = json!({
            "target": self.target, "distance": self.distance, "towards": self.towards,
            "up": self.up.unwrap_or([0.0, 0.0, 1.0]),
        });
        if let Some(p) = self.perspective {
            j["perspective"] = json!(p);
        }
        if let Some(f) = self.fov_deg {
            j["fov_deg"] = json!(check_fov(f)?);
        }
        camera_of(&j).ok_or_else(|| {
            bad("The camera needs finite numbers, a distance above 0 and a direction that is not [0, 0, 0].")
        })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveInput {
    doc: Option<String>,
    /// The name of the view. One with this name is replaced.
    name: String,
    /// The camera to keep.
    camera: CameraIn,
}

fn save(session: &mut Session, i: SaveInput) -> CommandResult {
    let name = clean_name(&i.name)?;
    let cam = i.camera.camera()?;
    let (doc, mut s) = store_of(session, i.doc.as_deref())?;
    let replaced = s.find(&name).is_some();
    s.put(SavedView::from_camera(&name, &cam));
    put_store(session, &doc, &s)?;
    Ok(Output::new(
        json!({"doc": doc, "name": name, "replaced": replaced, "count": s.views.len()}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CameraInput {
    doc: Option<String>,
    /// The name of the camera. One with this name is replaced.
    name: String,
    /// Where the eye is, [x, y, z] in mm.
    eye: [f64; 3],
    /// What it looks at, [x, y, z] in mm.
    target: [f64; 3],
    /// Which way is up on the screen. Z when left out (Y when looking along Z).
    up: Option<[f64; 3]>,
    /// The field of view in degrees, 5 to 120. 35 when left out.
    fov_deg: Option<f64>,
    /// Perspective (true, the default) or orthographic (false).
    perspective: Option<bool>,
}

fn camera_create(session: &mut Session, i: CameraInput) -> CommandResult {
    let name = clean_name(&i.name)?;
    let v = SavedView::user_camera(
        &name,
        i.eye,
        i.target,
        i.up,
        i.fov_deg.unwrap_or(DEFAULT_FOV),
        i.perspective.unwrap_or(true),
    )?;
    let (doc, mut s) = store_of(session, i.doc.as_deref())?;
    let replaced = s.find(&name).is_some();
    let out = v.to_json();
    s.put(v);
    put_store(session, &doc, &s)?;
    Ok(Output::new(
        json!({"doc": doc, "name": name, "replaced": replaced, "camera": out}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NameInput {
    doc: Option<String>,
    /// The name of the saved view.
    name: String,
}

fn restore(session: &mut Session, i: NameInput) -> CommandResult {
    let (doc, s) = store_of(session, i.doc.as_deref())?;
    let v = s.find(i.name.trim()).ok_or_else(|| unknown(&i.name, &s))?;
    Ok(Output::new(json!({"doc": doc, "view": v.to_json()})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameInput {
    doc: Option<String>,
    /// The name it has now.
    name: String,
    /// The name it gets. Another view with that name is not replaced: it is an error.
    new_name: String,
}

fn rename(session: &mut Session, i: RenameInput) -> CommandResult {
    let new = clean_name(&i.new_name)?;
    let (doc, mut s) = store_of(session, i.doc.as_deref())?;
    let from = i.name.trim().to_owned();
    if !s.views.iter().any(|v| v.name == from) {
        return Err(unknown(&from, &s));
    }
    if new != from && s.find(&new).is_some() {
        return Err(CommandError::new(
            "name_taken",
            format!("There is a saved view `{new}` already."),
        ));
    }
    if let Some(v) = s.views.iter_mut().find(|v| v.name == from) {
        v.name = new.clone();
    }
    put_store(session, &doc, &s)?;
    Ok(Output::new(json!({"doc": doc, "name": new, "was": from})))
}

fn delete(session: &mut Session, i: NameInput) -> CommandResult {
    let (doc, mut s) = store_of(session, i.doc.as_deref())?;
    let name = i.name.trim().to_owned();
    if s.find(&name).is_none() {
        return Err(unknown(&name, &s));
    }
    s.views.retain(|v| v.name != name);
    put_store(session, &doc, &s)?;
    Ok(Output::new(
        json!({"doc": doc, "deleted": name, "count": s.views.len()}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

fn list(session: &mut Session, i: DocInput) -> CommandResult {
    let (doc, s) = store_of(session, i.doc.as_deref())?;
    let mut v = s.to_json();
    v["doc"] = json!(doc);
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HomeInput {
    doc: Option<String>,
    /// Make this saved view the home view.
    name: Option<String>,
    /// Or give a camera.
    camera: Option<CameraIn>,
    /// Or go back to the standard isometric home view.
    clear: Option<bool>,
}

fn set_home(session: &mut Session, i: HomeInput) -> CommandResult {
    let (doc, mut s) = store_of(session, i.doc.as_deref())?;
    let given = [i.name.is_some(), i.camera.is_some(), i.clear == Some(true)]
        .iter()
        .filter(|b| **b)
        .count();
    if given != 1 {
        return Err(bad(
            "Give one of `name` (a saved view), `camera`, or `clear: true`.",
        ));
    }
    s.home = if let Some(n) = &i.name {
        Some(s.find(n.trim()).ok_or_else(|| unknown(n, &s))?.camera)
    } else if let Some(c) = &i.camera {
        Some(c.camera()?)
    } else {
        None
    };
    put_store(session, &doc, &s)?;
    Ok(Output::new(
        json!({"doc": doc, "home": s.home.as_ref().map(camera_json)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StandardInput {
    /// `front`, `back`, `left`, `right`, `top`, `bottom` or `iso`; or leave out and give `facet`.
    name: Option<String>,
    /// A face, edge or corner of the view cube: [x, y, z] each -1, 0 or 1, the way the facet
    /// looks from the middle of the cube. [1, -1, 1] is the isometric corner.
    facet: Option<[i8; 3]>,
}

/// The camera direction and up of a standard view or a cube facet, with the screen's right.
pub fn standard_camera(dir: [i8; 3]) -> Option<(V3, V3, V3)> {
    if dir == [0, 0, 0] || dir.iter().any(|c| c.abs() > 1) {
        return None;
    }
    let c = Cam::default().looking_along(dir.map(f64::from));
    let right = [
        c.up[1] * c.towards[2] - c.up[2] * c.towards[1],
        c.up[2] * c.towards[0] - c.up[0] * c.towards[2],
        c.up[0] * c.towards[1] - c.up[1] * c.towards[0],
    ];
    Some((c.towards, c.up, right))
}

fn standard(_: &mut Session, i: StandardInput) -> CommandResult {
    let (name, dir) = match (&i.name, i.facet) {
        (Some(n), None) => {
            let k = n.trim().to_ascii_lowercase();
            let (nm, d) = STANDARD.iter().find(|(s, _)| *s == k).ok_or_else(|| {
                CommandError::new("unknown_view", format!("`{n}` is not a standard view."))
                    .with_hint(
                        "The standard views are front, back, left, right, top, bottom and iso.",
                    )
            })?;
            ((*nm).to_owned(), *d)
        }
        (None, Some(d)) => ("facet".to_owned(), d),
        _ => return Err(bad("Give either `name` or `facet`.")),
    };
    let (towards, up, right) = standard_camera(dir)
        .ok_or_else(|| bad("A facet is [x, y, z] with each of them -1, 0 or 1, not all 0."))?;
    Ok(Output::new(json!({
        "name": name, "facet": dir, "towards": towards, "up": up, "right": right,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "view.save", CommandKind::Write,
        "Keep the camera of the 3D view as a named saved view in the document's file. A view with the same name is replaced. Give the camera as it is (`target`, `distance`, `towards`, `up`, `perspective`, `fov_deg`). Example: {\"name\": \"Back\", \"camera\": {\"target\": [0, 0, 0], \"distance\": 200, \"towards\": [0, 1, 0]}}",
        save);
    r.add(MODULE, "view.camera_create", CommandKind::Write,
        "Make a user camera from numbers: where the eye stands (`eye`), what it looks at (`target`), which way is up (Z when left out), the field of view in degrees (5 to 120, default 35) and perspective or orthographic. It is kept in the document's file as a saved view marked `user_camera`, and restored like one. Example: {\"name\": \"Inspector\", \"eye\": [300, -300, 200], \"target\": [0, 0, 0], \"fov_deg\": 50}",
        camera_create);
    r.add(MODULE, "view.restore", CommandKind::Read,
        "Give the camera of a saved view (also a user camera) so it can be put on the 3D view: `target`, `distance`, `towards`, `up`, `perspective`, `fov_deg` and the `eye`. Changes nothing in the document.",
        restore);
    r.add(
        MODULE,
        "view.rename",
        CommandKind::Write,
        "Give a saved view another name. A name that another view has is refused.",
        rename,
    );
    r.add(MODULE, "view.delete", CommandKind::Write,
        "Delete a saved view (also a user camera). The home view is not touched, even when it was made from it.",
        delete);
    r.add(MODULE, "view.list", CommandKind::Read,
        "List the saved views and user cameras of the document, in the order they were made, and its home view (`home` is null when Home goes to the standard isometric view).",
        list);
    r.add(MODULE, "view.set_home", CommandKind::Write,
        "Choose what the Home button of the view cube goes to: a saved view (`name`), a camera, or with `clear: true` the standard isometric view again. Kept in the document's file.",
        set_home);
    r.add(MODULE, "view.standard", CommandKind::Read,
        "Say which way a standard view (front, back, left, right, top, bottom, iso) or a view cube facet looks from: the unit vector from the target to the eye (`towards`), the unit `up` on the screen and the unit `right`. A face of the cube gives the view from that side, an edge the view from between two sides, a corner the view from between three. Z is up (Y when looking along Z).",
        standard);
}
