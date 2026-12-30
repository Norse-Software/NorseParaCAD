#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The generator kinds of the catalogue (gears, springs, the sprocket), made the way an agent
//! makes them, and checked against oracles written out here and not taken from the crate:
//!
//! - a gear's volume against the area of its outline worked out in closed form (the involute's
//!   polar area, the tip and root arcs) times the face width;
//! - the number of teeth by counting the tip arcs of the made part and the angles between them;
//! - the tip, root and bore radii read back from the edges and faces of the made part, the pitch
//!   and base diameters from its parameters against m z and m z cos alpha;
//! - a helical gear's twist over the face width, b tan(beta) / r, from the ends of its tip arcs;
//! - a spring's length and its wire volume (pi d^2 / 4 times the wire's length);
//! - a sprocket's pitch diameter p / sin(180 / z), from the centres of its roller seats.

use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Instant;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_catalog::register(&mut r);
    r
}

fn setup() -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let r = Rc::new(registry());
    let mut s = Session::new();
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn make(r: &CommandRegistry, s: &mut Session, kind: &str, params: Value) -> Value {
    let t = Instant::now();
    let v = run(
        r,
        s,
        "catalog.make",
        json!({"kind": kind, "params": params}),
    );
    eprintln!(
        "{kind} {params}: made in {:.2} s",
        t.elapsed().as_secs_f64()
    );
    ok(&v).clone()
}

fn volume(made: &Value) -> f64 {
    let bodies = made["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1, "{made}");
    assert_eq!(bodies[0]["solids"], 1, "{}", bodies[0]);
    bodies[0]["volume"].as_f64().unwrap()
}

fn param(made: &Value, name: &str) -> f64 {
    made["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no parameter {name}"))["value"]
        .as_f64()
        .unwrap()
}

fn edges(r: &CommandRegistry, s: &mut Session, made: &Value, filter: Value) -> Vec<Value> {
    let v = run(
        r,
        s,
        "model.edges",
        json!({"doc": made["doc"], "where": filter}),
    );
    ok(&v)["edges"].as_array().cloned().unwrap_or_default()
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-12)
}

// ------------------------------------------------------------------ oracles

fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// Half the angle of an external tooth at radius r, from the tooth's centre line:
/// (pi / 2 + 2 x tan alpha) / z + inv alpha - inv alpha_r, cos alpha_r = r_b / r.
fn half_angle(z: f64, alpha: f64, x: f64, rb: f64, r: f64) -> f64 {
    (PI / 2.0 + 2.0 * x * alpha.tan()) / z + inv(alpha) - inv((rb / r).acos())
}

/// The area of the outline of an external involute gear (no bore), in closed form: per tooth the
/// tip arc's sector, the root land's sector, and the two flanks, whose polar area
/// (1/2) int r^2 dtheta along an involute is ((r^2 - r_b^2)^(3/2)) / (6 r_b) between the radii.
fn spur_area(m: f64, z: f64, alpha_deg: f64, x: f64) -> f64 {
    let alpha = alpha_deg.to_radians();
    let rp = m * z / 2.0;
    let rb = rp * alpha.cos();
    let ra = rp + m * (1.0 + x);
    let rf = rp - m * (1.25 - x);
    let rs = rb.max(rf);
    let phi_a = half_angle(z, alpha, x, rb, ra);
    let phi_s = half_angle(z, alpha, x, rb, rs);
    let flank = |r: f64| (r * r - rb * rb).max(0.0).powf(1.5) / (6.0 * rb);
    z * (ra * ra * phi_a + rf * rf * (PI / z - phi_s) + 2.0 * (flank(ra) - flank(rs)))
}

fn disc(d: f64) -> f64 {
    PI * d * d / 4.0
}

/// The angle of a point about the Z axis, in 0 to 2 pi.
fn angle(p: &Value) -> f64 {
    let a = p[1].as_f64().unwrap().atan2(p[0].as_f64().unwrap());
    if a < 0.0 { a + 2.0 * PI } else { a }
}

// ------------------------------------------------------------------ gears

