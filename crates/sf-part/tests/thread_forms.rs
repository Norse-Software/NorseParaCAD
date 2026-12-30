#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Threads with a tolerance class (ISO 965-1) and tapered pipe threads (NPT, R, Rc), called the
//! way an agent calls them. What is checked is the part that comes out, against volumes and
//! radii worked out here from the standards' own formulas (written again in this file, not taken
//! from the crate), and the limits against values of the standard's table.
//!
//! The volume a thread takes out is found by slices: at the height z along the thread and the
//! radius r, a helical groove takes the share `w(r, z) / P` of the circle, w its width there
//! (whatever the hand, the number of starts or the phase), so the volume is the sum of
//! `2 pi r share dr dz`. The thread's ends (where the groove stops part way round) are what is
//! left over; they are under a turn's groove.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn rebuild_text(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({}))).to_string()
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

/// A shaft of diameter `d`, 30 long, standing on the origin along +Z.
fn shaft(d: f64) -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": d / 2.0, "b": 30}),
    ));
    (r, s)
}

/// A block 40 x 40 x 20 with a through hole of diameter `d` at (20, 20).
fn drilled(d: f64) -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20.0, 20.0], "radius": 1.0}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_hole",
        json!({"sketch_id": sk, "diameter": d}),
    ));
    (r, s)
}

fn thread_on(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let mut a = json!({"face": {"where": {"type": "cylinder"}}});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    run(r, s, "feature.add_thread", a)
}

/// Whether there is material at a point of the part: a small ball there meets it.
fn solid_at(s: &mut Session, p: [f64; 3]) -> bool {
    let (_, built) = sf_part::commands::rebuilt(s, None).unwrap();
    let part = built.shape().unwrap();
    let r = 0.01;
    let ball = sf_kernel::sphere(r, p).unwrap();
    let v = sf_kernel::boolean(&part, &ball, sf_kernel::BoolOp::Intersect)
        .and_then(|both| both.properties())
        .map_or(0.0, |p| p.volume);
    let full = 4.0 / 3.0 * PI * r.powi(3);
    assert!(
        v < 0.05 * full || v > 0.95 * full,
        "the probe at {p:?} is on a surface ({v} of {full})"
    );
    v > 0.5 * full
}

/// The sum of `2 pi r share(z, r) dr dz` over 0 <= z <= `length`, `r_lo` <= r <= `r_hi`.
fn by_slices(length: f64, r_lo: f64, r_hi: f64, share: impl Fn(f64, f64) -> f64) -> f64 {
    let (nz, nr) = (300, 1500);
    let (dz, dr) = (length / f64::from(nz), (r_hi - r_lo) / f64::from(nr));
    let mut v = 0.0;
    for i in 0..nz {
        let z = (f64::from(i) + 0.5) * dz;
        for j in 0..nr {
            let r = r_lo + (f64::from(j) + 0.5) * dr;
            v += 2.0 * PI * r * share(z, r).clamp(0.0, 1.0) * dr * dz;
        }
    }
    v
}

// ---------------------------------------------------------------- ISO 965-1, written again here

const TAN30: f64 = 0.577_350_269_189_625_8;

/// es (bolt) or EI (nut) in mm.
fn deviation(pos: char, p: f64) -> f64 {
    1e-3 * match pos {
        'g' => -(15.0 + 11.0 * p),
        'f' => -(30.0 + 11.0 * p),
        'e' => -(50.0 + 11.0 * p),
        'G' => 15.0 + 11.0 * p,
        _ => 0.0,
    }
}

/// Td2 of grade 6 in mm, d in the range 5.6 to 11.2.
fn td2_6(p: f64) -> f64 {
    1e-3 * 90.0 * p.powf(0.4) * (5.6_f64 * 11.2).sqrt().powf(0.1)
}

/// Td of grade 6 in mm.
fn td_6(p: f64) -> f64 {
    1e-3 * (180.0 * p.powf(2.0 / 3.0) - 3.15 / p.sqrt())
}

/// TD1 of grade 6 in mm (pitch 1 mm and over).
fn td1_6(p: f64) -> f64 {
    1e-3 * 230.0 * p.powf(0.7)
}

