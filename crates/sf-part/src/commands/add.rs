//! Making features: one command for each kind, with its own schema, so an agent
//! sees exactly which fields that kind takes and what each means.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::fields::*;
use super::model::{capture_edge, capture_face, capture_refs};
use super::state::{
    build_report, features, features_mut, next_id, part_id, rebuilt_first, rebuilt_now, unique_name,
};

const MODULE: &str = "part";

/// What every `feature.add_…` command takes: a few fields of its own, then the
/// feature's fields beside them.
///
/// Read by hand rather than with `#[serde(flatten)]`, because serde ignores a field
/// nobody knows when flattening, and a misspelt `distnce` must be an error, not
/// quietly the default.
pub struct AddInput<F> {
    pub(super) doc: Option<String>,
    pub(super) name: Option<String>,
    index: Option<usize>,
    pub(super) fields: F,
}

impl<'de, F: serde::de::DeserializeOwned> Deserialize<'de> for AddInput<F> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut rest = Map::<String, Value>::deserialize(d)?;
        let mut own = |key: &str| rest.remove(key).filter(|v| !v.is_null());
        let text = |v: Option<Value>, key: &str| match v {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(other) => Err(D::Error::custom(format!(
                "`{key}` must be text, found {other}"
            ))),
        };
        let doc = text(own("doc"), "doc")?;
        let name = text(own("name"), "name")?;
        let index = match own("index") {
            None => None,
            Some(v) => Some(
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| {
                        D::Error::custom(format!(
                            "`index` must be a whole number from 0, found {v}"
                        ))
                    })?,
            ),
        };
        let fields = serde_json::from_value(Value::Object(rest)).map_err(D::Error::custom)?;
        Ok(AddInput {
            doc,
            name,
            index,
            fields,
        })
    }
}

impl<F: JsonSchema> JsonSchema for AddInput<F> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("AddInput_{}", F::schema_name()).into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut v = serde_json::to_value(F::json_schema(generator)).unwrap_or(Value::Null);
        if let Some(props) = v.get_mut("properties").and_then(Value::as_object_mut) {
            let own = [
                (
                    "doc",
                    "The part's document id. The active document when left out.",
                ),
                (
                    "name",
                    "The feature's name. Made from the kind (Extrude, Hole …) when left out; a number is added if it is taken.",
                ),
                (
                    "index",
                    "Where in the list to put it, counting from 0. At the end when left out.",
                ),
            ];
            let mut with_own = Map::new();
            for (k, d) in own {
                let ty = if k == "index" { "integer" } else { "string" };
                with_own.insert(
                    k.to_owned(),
                    json!({"type": [ty, "null"], "description": d}),
                );
            }
            with_own.extend(std::mem::take(props));
            *props = with_own;
        }
        schemars::Schema::try_from(v).unwrap_or_else(|_| schemars::Schema::from(true))
    }
}

/// The sketch points that say which regions to use: `[sketch id, u, v]`.
pub fn regions_to_profiles(
    session: &Session,
    doc: &str,
    sketch: i64,
    wanted: &[usize],
) -> Result<Vec<Value>, CommandError> {
    let built = rebuilt_now(session, doc)?;
    let Some(s) = built.sketches.get(&sketch) else {
        return Err(CommandError::new("unknown_sketch", format!("Feature {sketch} is not a sketch that builds."))
            .with_hint("Use the id of a sketch feature (see document.info), and make sure it is not suppressed."));
    };
    let regions = sf_profile::sketch_regions(s);
    wanted
        .iter()
        .map(|&i| {
            let r = regions.get(i).ok_or_else(|| {
                CommandError::new(
                    "no_such_region",
                    format!(
                        "Sketch {sketch} has {} closed regions, so there is no region {i}.",
                        regions.len()
                    ),
                )
                .with_hint("List them with part.regions.")
            })?;
            Ok(json!([sketch, r.centre[0], r.centre[1]]))
        })
        .collect()
}

fn to_map<F: FeatureFields>(fields: &F) -> Result<Map<String, Value>, CommandError> {
    match serde_json::to_value(fields) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(CommandError::new(
            "internal_error",
            "a feature's fields did not become an object",
        )),
    }
}

fn too_far(index: usize, count: usize) -> CommandError {
    CommandError::new(
        "invalid_input",
        format!("index {index} is past the end: the part has {count} features."),
    )
    .with_hint("Use an index from 0 to the number of features, or leave it out to add at the end.")
}

