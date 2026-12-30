#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Motion studies driven as an agent drives them: a four-bar linkage and an offset slider and
//! crank built from real parts with revolute joints, the crank driven by a law of time, and the
//! positions, speeds and joint turns read off the table compared with the closed-form loop
//! equations, worked out here from the link lengths alone (circle intersection for the four-bar,
//! x = a cos t + sqrt(l^2 - (a sin t - e)^2) for the slider), not from the code under test.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-motion-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, first: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", first));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

/// A link 12 wide and 4 thick with holes of radius 4 at (0, 0) and (len, 0): its origin is the
/// centre of the first hole.
fn link(r: &CommandRegistry, s: &mut Session, file: &str, len: f64) {
    make_part(
        r,
        s,
        file,
        json!({"a": len + 12.0, "b": 12, "c": 4, "origin": [-6, -6, 0]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [0, 0, -1]}),
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [len, 0, -1]}),
        ],
    );
}

fn place(r: &CommandRegistry, s: &mut Session, file: &str, at: [f64; 3], turn_deg: f64) {
    let v = ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": file, "position": at}),
    ))
    .clone();
    let name = v["name"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            v["occurrences"]
                .as_array()
                .and_then(|a| a.last())
                .and_then(|o| o["name"].as_str().map(str::to_owned))
        })
        .unwrap();
    if turn_deg != 0.0 {
        ok(&run(
            r,
            s,
            "assembly.move",
            json!({"occurrence": name, "rotate": {"axis": [0, 0, 1], "angle_deg": turn_deg}}),
        ));
    }
}

fn hole(occurrence: &str, x: f64) -> Value {
    json!({"occurrence": occurrence, "face": {"near": [x + 4.0, 0, 2]}})
}

fn revolute(r: &CommandRegistry, s: &mut Session, name: &str, a: Value, b: Value) {
    let v = run(
        r,
        s,
        "assembly.joint",
        json!({"kind": "revolute", "name": name, "a": a, "b": b}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
}

/// The sign of a turn about the crank's joint axis seen from +z: +1 when the axis points up.
fn crank_sign(r: &CommandRegistry, s: &mut Session) -> f64 {
    let js = ok(&run(r, s, "assembly.joints", json!({}))).clone();
    let j = js["joints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == "Crank")
        .unwrap()
        .clone();
    let z = j["axis"]["direction"][2].as_f64().unwrap();
    assert!((z.abs() - 1.0).abs() < 1e-9, "the crank turns about z: {j}");
    z.signum()
}

// ------------------------------------------------------------------ four-bar

const D: f64 = 60.0; // ground
const A: f64 = 20.0; // crank
const B: f64 = 60.0; // coupler
const C: f64 = 50.0; // rocker

/// The coupler-rocker pin of the four-bar for a crank angle (radians, from +x, seen from +z),
/// on the side of the line from the crank pin to the rocker pivot where it starts (the left).
fn four_bar_c(theta: f64) -> [f64; 2] {
    let p = [A * theta.cos(), A * theta.sin()];
    let q = [D, 0.0];
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let dist = (dx * dx + dy * dy).sqrt();
    let along = (B * B - C * C + dist * dist) / (2.0 * dist);
    let h = (B * B - along * along).sqrt();
    let (ux, uy) = (dx / dist, dy / dist);
    [p[0] + along * ux - h * uy, p[1] + along * uy + h * ux]
}

fn four_bar(r: &CommandRegistry, s: &mut Session) {
    // the ground: a plate whose top is z = 0, with pins of radius 4 at (0, 0) and (D, 0)
    make_part(
        r,
        s,
        "ground",
        json!({"a": D + 40.0, "b": 40, "c": 5, "origin": [-20, -20, -5]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "origin": [0, 0, -5]}),
            json!({"kind": "cylinder", "a": 4, "b": 30, "origin": [D, 0, -5]}),
        ],
    );
    link(r, s, "crank", A);
    link(r, s, "coupler", B);
    link(r, s, "rocker", C);
    ok(&run(r, s, "assembly.new", json!({})));
    let c0 = four_bar_c(0.0);
    place(r, s, "ground.sforge", [0.0, 0.0, 0.0], 0.0);
    place(r, s, "crank.sforge", [0.0, 0.0, 0.0], 0.0);
    place(
        r,
        s,
        "coupler.sforge",
        [A, 0.0, 4.0],
        (c0[1]).atan2(c0[0] - A).to_degrees(),
    );
    place(
        r,
        s,
        "rocker.sforge",
        [D, 0.0, 0.0],
        (c0[1]).atan2(c0[0] - D).to_degrees(),
    );
    let pin = |x: f64| json!({"occurrence": "ground:1", "face": {"near": [x + 4.0, 0, 10]}});
    revolute(r, s, "Crank", pin(0.0), hole("crank:1", 0.0));
    revolute(r, s, "Rocker", pin(D), hole("rocker:1", 0.0));
    revolute(r, s, "Knee", hole("crank:1", A), hole("coupler:1", 0.0));
    revolute(r, s, "Elbow", hole("coupler:1", B), hole("rocker:1", C));
}

fn study_four_bar(law: Value, steps: usize) -> Value {
    json!({"drivers": [{"joint": "Crank", "law": law}], "duration": 1.0, "steps": steps,
           "points": [{"occurrence": "coupler:1", "point": [B, 0, 2], "name": "C"},
                      {"occurrence": "crank:1", "point": [A, 0, 2], "name": "B"}]})
}

fn xyz(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|k| v[k].as_f64().unwrap())
}

fn joint_of<'a>(t: &'a Value, name: &str) -> &'a Value {
    t["joints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == name)
        .unwrap()
}