/// The space between the ridges of a bolt whose ridge is `w_root` wide at `root` and narrows by
/// 2 tan 30 for every mm out, as a share of the pitch, at r (0 below the root, 1 past the crest).
fn bolt_groove(r: f64, root: f64, crest: f64, w_root: f64, p: f64) -> f64 {
    if r < root {
        0.0
    } else if r > crest {
        1.0
    } else {
        1.0 - (w_root - (r - root) * 2.0 * TAN30) / p
    }
}

#[test]
fn a_bolt_class_6g_turns_the_shaft_to_the_middle_of_the_major_zone_and_moves_the_flanks_in() {
    let (d, p, length) = (10.0, 1.5, 15.0);
    let es = deviation('g', p);
    // the profile moved in to the middle of the pitch zone, the crest at the middle of the major one
    let shift = (es - td2_6(p) / 2.0) / 2.0;
    let root = (d - 1.082_532 * p) / 2.0 + shift;
    let crest = (d + es - td_6(p) / 2.0) / 2.0;
    let want = by_slices(length, 0.0, d / 2.0, |_, r| {
        bolt_groove(r, root, crest, 0.75 * p, p)
    });
    let basic_want = by_slices(length, 0.0, d / 2.0, |_, r| {
        bolt_groove(r, (d - 1.082_532 * p) / 2.0, d / 2.0, 0.75 * p, p)
    });
    let full = PI * 25.0 * 30.0;
    let (r6, mut s6) = shaft(d);
    ok(&thread_on(
        &r6,
        &mut s6,
        json!({"standard": "M10", "length": length, "modelled": true, "tolerance_class": "6g"}),
    ));
    let got = full - volume(&r6, &mut s6);
    let (rb, mut sb) = shaft(d);
    ok(&thread_on(
        &rb,
        &mut sb,
        json!({"standard": "M10", "length": length, "modelled": true}),
    ));
    let basic = full - volume(&rb, &mut sb);
    assert!(near(got, want, 1.5e-2), "6g: {got} against {want}");
    assert!(
        near(basic, basic_want, 1.5e-2),
        "basic: {basic} against {basic_want}"
    );
    // what the class adds (the turned crest and the thinner ridge), the ends cancelling out
    let (extra, extra_want) = (got - basic, want - basic_want);
    assert!(
        extra > 0.0 && near(extra, extra_want, 0.1),
        "{extra} against {extra_want}"
    );
    // in the middle of a ridge (+X, half a pitch past a groove): metal just under the turned crest,
    // none just over it, where the basic thread still has its crest
    let z = 4.0 * p + p / 2.0;
    assert!(solid_at(&mut s6, [crest - 0.02, 0.0, z]));
    assert!(!solid_at(&mut s6, [crest + 0.02, 0.0, z]));
    assert!(solid_at(&mut sb, [crest + 0.02, 0.0, z]));
    // past the thread the shaft is whole
    assert!(solid_at(&mut s6, [d / 2.0 - 0.02, 0.0, length + 2.0]));
    // the noted thread says the class, and so does the cosmetic callout
    let t = ok(&run(&r6, &mut s6, "part.threads", json!({}))).clone();
    assert_eq!(t["threads"][0]["tolerance_class"], "6g");
    assert_eq!(t["threads"][0]["form"]["callout"], "M10-6g");
    let (rc, mut sc) = shaft(d);
    ok(&thread_on(
        &rc,
        &mut sc,
        json!({"standard": "M10", "tolerance_class": "6g", "left_hand": true}),
    ));
    let t = ok(&run(&rc, &mut sc, "part.threads", json!({}))).clone();
    assert_eq!(t["threads"][0]["cosmetic"][0]["callout"], "M10-6g LH");
}

