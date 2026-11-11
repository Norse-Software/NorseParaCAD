//! `catalog.make`: a standard part built as an ordinary part, feature by feature, through the
//! command registry.
//!
//! Where things are: the axis of every part is the Z axis. z = 0 is the face the part sits on:
//! the underside of a bolt's or cap screw's head (the head above, the shank below, down to
//! z = -length), the top of a countersunk screw (all of it below), the underside of a nut or
//! washer (all of it above). A hexagon has two of its corners on the X axis, so it is as wide as
//! across the corners along X and across the flats along Y.
//!
//! What is left out: the chamfers and washer faces of heads and nuts, the reduced shank of a
//! partial thread, the cone at the bottom of a hexagon socket. The tip of a bolt or screw has a
//! 45 degree chamfer one pitch long.
//!
//! The other standard parts (pins, bearings, rings, keys, O-rings, profiles) are built in
//! `make_parts`.

use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_standards::fasteners::{self, Dimensions, FastenerKind};
use sf_standards::parts::{self, PartKind};

use crate::{Kind, check_length, find_kind, generators, need_size, not_yet};

/// How the thread of a part is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThreadMode {
    /// No thread at all: a plain shank, or a nut with a plain hole of the tap drill.
    None,
    /// The thread is noted on the face (for drawings and part.threads), not cut.
    #[default]
    Cosmetic,
    /// The thread is cut as geometry. Slow to build on long bolts.
    Modelled,
}

impl ThreadMode {
    fn as_str(self) -> &'static str {
        match self {
            ThreadMode::None => "none",
            ThreadMode::Cosmetic => "cosmetic",
            ThreadMode::Modelled => "modelled",
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct MakeInput {
    /// The kind: its id (`iso4017`, `iso15`, `spur_gear`) or its standard (`ISO 4017`). See
    /// catalog.list.
    kind: String,
    /// The size: `M8`, `6204`, `8x7`, `40x40x4`. Not for a generator kind, which takes `params`.
    size: Option<String>,
    /// For a generator kind (a gear, spring or sprocket): its parameters by name
    /// (`{"module": 2, "teeth": 20, "face_width": 15}`); those left out take their defaults.
    params: Option<Map<String, Value>>,
    /// For a bolt, screw, pin or key: the nominal length, one of the lengths catalog.list gives
    /// for the size. For a profile: the length it is cut to (any, in mm). Left out for nuts,
    /// washers, bearings, rings and O-rings.
    length: Option<f64>,
    /// The thread of a bolt, screw or nut: `cosmetic` (the default), `modelled` or `none`. Not
    /// used by the other parts.
    #[serde(default)]
    thread: ThreadMode,
    /// The part's title. `ISO 4017 M8x30`, `ISO 15 6204`, `IPE 100 x 1000` and the like when
    /// left out.
    name: Option<String>,
    /// Save the part to this file in the project folder (`.sforge` is added when the name has no
    /// extension), so it can be placed in an assembly. Not saved when left out.
    path: Option<String>,
    /// With `path`: allow replacing a file that is already there.
    #[serde(default)]
    overwrite: bool,
}

/// The commands of one part being built: every call goes to the new document.
pub(crate) struct Builder {
    reg: Rc<CommandRegistry>,
    doc: String,
    what: String,
}

pub(crate) fn num(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r}")
    }
}

impl Builder {
    pub(crate) fn call(
        &self,
        s: &mut Session,
        name: &str,
        mut args: Value,
    ) -> Result<Value, CommandError> {
        args["doc"] = json!(self.doc);
        let out = self.reg.run(s, name, args).map_err(|e| {
            let d = e.to_json();
            let msg = d["message"].as_str().unwrap_or("it failed").to_owned();
            CommandError::new(
                "catalog_build_failed",
                format!("Making {} failed at `{name}`: {msg}", self.what),
            )
            .with_hint("This is a bug in the catalogue; the part was not made.")
        })?;
        if out.value.get("built") == Some(&json!(false)) {
            let why = out.value["error"].as_str().unwrap_or("it did not build");
            return Err(CommandError::new(
                "catalog_build_failed",
                format!("Making {} failed at `{name}`: {why}", self.what),
            )
            .with_hint("This is a bug in the catalogue; the part was not made."));
        }
        Ok(out.value)
    }

