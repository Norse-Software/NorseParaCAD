//! The quick indicative check (F17.2) on a part: its geometry from the rebuilt model, the setup
//! from the document, and the pure parts ([`crate::beam`], [`crate::section`], [`crate::notch`],
//! the wall thickness of `sf_sculpt::export`) put together into one answer.

use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_naming::{RefKind, RefSet, ShapeRef};
use sf_part::commands::{FaceFilter, PartShape, Pick, part_id, rebuilt, resolve_faces};

use crate::beam::{self, Action, BeamResult, Hold, Station};
use crate::geom::{V3, add, cross, dot, norm, scale, sub, unit};
use crate::materials::{self, Structural};
use crate::notch::{self, Corner};
use crate::section::{self, Frame};
use crate::setup::{BodyId, LoadKind, Method, Setup, SupportKind, TwoSupports, body_ids};
use crate::{DISCLAIMER, status_of};

/// Standard gravity, m/s^2.
pub const G: f64 = 9.81;

/// The most triangles the wall thickness is measured on (it costs the square of the count).
pub const MAX_WALL_TRIANGLES: usize = 6000;

/// The corner radius a sharp corner is taken to have, mm, unless the setup says.
pub const DEFAULT_NOTCH_RADIUS: f64 = 0.5;

/// Stations along the axis, unless the setup says.
pub const DEFAULT_STATIONS: u32 = 80;

/// The long axis is taken as X, Y or Z when it is within this many degrees of one.
pub const SNAP_DEG: f64 = 5.0;

/// A part is a slender beam when its length is more than this many times its section.
pub const SLENDER: f64 = 4.0;

pub fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn kernel(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new(
        "kernel_error",
        format!("The geometry kernel failed: {}", e.0),
    )
}

/// A JSON number, or null when it is not finite.
pub fn num(x: f64) -> Value {
    if x.is_finite() { json!(x) } else { Value::Null }
}

fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}

fn p3(p: V3) -> Value {
    json!([round(p[0], 4), round(p[1], 4), round(p[2], 4)])
}

/// The structural material of the check: the one the setup names, else the one standing for
/// the part's material.
pub fn material_of(
    s: &Session,
    doc: &str,
    setup: &Setup,
) -> Result<&'static Structural, CommandError> {
    if let Some(name) = &setup.material {
        return materials::by_name(name).ok_or_else(|| {
            CommandError::new(
                "unknown_material",
                format!("`{name}` is not in the table of structural materials."),
            )
            .with_hint(format!("Choose one of: {}.", materials::names().join(", ")))
        });
    }
    let (_, entry) = s.entry(Some(doc))?;
    let part = entry.doc.model.get("material").and_then(Value::as_str);
    match part.and_then(materials::for_part_material) {
        Some(m) => Ok(m),
        None => Err(CommandError::new(
            "no_material",
            match part {
                Some(p) if p != "Generic" => format!(
                    "The part is made of `{p}`, which has no structural data, so the check needs a material."
                ),
                _ => "The part has no material, so the check needs one.".to_owned(),
            },
        )
        .with_hint(format!(
            "Choose one with analysis.set_options {{\"material\": \"Steel S235\"}}. Materials: {}.",
            materials::names().join(", ")
        ))),
    }
}

/// The structural material of one body of the part: the one the setup gives the body
/// (`analysis.set_body_material`), else the check's (`material_of`).
pub fn material_for_body(
    s: &Session,
    doc: &str,
    setup: &Setup,
    body: &BodyId,
) -> Result<&'static Structural, CommandError> {
    let body_name = body.name.as_str();
    if let Some(name) = setup.own_material(body) {
        return materials::by_name(name).ok_or_else(|| {
            CommandError::new(
                "unknown_material",
                format!("The body `{body_name}` is given `{name}`, which is not in the table of structural materials."),
            )
            .with_hint(format!(
                "Give it another with analysis.set_body_material. Materials: {}.",
                materials::names().join(", ")
            ))
        });
    }
    material_of(s, doc, setup).map_err(|e| {
        let hint = format!(
            "{} Or give the body `{body_name}` a material of its own with analysis.set_body_material {{\"body\": \"{body_name}\", \"material\": \"Steel S235\"}}.",
            e.hint.clone().unwrap_or_default()
        );
        CommandError::new(&e.code, e.message.clone()).with_hint(hint.trim_start().to_owned())
    })
}

/// Take a face pick down to a stable reference and a point on the face.
pub fn capture(
    s: &mut Session,
    doc: &str,
    pick: &Pick<FaceFilter>,
) -> Result<(Value, V3), CommandError> {
    let (_, built) = rebuilt(s, Some(doc))?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(CommandError::new(
            "no_body",
            "The part has no body, so there is no face to point at.",
        )
        .with_hint("Make the part first."));
    };
    let chosen = resolve_faces(&part, std::slice::from_ref(pick))?;
    if chosen.len() != 1 {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} faces; one is needed.",
                chosen.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.faces."));
    }
    let face = part.face_pool[chosen[0]].clone();
    let mut set = RefSet::new();
    set.capture_from(&part.shape, RefKind::Face, std::slice::from_ref(&face))
        .map_err(kernel)?;
    let reference = set.to_json().into_iter().next().unwrap_or(Value::Null);
    let near = face.centre().map_err(kernel)?;
    Ok((reference, near))
}

/// Where a stored face reference points now: its number among the part's faces, or None when
/// it could not be found with confidence.
pub fn locate(part: &PartShape, reference: &Value) -> Option<usize> {
    let mut r = ShapeRef::from_json(reference);
    let face: Shape = r.resolve(&part.shape).ok()??;
    if !r.resolved {
        return None;
    }
    part.face_pool.iter().position(|c| c.same_as(&face))
}

/// Each support and load with the face it points at now (None: lost, or not on a face).
pub struct Resolved {
    pub supports: Vec<Option<usize>>,
    pub loads: Vec<Option<usize>>,
    /// The ids of those that lost their face.
    pub lost: Vec<String>,
}

pub fn resolve(part: Option<&PartShape>, setup: &Setup) -> Resolved {
    let find = |r: &Value| part.and_then(|p| locate(p, r));
    let supports: Vec<Option<usize>> = setup.supports.iter().map(|x| find(&x.face)).collect();
    let loads: Vec<Option<usize>> = setup
        .loads
        .iter()
        .map(|l| l.face.as_ref().and_then(find))
        .collect();
    let mut lost: Vec<String> = setup
        .supports
        .iter()
        .zip(&supports)
        .filter(|(_, f)| f.is_none())
        .map(|(x, _)| x.id.clone())
        .collect();
    lost.extend(
        setup
            .loads
            .iter()
            .zip(&loads)
            .filter(|(l, f)| l.face.is_some() && f.is_none())
            .map(|(l, _)| l.id.clone()),
    );
    Resolved {
        supports,
        loads,
        lost,
    }
}