#[test]
fn a_spur_gear_has_the_volume_of_its_involute_outline_and_its_teeth_radii_and_bore() {
    let (r, mut s) = setup();
    let (m, z, b, bore) = (2.0, 20.0, 12.0, 10.0);
    let made = make(
        &r,
        &mut s,
        "spur_gear",
        json!({"module": m, "teeth": z, "face_width": b, "bore": bore}),
    );
    let want = (spur_area(m, z, 20.0, 0.0) - disc(bore)) * b;
    let got = volume(&made);
    assert!(rel(got, want) < 2e-4, "{got} against {want}");
    // the diameters kept in the part
    assert!((param(&made, "pitch_diameter") - m * z).abs() < 1e-9);
    assert!((param(&made, "base_diameter") - m * z * 20f64.to_radians().cos()).abs() < 1e-6);
    // the tip and root circles of the made part: one tip arc a tooth on each face
    let ra = m * z / 2.0 + m;
    let rf = m * z / 2.0 - 1.25 * m;
    let tips = edges(
        &r,
        &mut s,
        &made,
        json!({"type": "circle", "radius": ra, "at": {"axis": "z", "value": 0.0}}),
    );
    assert_eq!(tips.len(), z as usize, "one tip arc per tooth");
    let roots = edges(
        &r,
        &mut s,
        &made,
        json!({"type": "circle", "radius": rf, "at": {"axis": "z", "value": 0.0}}),
    );
    assert_eq!(roots.len(), z as usize, "one root land per tooth");
    // the teeth are evenly spaced: the tip arcs' mid angles step by 360 / z
    let mut mids: Vec<f64> = tips.iter().map(|e| angle(&e["centre"])).collect();
    mids.sort_by(f64::total_cmp);
    for w in mids.windows(2) {
        assert!(((w[1] - w[0]) - 2.0 * PI / z).abs() < 1e-6, "{mids:?}");
    }
    // the bore
    let v = run(
        &r,
        &mut s,
        "model.faces",
        json!({"doc": made["doc"], "where": {"type": "cylinder", "radius": bore / 2.0}}),
    );
    assert_eq!(ok(&v)["faces"].as_array().unwrap().len(), 1);
}

#[test]
fn a_shifted_spur_gear_with_a_hub_and_a_keyway_has_the_volume_of_its_pieces() {
    let (r, mut s) = setup();
    // few teeth, shifted out so the root is not undercut: the root circle is outside the base
    let (m, z, x, b, bore, hub, hl) = (3.0, 12.0, 0.4, 10.0, 16.0, 26.0, 8.0);
    let made = make(
        &r,
        &mut s,
        "spur_gear",
        json!({"module": m, "teeth": z, "shift": x, "face_width": b, "bore": bore,
               "hub_diameter": hub, "hub_length": hl, "keyway": "din6885"}),
    );
    // DIN 6885-1 for a 16 mm bore (over 12 up to 17): a 5 x 5 key; the keyway is drawn
    // h / 2 + 0.1 deep from the bore's edge
    let (kw, depth) = (5.0, 2.6);
    assert!((param(&made, "keyway_width") - kw).abs() < 1e-9);
    let rb = bore / 2.0;
    // the keyway's section beyond the bore: its rectangle less the part of the disc in it
    let in_disc = (kw / 2.0) * (rb * rb - kw * kw / 4.0).sqrt() + rb * rb * (kw / 2.0 / rb).asin();
    let keyway = kw * (rb + depth) - in_disc;
    let want = (spur_area(m, z, 20.0, x) - disc(bore) - keyway) * b
        + (disc(hub) - disc(bore) - keyway) * hl;
    let got = volume(&made);
    assert!(rel(got, want) < 2e-4, "{got} against {want}");
    let tips = edges(
        &r,
        &mut s,
        &made,
        json!({"type": "circle", "radius": m * z / 2.0 + m * (1.0 + x),
               "at": {"axis": "z", "value": 0.0}}),
    );
    assert_eq!(tips.len(), 12);
    // the root is the shifted one, d - 2 m (1.25 - x)
    let rf = m * z / 2.0 - m * (1.25 - x);
    assert!((param(&made, "root_diameter") - 2.0 * rf).abs() < 1e-9);
    assert_eq!(
        edges(
            &r,
            &mut s,
            &made,
            json!({"type": "circle", "radius": rf, "at": {"axis": "z", "value": b}}),
        )
        .len(),
        12
    );
}

#[test]
fn a_bore_chamfer_takes_two_rings_of_its_triangle_out() {
    let (r, mut s) = setup();
    let p = json!({"module": 1.5, "teeth": 30, "face_width": 8, "bore": 12});
    let plain = volume(&make(&r, &mut s, "spur_gear", p.clone()));
    let mut q = p.clone();
    q["bore_chamfer"] = json!(1.0);
    let chamfered = volume(&make(&r, &mut s, "spur_gear", q));
    // Pappus: a triangle of legs c turned about the axis, its centre c / 3 out from the bore
    let (c, rb) = (1.0, 6.0);
    let ring = 2.0 * PI * (rb + c / 3.0) * c * c / 2.0;
    assert!(
        rel(plain - chamfered, 2.0 * ring) < 1e-4,
        "{}",
        plain - chamfered
    );
}

/// The area of the space inside a ring gear's teeth (per tooth: the sector under the tip arc, the
/// root sector of the space, and the two flanks, whose polar area runs the other way).
fn ring_hole_area(m: f64, z: f64, alpha_deg: f64, x: f64) -> f64 {
    let alpha = alpha_deg.to_radians();
    let rp = m * z / 2.0;
    let rb = rp * alpha.cos();
    let ra = rp - m * (1.0 + x);
    let rf = rp + m * (1.25 - x);
    // half the angle of a ring's tooth: (pi / 2 + 2 x tan alpha) / z - inv alpha + inv alpha_r
    let half = |r: f64| (PI / 2.0 + 2.0 * x * alpha.tan()) / z - inv(alpha) + inv((rb / r).acos());
    let flank = |r: f64| (r * r - rb * rb).max(0.0).powf(1.5) / (6.0 * rb);
    z * (ra * ra * half(ra) + rf * rf * (PI / z - half(rf)) + 2.0 * (flank(rf) - flank(ra)))
}

