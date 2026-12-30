//! The commands of the stress check: everything the Stress check window does is one of these,
//! so an agent can do the same. Call [`register`] beside the other modules.
//!
//! `analysis.materials`, `analysis.material`, `analysis.setup`, `analysis.set_options`,
//! `analysis.set_body_material`, `analysis.add_support`, `analysis.add_load`, `analysis.remove`, `analysis.clear`,
//! `analysis.check`, `analysis.report`.
//!
//! Every answer carries `disclaimer`: the results are indicative, not a certification.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_part::commands::{FaceFilter, Pick, part_id};

use crate::DISCLAIMER;
use crate::check::{self, Ask, invalid};
use crate::fem::{MAX_MESH_SIZE, MAX_NODE_LIMIT, MAX_NODES, MIN_MESH_SIZE, MIN_NODE_LIMIT};
use crate::geom::unit;
use crate::materials::{self, STRUCTURAL, Structural};
use crate::setup::{
    BodyId, Contact, Load, LoadKind, Method, Setup, Support, SupportKind, TwoSupports,
};

const MODULE: &str = "analysis";

/// A material as the answers give it.
pub fn material_json(m: &Structural) -> Value {
    json!({
        "name": m.name,
        "part_material": m.part_material,
        "category": m.category,
        "density_g_per_cm3": m.density,
        "youngs_modulus_mpa": m.youngs_modulus,
        "poisson_ratio": m.poisson_ratio,
        "shear_modulus_mpa": (m.shear_modulus() * 10.0).round() / 10.0,
        "yield_strength_mpa": m.yield_strength,
        "ultimate_strength_mpa": m.ultimate_strength,
        "brittle": m.brittle,
        "anisotropic": m.anisotropic,
        "note": m.note,
        "source": m.source,
        "basis": m.basis,
        "verify": m.verify,
        "plausible": {
            "youngs_modulus_mpa": [m.plausible.youngs_modulus.0, m.plausible.youngs_modulus.1],
            "poisson_ratio": [m.plausible.poisson_ratio.0, m.plausible.poisson_ratio.1],
            "yield_strength_mpa": [m.plausible.yield_strength.0, m.plausible.yield_strength.1],
            "ultimate_strength_mpa": [m.plausible.ultimate_strength.0, m.plausible.ultimate_strength.1],
            "density_g_per_cm3": [m.plausible.density.0, m.plausible.density.1],
        },
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

fn list(_: &mut Session, _: Empty) -> CommandResult {
    let all: Vec<Value> = STRUCTURAL.iter().map(material_json).collect();
    Ok(Output::new(json!({
        "count": all.len(),
        "materials": all,
        "units": {"modulus": "MPa", "strength": "MPa", "density": "g/cm3"},
        "disclaimer": DISCLAIMER,
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// A name from analysis.materials. When left out: the material the check of the part uses
    /// (the one chosen in the setup, else the one standing for the part's own material).
    name: Option<String>,
    /// With no `name`: the material of this body of the part (its own, else the check's).
    body: Option<String>,
}

fn material(s: &mut Session, i: MaterialInput) -> CommandResult {
    let m = match &i.name {
        Some(n) => materials::by_name(n).ok_or_else(|| {
            CommandError::new(
                "unknown_material",
                format!("`{n}` is not in the table of structural materials."),
            )
            .with_hint(format!("Choose one of: {}.", materials::names().join(", ")))
        })?,
        None => {
            let id = part_id(s, i.doc.as_deref())?;
            let setup = Setup::read(&s.entry(Some(&id))?.1.doc)?;
            match &i.body {
                Some(b) => {
                    let ids = body_ids_of(s, &id)?;
                    let found = ids.iter().find(|x| &x.name == b).cloned();
                    // a name the part does not have: only an old entry by name can match
                    let who = found.unwrap_or(BodyId {
                        name: b.clone(),
                        key: None,
                    });
                    check::material_for_body(s, &id, &setup, &who)?
                }
                None => check::material_of(s, &id, &setup)?,
            }
        }
    };
    let mut v = material_json(m);
    v["disclaimer"] = json!(DISCLAIMER);
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn get(s: &mut Session, i: DocInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let setup = Setup::read(&s.entry(Some(&id))?.1.doc)?;
    Ok(Output::new(check::setup_json(s, &id, &setup)))
}

/// Change the setup of a part in this command's undo step; the answer is the setup after it.
fn edit<R>(
    s: &mut Session,
    doc: Option<&str>,
    f: impl FnOnce(&mut Setup) -> Result<R, CommandError>,
) -> Result<(String, R, Value), CommandError> {
    let id = part_id(s, doc)?;
    let mut setup = Setup::read(&s.entry(Some(&id))?.1.doc)?;
    let r = f(&mut setup)?;
    setup.write(s.document_mut(Some(&id))?)?;
    let v = check::setup_json(s, &id, &setup);
    Ok((id, r, v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OptionsInput {
    doc: Option<String>,
    /// The structural material (a name from analysis.materials); an empty text goes back to the
    /// one standing for the part's own material.
    material: Option<String>,
    /// The beam axis as a direction, when the part's long axis is not the one meant.
    axis: Option<[f64; 3]>,
    /// Go back to the part's long axis.
    auto_axis: Option<bool>,
    /// The buckling end factor K: 1.0 pinned-pinned, 2.0 cantilever (fixed-free), 0.5
    /// fixed-fixed, 0.7 fixed-pinned. When not given it follows the case (2 for a cantilever,
    /// 1 for two simple supports, 0.5 for clamped ends).
    buckling_k: Option<f64>,
    /// Go back to the K that follows the case.
    auto_k: Option<bool>,
    /// How a beam on two supports is held: `simple` (the default, on the safe side) or
    /// `clamped` (both ends clamped; both supports must be `fixed`).
    two_supports: Option<TwoSupports>,
    /// Walls thinner than this many mm are listed.
    min_wall: Option<f64>,
    /// The radius (mm) a corner modelled sharp is taken to have when it is made.
    notch_radius: Option<f64>,
    /// Stations along the axis, 4 to 2000 (80 when not given).
    stations: Option<u32>,
    /// How the check is worked out: `auto` (the default: the beam check for a slender body,
    /// the finite element analysis for any other when the mesher is available), `beam` (the
    /// quick hand-book check) or `fem` (linear finite element analysis on 10-node tetrahedra).
    method: Option<Method>,
    /// The global element size of the finite element mesh, mm (0.1 to 1000); 0 goes back to the
    /// size rule (the smaller of the box diagonal / 20 and the thinnest wall).
    mesh_size: Option<f64>,
    /// The most nodes the finite element mesh may have, 10000 to 300000 (100000 when not given;
    /// 0 goes back to it). Above 100000 the check takes more memory and time (measured on the
    /// development machine: about 3 GB and 7 s of solving at 96000 nodes, 15 GB and 2 minutes at
    /// 285000; `docs/ANALYSIS.md`); the answer warns.
    node_limit: Option<usize>,
    /// How touching bodies are joined when all the bodies of the part are checked together
    /// (`all_bodies` of analysis.check): `bonded` (the default: glued, no gap and no sliding),
    /// `frictionless` (they may slide along each other and come apart, but not go into each
    /// other) or `friction` (as frictionless, with Coulomb friction `contact_friction` along the
    /// faces).
    contact: Option<Contact>,
    /// The largest gap (mm, up to 50) between bodies that a frictionless contact may close under
    /// the load: faces this close count as a contact that starts open and presses only once the
    /// gap has closed (small displacements). 0 goes back to only touching faces.
    contact_gap: Option<f64>,
    /// Weak springs along the faces of a frictionless (or friction) contact (a millionth of E
    /// over the size of the bodies, per unit area), so that a body held only through the contact
    /// does not slide or turn freely; the force they carry is reported and warned about when it
    /// is not small.
    contact_stabilise: Option<bool>,
    /// The Coulomb friction coefficient of a friction contact, 0 to 2 (0.3 when not given):
    /// a place sticks while the force along the faces is at most this times the force pressing
    /// them together, else it slips with that force.
    contact_friction: Option<f64>,
}

/// The largest `contact_friction`.
pub const MAX_FRICTION: f64 = 2.0;

/// The largest `contact_gap`, mm.
pub const MAX_CONTACT_GAP: f64 = 50.0;

fn positive(x: Option<f64>, what: &str) -> Result<Option<f64>, CommandError> {
    match x {
        Some(v) if !(v.is_finite() && v > 0.0) => {
            Err(invalid(format!("`{what}` must be a number above 0.")))
        }
        _ => Ok(x),
    }
}

fn set_options(s: &mut Session, i: OptionsInput) -> CommandResult {
    let k = positive(i.buckling_k, "buckling_k")?;
    let wall = positive(i.min_wall, "min_wall")?;
    let radius = positive(i.notch_radius, "notch_radius")?;
    if let Some(n) = i.stations
        && !(4..=2000).contains(&n)
    {
        return Err(invalid("`stations` must be from 4 to 2000."));
    }
    let axis = match i.axis {
        Some(a) => Some(unit(a).ok_or_else(|| invalid("The `axis` has no length."))?),
        None => None,
    };
    if let Some(h) = i.mesh_size
        && !(h == 0.0 || (h.is_finite() && (MIN_MESH_SIZE..=MAX_MESH_SIZE).contains(&h)))
    {
        return Err(invalid(format!(
            "`mesh_size` must be from {MIN_MESH_SIZE} to {MAX_MESH_SIZE} mm, or 0 for the size rule."
        )));
    }
    if let Some(n) = i.node_limit
        && n != 0
        && !(MIN_NODE_LIMIT..=MAX_NODE_LIMIT).contains(&n)
    {
        return Err(invalid(format!(
            "`node_limit` must be from {MIN_NODE_LIMIT} to {MAX_NODE_LIMIT}, or 0 for the default {MAX_NODES}."
        )));
    }
    if let Some(g) = i.contact_gap
        && !(g.is_finite() && (0.0..=MAX_CONTACT_GAP).contains(&g))
    {
        return Err(invalid(format!(
            "`contact_gap` must be from 0 to {MAX_CONTACT_GAP} mm (0: only touching faces)."
        )));
    }
    if let Some(mu) = i.contact_friction
        && !(mu.is_finite() && (0.0..=MAX_FRICTION).contains(&mu))
    {
        return Err(invalid(format!(
            "`contact_friction` must be from 0 to {MAX_FRICTION} (0: no friction)."
        )));
    }
    let (_, _, v) = edit(s, i.doc.as_deref(), |st| {
        if let Some(m) = &i.material {
            if m.trim().is_empty() {
                st.material = None;
            } else {
                let found = materials::by_name(m).ok_or_else(|| {
                    CommandError::new(
                        "unknown_material",
                        format!("`{m}` is not in the table of structural materials."),
                    )
                    .with_hint(format!("Choose one of: {}.", materials::names().join(", ")))
                })?;
                st.material = Some(found.name.to_owned());
            }
        }
        if i.auto_axis == Some(true) {
            st.options.axis = None;
        }
        if axis.is_some() {
            st.options.axis = axis;
        }
        if i.auto_k == Some(true) {
            st.options.buckling_k = None;
        }
        if k.is_some() {
            st.options.buckling_k = k;
        }
        match i.two_supports {
            Some(TwoSupports::Simple) => st.options.two_supports = None,
            Some(TwoSupports::Clamped) => st.options.two_supports = Some(TwoSupports::Clamped),
            None => {}
        }
        if wall.is_some() {
            st.options.min_wall = wall;
        }
        if radius.is_some() {
            st.options.notch_radius = radius;
        }
        if i.stations.is_some() {
            st.options.stations = i.stations;
        }
        match i.method {
            Some(Method::Auto) => st.options.method = None,
            Some(m) => st.options.method = Some(m),
            None => {}
        }
        match i.mesh_size {
            Some(0.0) => st.options.mesh_size = None,
            Some(h) => st.options.mesh_size = Some(h),
            None => {}
        }
        match i.node_limit {
            Some(0) => st.options.node_limit = None,
            Some(n) if n == MAX_NODES => st.options.node_limit = None,
            Some(n) => st.options.node_limit = Some(n),
            None => {}
        }
        match i.contact {
            Some(Contact::Bonded) => st.options.contact = None,
            Some(c) => st.options.contact = Some(c),
            None => {}
        }
        match i.contact_gap {
            Some(0.0) => st.options.contact_gap = None,
            Some(g) => st.options.contact_gap = Some(g),
            None => {}
        }
        match i.contact_stabilise {
            Some(false) => st.options.contact_stabilise = None,
            Some(true) => st.options.contact_stabilise = Some(true),
            None => {}
        }
        if let Some(mu) = i.contact_friction {
            st.options.contact_friction = Some(mu);
        }
        Ok(())
    })?;
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BodyMaterialInput {
    doc: Option<String>,
    /// The body, by name (as analysis.setup lists them).
    body: String,
    /// A name from analysis.materials; an empty text goes back to the check's material.
    material: String,
}

/// The ids (name and stable key) of the part's bodies.
fn body_ids_of(s: &mut Session, id: &str) -> Result<Vec<BodyId>, CommandError> {
    let (_, built) = sf_part::commands::rebuilt(s, Some(id))?;
    Ok(crate::setup::body_ids(
        &built
            .bodies
            .iter()
            .filter(|b| b.valid())
            .collect::<Vec<_>>(),
    ))
}

fn set_body_material(s: &mut Session, i: BodyMaterialInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let ids = body_ids_of(s, &id)?;
    let names: Vec<String> = ids.iter().map(|b| b.name.clone()).collect();
    let clear = i.material.trim().is_empty();
    // a body the part no longer has may still be cleared
    if !names.contains(&i.body) && !clear {
        return Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{}`.", i.body),
        )
        .with_hint(format!("Bodies: {}.", names.join(", "))));
    }
    let found = if clear {
        None
    } else {
        Some(materials::by_name(&i.material).ok_or_else(|| {
            CommandError::new(
                "unknown_material",
                format!(
                    "`{}` is not in the table of structural materials.",
                    i.material
                ),
            )
            .with_hint(format!("Choose one of: {}.", materials::names().join(", ")))
        })?)
    };
    let who = ids
        .iter()
        .find(|b| b.name == i.body)
        .cloned()
        .unwrap_or(BodyId {
            name: i.body.clone(),
            key: None,
        });
    let (_, _, v) = edit(s, Some(&id), |st| {
        // entries by name from older files move to the bodies' stable keys
        st.adopt_names(&ids);
        st.set_own_material(&who, found.map(|m| m.name));
        Ok(())
    })?;
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SupportInput {
    doc: Option<String>,
    /// `fixed` (clamped, the default) or `pinned` (held but free to turn).
    kind: Option<SupportKind>,
    /// The face: `{"index": n}` from model.faces, `{"near": [x, y, z]}` or `{"where": {...}}`.
    face: Pick<FaceFilter>,
}

fn add_support(s: &mut Session, i: SupportInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let (face, near) = check::capture(s, &id, &i.face)?;
    let (_, new_id, mut v) = edit(s, Some(&id), |st| {
        let new_id = st.next_id('S');
        st.supports.push(Support {
            id: new_id.clone(),
            kind: i.kind.unwrap_or(SupportKind::Fixed),
            face,
            near,
        });
        Ok(new_id)
    })?;
    v["id"] = json!(new_id);
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadInput {
    doc: Option<String>,
    /// `force` (N), `pressure` (MPa, pushing into the face), `moment` (a couple, N mm) or
    /// `gravity` (the part's own weight).
    kind: LoadKind,
    /// The face it acts on (a force and a moment act at the face's centroid).
    face: Option<Pick<FaceFilter>>,
    /// Or the point a force or a moment acts at, mm.
    point: Option<[f64; 3]>,
    /// The force (N) or the moment (N mm) as a vector.
    vector: Option<[f64; 3]>,
    /// Or its size (N or N mm) ...
    magnitude: Option<f64>,
    /// ... and direction (made one unit long). For gravity the way it pulls (-Z when left out).
    direction: Option<[f64; 3]>,
    /// The pressure, MPa (1 MPa = 1 N/mm2 = 10 bar).
    pressure: Option<f64>,
    /// The acceleration of gravity, m/s2 (9.81 when left out).
    g: Option<f64>,
}

fn finite3(v: [f64; 3], what: &str) -> Result<[f64; 3], CommandError> {
    if v.iter().all(|x| x.is_finite()) {
        Ok(v)
    } else {
        Err(invalid(format!("`{what}` must be three numbers.")))
    }
}

fn add_load(s: &mut Session, i: LoadInput) -> CommandResult {
    let id = part_id(s, i.doc.as_deref())?;
    let vector = match (i.vector, i.magnitude, i.direction) {
        (Some(v), None, _) if i.kind != LoadKind::Gravity => Some(finite3(v, "vector")?),
        (None, Some(m), Some(d)) if i.kind != LoadKind::Gravity => {
            if !m.is_finite() {
                return Err(invalid("`magnitude` must be a number."));
            }
            let d = unit(finite3(d, "direction")?)
                .ok_or_else(|| invalid("The `direction` has no length."))?;
            Some([d[0] * m, d[1] * m, d[2] * m])
        }
        (None, None, d) if i.kind == LoadKind::Gravity => Some(
            unit(finite3(d.unwrap_or([0.0, 0.0, -1.0]), "direction")?)
                .ok_or_else(|| invalid("The `direction` has no length."))?,
        ),
        _ => None,
    };
    let mut load = Load {
        id: String::new(),
        kind: i.kind,
        face: None,
        point: None,
        vector: None,
        pressure: None,
        g: None,
    };
    match i.kind {
        LoadKind::Force | LoadKind::Moment => {
            let what = if i.kind == LoadKind::Force {
                "force"
            } else {
                "moment"
            };
            load.vector = Some(vector.ok_or_else(|| {
                invalid(format!(
                    "A {what} needs `vector` [x, y, z], or `magnitude` with `direction`."
                ))
            })?);
            match (&i.face, i.point) {
                (Some(f), None) => {
                    let (r, near) = check::capture(s, &id, f)?;
                    load.face = Some(r);
                    load.point = Some(near);
                }
                (None, Some(p)) => load.point = Some(finite3(p, "point")?),
                _ => {
                    return Err(invalid(format!(
                        "A {what} needs a `face` or a `point`, one of them."
                    )));
                }
            }
        }
        LoadKind::Pressure => {
            let p = i
                .pressure
                .filter(|p| p.is_finite())
                .ok_or_else(|| invalid("A pressure needs `pressure` in MPa."))?;
            let f = i
                .face
                .as_ref()
                .ok_or_else(|| invalid("A pressure needs a `face`."))?;
            let (r, near) = check::capture(s, &id, f)?;
            load.face = Some(r);
            load.point = Some(near);
            load.pressure = Some(p);
        }
        LoadKind::Gravity => {
            let g = i.g.unwrap_or(check::G);
            if !(g.is_finite() && g > 0.0) {
                return Err(invalid("`g` must be a number above 0."));
            }
            load.vector = vector;
            load.g = Some(g);
        }
    }
    let (_, new_id, mut v) = edit(s, Some(&id), |st| {
        if load.kind == LoadKind::Gravity && st.loads.iter().any(|l| l.kind == LoadKind::Gravity) {
            return Err(
                CommandError::new("gravity_exists", "The setup has gravity already.")
                    .with_hint("Remove it with analysis.remove first to change it."),
            );
        }
        load.id = st.next_id('L');
        let id = load.id.clone();
        st.loads.push(load);
        Ok(id)
    })?;
    v["id"] = json!(new_id);
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveInput {
    doc: Option<String>,
    /// The id of a support (`S1`) or a load (`L2`), as analysis.setup lists them.
    id: String,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let (_, _, v) = edit(s, i.doc.as_deref(), |st| {
        let before = st.supports.len() + st.loads.len();
        st.supports.retain(|x| x.id != i.id);
        st.loads.retain(|x| x.id != i.id);
        if st.supports.len() + st.loads.len() == before {
            let ids: Vec<&str> = st
                .supports
                .iter()
                .map(|x| x.id.as_str())
                .chain(st.loads.iter().map(|x| x.id.as_str()))
                .collect();
            return Err(CommandError::new(
                "unknown_id",
                format!("There is no support or load `{}`.", i.id),
            )
            .with_hint(if ids.is_empty() {
                "The setup is empty.".to_owned()
            } else {
                format!("The setup has: {}.", ids.join(", "))
            }));
        }
        Ok(())
    })?;
    Ok(Output::new(v))
}

fn clear(s: &mut Session, i: DocInput) -> CommandResult {
    let (_, _, v) = edit(s, i.doc.as_deref(), |st| {
        *st = Setup::default();
        Ok(())
    })?;
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    doc: Option<String>,
    /// The body to check, by name. When left out: the only body, or the first one with a
    /// support (a warning lists the others). Supports and loads on faces of other bodies are
    /// left out; a load at a point counts for the body nearest to it; gravity for every body.
    body: Option<String>,
    /// Also give the body's mesh with a safety factor at every corner, for a colour map.
    overlay: Option<bool>,
    /// The method for this run only (`auto`, `beam` or `fem`); the setup's when left out.
    method: Option<Method>,
    /// Check all the bodies of the part together (finite elements only): each body meshed on
    /// its own, joined where they touch by the setup's `contact` (bonded when not set), every
    /// support and load counted. Not with `body`.
    all_bodies: Option<bool>,
}

fn run_check(s: &mut Session, i: CheckInput) -> CommandResult {
    let ask = Ask {
        body: i.body,
        overlay: i.overlay.unwrap_or(false),
        method: i.method,
        all_bodies: i.all_bodies.unwrap_or(false),
        without_loads: false,
    };
    let job = sf_core::progress::start(s, "analysis.check");
    let v = check::run(s, i.doc.as_deref(), &ask, &job)?;
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportInput {
    doc: Option<String>,
    /// The body to check (as analysis.check).
    body: Option<String>,
    /// Where to write, inside the project folder: `name`, `name.txt` or `name.png` all write
    /// `name.txt` and `name.png`. When left out: `<document>-stress-report` in the document's
    /// folder (or the project folder, or a Norse ParaCAD folder in the temporary folder).
    path: Option<String>,
    /// Write over files that are there (false when left out).
    overwrite: Option<bool>,
    /// The method for this report only (`auto`, `beam` or `fem`); the setup's when left out.
    method: Option<Method>,
    /// All the bodies together (as analysis.check).
    all_bodies: Option<bool>,
}

fn report(s: &mut Session, i: ReportInput) -> CommandResult {
    let v = crate::report::write(
        s,
        i.doc.as_deref(),
        crate::report::Which {
            body: i.body,
            all_bodies: i.all_bodies.unwrap_or(false),
            method: i.method,
        },
        i.path.as_deref(),
        i.overwrite.unwrap_or(false),
    )?;
    Ok(Output::new(v))
}

/// The commands, for the registry.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "analysis.materials",
        CommandKind::Read,
        "List the structural materials of the stress check: Young's modulus, Poisson's ratio, shear modulus, yield and ultimate strength (MPa), density, whether brittle or printed in layers (anisotropic, values conservative), the part-library material each stands for, a note and the source. Indicative values. Example: {}.",
        list,
    );
    r.add(
        MODULE,
        "analysis.material",
        CommandKind::Read,
        "One structural material by name, or (no name) the one the stress check of the part uses: the material chosen with analysis.set_options, else the one standing for the part's own material; with `body` (and no name) the material of that body (its own from analysis.set_body_material, else the check's). Example: {\"name\": \"Steel S355\"}.",
        material,
    );
    r.add(
        MODULE,
        "analysis.setup",
        CommandKind::Read,
        "The stress-check setup of a part: material, options, supports and loads, each with the face it points at now. `lost` lists those whose face could not be found again after the part changed. Example: {}.",
        get,
    );
    r.add(
        MODULE,
        "analysis.set_options",
        CommandKind::Write,
        "Set the material of the stress check (a name from analysis.materials; empty text goes back to the part's own) and options: `axis` (the beam axis, e.g. [1, 0, 0], when not the long axis; `auto_axis: true` goes back), `buckling_k` (1.0 pinned-pinned, 2.0 cantilever, 0.5 fixed-fixed, 0.7 fixed-pinned; `auto_k: true` goes back to the one that follows the case), `two_supports` (`simple`, the default and on the safe side, or `clamped`: both fixed supports clamped, M = F L / 8 for a central load), `min_wall` (mm), `notch_radius` (mm, the radius a sharp corner really has), `stations`, `method` (`auto`, the default: the beam check for a slender body and the finite element analysis for any other when the mesher is available; `beam`; `fem`), `mesh_size` (mm, the finite element mesh's global element size; 0 goes back to the rule), `contact` (how touching bodies are joined when all bodies are checked together: `bonded`, the default, `frictionless`, or `friction`: Coulomb friction along the faces), `contact_friction` (the friction coefficient, 0 to 2, 0.3 when not given: a place sticks while the force along the faces is at most this times the force pressing them, else it slips with that force; small sliding, the load in one step), `contact_gap` (mm, up to 50: a frictionless or friction contact also takes faces this far apart, which press only once the load has closed the gap; 0 goes back to touching faces only) and `contact_stabilise` (true: weak springs along the faces of a frictionless or friction contact hold a body that is held only through it; their force is reported). Kept in the document; undo takes it back. Example: {\"material\": \"Aluminium 6061-T6\", \"buckling_k\": 0.7, \"two_supports\": \"clamped\", \"method\": \"fem\", \"contact\": \"friction\", \"contact_friction\": 0.2, \"contact_gap\": 0.5}.",
        set_options,
    );
    r.add(
        MODULE,
        "analysis.set_body_material",
        CommandKind::Write,
        "Give one body of the part its own structural material for the stress check (a name from analysis.materials; empty text goes back to the check's material). Each body then uses its own Young's modulus, Poisson's ratio, density and strength, when checked alone and when all the bodies are checked together (the answer then gives the results per body). Kept in the document by the body's name; undo takes it back. Example: {\"body\": \"Solid2\", \"material\": \"Aluminium 6061-T6\"}.",
        set_body_material,
    );
    r.add(
        MODULE,
        "analysis.add_support",
        CommandKind::Write,
        "Hold a face of the part for the stress check: `fixed` (clamped, the default) or `pinned` (held, free to turn). The face is remembered by what it is like, so it is found again when the part changes. One support makes a cantilever, two a beam on two supports. Example: {\"face\": {\"near\": [0, 5, 2.5]}, \"kind\": \"fixed\"}.",
        add_support,
    );
    r.add(
        MODULE,
        "analysis.add_load",
        CommandKind::Write,
        "Add a load for the stress check: `force` (N, `vector` or `magnitude` with `direction`, on a `face` at its centroid or at a `point`), `pressure` (MPa pushing into a `face`), `moment` (N mm, as a force) or `gravity` (the part's weight; `direction`, default -Z, and `g`). Example: {\"kind\": \"force\", \"face\": {\"near\": [100, 5, 2.5]}, \"magnitude\": 100, \"direction\": [0, 0, -1]}.",
        add_load,
    );
    r.add(
        MODULE,
        "analysis.remove",
        CommandKind::Write,
        "Take a support or a load out of the stress-check setup by its id. Example: {\"id\": \"L1\"}.",
        remove,
    );
    r.add(
        MODULE,
        "analysis.clear",
        CommandKind::Write,
        "Clear the whole stress-check setup of a part (material, options, supports, loads). It can be undone. Example: {}.",
        clear,
    );
    r.mark_destructive("analysis.clear");
    r.add(
        MODULE,
        "analysis.check",
        CommandKind::Read,
        "Run the indicative stress check. `method` (else the setup's, else `auto`): `beam` is the quick check, `fem` a linear static finite element analysis (the body meshed into 10-node tetrahedra by the mesher, supports and loads on the faces, nodal von Mises stress, displacement, safety factor; refused with a plain message when the mesher is not available or the mesh would pass 100000 nodes), `auto` the beam check for a slender body and the finite element analysis for any other when the mesher is available. Every answer has `method`, `max_deflection` (mm and where) and, for `fem`, `fem` (mesh, quality, volume check, largest von Mises stress and displacement). The beam check: the part as a beam along its long axis (sections cut at stations, bending stress M c / I and axial stress F / A, deflection, Euler buckling), sharp inside corners with a rough stress concentration factor, and thin walls. Gives the safety factor (yield strength over stress) per station and region, the smallest and where, a `status` (ok, marginal below 2, weak below 1.2, fails below 1), warnings, a `report` and a `disclaimer`; `overlay: true` adds the mesh with a safety factor at every corner for a colour map. `body` chooses the body of a part with several (results per body: only the supports and loads on its faces count); without it the only body, or the first one with a support, is checked and a warning lists the others. `all_bodies: true` checks all the bodies together by finite elements instead: each meshed on its own and joined where they touch by the setup's `contact` (`bonded`: glued; `frictionless`: they slide and may come apart but do not go into each other; `friction`: as frictionless with Coulomb friction, each place sticking or slipping), every support and load counted; the answer has `contact` (per pair of touching bodies the area and the force through the joint; for friction also the sticking and slipping places, the friction force and its limit mu N, and `settled: false` with a warning when the sticking and slipping did not settle) and the body with the weakest place. Indicative, not a certification. Example: {\"overlay\": false, \"body\": \"Solid1\", \"method\": \"fem\"}.",
        run_check,
    );
    r.add(
        MODULE,
        "analysis.report",
        CommandKind::Session,
        "Run the stress check and write its report: a plain-text file (the disclaimer at the top and the bottom, document, date, material with all its constants, supports and loads, the method with the formulas and the numbers put in, the results along the beam, warnings, status) and a PNG picture (the part painted with its safety factor, the scale, the main numbers and the disclaimer). Both are indicative, not a certification. `path` inside the project folder (`name` writes name.txt and name.png); `body`, `all_bodies` and `method` as analysis.check (a finite element report gives the mesh, the von Mises stress and the deflection instead of the beam formulas). Example: {\"path\": \"bracket-report\"}.",
        report,
    );
    r.mark_writes_files("analysis.report");
    crate::inspect::register(r);
    crate::dynamics::register(r);
}