    pub(crate) fn param(
        &self,
        s: &mut Session,
        name: &str,
        value: f64,
        comment: &str,
    ) -> Result<(), CommandError> {
        self.call(
            s,
            "param.set",
            json!({"name": name, "expression": num(value), "unit": "mm", "comment": comment}),
        )
        .map(|_| ())
    }

    /// A regular hexagon on a sketch, centred on the sketch's origin, as wide across the flats as
    /// the parameter `across` says, with two corners on the sketch's X axis.
    fn hexagon(
        &self,
        s: &mut Session,
        plane: &str,
        name: &str,
        across: &str,
        across_value: f64,
    ) -> Result<i64, CommandError> {
        let made = self.call(s, "sketch.new", json!({"plane": plane, "name": name}))?;
        let sk = made["sketch"].as_i64().unwrap_or(0);
        let origin = made["origin_point"].clone();
        let poly = self.call(
            s,
            "sketch.add_polygon",
            json!({"sketch": sk, "center": [0.0, 0.0],
                   "radius": across_value / 3f64.sqrt(), "sides": 6}),
        )?;
        let info = self.call(s, "sketch.info", json!({"sketch": sk}))?;
        let circle = info["entities"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|e| e["kind"] == "circle" && e["construction"] == true)
            })
            .cloned()
            .unwrap_or(Value::Null);
        let centre = circle["points"][0].clone();
        // the top flat: from the corner at 60 degrees to the one at 120
        let flat = poly["entities"][1].clone();
        self.call(
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "coincident", "points": [origin, centre]}),
        )?;
        self.call(
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "horizontal", "entities": [flat]}),
        )?;
        self.call(
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "diameter", "entities": [circle["id"]],
                   "expression": format!("{across} * 2 / sqrt(3)")}),
        )?;
        Ok(sk)
    }

    fn cylinder(
        &self,
        s: &mut Session,
        name: &str,
        radius: &str,
        height: &str,
        z: &str,
        operation: &str,
    ) -> Result<(), CommandError> {
        self.call(
            s,
            "feature.add_primitive",
            json!({"name": name, "kind": "cylinder", "a": radius, "b": height,
                   "origin": [0, 0, z], "operation": operation}),
        )
        .map(|_| ())
    }

    /// The 45 degree chamfer at the tip of a shank of diameter `d` that ends at z = `z`.
    fn tip_chamfer(&self, s: &mut Session, d: f64, z: f64) -> Result<(), CommandError> {
        self.call(
            s,
            "feature.add_chamfer",
            json!({"name": "Tip chamfer", "distance": "tip_chamfer",
                   "edges": [{"where": {"type": "circle", "radius": d / 2.0,
                                        "at": {"axis": "z", "value": z}}}]}),
        )
        .map(|_| ())
    }

    /// The thread on the shank of diameter `d`, from its tip, as long as `length` says (blank:
    /// the whole shank).
    fn shank_thread(
        &self,
        s: &mut Session,
        size: &str,
        d: f64,
        length: &str,
        mode: ThreadMode,
    ) -> Result<(), CommandError> {
        if mode == ThreadMode::None {
            return Ok(());
        }
        self.call(
            s,
            "feature.add_thread",
            json!({"name": "Thread", "face": {"where": {"type": "cylinder", "radius": d / 2.0}},
                   "standard": size, "length": length,
                   "modelled": mode == ThreadMode::Modelled}),
        )
        .map(|_| ())
    }
}

fn need(v: Option<f64>, what: &str, k: &FastenerKind) -> Result<f64, CommandError> {
    v.ok_or_else(|| {
        CommandError::new(
            "catalog_build_failed",
            format!("The table of {} has no {what}.", k.standard),
        )
    })
}