pub(super) fn add<F: FeatureFields>(session: &mut Session, input: AddInput<F>) -> CommandResult {
    let doc = part_id(session, input.doc.as_deref())?;
    let mut fields = to_map(&input.fields)?;
    if let Some(wanted) = input.fields.regions() {
        let sketch = input.fields.sketch_id().unwrap_or(0);
        fields.insert(
            "profiles".into(),
            Value::Array(regions_to_profiles(session, &doc, sketch, wanted)?),
        );
    }
    F::finish(&mut fields);

    let count = features(&session.document_mut(Some(&doc))?.model).len();
    // rolled back: a new feature goes in at the mark (and is built), not after the unbuilt ones
    let mark = session
        .document_mut(Some(&doc))?
        .model
        .get("rollback")
        .and_then(Value::as_u64)
        .map(|m| m as usize)
        .filter(|m| *m < count);
    let index = input.index.unwrap_or(mark.unwrap_or(count));
    let mut references = None;
    input.fields.check()?;
    let face_picks = input.fields.face_picks();
    let edge_picks = input.fields.edge_picks();
    let face_lists = input.fields.extra_face_lists();
    let curve_picks = input.fields.curve_picks();
    if input.fields.picks().is_some()
        || !curve_picks.is_empty()
        || !face_picks.is_empty()
        || !edge_picks.is_empty()
        || face_lists.iter().any(|(_, l)| !l.is_empty())
    {
        if index > count {
            return Err(too_far(index, count));
        }
        let before = rebuilt_first(session, Some(&doc), index)?;
        if let Some(picks) = input.fields.picks() {
            let refs = capture_refs(&before, &picks)?;
            references = Some(refs.len());
            fields.insert("refs".into(), Value::Array(refs));
        }
        for (key, pick) in face_picks {
            fields.insert(key.into(), capture_face(&before, pick)?.0);
        }
        for (key, list) in face_lists {
            if !list.is_empty() {
                let refs = capture_refs(&before, &Picks::Faces(list))?;
                fields.insert(key.into(), Value::Array(refs));
            }
        }
        for (key, pick) in edge_picks {
            fields.insert(key.into(), capture_edge(&before, pick)?.0);
        }
        for (key, pick) in curve_picks {
            fields.insert(
                key.into(),
                super::workgeo_cmd::capture_curve(&before, pick)?.0,
            );
        }
    }
    let model = &mut session.document_mut(Some(&doc))?.model;
    if index > count {
        return Err(too_far(index, count));
    }
    let base = input.name.unwrap_or_else(|| input.fields.base_name());
    let name = unique_name(features(model), &base);
    let id = next_id(model);

    let mut feature = Map::new();
    feature.insert("id".into(), json!(id));
    feature.insert("name".into(), json!(name));
    feature.insert("type".into(), json!(F::TYPE));
    feature.insert("suppressed".into(), json!(false));
    feature.extend(fields);
    features_mut(model).insert(index, Value::Object(feature));
    if let Some(m) = mark
        && index <= m
    {
        // it came in at or above the mark: the mark stays after the same features
        model.insert("rollback".into(), json!(m + 1));
    }

    let (mut report, error, notes) = build_report(session, &doc, id)?;
    report["feature"] = json!(id);
    report["name"] = json!(name);
    report["type"] = json!(F::TYPE);
    report["index"] = json!(index);
    if let Some(n) = references {
        report["references"] = json!(n);
    }
    let mut out = Output::new(report);
    if let Some(e) = error {
        out = out.with_warning(format!("The feature was added but does not build: {e}"));
    }
    for note in notes {
        out = out.with_warning(note);
    }
    Ok(out)
}

pub(super) fn register_add<F: FeatureFields>(
    r: &mut CommandRegistry,
    name: &str,
    description: &str,
) {
    r.add(MODULE, name, CommandKind::Write, description, add::<F>);
}

