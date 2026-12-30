//! `catalog.make` for the generator kinds: gears, the gear rack, the roller-chain sprocket and
//! the springs, each built from ordinary features through the command registry, as a person
//! would build it:
//!
//! - a gear: one tooth drawn in a sketch on XY (the flanks as splines through points of the
//!   involute, within [`crate::generators::FLANK_TOLERANCE`] of it; the tip and root as arcs),
//!   repeated round the centre with the sketch's circular pattern, extruded `face_width` up; then
//!   a hub (a cylinder), a bore (a hole) with an optional keyway (a box cut) and chamfer;
//! - a helical gear: the same outline on several work planes up the face, each turned by
//!   `z tan(beta) / r` (the kernel's extrude has no twist, so the teeth are a smooth loft
//!   through the turned sections), then the bore;
//! - a ring gear: a rim circle around the teeth, drawn inward; a rack: a closed polyline of the
//!   basic rack; a sprocket: the ISO 606 tooth form as arcs (seat, flanks, tip);
//! - springs: the Coil feature (`make_springs`).
//!
//! The sizes the features use are parameters (`face_width`, `bore`, `hub_diameter` …), so
//! the part can be changed. The tooth outline is drawn from `module`, `teeth`, `shift` and the
//! angles when the part is made: to change those, make the part again (catalog.make).
//!
//! Where things are: the axis is the Z axis, the part stands on z = 0, the first tooth (of a
//! gear) or the first tooth space (of a sprocket) is centred on the +X axis.

use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_standards::data::Generator;

use crate::generators::{self as generator, Seg, Values};
use crate::make::{Builder, finish, num};

/// A parameter with its unit and a comment.
fn param(
    b: &Builder,
    s: &mut Session,
    name: &str,
    expression: &str,
    unit: &str,
    comment: &str,
) -> Result<(), CommandError> {
    b.call(
        s,
        "param.set",
        json!({"name": name, "expression": expression, "unit": unit, "comment": comment}),
    )
    .map(|_| ())
}

/// Every number of the kind's parameters as a parameter of the part, with what it is.
fn store_params(
    b: &Builder,
    s: &mut Session,
    g: &Generator,
    v: &Values,
) -> Result<(), CommandError> {
    for p in &g.params {
        if p.kind == "choice" {
            continue;
        }
        param(b, s, &p.name, &num(v.num(&p.name)), &p.unit, &p.what)?;
    }
    Ok(())
}

/// A new sketch on a plane; its id.
fn sketch(b: &Builder, s: &mut Session, plane: &str, name: &str) -> Result<i64, CommandError> {
    let made = b.call(s, "sketch.new", json!({"plane": plane, "name": name}))?;
    Ok(made["sketch"].as_i64().unwrap_or(0))
}

/// Draw curves in a sketch: the splines first, so the lines and arcs drawn after them join their
/// ends. The ids of what was drawn.
fn draw(b: &Builder, s: &mut Session, sk: i64, segs: &[Seg]) -> Result<Vec<Value>, CommandError> {
    let mut ids = Vec::new();
    let ordered = segs
        .iter()
        .filter(|x| matches!(x, Seg::Spline(_)))
        .chain(segs.iter().filter(|x| !matches!(x, Seg::Spline(_))));
    for seg in ordered {
        let out = match seg {
            Seg::Spline(points) => b.call(
                s,
                "sketch.add_spline",
                json!({"sketch": sk, "points": points}),
            )?,
            Seg::Line(a, c) => b.call(
                s,
                "sketch.add_line",
                json!({"sketch": sk, "from": a, "to": c, "weld": true}),
            )?,
            Seg::Arc { c, r, a0, a1 } => b.call(
                s,
                "sketch.add_arc",
                json!({"sketch": sk, "center": c, "radius": r,
                       "start_deg": a0.to_degrees(), "end_deg": a1.to_degrees()}),
            )?,
        };
        ids.extend(out["entities"].as_array().cloned().unwrap_or_default());
    }
    Ok(ids)
}

/// The curves of one tooth, and `count - 1` copies of them round the origin.
fn teeth(
    b: &Builder,
    s: &mut Session,
    sk: i64,
    segs: &[Seg],
    count: u32,
) -> Result<(), CommandError> {
    let ids = draw(b, s, sk, segs)?;
    b.call(
        s,
        "sketch.pattern_circular",
        json!({"sketch": sk, "entities": ids, "count": count, "center": [0.0, 0.0]}),
    )
    .map(|_| ())
}

/// A circle about the origin of a sketch whose diameter is held to an expression.
fn circle(
    b: &Builder,
    s: &mut Session,
    sk: i64,
    diameter: (&str, f64),
) -> Result<(), CommandError> {
    let c = b.call(
        s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0.0, 0.0], "radius": diameter.1 / 2.0}),
    )?;
    b.call(
        s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "diameter", "entities": [c["entities"][0]],
               "expression": diameter.0}),
    )
    .map(|_| ())
}