fn build(
    b: &Builder,
    s: &mut Session,
    k: &FastenerKind,
    size: &str,
    dims: &Dimensions,
    length: Option<f64>,
    mode: ThreadMode,
) -> Result<(), CommandError> {
    let d = dims.d;
    let std = k.standard;
    let l = length.unwrap_or(0.0);
    match k.id {
        "iso4017" | "iso4014" => {
            let s_ = need(dims.s, "s", k)?;
            let k_ = need(dims.k, "k", k)?;
            b.param(s, "diameter", d, &format!("thread {size}"))?;
            b.param(s, "length", l, "nominal length, under the head")?;
            b.param(s, "across_flats", s_, &format!("s, {std}"))?;
            b.param(s, "head_height", k_, &format!("k, {std}"))?;
            b.param(s, "tip_chamfer", dims.pitch, "one pitch")?;
            if k.id == "iso4014" {
                let tl = fasteners::thread_length(k.id, size, l).unwrap_or(l);
                b.param(s, "thread_length", tl, &format!("b, {std}"))?;
            }
            let sk = b.hexagon(s, "XY", "Head sketch", "across_flats", s_)?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Head", "sketch_id": sk, "distance": "head_height"}),
            )?;
            b.cylinder(s, "Shank", "diameter / 2", "length", "-length", "join")?;
            b.tip_chamfer(s, d, -l)?;
            let tl = if k.id == "iso4014" {
                "thread_length - tip_chamfer"
            } else {
                ""
            };
            b.shank_thread(s, size, d, tl, mode)?;
        }
        "iso4762" => {
            let dk = need(dims.dk, "dk", k)?;
            let k_ = need(dims.k, "k", k)?;
            let s_ = need(dims.s, "s", k)?;
            let t = need(dims.t, "t", k)?;
            b.param(s, "diameter", d, &format!("thread {size}"))?;
            b.param(s, "length", l, "nominal length, under the head")?;
            b.param(s, "head_diameter", dk, &format!("dk, {std}"))?;
            b.param(s, "head_height", k_, &format!("k, {std}"))?;
            b.param(s, "socket_size", s_, &format!("s, {std}"))?;
            b.param(s, "socket_depth", t, &format!("t, {std}"))?;
            b.param(s, "tip_chamfer", dims.pitch, "one pitch")?;
            let tl = fasteners::thread_length(k.id, size, l).unwrap_or(l);
            b.param(s, "thread_length", tl, &format!("b, {std}"))?;
            b.cylinder(s, "Head", "head_diameter / 2", "head_height", "0", "join")?;
            b.cylinder(s, "Shank", "diameter / 2", "length", "-length", "join")?;
            b.call(
                s,
                "feature.add_workplane",
                json!({"name": "Head top", "base": "XY", "offset": "head_height"}),
            )?;
            let sk = b.hexagon(s, "Head top", "Socket sketch", "socket_size", s_)?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Socket", "sketch_id": sk, "distance": "socket_depth",
                       "operation": "cut", "reversed": true}),
            )?;
            b.tip_chamfer(s, d, -l)?;
            b.shank_thread(s, size, d, "thread_length - tip_chamfer", mode)?;
        }
        "iso10642" => {
            let dk = need(dims.dk, "dk", k)?;
            let k_ = need(dims.k, "k", k)?;
            let s_ = need(dims.s, "s", k)?;
            let t = need(dims.t, "t", k)?;
            b.param(s, "diameter", d, &format!("thread {size}"))?;
            b.param(s, "length", l, "nominal length, head included")?;
            b.param(s, "head_diameter", dk, &format!("dk, {std}"))?;
            b.param(s, "head_height", k_, &format!("k, {std}"))?;
            b.param(s, "socket_size", s_, &format!("s, {std}"))?;
            b.param(s, "socket_depth", t, &format!("t, {std}"))?;
            b.param(s, "tip_chamfer", dims.pitch, "one pitch")?;
            b.call(
                s,
                "feature.add_primitive",
                json!({"name": "Head", "kind": "cone", "a": "diameter / 2",
                       "b": "head_diameter / 2", "c": "head_height",
                       "origin": [0, 0, "-head_height"]}),
            )?;
            b.cylinder(
                s,
                "Shank",
                "diameter / 2",
                "length - head_height",
                "-length",
                "join",
            )?;
            let sk = b.hexagon(s, "XY", "Socket sketch", "socket_size", s_)?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Socket", "sketch_id": sk, "distance": "socket_depth",
                       "operation": "cut", "reversed": true}),
            )?;
            b.tip_chamfer(s, d, -l)?;
            b.shank_thread(s, size, d, "", mode)?;
        }
        "iso4032" | "iso4035" => {
            let s_ = need(dims.s, "s", k)?;
            let m = need(dims.m, "m", k)?;
            b.param(s, "across_flats", s_, &format!("s, {std}"))?;
            b.param(s, "nut_height", m, &format!("m, {std}"))?;
            let sk = b.hexagon(s, "XY", "Nut sketch", "across_flats", s_)?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Nut", "sketch_id": sk, "distance": "nut_height"}),
            )?;
            let hole = b.call(
                s,
                "sketch.new",
                json!({"plane": "XY", "name": "Hole sketch"}),
            )?;
            let hs = hole["sketch"].as_i64().unwrap_or(0);
            b.call(
                s,
                "sketch.add_circle",
                json!({"sketch": hs, "center": [0.0, 0.0], "radius": d / 4.0}),
            )?;
            let args = match mode {
                ThreadMode::None => {
                    let drill = sf_standards::Thread::find(size).map_or(d, |t| t.tap_drill);
                    json!({"name": "Hole", "sketch_id": hs, "diameter": num(drill)})
                }
                _ => json!({"name": "Threaded hole", "sketch_id": hs, "standard": size,
                            "purpose": "tapped", "modelled": mode == ThreadMode::Modelled}),
            };
            b.call(s, "feature.add_hole", args)?;
        }
        "iso7089" => {
            let d1 = need(dims.d1, "d1", k)?;
            let d2 = need(dims.d2, "d2", k)?;
            let h = need(dims.h, "h", k)?;
            b.param(s, "inner_diameter", d1, &format!("d1, {std}"))?;
            b.param(s, "outer_diameter", d2, &format!("d2, {std}"))?;
            b.param(s, "thickness", h, &format!("h, {std}"))?;
            b.cylinder(s, "Washer", "outer_diameter / 2", "thickness", "0", "join")?;
            b.cylinder(
                s,
                "Bore",
                "inner_diameter / 2",
                "thickness + 2",
                "-1",
                "cut",
            )?;
        }
        other => {
            return Err(CommandError::new(
                "catalog_build_failed",
                format!("The catalogue cannot make `{other}` yet."),
            ));
        }
    }
    finish(b, s, "Steel, Mild")
}