fn series(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
fn a_four_bar_driven_at_the_crank_closes_its_loop_as_the_circle_intersection_says() {
    let (r, mut s, _) = project("fourbar");
    four_bar(&r, &mut s);
    let sign = crank_sign(&r, &mut s);
    let steps = 36;
    let t = ok(&run(
        &r,
        &mut s,
        "assembly.simulate",
        json!({"study": study_four_bar(json!({"kind": "constant", "rate": 360}), steps)}),
    ))
    .clone();
    assert!(t["failed"].is_null(), "{}", t["failed"]);
    assert_eq!(t["rows"], steps + 1);
    let times = series(&t["times"]);
    let pc = &t["points"][0];
    let pb = &t["points"][1];
    let rocker0 = (four_bar_c(0.0)[1]).atan2(four_bar_c(0.0)[0] - D);
    let crank = series(&joint_of(&t, "Crank")["turn"]);
    let rocker = series(&joint_of(&t, "Rocker")["turn"]);
    let mut worst: f64 = 0.0;
    for (k, time) in times.iter().enumerate() {
        // the crank turns 360 degrees a second, counted from where the joint was made
        assert!((crank[k] - 360.0 * time).abs() < 1e-6, "{k}: {}", crank[k]);
        let theta = sign * 2.0 * PI * time;
        let b = xyz(&pb["position"][k]);
        assert!(
            (b[0] - A * theta.cos()).abs() < 1e-4 && (b[1] - A * theta.sin()).abs() < 1e-4,
            "{k}: crank pin {b:?}"
        );
        let c = xyz(&pc["position"][k]);
        let want = four_bar_c(theta);
        let off = ((c[0] - want[0]).powi(2) + (c[1] - want[1]).powi(2)).sqrt();
        worst = worst.max(off);
        assert!(off < 1e-3, "{k}: coupler pin {c:?}, the loop says {want:?}");
        assert!(
            (c[2] - 6.0).abs() < 1e-4,
            "{k}: the coupler stays at its height"
        );
        // the rocker's turn about its own pin, seen the way its joint measures it
        let psi = (want[1]).atan2(want[0] - D) - rocker0;
        let measured = (rocker[k] * sign).to_radians();
        let diff = (measured - psi + PI).rem_euclid(2.0 * PI) - PI;
        assert!(diff.abs() < 1e-5, "{k}: rocker {measured} against {psi}");
    }
    assert!(worst < 1e-3);
    // the crank pin goes round at a x omega; the coupler pin's speed follows the derivative of
    // the closed form (central difference of the formula with a tiny step here)
    // on a circle the differences are known exactly: a central difference over two steps of
    // phase phi gives a omega sin(phi) / phi, the three-point one at the ends
    // a |-3 + 4 e^(i phi) - e^(2 i phi)| / (2 h)
    let speed_b = series(&pb["speed"]);
    let h = times[1] - times[0];
    let phi = 2.0 * PI * h;
    let inside = A * 2.0 * PI * phi.sin() / phi;
    let (re, im) = (
        -3.0 + 4.0 * phi.cos() - (2.0 * phi).cos(),
        4.0 * phi.sin() - (2.0 * phi).sin(),
    );
    let ends = A * (re * re + im * im).sqrt() / (2.0 * h);
    for (k, v) in speed_b.iter().enumerate() {
        let want = if k == 0 || k == steps { ends } else { inside };
        assert!(
            (v - want).abs() < 1e-3,
            "{k}: crank pin speed {v} against {want}"
        );
    }
    let speed_c = series(&pc["speed"]);
    for k in [3usize, 9, 18, 27] {
        let h = 1e-6;
        let (p, q) = (
            four_bar_c(sign * 2.0 * PI * (times[k] - h)),
            four_bar_c(sign * 2.0 * PI * (times[k] + h)),
        );
        let exact = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt() / (2.0 * h);
        assert!(
            (speed_c[k] - exact).abs() < 0.02 * exact.max(10.0),
            "{k}: coupler pin speed {} against {exact}",
            speed_c[k]
        );
    }
    // nothing was changed by the run
    let info = ok(&run(&r, &mut s, "assembly.joints", json!({}))).clone();
    assert_eq!(joint_of(&info, "Crank")["value"], 0.0);
}

// ------------------------------------------------------------------ slider and crank

const SA: f64 = 20.0; // crank
const SL: f64 = 70.0; // rod
const SE: f64 = 5.0; // offset of the slide line

fn slider_x(theta: f64) -> f64 {
    SA * theta.cos() + (SL * SL - (SA * theta.sin() - SE).powi(2)).sqrt()
}

/// d x / d theta of the slider, by hand.
fn slider_dx(theta: f64) -> f64 {
    let k = SA * theta.sin() - SE;
    -SA * theta.sin() - k * SA * theta.cos() / (SL * SL - k * k).sqrt()
}

fn slider_crank(r: &CommandRegistry, s: &mut Session) {
    // the ground: a plate (top at z = 0), a pin at the origin, and a fence whose face y = e - 6
    // faces +y, for the slider's side to run on
    make_part(
        r,
        s,
        "frame",
        json!({"a": 200, "b": 60, "c": 5, "origin": [-40, -30, -5]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "origin": [0, 0, -5]}),
            json!({"a": 140, "b": 10, "c": 10, "origin": [30, SE - 16.0, 0]}),
        ],
    );
    link(r, s, "arm", SA);
    link(r, s, "rod", SL);
    // the slider: 20 x 12 x 4 with its hole at its origin
    make_part(
        r,
        s,
        "slider",
        json!({"a": 20, "b": 12, "c": 4, "origin": [-10, -6, 0]}),
        &[json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [0, 0, -1]})],
    );
    ok(&run(r, s, "assembly.new", json!({})));
    let x0 = slider_x(0.0);
    place(r, s, "frame.sforge", [0.0, 0.0, 0.0], 0.0);
    place(r, s, "arm.sforge", [0.0, 0.0, 0.0], 0.0);
    place(
        r,
        s,
        "rod.sforge",
        [SA, 0.0, 4.0],
        SE.atan2(x0 - SA).to_degrees(),
    );
    place(r, s, "slider.sforge", [x0, SE, 0.0], 0.0);
    revolute(
        r,
        s,
        "Crank",
        json!({"occurrence": "frame:1", "face": {"near": [4, 0, 10]}}),
        hole("arm:1", 0.0),
    );
    revolute(r, s, "Knee", hole("arm:1", SA), hole("rod:1", 0.0));
    revolute(
        r,
        s,
        "Wrist",
        hole("rod:1", SL),
        json!({"occurrence": "slider:1", "face": {"near": [4, 0, 2]}}),
    );
    let v = run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Guide", "offset": 0,
               "a": {"occurrence": "frame:1", "face": {"near": [100, SE - 6.0, 5]}},
               "b": {"occurrence": "slider:1", "face": {"near": [0, -6, 2]}}}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
}