/// The hub, the bore, its keyway and chamfer, as the parameters say (`top` is the expression of
/// the height of the toothed body).
fn bore_and_hub(
    b: &Builder,
    s: &mut Session,
    g: &Generator,
    v: &Values,
    top: &str,
) -> Result<(), CommandError> {
    let has = |name: &str| g.param(name).is_some();
    let hub = has("hub_diameter") && v.num("hub_diameter") > 0.0;
    if hub {
        b.call(
            s,
            "feature.add_primitive",
            json!({"name": "Hub", "kind": "cylinder", "a": "hub_diameter / 2",
                   "b": "hub_length", "origin": [0, 0, top], "operation": "join"}),
        )?;
    }
    let bore = v.num("bore");
    if bore <= 0.0 {
        return Ok(());
    }
    let total = if hub {
        format!("{top} + hub_length")
    } else {
        top.to_owned()
    };
    let hs = sketch(b, s, "XY", "Bore sketch")?;
    b.call(
        s,
        "sketch.add_circle",
        json!({"sketch": hs, "center": [0.0, 0.0], "radius": bore / 4.0}),
    )?;
    b.call(
        s,
        "feature.add_hole",
        json!({"name": "Bore", "sketch_id": hs, "diameter": "bore", "through": true}),
    )?;
    if let (Some((size, width, _)), Some(depth)) = (
        (v.word("keyway") == "din6885")
            .then(|| generator::key_for(bore))
            .flatten(),
        generator::keyway_depth(v),
    ) {
        param(
            b,
            s,
            "keyway_width",
            &num(width),
            "mm",
            &format!("b of DIN 6885-1 {size}, for the bore"),
        )?;
        param(
            b,
            s,
            "keyway_depth",
            &num(depth),
            "mm",
            "depth from the bore's edge: drawn as h / 2 + 0.1, not the t2 of the standard",
        )?;
        b.call(
            s,
            "feature.add_primitive",
            json!({"name": "Keyway", "kind": "box",
                   "a": "keyway_width", "b": "bore / 2 + keyway_depth", "c": format!("{total} + 2"),
                   "origin": ["-keyway_width / 2", "0", "-1"], "operation": "cut"}),
        )?;
    }
    if has("bore_chamfer") && v.num("bore_chamfer") > 0.0 {
        let height = match g.id.as_str() {
            "sprocket" => v.num("tooth_width"),
            _ => v.num("face_width"),
        } + if hub { v.num("hub_length") } else { 0.0 };
        let edge = |z: f64| {
            json!({"where": {"type": "circle", "radius": bore / 2.0,
                                             "at": {"axis": "z", "value": z}}})
        };
        b.call(
            s,
            "feature.add_chamfer",
            json!({"name": "Bore chamfer", "distance": "bore_chamfer",
                   "edges": [edge(0.0), edge(height)]}),
        )?;
    }
    Ok(())
}