/// The material, and a rebuild that must be clean.
pub(crate) fn finish(b: &Builder, s: &mut Session, material: &str) -> Result<(), CommandError> {
    b.call(s, "part.set_material", json!({"material": material}))?;
    let report = b.call(s, "part.rebuild", json!({}))?;
    if report["ok"] != json!(true) {
        return Err(CommandError::new(
            "catalog_build_failed",
            format!("Making {} failed: {}", b.what, report["errors"]),
        )
        .with_hint("This is a bug in the catalogue; the part was not made."));
    }
    Ok(())
}

/// The title a part gets when it is not given one: `ISO 4017 M8x30`, `ISO 4032 M10`.
pub fn title(k: &FastenerKind, size: &str, length: Option<f64>) -> String {
    match length {
        Some(l) => format!("{} {size}x{}", k.standard, num(l)),
        None => format!("{} {size}", k.standard),
    }
}

/// The title a part other than a fastener gets when it is not given one: `ISO 15 6204`,
/// `ISO 2338 6 m6 x 30`, `IPE 100 x 1000`.
pub fn part_title(k: &PartKind, size: &str, length: Option<f64>) -> String {
    let base = parts::designation(k.id, size).unwrap_or_else(|| format!("{} {size}", k.standard));
    match length {
        Some(l) => format!("{base} x {}", num(l)),
        None => base,
    }
}

