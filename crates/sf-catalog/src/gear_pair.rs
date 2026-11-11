//! `catalog.gear_pair`: two gears that mesh, by the formulas of `sf_standards::gears` (ISO 21771
//! geometry): their centre distance from the working pressure angle of their shifts (and the
//! backlash asked for), the transverse contact ratio, for helical gears the overlap ratio, and
//! the ratio. In an assembly the second gear is held to the first at that distance.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandResult, Output};
use sf_core::session::Session;
use sf_standards::gears::{self, Gear, Helical, Rack};

use crate::generators::{self, Values};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GearRef {
    /// A gear kind of the catalogue: `spur_gear`, `helical_gear`, `internal_gear` or `rack`.
    kind: Option<String>,
    /// Its parameters, as catalog.make takes them (defaults for those left out).
    params: Option<Map<String, Value>>,
    /// Or an open part document made by catalog.make: its kind and parameters are read from it.
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GearPairInput {
    /// The first gear (the driver; a pinion with a ring gear or a rack).
    gear1: GearRef,
    /// The second gear.
    gear2: GearRef,
    /// Backlash along the line of action (normal to the flanks for helical gears), mm. 0 when
    /// left out: the flanks touch on both sides.
    #[serde(default)]
    backlash: f64,
    /// An assembly with both gears placed: the second is held to the first at the centre
    /// distance (with `component1` and `component2`).
    assembly: Option<String>,
    /// The component of the first gear in the assembly, by name or id.
    component1: Option<String>,
    /// The component of the second gear.
    component2: Option<String>,
}

/// A gear as the pair formulas need it.
struct One {
    id: String,
    values: Values,
}

fn read(s: &Session, which: &str, r: &GearRef) -> Result<One, CommandError> {
    let (kind, params) = match (&r.doc, &r.kind) {
        (Some(doc), _) => {
            let (_, e) = s.entry(Some(doc))?;
            let c = e.doc.model.get("catalogue").cloned().unwrap_or(Value::Null);
            let kind = c["kind"].as_str().map(str::to_owned).ok_or_else(|| {
                CommandError::new(
                    "not_a_gear",
                    format!("`{doc}` ({which}) was not made as a gear of the catalogue."),
                )
                .with_hint("Make it with catalog.make, or give `kind` and `params`.")
            })?;
            (kind, c["params"].as_object().cloned())
        }
        (None, Some(kind)) => (kind.clone(), r.params.clone()),
        (None, None) => {
            return Err(CommandError::new(
                "invalid_input",
                format!("Say what `{which}` is: `kind` and `params`, or `doc`."),
            ));
        }
    };
    let g = generators::find(&kind)
        .filter(|g| g.group == "Gears")
        .ok_or_else(|| {
            CommandError::new(
                "not_a_gear",
                format!("`{kind}` ({which}) is not a gear of the catalogue."),
            )
            .with_hint("The gears are spur_gear, helical_gear, internal_gear and rack.")
        })?;
    let values = generators::values(g, params.as_ref()).map_err(|e| {
        let d = e.to_json();
        CommandError::new(
            d["code"].as_str().unwrap_or("invalid_param"),
            format!("{which}: {}", d["message"].as_str().unwrap_or("")),
        )
        .with_hint(d["hint"].as_str().unwrap_or(""))
    })?;
    Ok(One {
        id: g.id.clone(),
        values,
    })
}

fn failed(e: String) -> CommandError {
    CommandError::new("gears_do_not_mesh", format!("These gears do not mesh: {e}."))
        .with_hint("A pair needs the same module and pressure angle (and for helical gears the same helix angle).")
}

/// The numbers of a pair: centre distance, working pressure angle, contact ratio, overlap ratio,
/// ratio, and the sign of the ratio of turning (-1 when the second turns the other way).
struct Mesh {
    centre_distance: f64,
    working_pressure_angle_deg: f64,
    contact_ratio: f64,
    overlap_ratio: Option<f64>,
    ratio: f64,
    turns_same_way: bool,
    notes: Vec<String>,
}

fn spur_pair(g1: &Gear, g2: &Gear, backlash: f64) -> Result<Mesh, CommandError> {
    let a = gears::centre_distance(g1, g2, backlash).map_err(failed)?;
    let aw = gears::working_pressure_angle(g1, g2, backlash).map_err(failed)?;
    let eps = gears::contact_ratio(g1, g2, a).map_err(failed)?;
    Ok(Mesh {
        centre_distance: a,
        working_pressure_angle_deg: aw.to_degrees(),
        contact_ratio: eps,
        overlap_ratio: None,
        ratio: f64::from(g2.teeth()) / f64::from(g1.teeth()),
        turns_same_way: g2.is_internal(),
        notes: Vec::new(),
    })
}

fn mesh(a: &One, b: &One, backlash: f64) -> Result<Mesh, CommandError> {
    let (ia, ib) = (a.id.as_str(), b.id.as_str());
    match (ia, ib) {
        ("spur_gear", "spur_gear") | ("spur_gear", "internal_gear") => spur_pair(
            &generators::spur(&a.values)?,
            &if ib == "internal_gear" {
                generators::ring(&b.values)?
            } else {
                generators::spur(&b.values)?
            },
            backlash,
        ),
        ("internal_gear", "spur_gear") => Err(CommandError::new(
            "invalid_input",
            "Give the pinion first and the ring gear second.",
        )),
        ("helical_gear", "helical_gear") => {
            let (h1, h2): (Helical, Helical) =
                (generators::helical(&a.values)?, generators::helical(&b.values)?);
            let c = gears::helical_centre_distance(&h1, &h2, backlash).map_err(failed)?;
            let t1 = h1.transverse().map_err(failed)?;
            let t2 = h2.transverse().map_err(failed)?;
            let eps = gears::contact_ratio(&t1, &t2, c).map_err(failed)?;
            let jt = backlash / h1.base_helix_angle_deg().to_radians().cos();
            let aw = gears::working_pressure_angle(&t1, &t2, jt).map_err(failed)?;
            let width = a.values.num("face_width").min(b.values.num("face_width"));
            let mut notes = Vec::new();
            if a.values.word("hand") == b.values.word("hand") {
                notes.push(
                    "Both gears have the same hand: parallel helical gears mesh only with one of each."
                        .to_owned(),
                );
            }
            Ok(Mesh {
                centre_distance: c,
                working_pressure_angle_deg: aw.to_degrees(),
                contact_ratio: eps,
                overlap_ratio: h1.overlap_ratio(width).ok(),
                ratio: f64::from(b.values.whole("teeth")) / f64::from(a.values.whole("teeth")),
                turns_same_way: false,
                notes,
            })
        }
        ("spur_gear", "rack") => {
            let g = generators::spur(&a.values)?;
            let r: Rack = generators::rack(&b.values)?;
            if (g.module() - r.module()).abs() > 1e-9
                || (g.pressure_angle_deg() - b.values.num("pressure_angle")).abs() > 1e-9
            {
                return Err(failed(
                    "the pinion and the rack must have the same module and pressure angle".into(),
                ));
            }
            // the rack's line of action meets the pinion's tip circle and its own tip line
            let alpha = g.pressure_angle_deg().to_radians();
            let (ra, rb) = (g.tip_diameter() / 2.0, g.base_diameter() / 2.0);
            let rp = g.pitch_diameter() / 2.0;
            let pinion = (ra * ra - rb * rb).sqrt() - rp * alpha.sin();
            let rack = (r.addendum() - g.shift() * g.module()) / alpha.sin();
            Ok(Mesh {
                centre_distance: r.pinion_axis_distance(&g),
                working_pressure_angle_deg: g.pressure_angle_deg(),
                contact_ratio: (pinion + rack) / g.base_pitch(),
                overlap_ratio: None,
                ratio: r.travel_per_turn(g.teeth()),
                turns_same_way: true,
                notes: vec![
                    "For a rack the centre distance is from the pinion's axis to the rack's pitch line, and the ratio is the rack's travel in mm for one turn of the pinion."
                        .to_owned(),
                ],
            })
        }
        _ => Err(CommandError::new(
            "gears_do_not_mesh",
            format!("A {ia} and a {ib} are not a pair the catalogue works out."),
        )
        .with_hint(
            "The pairs are: two spur gears, a spur gear and a ring gear (ring second), two helical gears, a spur gear and a rack (rack second).",
        )),
    }
}

pub(crate) fn gear_pair(s: &mut Session, i: GearPairInput) -> CommandResult {
    if !i.backlash.is_finite() || i.backlash < 0.0 {
        return Err(CommandError::new(
            "invalid_input",
            format!("`backlash` must be zero or more, not {}.", i.backlash),
        ));
    }
    let a = read(s, "gear1", &i.gear1)?;
    let b = read(s, "gear2", &i.gear2)?;
    let m = mesh(&a, &b, i.backlash)?;
    let mut out = json!({
        "gear1": {"kind": a.id, "params": a.values.to_json()},
        "gear2": {"kind": b.id, "params": b.values.to_json()},
        "centre_distance": m.centre_distance,
        "working_pressure_angle": m.working_pressure_angle_deg,
        "contact_ratio": m.contact_ratio,
        "ratio": m.ratio,
        "turns_same_way": m.turns_same_way,
        "backlash": i.backlash,
        "notes": m.notes,
    });
    if let Some(o) = m.overlap_ratio {
        out["overlap_ratio"] = json!(o);
        out["total_contact_ratio"] = json!(m.contact_ratio + o);
    }
    if m.contact_ratio < 1.2 {
        out["notes"]
            .as_array_mut()
            .expect("an array")
            .push(json!(format!(
                "The contact ratio is only {:.3}: below about 1.2 the mesh runs rough, below 1 it does not run at all.",
                m.contact_ratio
            )));
    }
    if let Some(asm) = &i.assembly {
        out["placed"] = place(s, asm, &i, &a, &b, &m)?;
    }
    Ok(Output::new(out))
}

/// Hold the second gear to the first in an assembly: the bottom faces flush, the bores' axes
/// the centre distance apart, and a gear constraint with the ratio.
fn place(
    s: &mut Session,
    asm: &str,
    i: &GearPairInput,
    a: &One,
    b: &One,
    m: &Mesh,
) -> Result<Value, CommandError> {
    let (Some(c1), Some(c2)) = (&i.component1, &i.component2) else {
        return Err(CommandError::new(
            "invalid_input",
            "To place the gears give `component1` and `component2` with `assembly`.",
        ));
    };
    if a.id == "rack" || b.id == "rack" {
        return Err(CommandError::new(
            "invalid_input",
            "A rack is placed by hand (assembly.constrain with kind rack); only round gears are placed here.",
        ));
    }
    let bore = |o: &One| o.values.num("bore");
    if bore(a) <= 0.0 || (b.id != "internal_gear" && bore(b) <= 0.0) {
        return Err(CommandError::new(
            "invalid_input",
            "Both gears need a bore to be placed by: its axis is the gear's axis.",
        ));
    }
    let Some(reg) = s.registry() else {
        return Err(CommandError::new(
            "no_registry",
            "catalog.gear_pair places the gears with the assembly commands, and this session has none attached.",
        ));
    };
    // a gear's axis is its bore's, a ring gear's its outside cylinder's
    let axis_of = |o: &One| -> Result<Value, CommandError> {
        let r = if o.id == "internal_gear" {
            generators::rim_diameter(&o.values, &generators::ring(&o.values)?) / 2.0
        } else {
            o.values.num("bore") / 2.0
        };
        Ok(json!({"where": {"type": "cylinder", "radius": r}}))
    };
    let (axis_a, axis_b) = (axis_of(a)?, axis_of(b)?);
    let bottom = json!({"where": {"facing": "bottom"}});
    let mut made = Vec::new();
    for (kind, fa, fb, offset) in [
        ("flush", bottom.clone(), bottom.clone(), 0.0),
        (
            "distance",
            axis_a.clone(),
            axis_b.clone(),
            m.centre_distance,
        ),
    ] {
        let v = reg.run(
            s,
            "assembly.constrain",
            json!({"doc": asm, "kind": kind,
                   "a": {"occurrence": c1, "face": fa},
                   "b": {"occurrence": c2, "face": fb},
                   "offset": crate::make::num(offset)}),
        )?;
        made.push(v.value);
    }
    let sign = if m.turns_same_way { 1.0 } else { -1.0 };
    let v = reg.run(
        s,
        "assembly.constrain",
        json!({"doc": asm, "kind": "gear",
               "a": {"occurrence": c1, "face": axis_a},
               "b": {"occurrence": c2, "face": axis_b},
               "offset": crate::make::num(sign / m.ratio)}),
    )?;
    made.push(v.value);
    Ok(json!(made))
}