#[test]
fn a_nut_class_6h_opens_the_hole_to_the_middle_of_the_minor_zone_and_moves_the_flanks_out() {
    // drilled a little under the usual 8.5, so that the opening to the class's minor shows
    let (d, p, drill) = (10.0, 1.5, 8.4);
    let d1 = d - 1.082_532 * p;
    let bore = (d1 + td1_6(p) / 2.0) / 2.0;
    let shift = 1.32 * td2_6(p) / 4.0;
    let (r_in, r_out) = (d1 / 2.0 + shift, d / 2.0 + shift);
    // the nut's groove is the bolt's ridge: 0.75 P wide at the nut's minor diameter
    let share = |r: f64, r_in: f64, r_out: f64, bore: f64| {
        if r < bore.max(r_in) {
            1.0
        } else if r > r_out {
            0.0
        } else {
            (0.75 * p - (r - r_in) * 2.0 * TAN30) / p
        }
    };
    let want = by_slices(20.0, drill / 2.0, r_out + 0.1, |_, r| {
        share(r, r_in, r_out, bore)
    });
    let basic_want = by_slices(20.0, drill / 2.0, d / 2.0 + 0.1, |_, r| {
        share(r, d1 / 2.0, d / 2.0, 0.0)
    });
    let (r6, mut s6) = drilled(drill);
    let before = volume(&r6, &mut s6);
    ok(&thread_on(
        &r6,
        &mut s6,
        json!({"standard": "M10", "modelled": true, "tolerance_class": "6H"}),
    ));
    let got = before - volume(&r6, &mut s6);
    let (rb, mut sb) = drilled(drill);
    ok(&thread_on(
        &rb,
        &mut sb,
        json!({"standard": "M10", "modelled": true}),
    ));
    let basic = before - volume(&rb, &mut sb);
    // (under the slices by up to a third of a turn: the groove stops short of the far end)
    assert!(
        got < want && near(got, want, 3.5e-2),
        "6H: {got} against {want}"
    );
    assert!(basic < basic_want && near(basic, basic_want, 3.5e-2));
    let (extra, extra_want) = (got - basic, want - basic_want);
    assert!(
        extra > 0.0 && near(extra, extra_want, 0.1),
        "{extra} against {extra_want}"
    );
    // between the grooves (+X half a pitch past one: the nut's ridge) the wall stands at the
    // middle of the minor zone; without the class it is the drill's
    let z = 4.0 * p + p / 2.0;
    assert!(!solid_at(&mut s6, [20.0 + bore - 0.03, 20.0, z]));
    assert!(solid_at(&mut s6, [20.0 + bore + 0.03, 20.0, z]));
    assert!(solid_at(&mut sb, [20.0 + bore - 0.03, 20.0, z]));
}

#[test]
fn the_limits_of_a_class_are_those_of_the_standard_table() {
    // ISO 965-1 table values (mm): M10 6g d 9.732-9.968, d2 8.862-8.994; M10 6H D2 9.026-9.206,
    // D1 8.376-8.676; M6 6g d 5.794-5.974, d2 5.212-5.324; M6 6H D1 4.917-5.153, D2 5.350-5.500.
    // The formulas give the values before the table's rounding: within 10 micrometres.
    let cases: &[(&str, f64, &str, &str, f64, f64)] = &[
        ("M10", 10.0, "6g", "major", 9.732, 9.968),
        ("M10", 10.0, "6g", "pitch", 8.862, 8.994),
        ("M10", 10.0, "6H", "pitch", 9.026, 9.206),
        ("M6", 6.0, "6g", "major", 5.794, 5.974),
        ("M6", 6.0, "6g", "pitch", 5.212, 5.324),
        ("M6", 6.0, "6H", "pitch", 5.350, 5.500),
    ];
    check_limits(cases);
}

#[test]
fn the_minor_limits_of_a_nut_class_are_those_of_the_standard_table() {
    // TD1 of grade 6 is 230 P^0.7 from 1 mm pitch (433 P - 190 P^1.22 below): M10 6H D1
    // 8.376-8.676 (TD1 300), M6 6H D1 4.917-5.153 (TD1 236, the formula's 230 rounded up)
    check_limits(&[
        ("M10", 10.0, "6H", "minor", 8.376, 8.676),
        ("M6", 6.0, "6H", "minor", 4.917, 5.153),
    ]);
}