/// What is made: a fastener with its row, or another part with its row.
enum Made {
    Fastener(&'static FastenerKind, Dimensions),
    Part(&'static PartKind, parts::Row),
}

/// The title of a generator part: `Spur gear m2 z20`, `Compression spring d2 D20 n8`.
pub fn generator_title(g: &sf_standards::data::Generator, v: &generators::Values) -> String {
    let words: &[(&str, &str)] = match g.id.as_str() {
        "spur_gear" | "helical_gear" | "internal_gear" => &[("m", "module"), ("z", "teeth")],
        "rack" => &[("m", "module"), ("z", "teeth")],
        "sprocket" => &[("p", "chain_pitch"), ("z", "teeth")],
        "torsion_spring" => &[
            ("d", "wire_diameter"),
            ("D", "mean_diameter"),
            ("n", "body_coils"),
        ],
        _ => &[
            ("d", "wire_diameter"),
            ("D", "mean_diameter"),
            ("n", "active_coils"),
        ],
    };
    let mut t = g.name.clone();
    for (w, p) in words {
        t.push_str(&format!(" {w}{}", num(v.num(p))));
    }
    t
}

/// Run the build of a part in a new document, quietly, closing the document if it fails.
fn new_part(
    s: &mut Session,
    title: &str,
    what: &str,
) -> Result<(Rc<CommandRegistry>, Builder), CommandError> {
    let Some(reg) = s.registry() else {
        return Err(CommandError::new(
            "no_registry",
            "catalog.make builds the part with the other commands, and this session has none attached.",
        )
        .with_hint("The front end must call Session::attach_registry with its command registry."));
    };
    let made = reg.run(s, "part.new", json!({"title": title}))?;
    let doc = made.value["doc"].as_str().unwrap_or_default().to_owned();
    let b = Builder {
        reg: Rc::clone(&reg),
        doc,
        what: what.to_owned(),
    };
    Ok((reg, b))
}

/// Save a made part when a path was asked for; all or nothing.
fn save(
    s: &mut Session,
    reg: &CommandRegistry,
    doc: &str,
    name: &str,
    i: &MakeInput,
    out: &mut Value,
) -> Result<(), CommandError> {
    let Some(path) = &i.path else {
        return Ok(());
    };
    match reg.run(
        s,
        "document.save",
        json!({"doc": doc, "path": path, "overwrite": i.overwrite}),
    ) {
        Ok(o) => {
            out["saved"] = o.value;
            Ok(())
        }
        Err(e) => {
            // a part that was asked to be saved and could not be is not left open half done
            s.close_document(doc);
            let d = e.to_json();
            Err(CommandError::new(
                d["code"].as_str().unwrap_or("save_failed"),
                format!(
                    "{name} could not be saved, so it was not made: {}",
                    d["message"].as_str().unwrap_or("")
                ),
            )
            .with_hint(d["hint"].as_str().unwrap_or("Check the path.")))
        }
    }
}

/// `catalog.make` for a generator kind: its parameters checked, the part built from them.
fn make_generator(
    s: &mut Session,
    g: &'static sf_standards::data::Generator,
    i: &MakeInput,
) -> CommandResult {
    if i.size.is_some() || i.length.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "A {} has no sizes or lengths: give `params`.",
                g.name.to_lowercase()
            ),
        )
        .with_hint("catalog.list gives its parameters with their defaults and limits."));
    }
    let v = generators::values(g, i.params.as_ref())?;
    let results = generators::results(g, &v)?;
    let auto_title = generator_title(g, &v);
    let name = i
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| auto_title.clone());
    let (reg, b) = new_part(s, &name, &auto_title)?;
    let doc = b.doc.clone();
    s.set_quiet(true);
    let built = crate::make_gears::build(&b, s, g, &v);
    s.set_quiet(false);
    if let Err(e) = built {
        s.close_document(&doc);
        return Err(e);
    }
    let summary = sf_standards::data::summary(&g.provenance);
    if let Ok(entry) = s.entry_mut(Some(&doc)) {
        let props = entry
            .doc
            .model
            .entry("properties")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(p) = props.as_object_mut() {
            p.insert("Standard".into(), json!(g.standard));
            p.insert(
                "Description".into(),
                json!(format!("{}, {auto_title}", g.name)),
            );
            p.insert("Catalogue".into(), json!(g.id));
            p.insert("Source".into(), json!(summary));
            p.insert("Verified".into(), json!(g.provenance.verified));
        }
        // what it was made from, so it can be made again with other parameters
        entry.doc.model.insert(
            "catalogue".into(),
            json!({"kind": g.id, "params": v.to_json()}),
        );
    }
    let params = b.call(s, "param.list", json!({}))?;
    let measure = b.call(s, "part.measure", json!({}))?;
    let mut out = json!({
        "doc": doc,
        "kind": g.id,
        "standard": g.standard,
        "name": g.name,
        "group": g.group,
        "generator": true,
        "values": v.to_json(),
        "results": generators::results_json(&results),
        "title": name,
        "parameters": params["parameters"],
        "bodies": measure["bodies"],
        "source": crate::source_json(&g.provenance),
        "verified": g.provenance.verified,
    });
    if g.id == "helical_gear" {
        // the kernel's extrude has no twist: say how the helix was made instead
        let n = crate::make_gears::helical_sections(generators::twist_deg(
            &v,
            &generators::helical(&v)?,
        ));
        out["method"] = json!(format!(
            "loft through {n} sections of the transverse outline, each turned along the helix \
             (the kernel has no twisted extrude or sweep for this)"
        ));
    }
    save(s, &reg, &doc, &name, i, &mut out)?;
    Ok(Output::new(out))
}