/// The setup as an answer: every support and load with its face now.
pub fn setup_json(s: &mut Session, doc: &str, setup: &Setup) -> Value {
    let built = rebuilt(s, Some(doc)).ok().map(|(_, b)| b);
    let part = built
        .as_ref()
        .and_then(|b| PartShape::new(b).ok().flatten());
    let r = resolve(part.as_ref(), setup);
    // the bodies, and which supports and loads are on each
    let ids: Vec<BodyId> = built
        .as_ref()
        .map(|b| body_ids(&b.bodies.iter().filter(|x| x.valid()).collect::<Vec<_>>()))
        .unwrap_or_default();
    let names: Vec<String> = ids.iter().map(|b| b.name.clone()).collect();
    let on = |f: &Option<usize>| -> Option<String> {
        if names.len() == 1 {
            return f.map(|_| names[0].clone());
        }
        f.and_then(|i| part.as_ref()?.face_body(i).map(str::to_owned))
    };
    let bodies: Vec<Value> = names
        .iter()
        .map(|n| {
            let sup: Vec<&str> = setup
                .supports
                .iter()
                .zip(&r.supports)
                .filter(|(_, f)| on(f).as_deref() == Some(n.as_str()))
                .map(|(x, _)| x.id.as_str())
                .collect();
            let lds: Vec<&str> = setup
                .loads
                .iter()
                .zip(&r.loads)
                .filter(|(_, f)| on(f).as_deref() == Some(n.as_str()))
                .map(|(x, _)| x.id.as_str())
                .collect();
            json!({"name": n, "supports": sup, "loads": lds})
        })
        .collect();
    // the material of each body: its own, else the check's
    let body_materials_used: Vec<Value> = ids
        .iter()
        .map(|b| {
            let material = material_for_body(s, doc, setup, b).ok().map(|m| m.name);
            json!({"name": b.name, "material_used": material, "own_material": setup.own_material(b)})
        })
        .collect();
    // body materials given to a body the part no longer has (by name, or by the feature that
    // made the body)
    let mut unknown: Vec<String> = setup
        .body_materials
        .keys()
        .filter(|b| !names.contains(b))
        .cloned()
        .collect();
    unknown.extend(
        setup
            .body_materials_by_origin
            .keys()
            .filter(|k| !ids.iter().any(|b| b.key.as_ref() == Some(*k)))
            .map(|k| format!("body made by feature {}", k.split(':').next().unwrap_or(k))),
    );
    let supports: Vec<Value> = setup
        .supports
        .iter()
        .zip(&r.supports)
        .map(|(x, f)| {
            json!({"id": x.id, "kind": x.kind, "face": f, "resolved": f.is_some(),
                   "near": p3(x.near), "text": describe_support(x)})
        })
        .collect();
    let loads: Vec<Value> = setup
        .loads
        .iter()
        .zip(&r.loads)
        .map(|(l, f)| {
            let mut v = json!({"id": l.id, "kind": l.kind, "text": describe_load(l)});
            if l.face.is_some() {
                v["face"] = json!(f);
                v["resolved"] = json!(f.is_some());
            }
            if let Some(p) = l.point {
                v["point"] = p3(p);
            }
            if let Some(x) = l.vector {
                v["vector"] = json!(x);
            }
            if let Some(x) = l.pressure {
                v["pressure_mpa"] = json!(x);
            }
            if let Some(x) = l.g {
                v["g"] = json!(x);
            }
            v
        })
        .collect();
    let material = material_of(s, doc, setup).ok().map(|m| m.name);
    json!({
        "doc": doc,
        "material": setup.material,
        "material_used": material,
        "body_materials": setup.materials_by_name(&ids),
        "body_materials_used": body_materials_used,
        "body_materials_unknown": unknown,
        "options": serde_json::to_value(&setup.options).unwrap_or(Value::Null),
        "supports": supports,
        "loads": loads,
        "lost": r.lost,
        "bodies": bodies,
        "disclaimer": DISCLAIMER,
    })
}

fn describe_support(x: &crate::setup::Support) -> String {
    let k = match x.kind {
        SupportKind::Fixed => "Fixed",
        SupportKind::Pinned => "Pinned",
    };
    format!("{} {k} face", x.id)
}

fn vec_text(v: [f64; 3]) -> String {
    format!(
        "({}, {}, {})",
        round(v[0], 3),
        round(v[1], 3),
        round(v[2], 3)
    )
}

fn describe_load(l: &crate::setup::Load) -> String {
    let on = if l.face.is_some() {
        "on face"
    } else {
        "at point"
    };
    match l.kind {
        LoadKind::Force => format!(
            "{} Force {} N {on}",
            l.id,
            vec_text(l.vector.unwrap_or_default())
        ),
        LoadKind::Moment => format!(
            "{} Moment {} N mm {on}",
            l.id,
            vec_text(l.vector.unwrap_or_default())
        ),
        LoadKind::Pressure => format!(
            "{} Pressure {} MPa on face",
            l.id,
            l.pressure.unwrap_or_default()
        ),
        LoadKind::Gravity => format!(
            "{} Gravity {} m/s2 towards {}",
            l.id,
            l.g.unwrap_or(G),
            vec_text(l.vector.unwrap_or([0.0, 0.0, -1.0]))
        ),
    }
}

/// One face: its area, area-weighted centroid and the sum of its area vectors
/// (outward).
pub struct FaceGeo {
    pub area: f64,
    pub centroid: V3,
    pub area_vector: V3,
}

pub fn face_geo(tris: &[[V3; 3]]) -> FaceGeo {
    let (mut area, mut c, mut av) = (0.0, [0.0; 3], [0.0; 3]);
    for t in tris {
        let n = scale(cross(sub(t[1], t[0]), sub(t[2], t[0])), 0.5);
        let a = norm(n);
        area += a;
        av = add(av, n);
        let m = scale(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
        c = add(c, scale(m, a));
    }
    let centroid = if area > 0.0 { scale(c, 1.0 / area) } else { c };
    FaceGeo {
        area,
        centroid,
        area_vector: av,
    }
}

/// What the check is told beyond the setup.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub body: Option<String>,
    pub overlay: bool,
    /// The method for this run, over the setup's (`method` of `analysis.check`).
    pub method: Option<Method>,
    /// Check all the bodies of the part together (finite elements, joined where they touch by
    /// the setup's `contact`), not one body.
    pub all_bodies: bool,
    /// The setup's loads are not needed (the natural frequencies, `analysis.frequency`, use
    /// only the supports).
    pub without_loads: bool,
}