#[allow(clippy::type_complexity)]
fn check_limits(cases: &[(&str, f64, &str, &str, f64, f64)]) {
    for &(size, d, class, which, lo, hi) in cases {
        let (r, mut s) = if class.ends_with('H') {
            drilled(if d > 8.0 { 8.5 } else { 5.0 })
        } else {
            shaft(d)
        };
        ok(&thread_on(
            &r,
            &mut s,
            json!({"standard": size, "tolerance_class": class}),
        ));
        let t = ok(&run(&r, &mut s, "part.threads", json!({}))).clone();
        let th = t["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["purpose"] == "face");
        let lim = &th.unwrap()["form"]["limits"];
        let (got_lo, got_hi) = (
            lim[format!("{which}_min")].as_f64().unwrap(),
            lim[format!("{which}_max")].as_f64().unwrap(),
        );
        assert!(
            (got_lo - lo).abs() < 0.01 && (got_hi - hi).abs() < 0.01,
            "{size} {class} {which}: {got_lo}-{got_hi} against {lo}-{hi}"
        );
    }
}

#[test]
fn a_class_that_does_not_fit_the_thread_or_the_face_is_refused_in_words() {
    let cases = [
        (
            json!({"standard": "M10", "tolerance_class": "6H"}),
            "the class of a nut",
        ),
        (
            json!({"standard": "M10", "tolerance_class": "6x"}),
            "not a thread tolerance class",
        ),
        (
            json!({"standard": "M10", "tolerance_class": "5g"}),
            "crest grade 4, 6 or 8",
        ),
        (
            json!({"standard": "M10", "tolerance_class": "g"}),
            "not a thread tolerance class",
        ),
    ];
    for (args, words) in cases {
        let (r, mut s) = shaft(10.0);
        ok(&thread_on(&r, &mut s, args.clone()));
        let text = rebuild_text(&r, &mut s);
        assert!(text.contains(words), "{args}: {text}");
    }
    let (r, mut s) = shaft(25.4 * 0.5);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "1/2-13 UNC", "tolerance_class": "6g"}),
    ));
    assert!(rebuild_text(&r, &mut s).contains("worked out for metric threads"));
}

// ---------------------------------------------------------------- tapered pipe threads

/// 1/2 NPT by ASME B1.20.1 (in mm): the pipe's outside diameter, the pitch, the pitch diameter
/// at the small end E0, the thread height, the flat at crest and root, the effective length L2
/// and the pitch diameter at the opening of a fitting E1 (L1 = 0.320 in).
struct Npt {
    od: f64,
    p: f64,
    e0: f64,
    h: f64,
    flat: f64,
    l2: f64,
    e1: f64,
}

fn npt_half() -> Npt {
    let (d, p) = (0.840, 1.0 / 14.0);
    let e0 = d - (0.05 * d + 1.1) * p;
    Npt {
        od: d * 25.4,
        p: p * 25.4,
        e0: e0 * 25.4,
        h: 0.8 * p * 25.4,
        flat: 2.0 * 0.033 * p * 25.4 * TAN30,
        l2: (0.8 * d + 6.8) * p * 25.4,
        e1: (e0 + 0.320 / 16.0) * 25.4,
    }
}

#[test]
fn an_npt_thread_on_a_pipe_is_cut_on_a_cone_growing_one_in_sixteen_from_the_small_end() {
    let n = npt_half();
    assert!((n.e0 - 19.264).abs() < 0.001, "E0 {}", n.e0); // 0.75843 in
    let length = 9.0;
    let crest = |z: f64| (n.e0 + n.h) / 2.0 + z / 32.0;
    let root = |z: f64| (n.e0 - n.h) / 2.0 + z / 32.0;
    let want = by_slices(length, 0.0, n.od / 2.0, |z, r| {
        bolt_groove(r, root(z), crest(z), n.p - n.flat, n.p)
    });
    let (r, mut s) = shaft(n.od);
    let full = volume(&r, &mut s);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "NPT 1/2", "length": length, "modelled": true}),
    ));
    let got = full - volume(&r, &mut s);
    assert!(near(got, want, 1.5e-2), "{got} against {want}");
    // the radius at both ends: in the middle of a ridge (+X, half a pitch past a groove) metal
    // just under the crest of the cone there, none just over it; at the root of a groove (+X, a
    // whole pitch) metal just under the root, none just over it
    for turn in [0.0, 3.0] {
        let z = turn * n.p + n.p / 2.0;
        assert!(solid_at(&mut s, [crest(z) - 0.03, 0.0, z]), "crest at {z}");
        assert!(!solid_at(&mut s, [crest(z) + 0.03, 0.0, z]), "crest at {z}");
        let z = (turn + 1.0) * n.p;
        assert!(solid_at(&mut s, [root(z) - 0.03, 0.0, z]), "root at {z}");
        assert!(!solid_at(&mut s, [root(z) + 0.03, 0.0, z]), "root at {z}");
    }
    // the crest at the far end is the small end's plus the length over 32: further out than at
    // the start by more than the probe's step
    assert!(crest(3.0 * n.p + n.p / 2.0) - crest(n.p / 2.0) > 0.15);
    assert!(!solid_at(&mut s, [crest(n.p / 2.0) + 0.1, 0.0, n.p / 2.0]));
    assert!(solid_at(
        &mut s,
        [crest(n.p / 2.0) + 0.1, 0.0, 3.0 * n.p + n.p / 2.0]
    ));
    // left blank the length is the effective thread L2, and part.threads says so
    let (r2, mut s2) = shaft(n.od);
    ok(&thread_on(&r2, &mut s2, json!({"standard": "1/2 NPT"})));
    let t = ok(&run(&r2, &mut s2, "part.threads", json!({}))).clone();
    let form = &t["threads"][0]["form"];
    assert!(
        (form["length"].as_f64().unwrap() - n.l2).abs() < 1e-6,
        "{form}"
    );
    assert_eq!(form["tapered"], true);
    assert!((form["start_diameters"]["pitch"].as_f64().unwrap() - n.e0).abs() < 1e-6);
    assert_eq!(t["threads"][0]["cosmetic"][0]["callout"], "NPT 1/2");
}