#[test]
fn a_ring_gear_is_its_rim_less_the_space_inside_its_teeth() {
    let (r, mut s) = setup();
    let (m, z, b) = (1.5, 48.0, 8.0);
    let made = make(
        &r,
        &mut s,
        "internal_gear",
        json!({"module": m, "teeth": z, "face_width": b, "rim_diameter": 90}),
    );
    let want = (disc(90.0) - ring_hole_area(m, z, 20.0, 0.0)) * b;
    let got = volume(&made);
    assert!(rel(got, want) < 2e-4, "{got} against {want}");
    // the tips point inward, at d - 2 m
    let ra = m * z / 2.0 - m;
    assert_eq!(
        edges(
            &r,
            &mut s,
            &made,
            json!({"type": "circle", "radius": ra, "at": {"axis": "z", "value": 0.0}}),
        )
        .len(),
        48
    );
}

#[test]
fn a_rack_is_its_trapezoid_teeth_on_a_bar() {
    let (r, mut s) = setup();
    let (m, n, b, back) = (2.5, 7.0, 15.0, 12.0);
    let made = make(
        &r,
        &mut s,
        "rack",
        json!({"module": m, "teeth": n, "face_width": b, "back": back}),
    );
    let t = 20f64.to_radians().tan();
    let p = PI * m;
    // a tooth from the root line (1.25 m down) to the tip (1 m up), half a pitch thick at the
    // pitch line, its flanks leaning 20 degrees
    let (bottom, top) = (p / 2.0 + 2.0 * 1.25 * m * t, p / 2.0 - 2.0 * m * t);
    let tooth = (bottom + top) / 2.0 * 2.25 * m;
    let want = (n * tooth + n * p * back) * b;
    let got = volume(&made);
    assert!(rel(got, want) < 1e-6, "{got} against {want}");
    let bb = &made["bodies"][0]["bbox"];
    assert!((bb["max"][0].as_f64().unwrap() - bb["min"][0].as_f64().unwrap() - n * p).abs() < 1e-3);
}

#[test]
fn a_helical_gear_turns_its_teeth_by_b_tan_beta_over_r_and_keeps_the_transverse_area() {
    let (r, mut s) = setup();
    let (mn, z, beta, b) = (2.0, 18.0, 20.0f64, 16.0);
    let made = make(
        &r,
        &mut s,
        "helical_gear",
        json!({"module": mn, "teeth": z, "helix_angle": beta, "face_width": b, "bore": 0}),
    );
    let cb = beta.to_radians().cos();
    let mt = mn / cb;
    let rp = mt * z / 2.0;
    assert!((param(&made, "pitch_diameter") - 2.0 * rp).abs() < 1e-6);
    // every section is the transverse profile: module m_n / cos beta, its angle tan a_t = tan a_n / cos beta
    let at = (20f64.to_radians().tan() / cb).atan().to_degrees();
    // the transverse gear's addendum and dedendum are those of the normal rack (1 m_n, 1.25 m_n)
    let area = {
        let alpha = at.to_radians();
        let rb = rp * alpha.cos();
        let ra = rp + mn;
        let rf = rp - 1.25 * mn;
        let rs = rb.max(rf);
        let half = |r: f64| PI / 2.0 / z + inv(alpha) - inv((rb / r).acos());
        let flank = |r: f64| (r * r - rb * rb).max(0.0).powf(1.5) / (6.0 * rb);
        z * (ra * ra * half(ra) + rf * rf * (PI / z - half(rs)) + 2.0 * (flank(ra) - flank(rs)))
    };
    let got = volume(&made);
    assert!(rel(got, area * b) < 2e-3, "{got} against {}", area * b);
    // the twist: the tip arcs at the top are turned b tan(beta) / r from those at the bottom
    let twist = b * beta.to_radians().tan() / rp;
    assert!((param(&made, "twist").to_radians() - twist).abs() < 1e-7);
    // the answer says how the helix was made: a loft, one section every 4 degrees or so
    let method = made["method"].as_str().unwrap_or_default();
    let sections = ((twist.to_degrees() / 4.0).ceil() as usize + 1).max(3);
    assert!(
        method.starts_with(&format!("loft through {sections} sections")),
        "{method}"
    );
    let ra = rp + mn;
    // the tip arcs of a face: its edges whose two ends are on the tip circle (the loft makes the
    // top ones splines, so they are found by where they are, not by their kind)
    let at_z = |s: &mut Session, zz: f64| -> Vec<f64> {
        let on_tip =
            |p: &Value| (p[0].as_f64().unwrap().hypot(p[1].as_f64().unwrap()) - ra).abs() < 1e-6;
        let mut a: Vec<f64> = edges(&r, s, &made, json!({"at": {"axis": "z", "value": zz}}))
            .iter()
            .filter(|e| on_tip(&e["start"]) && on_tip(&e["end"]))
            .map(|e| angle(&e["centre"]))
            .collect();
        a.sort_by(f64::total_cmp);
        a
    };
    let (bottom, top) = (at_z(&mut s, 0.0), at_z(&mut s, b));
    assert_eq!(bottom.len(), z as usize);
    assert_eq!(top.len(), z as usize);
    // the tooth nearest the +X axis at the bottom, and where it is at the top (right hand:
    // counter-clockwise going up)
    let first = bottom[0];
    let turned = top
        .iter()
        .map(|a| (a - first).rem_euclid(2.0 * PI))
        .fold(f64::MAX, f64::min);
    assert!((turned - twist).abs() < 1e-6, "{turned} against {twist}");
    // a left hand turns the other way
    let left = make(
        &r,
        &mut s,
        "helical_gear",
        json!({"module": mn, "teeth": z, "helix_angle": beta, "face_width": b, "bore": 0,
               "hand": "left"}),
    );
    assert!((param(&left, "twist").to_radians() + twist).abs() < 1e-7);
}