/// The body that is checked.
pub struct CheckedBody {
    pub name: String,
    pub shape: Shape,
}

/// What the beam check and the finite element analysis both start from: the setup, the
/// material, the body chosen and the supports and loads on it, and the body's surface as the
/// kernel tessellates it (one entry per face, in the order of the body's faces).
pub struct Common {
    pub id: String,
    pub setup: Setup,
    /// The material of the body checked (the first body when all are checked together; each of
    /// the others has its own in `extra`).
    pub mat: &'static Structural,
    pub res: Resolved,
    /// The names of the part's bodies.
    pub names: Vec<String>,
    pub body: CheckedBody,
    /// The supports and loads (indices into the setup's lists) that act on this body.
    pub used_supports: Vec<usize>,
    pub used_loads: Vec<usize>,
    pub warnings: Vec<String>,
    /// The part-wide number of the body's first face.
    pub face_start: usize,
    pub mesh: sf_kernel::mesh::Mesh,
    /// Every triangle of the body.
    pub tris: Vec<[V3; 3]>,
    /// Per face of the body: area, centroid, area vector.
    pub faces: Vec<FaceGeo>,
    /// The other bodies, when all the bodies are checked together (`Ask::all_bodies`); empty
    /// when one body is checked.
    pub extra: Vec<BodyData>,
    /// Where the finite element analysis leaves its mesh, when the session asks for it
    /// (`fem::KeepMesh`, for tests that measure the mesh themselves).
    pub keep_mesh: Option<crate::fem::KeptMesh>,
}

/// A body checked together with the first one (`Common::extra`): its name and shape, its
/// surface as the kernel tessellates it, the part-wide number of its first face and per face
/// area, centroid and area vector.
pub struct BodyData {
    pub name: String,
    /// Its structural material (`material_for_body`).
    pub mat: &'static Structural,
    pub shape: Shape,
    pub face_start: usize,
    pub mesh: sf_kernel::mesh::Mesh,
    pub tris: Vec<[V3; 3]>,
    pub faces: Vec<FaceGeo>,
}

impl BodyData {
    fn of(
        body: &sf_part::Body,
        face_start: usize,
        mat: &'static Structural,
    ) -> Result<BodyData, CommandError> {
        let mesh = sf_kernel::mesh::mesh_data(&body.shape, None).map_err(kernel)?;
        let mut tris: Vec<[V3; 3]> = Vec::new();
        let mut faces: Vec<FaceGeo> = Vec::new();
        for f in &mesh.faces {
            let t: Vec<[V3; 3]> = f
                .as_ref()
                .map(|m| m.triangles().collect())
                .unwrap_or_default();
            tris.extend(t.iter().copied());
            faces.push(face_geo(&t));
        }
        Ok(BodyData {
            name: body.name.clone(),
            mat,
            shape: body.shape.clone(),
            face_start,
            mesh,
            tris,
            faces,
        })
    }
}

impl Common {
    /// Whether all the bodies are checked together.
    pub fn together(&self) -> bool {
        !self.extra.is_empty()
    }
}

/// The face of the body that a part-wide face number is, or a message that it belongs to
/// another body.
pub fn face_in<'f>(
    faces: &'f [FaceGeo],
    face_start: usize,
    body: &str,
    part_index: usize,
    what: &str,
) -> Result<&'f FaceGeo, CommandError> {
    part_index
        .checked_sub(face_start)
        .and_then(|k| faces.get(k))
        .filter(|g| g.area > 0.0)
        .ok_or_else(|| {
            invalid(format!(
                "{what} is on a face of another body than `{body}`, which is the one checked."
            ))
            .with_hint(
                "Check one body at a time: give `body`, or put the supports and loads on one body.",
            )
        })
}

/// The safety factor at a point of the body: the station results on either side of its place
/// along the axis, blended linearly, give the stress at its place across the axis.
pub fn safety_at(beam: &BeamResult, frame: &Frame, strength: f64, p: V3) -> f64 {
    let st = &beam.stations;
    if st.is_empty() {
        return f64::INFINITY;
    }
    let s = frame.along(p);
    let uv = frame.across(p);
    let i = st.partition_point(|r| r.s < s);
    let sigma = if i == 0 {
        st[0].stress_at(uv)
    } else if i >= st.len() {
        st[st.len() - 1].stress_at(uv)
    } else {
        let (a, b) = (&st[i - 1], &st[i]);
        let f = if b.s > a.s {
            (s - a.s) / (b.s - a.s)
        } else {
            0.0
        };
        a.stress_at(uv) * (1.0 - f) + b.stress_at(uv) * f
    };
    if sigma.abs() > 0.0 {
        strength / sigma.abs()
    } else {
        f64::INFINITY
    }
}