#[test]
fn an_npt_thread_in_a_fitting_narrows_from_its_opening() {
    let n = npt_half();
    // drilled under the tap drill (18.26), so that the opening to the minor cone shows
    let drill = 18.0;
    let major = |z: f64| (n.e1 + n.h) / 2.0 - z / 32.0;
    let minor = |z: f64| (n.e1 - n.h) / 2.0 - z / 32.0;
    let want = by_slices(n.l2, drill / 2.0, major(0.0) + 0.1, |z, r| {
        if r < minor(z) {
            1.0
        } else if r > major(z) {
            0.0
        } else {
            (n.p - n.flat - (r - minor(z)) * 2.0 * TAN30) / n.p
        }
    });
    let (r, mut s) = drilled(drill);
    let before = volume(&r, &mut s);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "NPT 1/2", "modelled": true}),
    ));
    let got = before - volume(&r, &mut s);
    // under the slices by less than half a turn of the groove: it stops short of the far end (so
    // that it never reaches the bottom of a blind hole), as a parallel thread's does. A turn of the
    // groove is the bolt's ridge (P h / 2 in area) carried round at about the pitch radius.
    let turn = n.p * n.h / 2.0 * 2.0 * PI * n.e1 / 2.0;
    assert!(
        got < want && want - got < 0.5 * turn,
        "{got} against {want} (a turn {turn})"
    );
    // near the opening, between the grooves (+X half a pitch past one: the nut's ridge), the
    // hole is opened to the minor cone, wider than the drill
    let z = n.p / 2.0;
    assert!(minor(z) > drill / 2.0 + 0.05);
    assert!(!solid_at(&mut s, [20.0 + minor(z) - 0.03, 20.0, z]));
    assert!(solid_at(&mut s, [20.0 + minor(z) + 0.03, 20.0, z]));
    // the bottom of a groove (the bolt's ridge, +X at a whole pitch): open just under the major
    // cone, metal just over it, near both ends
    for turn in [1.0, 6.0] {
        let z = turn * n.p;
        assert!(
            !solid_at(&mut s, [20.0 + major(z) - 0.03, 20.0, z]),
            "major at {z}"
        );
        assert!(
            solid_at(&mut s, [20.0 + major(z) + 0.03, 20.0, z]),
            "major at {z}"
        );
    }
    // deeper in the minor cone is inside the drill, and between the grooves the wall is the drill's
    let z = 6.0 * n.p + n.p / 2.0;
    assert!(minor(z) < drill / 2.0 - 0.05);
    assert!(solid_at(&mut s, [20.0 + drill / 2.0 + 0.03, 20.0, z]));
    assert!(!solid_at(&mut s, [20.0 + drill / 2.0 - 0.03, 20.0, z]));
}