#[test]
fn a_slider_and_crank_slides_and_speeds_as_the_formula_says() {
    let (r, mut s, _) = project("slidercrank");
    slider_crank(&r, &mut s);
    let sign = crank_sign(&r, &mut s);
    let steps = 72;
    let t = ok(&run(
        &r,
        &mut s,
        "assembly.simulate",
        json!({"study": {"drivers": [{"joint": "Crank", "law": {"kind": "constant", "rate": 360}}],
                         "duration": 1.0, "steps": steps,
                         "points": [{"occurrence": "slider:1", "point": [0, 0, 2], "name": "Slider"}]}}),
    ))
    .clone();
    assert!(t["failed"].is_null(), "{}", t["failed"]);
    let times = series(&t["times"]);
    let p = &t["points"][0];
    let speed = series(&p["speed"]);
    for (k, time) in times.iter().enumerate() {
        let theta = sign * 2.0 * PI * time;
        let at = xyz(&p["position"][k]);
        assert!(
            (at[0] - slider_x(theta)).abs() < 1e-3,
            "{k}: slider at {} where the formula says {}",
            at[0],
            slider_x(theta)
        );
        assert!((at[1] - SE).abs() < 1e-4, "{k}: off its line {at:?}");
        let v = xyz(&p["velocity"][k]);
        let want = slider_dx(theta) * sign * 2.0 * PI;
        // central differences over 5 degree steps: well under 1 % of the largest speed
        assert!(
            (v[0] - want).abs() < 0.01 * 2.0 * PI * SA * 1.2,
            "{k}: slider speed {} against {want}",
            v[0]
        );
        assert!((speed[k] - v[0].abs()).abs() < 1e-3);
    }
    // the stroke is the difference of the extreme positions, (l + a)^2 - e^2 and (l - a)^2 - e^2
    let xs: Vec<f64> = (0..times.len())
        .map(|k| xyz(&p["position"][k])[0])
        .collect();
    let most = xs.iter().copied().fold(f64::MIN, f64::max);
    let least = xs.iter().copied().fold(f64::MAX, f64::min);
    let stroke = ((SL + SA).powi(2) - SE * SE).sqrt() - ((SL - SA).powi(2) - SE * SE).sqrt();
    assert!(
        (most - least - stroke).abs() < 0.2,
        "stroke {} against {stroke}",
        most - least
    );
}