/// Run the check and give the answer, by the method asked for (else the setup's, else `auto`).
pub fn run(
    s: &mut Session,
    doc: Option<&str>,
    ask: &Ask,
    job: &sf_core::progress::Job,
) -> Result<Value, CommandError> {
    job.check()?;
    job.report("Preparing the body", None, 0.0);
    let c = prepare(s, doc, ask)?;
    job.check()?;
    job.report("Beam check", None, 0.01);
    let method = ask
        .method
        .or(c.setup.options.method)
        .unwrap_or(Method::Auto);
    if c.together() {
        // only the finite element analysis can join bodies; no beam to fall back to
        if method == Method::Beam {
            return Err(CommandError::new(
                "beam_one_body",
                "The beam check works on one body at a time; checking all the bodies together needs the finite element analysis.",
            )
            .with_hint("Use method `fem` (or `auto`) with all_bodies, or check one body with `body`."));
        }
        let mesher = crate::fem::load_mesher(s).map_err(crate::fem::mesher_error)?;
        let cap = crate::fem::node_cap(s, &c.setup.options);
        let choice = *s.ext::<crate::fem::SolverChoice>();
        return crate::fem::answer(&c, ask, &mesher, method, None, cap, choice, job);
    }
    match method {
        Method::Beam => beam_answer(&c, ask, method),
        Method::Fem => {
            let mesher = crate::fem::load_mesher(s).map_err(crate::fem::mesher_error)?;
            let cap = crate::fem::node_cap(s, &c.setup.options);
            let choice = *s.ext::<crate::fem::SolverChoice>();
            crate::fem::answer(&c, ask, &mesher, method, None, cap, choice, job)
        }
        Method::Auto => {
            let beam = beam_answer(&c, ask, method);
            if let Ok(v) = &beam
                && v["beam"]["slender"] == json!(true)
            {
                return beam;
            }
            let mesher = match crate::fem::load_mesher(s) {
                Ok(m) => m,
                Err(e) => {
                    let mut v = beam?;
                    let why = format!(
                        "A finite element analysis would suit this body better than a beam, but it could not be made: {}.",
                        crate::fem::mesher_error(e).message
                    );
                    push_warning(&mut v, why);
                    no_reliable_value(&mut v);
                    return Ok(v);
                }
            };
            let cap = crate::fem::node_cap(s, &c.setup.options);
            let choice = *s.ext::<crate::fem::SolverChoice>();
            match crate::fem::answer(
                &c,
                ask,
                &mesher,
                method,
                beam.as_ref().ok(),
                cap,
                choice,
                job,
            ) {
                Ok(v) => Ok(v),
                // a cancel is an answer of its own, not a reason to fall back to the beam
                Err(e) if e.code == sf_core::progress::CANCELLED => Err(e),
                Err(e) => match beam {
                    Ok(mut v) => {
                        let hint = e.hint.as_deref().map_or(String::new(), |h| format!(" {h}"));
                        push_warning(
                            &mut v,
                            format!(
                                "The finite element analysis could not be made ({}{hint}); the beam check is shown.",
                                e.message
                            ),
                        );
                        no_reliable_value(&mut v);
                        Ok(v)
                    }
                    Err(_) => Err(e),
                },
            }
        }
    }
}

/// Turn a beam answer for a body that is not slender into one without a value (the finite
/// element analysis, which would suit it, could not be made): `reliable: false`, the status
/// `no_reliable_value`, no safety factor, weakest place, deflection or colour map, and the words
/// that say so first in the report. The beam data stay under `beam` for those who want to see
/// them. An answer of a slender body is left as it is.
pub fn no_reliable_value(v: &mut Value) {
    if v["reliable"] != json!(false) || v["method"] != json!("beam") {
        return;
    }
    let Some(o) = v.as_object_mut() else {
        return;
    };
    o.insert("status".into(), json!(crate::NO_RELIABLE_STATUS));
    o.insert("message".into(), json!(crate::NO_RELIABLE_VALUE));
    o.insert("min_safety".into(), Value::Null);
    o.insert("weakest".into(), json!({"kind": "none", "location": null}));
    o.insert(
        "max_deflection".into(),
        json!({"mm": null, "location": null}),
    );
    o.remove("overlay");
    if let Some(r) = o.get_mut("regions").and_then(Value::as_array_mut) {
        r.retain(|x| x["kind"] == "thin_wall");
    }
    if let Some(r) = o.get_mut("report").and_then(Value::as_array_mut) {
        // the numbers of the beam are not an answer here
        r.retain(|l| {
            !l.as_str().is_some_and(|l| {
                l.starts_with("Largest stress") || l.starts_with("Largest deflection")
            })
        });
        r.insert(1.min(r.len()), json!(crate::NO_RELIABLE_VALUE));
    }
}

/// Add a warning to an answer (its list and its report).
pub fn push_warning(v: &mut Value, w: String) {
    if let Some(a) = v["warnings"].as_array_mut() {
        a.push(json!(w));
    }
    if let Some(a) = v["report"].as_array_mut() {
        a.push(json!(w));
    }
}