pub(crate) fn make(s: &mut Session, i: MakeInput) -> CommandResult {
    if let Some(g) = generators::find(&i.kind) {
        return make_generator(s, g, &i);
    }
    if let Some(e) = not_yet(&i.kind) {
        return Err(e);
    }
    let kind = find_kind(&i.kind)?;
    if i.params.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "{} is picked by size, not made from parameters.",
                kind.standard()
            ),
        )
        .with_hint("Leave `params` out; give `size`."));
    }
    let size = need_size(kind, i.size.as_deref())?;
    let length = check_length(kind, &size, i.length)?;
    let no_row = || {
        CommandError::new(
            "unknown_size",
            format!("{} has no row for {size}.", kind.standard()),
        )
    };
    let what = match kind {
        Kind::Fastener(k) => {
            Made::Fastener(k, fasteners::dimensions(k.id, &size).ok_or_else(no_row)?)
        }
        Kind::Part(k) => Made::Part(k, parts::dimensions(k.id, &size).ok_or_else(no_row)?),
    };
    let auto_title = match &what {
        Made::Fastener(k, _) => title(k, &size, length),
        Made::Part(k, _) => part_title(k, &size, length),
    };
    let Some(reg) = s.registry() else {
        return Err(CommandError::new(
            "no_registry",
            "catalog.make builds the part with the other commands, and this session has none attached.",
        )
        .with_hint("The front end must call Session::attach_registry with its command registry."));
    };
    let name = i
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| auto_title.clone());
    let made = reg.run(s, "part.new", json!({"title": name}))?;
    let doc = made.value["doc"].as_str().unwrap_or_default().to_owned();
    let b = Builder {
        reg: Rc::clone(&reg),
        doc: doc.clone(),
        what: auto_title.clone(),
    };
    // the part is made in one go: its features are not undo steps of their own, as opening a
    // document is not
    s.set_quiet(true);
    let built = match &what {
        Made::Fastener(k, dims) => build(&b, s, k, &size, dims, length, i.thread),
        Made::Part(k, row) => crate::make_parts::build(&b, s, k, row, length),
    };
    s.set_quiet(false);
    if let Err(e) = built {
        s.close_document(&doc);
        return Err(e);
    }
    // what the part is, for parts lists
    if let Ok(entry) = s.entry_mut(Some(&doc)) {
        let props = entry
            .doc
            .model
            .entry("properties")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(p) = props.as_object_mut() {
            p.insert("Standard".into(), json!(kind.standard()));
            p.insert(
                "Description".into(),
                json!(format!("{}, {auto_title}", kind.name())),
            );
            p.insert("Catalogue".into(), json!(kind.id()));
            // where its numbers come from, and how far they were checked
            if let Some(prov) = kind.provenance(&size) {
                p.insert("Source".into(), json!(sf_standards::data::summary(prov)));
                p.insert("Verified".into(), json!(prov.verified));
            }
        }
        // what it was made as, so a placed copy can be changed to another size later
        entry.doc.model.insert(
            "catalogue".into(),
            json!({"kind": kind.id(), "size": size, "length": length,
                   "thread": i.thread.as_str()}),
        );
    }
    let params = b.call(s, "param.list", json!({}))?;
    let measure = b.call(s, "part.measure", json!({}))?;
    let mut out = json!({
        "doc": doc,
        "kind": kind.id(),
        "standard": kind.standard(),
        "name": kind.name(),
        "group": kind.group(),
        "size": size,
        "length": length,
        "thread": match kind {
            Kind::Fastener(_) => json!(i.thread.as_str()),
            Kind::Part(_) => Value::Null,
        },
        "title": name,
        "parameters": params["parameters"],
        "bodies": measure["bodies"],
    });
    if let Some(prov) = kind.provenance(&size) {
        out["source"] = crate::source_json(prov);
        out["verified"] = json!(prov.verified);
    }
    if let Some(path) = &i.path {
        let saved = reg.run(
            s,
            "document.save",
            json!({"doc": doc, "path": path, "overwrite": i.overwrite}),
        );
        match saved {
            Ok(o) => out["saved"] = o.value,
            Err(e) => {
                // all or nothing: a part that was asked to be saved and could not be is not left
                // open half done
                s.close_document(&doc);
                let d = e.to_json();
                return Err(CommandError::new(
                    d["code"].as_str().unwrap_or("save_failed"),
                    format!(
                        "{name} could not be saved, so it was not made: {}",
                        d["message"].as_str().unwrap_or("")
                    ),
                )
                .with_hint(d["hint"].as_str().unwrap_or("Check the path.")));
            }
        }
    }
    Ok(Output::new(out))
}