/// Build a generator kind's part.
pub(crate) fn build(
    b: &Builder,
    s: &mut Session,
    g: &Generator,
    v: &Values,
) -> Result<(), CommandError> {
    store_params(b, s, g, v)?;
    match g.id.as_str() {
        "spur_gear" => {
            let gear = generator::spur(v)?;
            param(
                b,
                s,
                "pitch_diameter",
                "module * teeth",
                "mm",
                "pitch diameter d = m z",
            )?;
            param(
                b,
                s,
                "base_diameter",
                &num(gear.base_diameter()),
                "mm",
                "base diameter d cos alpha (as drawn)",
            )?;
            param(
                b,
                s,
                "tip_diameter",
                &num(gear.tip_diameter()),
                "mm",
                "tip diameter d + 2 m (1 + x) (as drawn)",
            )?;
            param(
                b,
                s,
                "root_diameter",
                &num(gear.root_diameter()),
                "mm",
                "root diameter d - 2 m (1.25 - x) (as drawn)",
            )?;
            let sk = sketch(b, s, "XY", "Teeth sketch")?;
            teeth(b, s, sk, &generator::outline_external(&gear)?, gear.teeth())?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Teeth", "sketch_id": sk, "distance": "face_width"}),
            )?;
            bore_and_hub(b, s, g, v, "face_width")?;
        }
        "helical_gear" => {
            let h = generator::helical(v)?;
            let t = h.transverse().map_err(|e| {
                CommandError::new("invalid_param", format!("These teeth cannot be made: {e}."))
            })?;
            param(
                b,
                s,
                "pitch_diameter",
                &num(h.pitch_diameter()),
                "mm",
                "pitch diameter m_n z / cos beta",
            )?;
            param(
                b,
                s,
                "tip_diameter",
                &num(t.tip_diameter()),
                "mm",
                "tip diameter (as drawn)",
            )?;
            param(
                b,
                s,
                "root_diameter",
                &num(t.root_diameter()),
                "mm",
                "root diameter (as drawn)",
            )?;
            let twist = generator::twist_deg(v, &h);
            param(
                b,
                s,
                "twist",
                &num(twist),
                "deg",
                "how far the teeth turn over the face width: b tan(beta) / r",
            )?;
            let outline = generator::outline_external(&t)?;
            let k = helical_sections(twist);
            let width = v.num("face_width");
            // the work planes first: each feature added rebuilds the part up to it, and the
            // part has nothing to build yet
            let planes: Vec<String> = (0..k)
                .map(|i| {
                    if i == 0 {
                        Ok("XY".to_owned())
                    } else {
                        let name = format!("Section {i}");
                        let f = i as f64 / (k - 1) as f64;
                        b.call(
                            s,
                            "feature.add_workplane",
                            json!({"name": name, "base": "XY", "offset": num(width * f), "internal": true}),
                        )
                        .map(|_| name)
                    }
                })
                .collect::<Result<_, _>>()?;
            let mut sections = Vec::new();
            for (i, plane) in planes.iter().enumerate() {
                let f = i as f64 / (k - 1) as f64;
                let sk = sketch(b, s, plane, &format!("Section {i} sketch"))?;
                let turned: Vec<Seg> = outline
                    .iter()
                    .map(|x| x.turned((twist * f).to_radians()))
                    .collect();
                teeth(b, s, sk, &turned, t.teeth())?;
                sections.push(sk);
            }
            b.call(
                s,
                "feature.add_loft",
                json!({"name": "Teeth", "sections": sections}),
            )?;
            bore_and_hub(b, s, g, v, "face_width")?;
        }
        "internal_gear" => {
            let ring = generator::ring(v)?;
            let rim = generator::rim_diameter(v, &ring);
            param(
                b,
                s,
                "pitch_diameter",
                "module * teeth",
                "mm",
                "pitch diameter d = m z",
            )?;
            param(
                b,
                s,
                "tip_diameter",
                &num(ring.tip_diameter()),
                "mm",
                "tip diameter, inside: d - 2 m (1 + x) (as drawn)",
            )?;
            param(
                b,
                s,
                "root_diameter",
                &num(ring.root_diameter()),
                "mm",
                "root diameter, outside the teeth (as drawn)",
            )?;
            param(
                b,
                s,
                "outer_diameter",
                &num(rim),
                "mm",
                "outside diameter of the ring",
            )?;
            let sk = sketch(b, s, "XY", "Ring sketch")?;
            teeth(b, s, sk, &generator::outline_internal(&ring)?, ring.teeth())?;
            circle(b, s, sk, ("outer_diameter", rim))?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Ring", "sketch_id": sk, "distance": "face_width"}),
            )?;
        }
        "rack" => {
            let rk = generator::rack(v)?;
            let n = v.whole("teeth") as usize;
            let p = rk.pitch();
            param(b, s, "pitch", "pi * module", "mm", "pitch pi m")?;
            let mut pts = vec![[-p / 2.0, -rk.dedendum()]];
            for (x, y) in rk.profile(n).map_err(|e| {
                CommandError::new("invalid_param", format!("The rack cannot be made: {e}."))
            })? {
                pts.push([x, y]);
            }
            let end = p * n as f64 - p / 2.0;
            let back = -rk.dedendum() - v.num("back");
            pts.push([end, -rk.dedendum()]);
            pts.push([end, back]);
            pts.push([-p / 2.0, back]);
            let sk = sketch(b, s, "XY", "Rack sketch")?;
            b.call(
                s,
                "sketch.add_polyline",
                json!({"sketch": sk, "points": pts, "closed": true}),
            )?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Rack", "sketch_id": sk, "distance": "face_width"}),
            )?;
        }
        "sprocket" => {
            let sp = generator::sprocket(v)?;
            let tip = generator::sprocket_tip(v, &sp);
            let o = generator::sprocket_outline(&sp, tip)?;
            param(
                b,
                s,
                "pitch_diameter",
                "chain_pitch / sin(180 / teeth)",
                "mm",
                "pitch diameter p / sin(180 / z): the roller centres lie on it",
            )?;
            param(
                b,
                s,
                "seat_radius",
                &num(o.seat_radius),
                "mm",
                "roller seat radius (as drawn)",
            )?;
            param(
                b,
                s,
                "made_tip_diameter",
                &num(tip),
                "mm",
                "tip diameter (as drawn)",
            )?;
            let sk = sketch(b, s, "XY", "Teeth sketch")?;
            teeth(b, s, sk, &o.segs, v.whole("teeth"))?;
            b.call(
                s,
                "feature.add_extrude",
                json!({"name": "Teeth", "sketch_id": sk, "distance": "tooth_width"}),
            )?;
            bore_and_hub(b, s, g, v, "tooth_width")?;
        }
        "compression_spring" | "extension_spring" | "torsion_spring" => {
            crate::make_springs::build(b, s, g, v)?;
            return finish(b, s, "Steel, Mild");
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

/// How many sections a helical gear's loft goes through: one every four degrees of twist or so,
/// and never fewer than three.
pub fn helical_sections(twist_deg: f64) -> usize {
    ((twist_deg.abs() / 4.0).ceil() as usize + 1).max(3)
}