/// Everything both methods start from: the setup, the material, the body, its supports and
/// loads, and its surface.
pub fn prepare(s: &mut Session, doc: Option<&str>, ask: &Ask) -> Result<Common, CommandError> {
    let id = part_id(s, doc)?;
    let setup = {
        let (_, entry) = s.entry(Some(&id))?;
        Setup::read(&entry.doc)?
    };
    // without materials per body the check's material is needed first (as it always was)
    if setup.body_materials.is_empty() && setup.body_materials_by_origin.is_empty() {
        material_of(s, &id, &setup)?;
    }
    let (_, built) = rebuilt(s, Some(&id))?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(
            CommandError::new("no_body", "The part has no body to check.")
                .with_hint("Make the part first."),
        );
    };
    let res = resolve(Some(&part), &setup);
    if !res.lost.is_empty() {
        let what: Vec<String> = res
            .lost
            .iter()
            .map(|i| {
                if i.starts_with('S') {
                    format!("support {i}")
                } else {
                    format!("load {i}")
                }
            })
            .collect();
        return Err(CommandError::new(
            "lost_face",
            format!(
                "The model changed and {} lost {} face: it could not be found again.",
                what.join(" and "),
                if what.len() == 1 { "its" } else { "their" }
            ),
        )
        .with_hint(
            "Remove it with analysis.remove and add it again on the face you mean (analysis.add_support, analysis.add_load). analysis.setup lists what is lost.",
        ));
    }
    if setup.supports.is_empty() {
        return Err(CommandError::new(
            "no_support",
            "The part is not held anywhere: add a support first.",
        )
        .with_hint("analysis.add_support with the face that is clamped or rests on something."));
    }
    if setup.loads.is_empty() && !ask.without_loads {
        return Err(
            CommandError::new("no_load", "There is no load to check against.")
                .with_hint("analysis.add_load: a force, a pressure, a moment or gravity."),
        );
    }
    // the body: the one asked for; else the only one, or the first one that has a support (and
    // a warning that lists them all)
    let mut warnings: Vec<String> = Vec::new();
    let ranges = part.body_ranges();
    let bodies: Vec<&sf_part::Body> = built.bodies.iter().filter(|b| b.valid()).collect();
    let ids = body_ids(&bodies);
    let names: Vec<String> = bodies.iter().map(|b| b.name.clone()).collect();
    let body_of_face = |f: usize| -> Option<usize> {
        match &ranges {
            Some(r) => r.iter().position(|(faces, _)| faces.contains(&f)),
            None => Some(0),
        }
    };
    let boxes: Vec<Option<sf_kernel::BBox>> = if bodies.len() > 1 {
        bodies
            .iter()
            .map(|b| b.shape.bounding_box().ok().flatten())
            .collect()
    } else {
        Vec::new()
    };
    let body_of_point = |p: V3| -> usize { nearest_box(&boxes, p).unwrap_or(0) };
    let support_body: Vec<Option<usize>> = res
        .supports
        .iter()
        .map(|f| f.and_then(body_of_face))
        .collect();
    let together = ask.all_bodies && bodies.len() > 1;
    if ask.all_bodies && ask.body.is_some() {
        return Err(invalid(
            "Give `body` to check one body, or `all_bodies: true` to check them all together, not both.",
        ));
    }
    let body_index = match &ask.body {
        None if together => 0,
        Some(name) => names.iter().position(|b| b == name).ok_or_else(|| {
            CommandError::new(
                "unknown_body",
                format!("The part has no body called `{name}`."),
            )
            .with_hint(format!("Bodies: {}.", names.join(", ")))
        })?,
        None if bodies.len() <= 1 => 0,
        None => {
            let k = support_body.iter().flatten().min().copied().unwrap_or(0);
            warnings.push(format!(
                "The part has {} bodies ({}); `{}` was checked (the first one with a support). Give `body` to check another.",
                names.len(),
                names.join(", "),
                names.get(k).map_or("", String::as_str)
            ));
            k
        }
    };
    let Some(body) = bodies.get(body_index) else {
        return Err(
            CommandError::new("no_body", "The part has no body to check.")
                .with_hint("Make the part first."),
        );
    };
    // the supports and loads of this body: on its faces, or (a load at a point) nearest to it;
    // gravity pulls on every body
    let used_supports: Vec<usize> = (0..setup.supports.len())
        .filter(|k| {
            if together {
                support_body[*k].is_some()
            } else {
                support_body[*k] == Some(body_index)
            }
        })
        .collect();
    let used_loads: Vec<usize> = (0..setup.loads.len())
        .filter(|k| {
            let l = &setup.loads[*k];
            match (res.loads[*k], l.point) {
                _ if l.kind == LoadKind::Gravity => true,
                (Some(f), _) if together => body_of_face(f).is_some(),
                (Some(f), _) => body_of_face(f) == Some(body_index),
                (None, Some(_)) if together => true,
                (None, Some(p)) => bodies.len() <= 1 || body_of_point(p) == body_index,
                _ => true,
            }
        })
        .collect();
    let elsewhere = |ids: Vec<&str>| -> String {
        if ids.is_empty() {
            String::new()
        } else {
            format!(" ({} on other bodies)", ids.join(", "))
        }
    };
    if used_supports.is_empty() {
        let other: Vec<&str> = setup.supports.iter().map(|x| x.id.as_str()).collect();
        return Err(CommandError::new(
            "no_support",
            format!(
                "The body `{}` is not held anywhere{}: add a support on it first.",
                body.name,
                elsewhere(other)
            ),
        )
        .with_hint(format!(
            "analysis.add_support with a face of `{}`, or check another body (`body`: {}).",
            body.name,
            names.join(", ")
        )));
    }
    if used_loads.is_empty() && !ask.without_loads {
        let other: Vec<&str> = setup.loads.iter().map(|x| x.id.as_str()).collect();
        return Err(CommandError::new(
            "no_load",
            format!(
                "There is no load on the body `{}` to check against{}.",
                body.name,
                elsewhere(other)
            ),
        )
        .with_hint(format!(
            "analysis.add_load on a face of `{}`, or check another body (`body`: {}).",
            body.name,
            names.join(", ")
        )));
    }
    let start_of = |k: usize| {
        ranges
            .as_ref()
            .and_then(|r| r.get(k))
            .map_or(0, |(f, _)| f.start)
    };
    let face_start = start_of(body_index);
    // each body's material: its own, else the check's (with one body, the check's)
    let mat_of = |k: usize| {
        if bodies.len() > 1 || setup.own_material(&ids[k]).is_some() {
            material_for_body(s, &id, &setup, &ids[k])
        } else {
            material_of(s, &id, &setup)
        }
    };
    let mat = mat_of(body_index)?;
    let BodyData {
        mesh, tris, faces, ..
    } = BodyData::of(body, face_start, mat)?;
    let extra = if together {
        bodies
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != body_index)
            .map(|(k, b)| BodyData::of(b, start_of(k), mat_of(k)?))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok(Common {
        id,
        setup,
        mat,
        res,
        names,
        body: CheckedBody {
            name: body.name.clone(),
            shape: body.shape.clone(),
        },
        used_supports,
        used_loads,
        warnings,
        face_start,
        mesh,
        tris,
        faces,
        extra,
        keep_mesh: s.ext::<crate::fem::KeepMesh>().0.clone(),
    })
}