// ------------------------------------------------------------------ laws, keeping, CSV, time

#[test]
fn laws_the_kept_study_its_csv_and_a_pose_at_a_time() {
    let (r, mut s, dir) = project("keep");
    four_bar(&r, &mut s);
    let sign = crank_sign(&r, &mut s);
    // a harmonic law: the crank swings 60 degrees either side, once a second
    let study = study_four_bar(
        json!({"kind": "harmonic", "amplitude": 60, "frequency": 1}),
        24,
    );
    ok(&run(
        &r,
        &mut s,
        "assembly.motion_set",
        json!({"study": study}),
    ));
    let kept = ok(&run(&r, &mut s, "assembly.motion", json!({}))).clone();
    assert_eq!(kept["study"]["steps"], 24);
    assert_eq!(kept["joints"].as_array().unwrap().len(), 4);
    let t = ok(&run(&r, &mut s, "assembly.simulate", json!({"csv": true}))).clone();
    let times = series(&t["times"]);
    let crank = series(&joint_of(&t, "Crank")["turn"]);
    let rate = series(&joint_of(&t, "Crank")["turn_rate"]);
    for (k, time) in times.iter().enumerate() {
        let want = 60.0 * (2.0 * PI * time).sin();
        assert!(
            (crank[k] - want).abs() < 1e-6,
            "{k}: {} against {want}",
            crank[k]
        );
        // d/dt = 60 x 2 pi cos(2 pi t); 15 degree steps of the phase leave about 1 % (ends 3 %)
        let dw = 60.0 * 2.0 * PI * (2.0 * PI * time).cos();
        assert!(
            (rate[k] - dw).abs() < 0.04 * 60.0 * 2.0 * PI,
            "{k}: {} against {dw}",
            rate[k]
        );
        let c = xyz(&t["points"][0]["position"][k]);
        let want = four_bar_c(sign * want.to_radians());
        assert!((c[0] - want[0]).abs() < 1e-3 && (c[1] - want[1]).abs() < 1e-3);
    }
    // the CSV has a header, one line per row, and the numbers of the answer
    let csv = t["csv"].as_str().unwrap();
    let lines: Vec<&str> = csv.trim_end().split("\r\n").collect();
    assert_eq!(lines.len(), 26);
    let head: Vec<&str> = lines[0].split(',').collect();
    assert_eq!(head[0], "time (s)");
    let col = head.iter().position(|h| *h == "C x (mm)").unwrap();
    let row6: Vec<f64> = lines[7]
        .split(',')
        .map(|x| x.parse::<f64>().unwrap())
        .collect();
    assert!((row6[0] - 0.25).abs() < 1e-12);
    assert!((row6[col] - xyz(&t["points"][0]["position"][6])[0]).abs() < 1e-8);
    // written to a file too
    let e = ok(&run(
        &r,
        &mut s,
        "assembly.motion_export",
        json!({"path": "four-bar"}),
    ))
    .clone();
    let written = std::fs::read_to_string(dir.join("four-bar.csv")).unwrap();
    assert_eq!(written, csv);
    assert_eq!(e["rows"], 25);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.motion_export",
            json!({"path": "four-bar.csv"}),
        )),
        "file_exists"
    );
    // at a quarter second the crank stands at 60 degrees, and everything is where the loop says
    let v = ok(&run(
        &r,
        &mut s,
        "assembly.motion_at",
        json!({"time": 0.26}),
    ))
    .clone();
    assert!((v["time"].as_f64().unwrap() - 0.25).abs() < 1e-12);
    let js = ok(&run(&r, &mut s, "assembly.joints", json!({}))).clone();
    assert!((joint_of(&js, "Crank")["value"].as_f64().unwrap() - 60.0).abs() < 1e-6);
    let theta = sign * 60f64.to_radians();
    let at = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let crank_occ = at["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "crank:1")
        .unwrap();
    let turned = crank_occ["placement"]["rotation"]["angle_deg"]
        .as_f64()
        .unwrap()
        * crank_occ["placement"]["rotation"]["axis"][2]
            .as_f64()
            .unwrap();
    assert!(
        (turned.to_radians() - theta).abs() < 1e-6,
        "the crank stands at {turned} degrees"
    );
    // the study is kept in the file
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "linkage"}),
    ));
    ok(&run(&r, &mut s, "document.close", json!({"discard": true})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "linkage.sforge"}),
    ));
    let kept = ok(&run(&r, &mut s, "assembly.motion", json!({}))).clone();
    assert_eq!(kept["study"]["drivers"][0]["law"]["kind"], "harmonic");
    ok(&run(
        &r,
        &mut s,
        "assembly.motion_set",
        json!({"clear": true}),
    ));
    assert!(ok(&run(&r, &mut s, "assembly.motion", json!({})))["study"].is_null());
    assert_eq!(
        code(&run(&r, &mut s, "assembly.simulate", json!({}))),
        "no_study"
    );
}

#[test]
fn a_study_that_does_not_fit_the_assembly_is_refused() {
    let (r, mut s, _) = project("refuse");
    four_bar(&r, &mut s);
    let bad = |law: Value, joint: &str, duration: f64| json!({"study": {"drivers": [{"joint": joint, "law": law}], "duration": duration, "steps": 4}});
    let c = json!({"kind": "constant", "rate": 10});
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.simulate",
            bad(c.clone(), "Nope", 1.0)
        )),
        "unknown_joint"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.simulate",
            bad(c.clone(), "Crank", 0.0)
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.motion_set",
            bad(
                json!({"kind": "ramp", "from": 0, "to": 10, "start": 1, "end": 1}),
                "Crank",
                1.0
            )
        )),
        "invalid_input"
    );
    let slide = json!({"study": {"drivers": [{"joint": "Crank", "quantity": "slide", "law": c}],
                                 "duration": 1, "steps": 2}});
    assert_eq!(
        code(&run(&r, &mut s, "assembly.simulate", slide)),
        "invalid_input"
    );
}