// ------------------------------------------------------------------ springs

/// A coil's volume when its round section stays in the plane through the axis (as the Coil
/// feature sweeps it): Pappus, the section's area times the path of its centre round the axis.
fn coil_volume(d: f64, mean: f64, turns: f64) -> f64 {
    disc(d) * PI * mean * turns
}

/// The length of a helix of `turns` turns of diameter `mean` and pitch `p`.
fn helix_length(mean: f64, p: f64, turns: f64) -> f64 {
    turns * (PI * mean).hypot(p)
}

#[test]
fn an_open_compression_spring_is_its_wire_and_as_long_as_its_free_length() {
    let (r, mut s) = setup();
    let (d, mean, n, l0) = (2.0, 20.0, 6.0, 40.0);
    let made = make(
        &r,
        &mut s,
        "compression_spring",
        json!({"wire_diameter": d, "mean_diameter": mean, "active_coils": n,
               "free_length": l0, "ends": "open"}),
    );
    let p = (l0 - d) / n;
    assert!((param(&made, "pitch") - p).abs() < 1e-9);
    let got = volume(&made);
    assert!(rel(got, coil_volume(d, mean, n)) < 1e-5, "{got}");
    // pi d^2 / 4 times the wire's length: the section square to the wire is a little smaller than
    // the one in the plane through the axis, by the cosine of the helix's lead angle
    let wire = disc(d) * helix_length(mean, p, n);
    let lead = (p / (PI * mean)).atan();
    assert!(rel(got, wire * lead.cos()) < 1e-5, "{got} against {wire}");
    assert!(rel(got, wire) < 0.01);
    // the rate the formulas give: G d^4 / (8 D^3 n)
    let rate = made["results"]["rate"]["value"].as_f64().unwrap();
    assert!(rel(rate, 81500.0 * d.powi(4) / (8.0 * mean.powi(3) * n)) < 1e-12);
    // as long as its free length: the top of the wire at l0, its bottom at 0
    let tops = run(
        &r,
        &mut s,
        "model.faces",
        json!({"doc": made["doc"], "where": {"type": "plane"}}),
    );
    let ends: Vec<f64> = ok(&tops)["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["centre"][2].as_f64().unwrap())
        .collect();
    // the wire's two end faces: at the helix's start and end, d / 2 and l0 - d / 2 high
    assert_eq!(ends.len(), 2, "{ends:?}");
    assert!(ends.iter().any(|z| (z - d / 2.0).abs() < 1e-6), "{ends:?}");
    assert!(
        ends.iter().any(|z| (z - (l0 - d / 2.0)).abs() < 1e-6),
        "{ends:?}"
    );
}

#[test]
fn a_ground_compression_spring_has_flat_ends_at_0_and_its_free_length() {
    let (r, mut s) = setup();
    let (d, mean, n, l0) = (1.5, 12.0, 7.5, 35.0);
    let made = make(
        &r,
        &mut s,
        "compression_spring",
        json!({"wire_diameter": d, "mean_diameter": mean, "active_coils": n,
               "free_length": l0, "ends": "closed_ground"}),
    );
    let got = volume(&made);
    // the wire of n + 2 coils, less what the grinding takes (half the wire's section, on each
    // end for less than half a turn) and the short overlaps where coils meet
    let whole = coil_volume(d, mean, n + 2.0);
    assert!(got < whole && got > 0.9 * whole, "{got} against {whole}");
    let flats = run(
        &r,
        &mut s,
        "model.faces",
        json!({"doc": made["doc"], "where": {"type": "plane", "normal": [0, 0, 1]}}),
    );
    let tops: Vec<f64> = ok(&flats)["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["centre"][2].as_f64().unwrap())
        .collect();
    assert!(tops.iter().any(|z| (z - l0).abs() < 1e-6), "{tops:?}");
    let bottoms = run(
        &r,
        &mut s,
        "model.faces",
        json!({"doc": made["doc"], "where": {"type": "plane", "normal": [0, 0, -1]}}),
    );
    assert!(
        ok(&bottoms)["faces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["centre"][2].as_f64().unwrap().abs() < 1e-6)
    );
}

#[test]
fn a_closed_compression_spring_is_the_wire_of_its_coils() {
    let (r, mut s) = setup();
    let (d, mean, n, l0) = (2.0, 16.0, 5.0, 30.0);
    let made = make(
        &r,
        &mut s,
        "compression_spring",
        json!({"wire_diameter": d, "mean_diameter": mean, "active_coils": n,
               "free_length": l0, "ends": "closed"}),
    );
    let got = volume(&made);
    let e = 1.05 * d;
    let p = (l0 - d - 2.0 * e) / n;
    assert!((param(&made, "pitch") - p).abs() < 1e-9);
    // the wire of every coil, less the overlaps where the coils meet (each less than the volume
    // of a quarter of a turn of wire)
    let whole = coil_volume(d, mean, n + 2.0);
    assert!(
        got <= whole && got > whole - 2.0 * coil_volume(d, mean, 0.25),
        "{got} against {whole}"
    );
    // the wire's length as the read-out says, against pi d^2 / 4 times it
    let length = made["results"]["wire_length"]["value"].as_f64().unwrap();
    assert!(
        rel(
            length,
            helix_length(mean, p, n) + helix_length(mean, e, 2.0)
        ) < 1e-12
    );
    assert!(rel(got, disc(d) * length) < 0.05, "{got}");
}

#[test]
fn an_extension_spring_is_its_close_wound_body_and_two_loops() {
    let (r, mut s) = setup();
    let (d, mean, n) = (1.0, 10.0, 10.0);
    let made = make(
        &r,
        &mut s,
        "extension_spring",
        json!({"wire_diameter": d, "mean_diameter": mean, "active_coils": n}),
    );
    let got = volume(&made);
    // the body and two loops of a turn each, less the short pieces where the loops meet the body
    let whole = coil_volume(d, mean, n + 2.0);
    assert!(
        got < whole && got > whole - coil_volume(d, mean, 0.2),
        "{got} against {whole}"
    );
    let body = made["results"]["body_length"]["value"].as_f64().unwrap();
    assert!(rel(body, (n + 1.0) * d) < 1e-12);
}

#[test]
fn a_torsion_spring_has_two_straight_legs_along_its_tangents() {
    let (r, mut s) = setup();
    let (d, mean, n, l1, l2) = (1.5, 12.0, 4.25, 25.0, 15.0);
    let made = make(
        &r,
        &mut s,
        "torsion_spring",
        json!({"wire_diameter": d, "mean_diameter": mean, "body_coils": n,
               "leg1": l1, "leg2": l2}),
    );
    let got = volume(&made);
    // the body and the two legs (straight wire), less where each leg starts inside the coil's end
    let whole = coil_volume(d, mean, n) + disc(d) * (l1 + l2);
    assert!((got - whole).abs() < disc(d) * d, "{got} against {whole}");
    // the legs leave along the tangent: their round ends are l1 back from the start (-Y at +X)
    // and l2 on from the end
    let ends = run(
        &r,
        &mut s,
        "model.faces",
        json!({"doc": made["doc"], "where": {"type": "plane"}}),
    );
    let faces = ok(&ends)["faces"].as_array().unwrap().clone();
    let at = |f: &Value, i: usize| f["centre"][i].as_f64().unwrap();
    let r_ = mean / 2.0;
    assert!(
        faces
            .iter()
            .any(|f| (at(f, 0) - r_).abs() < 1e-6 && (at(f, 1) + l1).abs() < 1e-6),
        "{faces:?}"
    );
    let a = n * 2.0 * PI;
    let tip = [r_ * a.cos() - l2 * a.sin(), r_ * a.sin() + l2 * a.cos()];
    assert!(
        faces
            .iter()
            .any(|f| (at(f, 0) - tip[0]).abs() < 1e-6 && (at(f, 1) - tip[1]).abs() < 1e-6),
        "{tip:?} in {faces:?}"
    );
    let rate = made["results"]["rate"]["value"].as_f64().unwrap();
    let active = n + (l1 + l2) / (3.0 * PI * mean);
    assert!(
        rel(
            rate,
            206000.0 * d.powi(4) / (64.0 * mean * active) * PI / 180.0
        ) < 1e-12
    );
}

// ------------------------------------------------------------------ the sprocket

#[test]
fn a_sprocket_seats_its_rollers_on_the_pitch_circle_p_over_sin_180_over_z() {
    let (r, mut s) = setup();
    let (p, d1, z, w, bore) = (12.7, 7.92, 17.0, 7.0, 20.0);
    let made = make(
        &r,
        &mut s,
        "sprocket",
        json!({"chain_pitch": p, "roller_diameter": d1, "teeth": z, "tooth_width": w,
               "bore": bore}),
    );
    let pitch_d = p / (PI / z).sin();
    assert!((param(&made, "pitch_diameter") - pitch_d).abs() < 1e-9);
    // the roller seats: arcs whose centres are the rollers', on the pitch circle, a pitch apart
    let seat = param(&made, "seat_radius");
    // ISO 606: between 0.505 d1 and 0.505 d1 + 0.069 d1^(1/3)
    assert!(seat > 0.505 * d1 && seat < 0.505 * d1 + 0.069 * d1.cbrt());
    let seats = edges(
        &r,
        &mut s,
        &made,
        json!({"type": "circle", "radius": seat, "at": {"axis": "z", "value": 0.0}}),
    );
    assert_eq!(seats.len(), z as usize);
    let mut centres: Vec<(f64, f64)> = seats
        .iter()
        .map(|e| {
            let c = &e["circle_centre"];
            (c[0].as_f64().unwrap(), c[1].as_f64().unwrap())
        })
        .collect();
    for (x, y) in &centres {
        assert!((x.hypot(*y) - pitch_d / 2.0).abs() < 1e-6, "{x} {y}");
    }
    centres.sort_by(|a, b| a.1.atan2(a.0).total_cmp(&b.1.atan2(b.0)));
    for w2 in centres.windows(2) {
        let chord = (w2[1].0 - w2[0].0).hypot(w2[1].1 - w2[0].1);
        assert!((chord - p).abs() < 1e-6, "{chord}");
    }
    // the tip as the read-out says, between the ISO 606 limits
    let tip = made["results"]["tip_diameter"]["value"].as_f64().unwrap();
    let (lo, hi) = (pitch_d + p * (1.0 - 1.6 / z) - d1, pitch_d + 1.25 * p - d1);
    assert!(tip > lo && tip < hi, "{lo} {tip} {hi}");
    assert_eq!(
        edges(
            &r,
            &mut s,
            &made,
            json!({"type": "circle", "radius": tip / 2.0, "at": {"axis": "z", "value": w}}),
        )
        .len(),
        z as usize
    );
    // the solid lies between the tip disc and the disc under the seats, less the bore
    let got = volume(&made);
    assert!(got < (disc(tip) - disc(bore)) * w);
    assert!(got > (disc(pitch_d - 2.0 * seat) - disc(bore)) * w);
}

// ------------------------------------------------------------------ the commands

#[test]
fn generator_kinds_are_listed_with_their_parameters_and_refused_with_a_parameters_name() {
    let (r, mut s) = setup();
    let all = run(&r, &mut s, "catalog.list", json!({}));
    let kinds = ok(&all)["kinds"].as_array().unwrap().clone();
    let spur = kinds.iter().find(|k| k["id"] == "spur_gear").unwrap();
    assert_eq!(spur["generator"], true);
    assert_eq!(spur["group"], "Gears");
    assert_eq!(spur["verified"], "unverified");
    let module = spur["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "module")
        .unwrap();
    assert_eq!(module["unit"], "mm");
    assert!(module["min"].is_number() && module["max"].is_number() && module["what"].is_string());
    let gears = run(&r, &mut s, "catalog.list", json!({"group": "gears"}));
    let ids: Vec<&str> = ok(&gears)["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["spur_gear", "helical_gear", "internal_gear", "rack"]);
    // "spring" finds the three spring generators, and since P2 the spring pins and the spring
    // washer of the tables too
    let q = run(&r, &mut s, "catalog.list", json!({"query": "spring"}));
    let found: Vec<&str> = ok(&q)["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["id"].as_str().unwrap())
        .collect();
    assert_eq!(found.len(), 6, "{found:?}");
    assert_eq!(
        found.iter().filter(|id| id.ends_with("_spring")).count(),
        3,
        "{found:?}"
    );
    // a size asks for a table's kinds only
    let m8 = run(&r, &mut s, "catalog.list", json!({"size": "M8"}));
    assert!(
        ok(&m8)["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .all(|k| k["generator"].is_null())
    );
    // the read-out of a gear with the defaults filled in
    let d = run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "spur_gear", "params": {"module": 3, "teeth": 25}}),
    );
    let d = ok(&d);
    assert_eq!(d["values"]["face_width"], 20.0);
    assert!((d["results"]["pitch_diameter"]["value"].as_f64().unwrap() - 75.0).abs() < 1e-12);
    assert!((d["results"]["tip_diameter"]["value"].as_f64().unwrap() - 81.0).abs() < 1e-12);
    assert!((d["results"]["root_diameter"]["value"].as_f64().unwrap() - 67.5).abs() < 1e-12);
    assert_eq!(d["source"]["summary"], "ISO 53 (formulas applied)");
    assert_eq!(d["verified"], "unverified");
    // refusals name the parameter
    let bad = |s: &mut Session, args: Value| -> Value {
        let v = run(&r, s, "catalog.make", args);
        assert_eq!(v["ok"], false, "{v}");
        v["error"].clone()
    };
    let e = bad(&mut s, json!({"kind": "spur_gear", "params": {"teeth": 2}}));
    assert_eq!(e["details"]["param"], "teeth");
    let e = bad(
        &mut s,
        json!({"kind": "spur_gear", "params": {"module": 2.2}}),
    );
    assert_eq!(e["details"]["param"], "module");
    let e = bad(&mut s, json!({"kind": "spur_gear", "size": "M8"}));
    assert_eq!(e["code"], "invalid_input");
    let e = bad(&mut s, json!({"kind": "iso4017", "params": {"teeth": 20}}));
    assert_eq!(e["code"], "invalid_input");
    let e = bad(&mut s, json!({"kind": "iso4017"}));
    assert_eq!(e["code"], "missing_size");
    let e = bad(&mut s, json!({"kind": "bevel_gear"}));
    assert_eq!(e["code"], "not_made_yet");
    assert!(e["message"].as_str().unwrap().contains("not made yet"));
    let e = bad(
        &mut s,
        json!({"kind": "sprocket", "params": {"tip_diameter": 200}}),
    );
    assert_eq!(e["details"]["param"], "tip_diameter");
    // nothing half made was left open
    let docs = run(&r, &mut s, "document.list", json!({}));
    assert!(
        ok(&docs)["documents"].as_array().map_or(0, Vec::len) == 0,
        "{docs}"
    );
    // the made part keeps what it was made from
    let made = make(&r, &mut s, "spur_gear", json!({"teeth": 24}));
    let info = run(
        &r,
        &mut s,
        "part.property_list",
        json!({"doc": made["doc"]}),
    );
    let props = ok(&info).to_string();
    assert!(
        props.contains("ISO 53 (formulas applied)") && props.contains("unverified"),
        "{props}"
    );
    assert_eq!(made["title"], "Spur gear m2 z24");
    // the sources registry says which kinds apply a standard's formulas
    let src = run(&r, &mut s, "catalog.sources", json!({"id": "iso53"}));
    assert_eq!(
        ok(&src)["sources"][0]["kinds"],
        json!(["spur_gear", "helical_gear", "rack"])
    );
}

/// The working pressure angle of a pair with shifts: inv a_w = inv a + 2 tan a (x1 + x2) / (z1 + z2),
/// solved here by Newton's method.
fn working_angle(alpha: f64, x: f64, zs: f64) -> f64 {
    let target = inv(alpha) + 2.0 * alpha.tan() * x / zs;
    let mut a = alpha;
    for _ in 0..50 {
        // d(inv a)/da = tan^2 a
        a -= (inv(a) - target) / a.tan().powi(2);
    }
    a
}

#[test]
fn a_gear_pair_gives_its_centre_distance_and_contact_ratio() {
    let (r, mut s) = setup();
    let pair = |s: &mut Session, g1: Value, g2: Value| -> Value {
        let v = run(
            r.as_ref(),
            s,
            "catalog.gear_pair",
            json!({"gear1": g1, "gear2": g2}),
        );
        ok(&v).clone()
    };
    let (m, z1, z2) = (2.0, 20.0, 40.0);
    let p = pair(
        &mut s,
        json!({"kind": "spur_gear", "params": {"module": m, "teeth": z1}}),
        json!({"kind": "spur_gear", "params": {"module": m, "teeth": z2}}),
    );
    let alpha = 20f64.to_radians();
    assert!((p["centre_distance"].as_f64().unwrap() - m * (z1 + z2) / 2.0).abs() < 1e-9);
    let contact = |ra1: f64, rb1: f64, ra2: f64, rb2: f64, a: f64, aw: f64| {
        ((ra1 * ra1 - rb1 * rb1).sqrt() + (ra2 * ra2 - rb2 * rb2).sqrt() - a * aw.sin())
            / (PI * m * alpha.cos())
    };
    let (rb1, rb2) = (m * z1 / 2.0 * alpha.cos(), m * z2 / 2.0 * alpha.cos());
    let eps = contact(m * z1 / 2.0 + m, rb1, m * z2 / 2.0 + m, rb2, 60.0, alpha);
    assert!(
        (p["contact_ratio"].as_f64().unwrap() - eps).abs() < 1e-9,
        "{p}"
    );
    assert!((p["ratio"].as_f64().unwrap() - 2.0).abs() < 1e-12);
    // shifted: the centre distance grows by the working angle
    let (x1, x2) = (0.3, 0.2);
    let p = pair(
        &mut s,
        json!({"kind": "spur_gear", "params": {"module": m, "teeth": z1, "shift": x1}}),
        json!({"kind": "spur_gear", "params": {"module": m, "teeth": z2, "shift": x2}}),
    );
    let aw = working_angle(alpha, x1 + x2, z1 + z2);
    let a = m * (z1 + z2) / 2.0 * alpha.cos() / aw.cos();
    assert!(
        (p["centre_distance"].as_f64().unwrap() - a).abs() < 1e-9,
        "{p}"
    );
    let eps = contact(
        m * z1 / 2.0 + m * (1.0 + x1),
        rb1,
        m * z2 / 2.0 + m * (1.0 + x2),
        rb2,
        a,
        aw,
    );
    assert!(
        (p["contact_ratio"].as_f64().unwrap() - eps).abs() < 1e-9,
        "{p}"
    );
    // a pinion in a ring: the difference of the pitch radii
    let p = pair(
        &mut s,
        json!({"kind": "spur_gear", "params": {"module": m, "teeth": 18}}),
        json!({"kind": "internal_gear", "params": {"module": m, "teeth": 60}}),
    );
    assert!((p["centre_distance"].as_f64().unwrap() - m * (60.0 - 18.0) / 2.0).abs() < 1e-9);
    assert_eq!(p["turns_same_way"], true);
    // different modules do not mesh
    let v = run(
        &r,
        &mut s,
        "catalog.gear_pair",
        json!({"gear1": {"kind": "spur_gear", "params": {"module": 2}},
               "gear2": {"kind": "spur_gear", "params": {"module": 3}}}),
    );
    assert_eq!(v["error"]["code"], "gears_do_not_mesh");
    // two made gears, read from their documents
    let g1 = make(
        &r,
        &mut s,
        "spur_gear",
        json!({"module": 1, "teeth": 15, "face_width": 5}),
    );
    let g2 = make(
        &r,
        &mut s,
        "spur_gear",
        json!({"module": 1, "teeth": 45, "face_width": 5}),
    );
    let p = pair(&mut s, json!({"doc": g1["doc"]}), json!({"doc": g2["doc"]}));
    assert!((p["centre_distance"].as_f64().unwrap() - 30.0).abs() < 1e-9);
}

#[test]
fn a_gear_pair_in_an_assembly_puts_the_second_gear_at_the_centre_distance() {
    let (r, mut s) = setup();
    let dir = std::env::temp_dir().join(format!("sf-catalog-gears-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    let p1 = json!({"module": 2, "teeth": 14, "face_width": 6, "bore": 6, "shift": 0.3});
    let p2 = json!({"module": 2, "teeth": 30, "face_width": 6, "bore": 8});
    for (p, file) in [(&p1, "pinion"), (&p2, "wheel")] {
        let v = run(
            &r,
            &mut s,
            "catalog.make",
            json!({"kind": "spur_gear", "params": p, "path": file}),
        );
        let made = ok(&v).clone();
        s.close_document(made["doc"].as_str().unwrap());
    }
    let asm = ok(&run(&r, &mut s, "assembly.new", json!({})))["doc"].clone();
    let mut names = Vec::new();
    for (file, at) in [
        ("pinion.sforge", [0.0, 0.0, 0.0]),
        ("wheel.sforge", [80.0, 30.0, 5.0]),
    ] {
        let placed = ok(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"doc": asm, "path": file, "position": at}),
        ))
        .clone();
        names.push(placed["name"].as_str().unwrap().to_owned());
    }
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"doc": asm, "occurrence": names[0]}),
    ));
    let v = run(
        &r,
        &mut s,
        "catalog.gear_pair",
        json!({"gear1": {"kind": "spur_gear", "params": p1},
               "gear2": {"kind": "spur_gear", "params": p2},
               "assembly": asm, "component1": names[0], "component2": names[1]}),
    );
    let p = ok(&v).clone();
    let a = p["centre_distance"].as_f64().unwrap();
    // the shifted pair stands further apart than m (z1 + z2) / 2 = 44
    let alpha = 20f64.to_radians();
    let aw = working_angle(alpha, 0.3, 44.0);
    assert!((a - 44.0 * alpha.cos() / aw.cos()).abs() < 1e-9);
    let info = ok(&run(&r, &mut s, "assembly.info", json!({"doc": asm}))).clone();
    let occ = info["occurrences"].as_array().unwrap();
    let at = |i: usize| -> Vec<f64> {
        occ[i]["placement"]["position"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    let (g1, g2) = (at(0), at(1));
    // flush on their bottom faces, their axes the centre distance apart
    assert!((g2[2] - g1[2]).abs() < 1e-6, "{g1:?} {g2:?} {p}");
    assert!(
        ((g2[0] - g1[0]).hypot(g2[1] - g1[1]) - a).abs() < 1e-6,
        "{g1:?} {g2:?} {p}"
    );
    assert_eq!(p["placed"].as_array().unwrap().len(), 3, "{p}");
    std::fs::remove_dir_all(&dir).ok();
}