/// The beam check (F17.2, F17.3) of the body.
pub fn beam_answer(c: &Common, ask: &Ask, method: Method) -> Result<Value, CommandError> {
    let Common {
        id,
        setup,
        res,
        names,
        body,
        used_supports,
        used_loads,
        face_start,
        mesh,
        tris,
        faces,
        ..
    } = c;
    let mat = c.mat;
    let mut warnings = c.warnings.clone();
    let face_of = |part_index: usize, what: &str| -> Result<&FaceGeo, CommandError> {
        face_in(faces, *face_start, &body.name, part_index, what)
    };
    // the axis and the frame
    let (auto_axis, volume, centroid) = crate::geom::long_axis(tris)
        .ok_or_else(|| CommandError::new("no_volume", "The body has no volume to check."))?;
    let axis = match setup.options.axis {
        Some(a) => unit(a).ok_or_else(|| invalid("The axis of the setup has no length."))?,
        None => crate::geom::snap_axis(auto_axis, SNAP_DEG),
    };
    let (u, v) = crate::geom::frame_round(axis);
    let mut frame = Frame {
        origin: centroid,
        axis,
        u,
        v,
    };
    // supports and loads at their places
    let mut supports: Vec<beam::Support> = Vec::new();
    for (x, f) in used_supports
        .iter()
        .map(|k| (&setup.supports[*k], &res.supports[*k]))
    {
        let g = face_of(f.unwrap_or(usize::MAX), &format!("Support {}", x.id))?;
        supports.push(beam::Support {
            s: frame.along(g.centroid),
            at: g.centroid,
            hold: match x.kind {
                SupportKind::Fixed => Hold::Fixed,
                SupportKind::Pinned => Hold::Pinned,
            },
        });
    }
    // the first support at the low end of the axis
    if setup.options.axis.is_none() {
        let lo = tris
            .iter()
            .flatten()
            .map(|p| frame.along(*p))
            .fold(f64::INFINITY, f64::min);
        let hi = tris
            .iter()
            .flatten()
            .map(|p| frame.along(*p))
            .fold(f64::NEG_INFINITY, f64::max);
        if supports[0].s > 0.5 * (lo + hi) {
            let (u2, v2) = crate::geom::frame_round(scale(axis, -1.0));
            frame = Frame {
                origin: centroid,
                axis: scale(axis, -1.0),
                u: u2,
                v: v2,
            };
            for sp in &mut supports {
                sp.s = frame.along(sp.at);
            }
        }
    }
    let mut actions: Vec<Action> = Vec::new();
    let mut gravity: Vec<V3> = Vec::new();
    for (l, f) in used_loads
        .iter()
        .map(|k| (&setup.loads[*k], &res.loads[*k]))
    {
        let place = |what: &str| -> Result<V3, CommandError> {
            match (f, l.point) {
                (Some(i), _) => Ok(face_of(*i, what)?.centroid),
                (None, Some(p)) => Ok(p),
                _ => Err(invalid(format!("{what} has neither a face nor a point."))),
            }
        };
        let what = format!("Load {}", l.id);
        match l.kind {
            LoadKind::Force => {
                let at = place(&what)?;
                actions.push(Action {
                    s: frame.along(at),
                    at,
                    force: l.vector.unwrap_or_default(),
                    couple: [0.0; 3],
                });
            }
            LoadKind::Moment => {
                let at = place(&what)?;
                actions.push(Action {
                    s: frame.along(at),
                    at,
                    force: [0.0; 3],
                    couple: l.vector.unwrap_or_default(),
                });
            }
            LoadKind::Pressure => {
                let g = face_of(f.unwrap_or(usize::MAX), &what)?;
                let p = l.pressure.unwrap_or_default();
                actions.push(Action {
                    s: frame.along(g.centroid),
                    at: g.centroid,
                    // pushing into the face: against its outward area vector
                    force: scale(g.area_vector, -p),
                    couple: [0.0; 3],
                });
            }
            LoadKind::Gravity => {
                let dir = unit(l.vector.unwrap_or([0.0, 0.0, -1.0])).unwrap_or([0.0, 0.0, -1.0]);
                gravity.push(scale(dir, l.g.unwrap_or(G)));
            }
        }
    }
    // the stations
    let alongs: Vec<f64> = tris.iter().flatten().map(|p| frame.along(*p)).collect();
    let smin = alongs.iter().copied().fold(f64::INFINITY, f64::min);
    let smax = alongs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let length = smax - smin;
    if length.is_nan() || length <= 0.0 {
        return Err(CommandError::new(
            "no_volume",
            "The body has no length along its axis.",
        ));
    }
    let inset = 1e-6 * length;
    let clamp = |x: f64| x.clamp(smin + inset, smax - inset);
    let n = setup
        .options
        .stations
        .unwrap_or(DEFAULT_STATIONS)
        .clamp(4, 2000) as usize;
    let mut places: Vec<f64> = (0..=n)
        .map(|i| clamp(smin + length * i as f64 / n as f64))
        .collect();
    places.extend(supports.iter().map(|x| clamp(x.s)));
    places.extend(actions.iter().map(|x| clamp(x.s)));
    places.sort_by(f64::total_cmp);
    places.dedup_by(|a, b| (*a - *b).abs() < 1e-9 * length);
    let mut stations: Vec<Station> = Vec::new();
    for s in places {
        if let Some(sec) = section::properties(&section::slice(tris, &frame, s)) {
            stations.push(Station { s, section: sec });
        }
    }
    let trimmed = trim_slivers(&mut stations);
    if trimmed > 0.02 * length {
        warnings.push(format!(
            "The ends of the body are cut at a slant by the sections ({trimmed:.1} mm of its length is left out): give the beam axis with analysis.set_options if the long axis is not the one meant."
        ));
    }
    if stations.len() < 2 {
        return Err(CommandError::new(
            "no_sections",
            "The body could not be cut into sections along its axis.",
        )
        .with_hint("The mesh of the body may be open; check the part with part.rebuild."));
    }
    // gravity: the weight of each slice between stations, at its middle
    let weight_per_mm3 = mat.density * 1e-6; // kg/mm^3
    for gv in &gravity {
        let mut cuts: Vec<f64> = vec![smin];
        for w in stations.windows(2) {
            cuts.push(0.5 * (w[0].s + w[1].s));
        }
        cuts.push(smax);
        for (k, st) in stations.iter().enumerate() {
            let ds = cuts[k + 1] - cuts[k];
            let c = frame.point(st.s, st.section.centroid);
            let mass = weight_per_mm3 * st.section.area * ds;
            actions.push(Action {
                s: st.s,
                at: c,
                force: scale(*gv, mass),
                couple: [0.0; 3],
            });
        }
    }
    let size = stations
        .iter()
        .map(|x| x.section.size())
        .fold(0.0, f64::max);
    let ratio = if size > 0.0 { length / size } else { 0.0 };
    let slender = ratio > SLENDER;
    if !slender {
        warnings.push(format!(
            "The body is not slender (length {:.1} mm is {:.1} times its section of {:.1} mm, beam theory wants more than {SLENDER}): the beam numbers are rough.",
            length, ratio, size
        ));
    }
    if used_supports.len() > 2 {
        warnings.push(
            "More than two supports: the two furthest apart along the part are used, the others are left out."
                .to_owned(),
        );
    }
    let input = beam::Input {
        frame,
        stations: &stations,
        loads: &actions,
        supports: &supports,
        e: mat.youngs_modulus,
        strength: mat.yield_strength,
        k_factor: setup.options.buckling_k,
    };
    let clamped = setup.options.two_supports == Some(TwoSupports::Clamped);
    let b = beam::solve_with(&input, clamped).map_err(|m| CommandError::new("cannot_check", m))?;
    match b.case {
        beam::Case::SimplySupported if clamped => warnings.push(
            "Clamped ends were asked for, but the two supports used are not both fixed: the beam is taken as simply supported."
                .to_owned(),
        ),
        beam::Case::SimplySupported
            if supports.iter().filter(|x| x.hold == Hold::Fixed).count() >= 2 =>
        {
            warnings.push(
                "Two clamped ends are taken as simple supports: the moment in the middle is over-estimated (on the safe side) and the moment at the ends is not checked. Choose clamped ends (two_supports) to check them as clamped."
                    .to_owned(),
            )
        }
        beam::Case::Cantilever if clamped => warnings.push(
            "Clamped ends need two supports; with one the part is a cantilever.".to_owned(),
        ),
        beam::Case::ClampedClamped => warnings.push(
            "Both ends are taken as perfectly clamped: a real clamp gives a little, which moves moment to the middle of the span."
                .to_owned(),
        ),
        _ => {}
    }
    let total_load: f64 = actions
        .iter()
        .map(|a| norm(a.force))
        .sum::<f64>()
        .max(1e-300);
    if b.torsion.abs() > 1e-6 * total_load * length {
        warnings.push(format!(
            "The loads twist the part about its axis ({:.1} N mm); twisting is not checked.",
            b.torsion
        ));
    }
    // sharp inside corners
    let diag = {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in tris.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        norm(sub(hi, lo))
    };
    let welded = notch::weld(tris, 1e-7 * diag.max(1.0));
    let radius = setup.options.notch_radius.unwrap_or(DEFAULT_NOTCH_RADIUS);
    let corners = notch::sharp_inside_corners(&welded);
    let spacing = length / n as f64;
    let mut notches: Vec<(Corner, f64, f64, f64, f64)> = Vec::new(); // corner, depth, kt, nominal, safety
    for c in corners {
        let sc = frame.along(c.at);
        let h = (0.5 * size).max(2.0 * spacing);
        let near: Vec<&beam::StationResult> = b
            .stations
            .iter()
            .filter(|r| (r.s - sc).abs() <= h)
            .collect();
        let nominal = near.iter().map(|r| r.sigma).fold(0.0, f64::max);
        let side = |target: f64| {
            stations
                .iter()
                .min_by(|a, b| (a.s - target).abs().total_cmp(&(b.s - target).abs()))
                .map(|x| x.section.bounds)
        };
        let depth = match (side(sc - h), side(sc + h)) {
            (Some(a), Some(z)) => (0..4).map(|k| (a[k] - z[k]).abs()).fold(0.0, f64::max),
            _ => 0.0,
        };
        let depth = if depth < 1e-6 { radius } else { depth };
        let k = notch::kt(depth, radius);
        let sigma = k * nominal;
        let safety = if sigma > 0.0 {
            mat.yield_strength / sigma
        } else {
            f64::INFINITY
        };
        notches.push((c, depth, k, nominal, safety));
    }
    // thin walls
    let min_wall = setup.options.min_wall.unwrap_or(if mat.anisotropic {
        sf_sculpt::export::DEFAULT_MIN_WALL
    } else {
        1.0
    });
    let mut thin: Option<Value> = None;
    if welded.triangles.len() <= MAX_WALL_TRIANGLES {
        let m = sf_sculpt::export::Mesh::new(welded.points.clone(), welded.triangles.clone());
        let rep = sf_sculpt::export::wall_thickness(&m, min_wall);
        if !rep.thin.is_empty() {
            let (mut best, mut best_t) = (rep.thin[0] as usize, f64::INFINITY);
            let mut area = 0.0;
            for &t in &rep.thin {
                let t = t as usize;
                if let Some(x) = rep.per_triangle[t]
                    && x < best_t
                {
                    best_t = x;
                    best = t;
                }
                let [a, b2, c] = m.corners(t);
                area += 0.5 * norm(cross(sub(b2, a), sub(c, a)));
            }
            let [a, b2, c] = m.corners(best);
            thin = Some(json!({
                "kind": "thin_wall",
                "thinnest_mm": num(round(best_t, 4)),
                "limit_mm": min_wall,
                "triangles": rep.thin.len(),
                "area_mm2": round(area, 3),
                "location": p3(scale(add(add(a, b2), c), 1.0 / 3.0)),
                "note": format!("Walls thinner than {min_wall} mm: they bend and dent easily and may not make well. No safety factor is worked out for them."),
            }));
        }
    } else {
        warnings.push(format!(
            "The body has {} triangles, more than {MAX_WALL_TRIANGLES}: the wall thickness was not measured.",
            welded.triangles.len()
        ));
    }
    // the regions and the result
    let strength = mat.yield_strength;
    let weakest = &b.stations[b.weakest];
    let mut regions: Vec<Value> = Vec::new();
    let mut counted: Vec<(f64, V3, String)> = Vec::new();
    regions.push(json!({
        "kind": "beam",
        "safety": num(weakest.safety),
        "sigma_mpa": num(weakest.sigma),
        "location": p3(weakest.worst),
        "s": round(weakest.s, 4),
        "note": "The largest normal stress of bending and tension or compression along the beam.",
    }));
    counted.push((weakest.safety, weakest.worst, "beam".into()));
    if let Some(bk) = &b.buckling {
        let at = b
            .stations
            .iter()
            .max_by(|x, y| (-x.axial).total_cmp(&-y.axial))
            .map_or(weakest.centroid, |r| r.centroid);
        regions.push(json!({
            "kind": "buckling",
            "safety": num(bk.safety),
            "location": p3(at),
            "note": format!("Euler buckling with K = {} over {:.2} mm.", bk.k, bk.length),
        }));
        counted.push((bk.safety, at, "buckling".into()));
    }
    for (c, depth, k, nominal, safety) in &notches {
        regions.push(json!({
            "kind": "notch",
            "safety": num(*safety),
            "kt": round(*k, 3),
            "depth_mm": round(*depth, 4),
            "radius_mm": radius,
            "nominal_mpa": num(*nominal),
            "sigma_mpa": num(k * nominal),
            "location": p3(c.at),
            "length_mm": round(c.length, 3),
            "counts": mat.brittle,
            "rough": true,
            "note": if mat.brittle {
                "Sharp inside corner: a rough stress concentration factor (Kt) on the beam stress near it. Round it off."
            } else {
                "Sharp inside corner: a rough stress concentration factor (Kt) on the beam stress near it. A ductile metal yields locally under a steady load, so this counts for fatigue, not in the status. Round it off."
            },
        }));
        if mat.brittle {
            counted.push((*safety, c.at, "notch".into()));
        }
    }
    if let Some(t) = &thin {
        regions.push(t.clone());
    }
    let (min_safety, min_at, min_kind) = counted
        .iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .cloned()
        .unwrap_or((f64::INFINITY, centroid, "beam".into()));
    let status = status_of(min_safety);
    let station_json: Vec<Value> = b
        .stations
        .iter()
        .zip(&b.deflection)
        .map(|(r, d)| {
            json!({
                "s": round(r.s, 5),
                "at": p3(r.centroid),
                "area_mm2": round(r.area, 5),
                "i_min_mm4": round(r.i_min, 4),
                "axial_n": round(r.axial, 5),
                "moment_nmm": round(norm(r.moment), 4),
                "sigma_axial_mpa": round(r.sigma_axial, 5),
                "sigma_bending_mpa": round(r.sigma_bending, 5),
                "sigma_mpa": round(r.sigma, 5),
                "safety": num(r.safety),
                "deflection_mm": round(norm(*d), 7),
                "i_bend_mm4": round(r.i_bend, 5),
                "c_bend_mm": round(r.c_bend, 6),
            })
        })
        .collect();
    let max_sigma = b.stations.iter().map(|r| r.sigma).fold(0.0, f64::max);
    let defl_at = b.stations[b.max_deflection_at].centroid;
    let mut report = vec![
        format!("Stress check of {} ({DISCLAIMER}).", body.name),
        format!(
            "Material: {} (E {} MPa, yield {} MPa).",
            mat.name, mat.youngs_modulus, mat.yield_strength
        ),
        format!(
            "Beam: {} along ({:.3}, {:.3}, {:.3}), length {:.2} mm, span {:.2} mm.",
            b.case.name().replace('_', " "),
            frame.axis[0],
            frame.axis[1],
            frame.axis[2],
            length,
            b.span
        ),
        format!(
            "Largest stress {:.2} MPa; smallest safety factor {}; status {status}.",
            max_sigma,
            if min_safety.is_finite() {
                format!("{min_safety:.2} ({min_kind})")
            } else {
                "none (no stress)".to_owned()
            }
        ),
        format!("Largest deflection {} mm.", crate::sig(b.max_deflection, 3)),
    ];
    if let Some(bk) = &b.buckling {
        report.push(format!(
            "Buckling load {:.1} N against {:.1} N in compression (safety {:.2}).",
            bk.p_cr, bk.compression, bk.safety
        ));
    }
    report.extend(warnings.iter().cloned());
    let mut out = json!({
        "doc": id,
        "disclaimer": DISCLAIMER,
        "method": "beam",
        "method_asked": method.name(),
        "reliable": slender,
        "status": status,
        "max_deflection": {"mm": num(b.max_deflection), "location": p3(defl_at)},
        "min_safety": num(min_safety),
        "weakest": {"kind": min_kind, "location": p3(min_at)},
        "material": crate::commands::material_json(mat),
        "body": body.name,
        "bodies": names,
        "supports_used": used_supports.iter().map(|k| setup.supports[*k].id.clone()).collect::<Vec<_>>(),
        "loads_used": used_loads.iter().map(|k| setup.loads[*k].id.clone()).collect::<Vec<_>>(),
        "options": {
            "axis": match setup.options.axis { Some(a) => json!(a), None => json!("auto") },
            "buckling_k": setup.options.buckling_k,
            "two_supports": if clamped { "clamped" } else { "simple" },
            "stations": n,
            "method": setup.options.method.map_or("auto", Method::name),
            "mesh_size": setup.options.mesh_size,
        },
        "volume_mm3": round(volume, 4),
        "beam": {
            "case": b.case.name(),
            "axis": [frame.axis[0], frame.axis[1], frame.axis[2]],
            "origin": p3(frame.origin),
            "length_mm": round(length, 6),
            "span_mm": round(b.span, 6),
            "section_mm": round(size, 6),
            "ratio": round(ratio, 4),
            "slender": slender,
            "max_sigma_mpa": num(max_sigma),
            "max_deflection_mm": num(b.max_deflection),
            "max_deflection_at": p3(defl_at),
            "stations": station_json,
            "weakest_station": b.weakest,
            "end_couples_nmm": b.end_couples.map(|c| json!([p3(c[0]), p3(c[1])])),
            "buckling": b.buckling.as_ref().map(|bk| json!({
                "k": bk.k, "length_mm": bk.length, "i_min_mm4": bk.i_min,
                "p_cr_n": num(bk.p_cr), "compression_n": num(bk.compression), "safety": num(bk.safety),
            })),
        },
        "regions": regions,
        "warnings": warnings,
        "report": report,
    });
    if ask.overlay {
        let mut positions: Vec<Value> = Vec::new();
        let mut triangles: Vec<Value> = Vec::new();
        let mut safety: Vec<Value> = Vec::new();
        let notch_reach = 0.1 * size;
        for f in mesh.faces.iter().flatten() {
            let base = positions.len() as u32;
            for p in f.positions.chunks(3) {
                let p = [p[0], p[1], p[2]];
                let mut n = safety_at(&b, &frame, strength, p);
                if mat.brittle {
                    for (c, _, _, _, ns) in &notches {
                        if c.edges
                            .iter()
                            .any(|(a, z)| point_segment(p, *a, *z) <= notch_reach)
                        {
                            n = n.min(*ns);
                        }
                    }
                }
                positions.push(json!([p[0] as f32, p[1] as f32, p[2] as f32]));
                safety.push(num(if n.is_finite() { round(n, 4) } else { n }));
            }
            for t in f.indices.chunks(3) {
                triangles.push(json!([base + t[0], base + t[1], base + t[2]]));
            }
        }
        out["overlay"] = json!({"positions": positions, "triangles": triangles, "safety": safety});
    }
    Ok(out)
}