#[test]
fn a_tapered_thread_winds_by_its_hand_and_its_starts_like_a_parallel_one() {
    let n = npt_half();
    let mid = |z: f64| n.e0 / 2.0 + z / 32.0;
    let made = |extra: Value| {
        let (r, mut s) = shaft(n.od);
        let mut a = json!({"standard": "NPT 1/2", "length": 9, "modelled": true});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        ok(&thread_on(&r, &mut s, a));
        (r, s)
    };
    // a quarter turn on (+Y) a right-hand groove has climbed a quarter pitch, a left-hand one has
    // come down a quarter pitch: half a pitch apart, a groove against a ridge
    let z = 2.0 * n.p + n.p / 4.0;
    let (rr, mut right) = made(json!({}));
    let (rl, mut left) = made(json!({"left_hand": true}));
    assert!(!solid_at(&mut right, [0.0, mid(z), z]), "right: a groove");
    assert!(solid_at(&mut left, [0.0, mid(z), z]), "left: a ridge");
    // two starts: lead two pitches, the second start half a turn behind; at -X a one-start
    // groove has climbed half a pitch, the two-start has a groove back at the height of the start's
    let (r2, mut two) = made(json!({"starts": 2}));
    let z = 3.0 * n.p;
    assert!(
        solid_at(&mut right, [-mid(z), 0.0, z]),
        "one start: a ridge"
    );
    assert!(
        !solid_at(&mut two, [-mid(z), 0.0, z]),
        "two starts: a groove"
    );
    let full = PI * (n.od / 2.0).powi(2) * 30.0;
    let v = |r: &CommandRegistry, s: &mut Session| full - volume(r, s);
    let (vr, vl, v2) = (v(&rr, &mut right), v(&rl, &mut left), v(&r2, &mut two));
    assert!(near(vl, vr, 1e-3), "{vl} against {vr}");
    assert!(near(v2, vr, 2e-2), "{v2} against {vr}");
}

#[test]
fn r_and_rc_are_iso_7_on_the_sizes_of_g_and_go_on_a_pipe_and_in_a_fitting() {
    // R 1/2: the G 1/2 profile (major 20.955 at the gauge plane, 14 to the inch), the gauge
    // plane 8.2 in from the small end, the useful length 13.2
    let (d, p, gauge) = (20.955, 25.4 / 14.0, 8.2);
    let crest = |z: f64| d / 2.0 - gauge / 32.0 + z / 32.0;
    let (r, mut s) = shaft(d);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "R 1/2", "modelled": true}),
    ));
    // (the crest cone meets the pipe's surface at the gauge plane: probe before it)
    for turn in [0.0, 3.0] {
        let z = turn * p + p / 2.0;
        assert!(crest(z) + 0.05 < d / 2.0);
        assert!(solid_at(&mut s, [crest(z) - 0.03, 0.0, z]), "crest at {z}");
        assert!(!solid_at(&mut s, [crest(z) + 0.03, 0.0, z]), "crest at {z}");
    }
    let t = ok(&run(&r, &mut s, "part.threads", json!({}))).clone();
    assert!((t["threads"][0]["form"]["length"].as_f64().unwrap() - 13.2).abs() < 1e-9);
    // past the useful length the pipe is whole again
    assert!(solid_at(&mut s, [d / 2.0 - 0.03, 0.0, 15.0]));
    // the wrong one for the face is refused, in words that name the right one
    let (r, mut s) = shaft(d);
    ok(&thread_on(&r, &mut s, json!({"standard": "Rc 1/2"})));
    assert!(rebuild_text(&r, &mut s).contains("a pipe takes R 1/2"));
    let (r, mut s) = drilled(18.6);
    ok(&thread_on(&r, &mut s, json!({"standard": "R 1/2"})));
    assert!(rebuild_text(&r, &mut s).contains("a hole takes Rc 1/2"));
    // Rc in a fitting: the major diameter of G at the opening
    let (r, mut s) = drilled(18.6);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "Rc 1/2", "modelled": true}),
    ));
    let major = |z: f64| d / 2.0 - z / 32.0;
    let z = p;
    assert!(!solid_at(&mut s, [20.0 + major(z) - 0.03, 20.0, z]));
    assert!(solid_at(&mut s, [20.0 + major(z) + 0.03, 20.0, z]));
    // a class means nothing on a tapered thread, and a pipe of the wrong size is refused
    let (r, mut s) = shaft(d);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "R 1/2", "tolerance_class": "6g"}),
    ));
    assert!(rebuild_text(&r, &mut s).contains("no tolerance class"));
    let (r, mut s) = shaft(30.0);
    ok(&thread_on(&r, &mut s, json!({"standard": "NPT 1/2"})));
    assert!(rebuild_text(&r, &mut s).contains("is cut on a pipe of"));
}