pub fn register(r: &mut CommandRegistry) {
    register_add::<PrimitiveFields>(
        r,
        "feature.add_primitive",
        "Add a box, cylinder, sphere, cone or torus. The first solid in an empty part becomes its body; later ones join, cut, intersect or become a new body. Returns the part's bodies after the change.",
    );
    register_add::<CodeFields>(
        r,
        "feature.add_code",
        "Add a solid built by a script in Rhai: `result(solid)` hands it back, `params.width` reads a parameter, and box, cylinder, circle(..).extrude(..), path and sweep, a + b and the rest of the toolkit build it (script.help has them all). It runs on every rebuild, so the part follows the parameters. In a document from a file it does not run until the document is allowed. A script with a mistake is added and says where it went wrong when it is built.",
    );
    register_add::<WorkPlaneFields>(
        r,
        "feature.add_workplane",
        "Add a construction plane, offset from XY, XZ, YZ or an earlier work plane (`base`, `offset`, `angle`, or a flat `face`). `kind` three_points puts it through `p1`, `p2`, `p3` (each [x, y, z] or a work point's name); angle turns `base` (or a flat `face`) by `angle` degrees about `about_axis` (X, Y, Z or a work axis) or the straight or circular edge `about_edge`; tangent touches the round `face` (a cylinder) on the side of the place `at`; midplane lies halfway between the planes `plane1` and `plane2` (or the flat faces `face` and `face2`), or splits their angle if they meet. A sketch is placed on it by naming it as its plane. Example: {\"kind\": \"three_points\", \"p1\": [0, 0, 10], \"p2\": [1, 0, 10], \"p3\": [0, 1, 10]}",
    );
    register_add::<ExtrudeFields>(
        r,
        "feature.add_extrude",
        "Extrude the closed regions of a sketch into a solid, to join, cut, intersect or make a new body. Pick the regions with `regions` (numbers from part.regions); with none given the whole sketch is used. `extent` is distance, symmetric (`distance` shared half each way), two_distances (`distance` along the normal and `distance2` against it), to_next, to_face (`end_face`), between (`start_face` and `end_face`) or through_all; `taper` leans the walls and `taper2` leans the second side of symmetric and two_distances; `reversed` flips the direction. The feature is added even if it does not build; the result says so.",
    );
    register_add::<RevolveFields>(
        r,
        "feature.add_revolve",
        "Revolve the closed regions of a sketch about an axis: the sketch's X or Y axis (`axis`), a world axis (`axis`: world_x, world_y, world_z), a line of the sketch (`axis_line`, a construction line is the natural one) or a straight edge of the part (`axis_edge`). With none given, the sketch's one construction line is used if it has one, else its X axis. The profile must not cross the axis.",
    );
    register_add::<SweepFields>(
        r,
        "feature.add_sweep",
        "Sweep a profile along a path drawn in another sketch (`path_id`, a sketch or 3D sketch). `twist` turns the profile that many degrees about a smooth path from start to end, evenly by length. `guide_id` names a sketch or 3D sketch with a guide curve beside the path: the profile turns to keep pointing at it, and with `guide_mode` scale it is also sized so that its rim stays on the guide (the guide then starts on the rim). Twist and guide are not used together. Example: {\"sketch_id\": 2, \"path_id\": 3, \"twist\": 90}",
    );
    register_add::<LoftFields>(
        r,
        "feature.add_loft",
        "Blend between two or more sketches, each with a closed profile, usually on different planes. `rails` one or two guides the skin by the curves of `rail1` (and `rail2`), sketches or 3D sketches whose curve touches the outline of every section from the first to the last (with two, the section turns and scales to keep touching the second). Without rails, `continuity` c2 (default), c1 or c0 and `smoothing` set how smooth the skin is. Example: {\"sections\": [2, 4], \"rails\": \"one\", \"rail1\": 5}",
    );
    register_add::<HoleFields>(
        r,
        "feature.add_hole",
        "Drill holes at the centres of the circles in a sketch: simple, counterbore or countersink, through or to a depth. A blind hole can end in a drill point (`drill_point`, a cone of `point_angle`, 118 degrees by default, past `depth`, or ending at `depth` with `depth_to` tip). A `taper` angle makes a conical hole that narrows going in. `placement` puts the holes at the sketch's circles (default) or points (sketch_points), or with no sketch on a flat `face`: `distance1` from `edge1` and `distance2` from `edge2` (two_edges) or at a work point `point` (work_point). With a `standard` thread and `purpose` tapped the hole is drilled for the tap; its thread can be left-hand (`left_hand`) and have several `starts`, and is cut as geometry with `modelled` or else noted as a cosmetic thread (part.threads; drawn in the view and on drawings). Needs a body to cut.",
    );
    register_add::<MoveFields>(
        r,
        "feature.add_move",
        "Turn and shift the whole part. The part becomes one body.",
    );
    register_add::<MirrorFields>(
        r,
        "feature.add_mirror",
        "Mirror the whole part, or the solids of chosen features, across a plane and join the copy.",
    );
    register_add::<PatternFields>(
        r,
        "feature.add_pattern",
        "Make copies of what earlier features made (`parents`): `mode` rectangular (a grid), circular (round an axis through the origin, or round the work axis `about`), path (`count1` copies `spacing1` apart along the curve of the sketch `path_id`, or along the edge `path`; `spread` shares them over the whole path; `orientation` keep or follow), or points (one copy at each point of the sketch `points_id`; `reference` first_point or origin). `placement` puts the grid or the turn in a user coordinate system. `count1`, `spacing1` and the rest are expressions, such as floor(width / pitch). Example: {\"mode\": \"path\", \"parents\": [1], \"path_id\": 2, \"count1\": 5, \"spacing1\": 20}",
    );
    register_add::<FilletFields>(
        r,
        "feature.add_fillet",
        "Round edges of the part with a constant radius (or a radius that changes along the edge, `radius_end`). `kind` full_round rounds the `middle_face` all the way across between two opposite `side_face1` and `side_face2`; kind face rounds the edges that `face1` and `face2` share. Pick the edges with `edges` (numbers, points or descriptions, see model.edges) or use `all_edges`. The edges are remembered by what they are like, so they are found again when earlier features change the part.",
    );
    register_add::<ChamferFields>(
        r,
        "feature.add_chamfer",
        "Cut edges of the part with a chamfer. `mode` equal (the default) takes `distance` along both faces; two_distances takes `distance` along one face and `distance2` along the other; distance_angle takes `distance` and the `angle` in degrees to that face. `flip` swaps which face is which. Pick the edges with `edges` (see model.edges) or use `all_edges`.",
    );
    register_add::<ShellFields>(
        r,
        "feature.add_shell",
        "Hollow the part out, with walls of the given thickness, leaving the faces in `faces` open (see model.faces). `direction` is inward (the default: the outside stays), outward (the inside stays) or both (half each way). `thick_faces` with `thick_thickness` gives some faces a wall of their own thickness (not with both). Without `faces` the hollow is closed: a wall all round a cavity. A wall with no room for the hollow (at least half the width of a part it has walls on both sides of) is refused.",
    );
    register_add::<DraftFields>(
        r,
        "feature.add_draft",
        "Tilt faces about a neutral plane, as a moulded part is given draft. Pick the faces with `faces` (numbers, points or descriptions, see model.faces: the side faces of a box, not its top and bottom). `pull_direction` is x, y, z, -x, -y, -z or [x, y, z] (default z); a positive `angle_deg` narrows the body going along it, away from the neutral plane (negative widens). `neutral` is bottom or top (along the pull direction), XY, XZ, YZ or a work plane's name (with `neutral_offset`), or pick a flat face with `neutral_face`. The faces are found again after a rebuild. A face perpendicular to the pull direction cannot be drafted.",
    );
    register_add::<SplitFields>(
        r,
        "feature.add_split",
        "Cut the body at a plane: `plane` XY, XZ, YZ or a work plane's name, moved `offset` along its normal. `keep` both leaves two bodies; above (the side the plane's normal points to) or below keeps one side and drops the other. Without `body_name` every body the plane cuts is split.",
    );
    register_add::<ThickenFields>(
        r,
        "feature.add_thicken",
        "Make a slab from flat faces of the part: pick them with `faces` (see model.faces), give a `thickness` and a `direction` (outward, inward or both: half each way). `operation` new (the default) leaves the slab as a body of its own; join adds it to the body (a boss), cut takes it out (a pocket). Curved faces are refused.",
    );
    register_add::<ThreadFields>(
        r,
        "feature.add_thread",
        "Put a thread of the tables (see thread.list) on a cylindrical face: on a shaft or in a hole. With `modelled` the groove is cut as geometry; otherwise the thread is only noted as a cosmetic thread (part.threads), drawn as thin lines in the view and on drawings. `left_hand` makes a left-hand thread and `starts` (1 to 8) a thread of several starts, whose lead is the pitch times the starts. The size of the face must be the thread's: 6 mm across for M6, the tap drill for a hole.",
    );
    register_add::<CoilFields>(
        r,
        "feature.add_coil",
        "Add a coil: a helical solid for springs, worms and helical ribs. A round wire (`wire_diameter`) or a rectangular one (`width` radially, `height` along the axis) is carried along a helix of centre `radius` and `pitch`, for `turns` turns (fractions allowed, below 200). The coil's axis runs through `origin` along `axis` (the Z axis from the origin when left out); for a Z axis it starts on the +X side of the axis, at `radius` from it, and climbs `pitch` a turn. `handedness` is `right` (counter-clockwise going up, seen from the axis tip) or `left` (mirrored). `ground_ends` cuts both ends flat at the helix's first and last points. The wire must be thinner than the pitch and the radius must exceed half the wire. `operation` joins it to the body it touches, cuts it from it, intersects, or leaves it as a new body.",
    );
    register_add::<ImportFields>(
        r,
        "feature.add_import",
        "Bring a STEP, IGES or BREP file in as a body.",
    );
}