/// Drop the stations at either end whose section is a sliver (less than a fifth of the largest
/// section): a plane that cuts a slanted or pointed end. Returns the length taken off.
pub fn trim_slivers(stations: &mut Vec<Station>) -> f64 {
    let top = stations.iter().map(|x| x.section.area).fold(0.0, f64::max);
    let full = |x: &Station| x.section.area >= 0.2 * top;
    let (Some(first), Some(last)) = (
        stations.iter().position(full),
        stations.iter().rposition(full),
    ) else {
        return 0.0;
    };
    let span = stations.last().map_or(0.0, |l| l.s) - stations.first().map_or(0.0, |f| f.s);
    stations.truncate(last + 1);
    stations.drain(..first);
    let kept = stations.last().map_or(0.0, |l| l.s) - stations.first().map_or(0.0, |f| f.s);
    span - kept
}

/// The box (of those given) nearest to `p`, by the distance from the point to the box.
fn nearest_box(boxes: &[Option<sf_kernel::BBox>], p: V3) -> Option<usize> {
    let dist = |b: &sf_kernel::BBox| {
        (0..3)
            .map(|k| (b.min[k] - p[k]).max(p[k] - b.max[k]).max(0.0).powi(2))
            .sum::<f64>()
    };
    boxes
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.as_ref().map(|b| (i, dist(b))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn point_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 {
        (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    norm(sub(p, add(a, scale(ab, t))))
}
