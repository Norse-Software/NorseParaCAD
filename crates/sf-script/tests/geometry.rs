#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The toolkit against formulas, without the old program: volumes of what is built, what
//! transforms do, what scripts may and may not ask for.

use std::f64::consts::PI;

use sf_script::{Limits, RhaiHost};

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-12)
}

fn build(source: &str) -> sf_script::geometry::Solid {
    sf_kernel::init();
    let host = RhaiHost::new(Limits::code_feature());
    host.build_solid(source, &[])
        .unwrap_or_else(|e| panic!("{source}: {e}"))
        .solid
        .unwrap_or_else(|| panic!("{source} made nothing"))
}

fn volume(source: &str) -> f64 {
    build(&format!("result({source});")).volume().unwrap()
}

fn refused(source: &str) -> String {
    sf_kernel::init();
    RhaiHost::new(Limits::code_feature())
        .build_solid(source, &[])
        .map(|_| ())
        .expect_err(source)
        .to_string()
}

#[test]
fn volumes_of_what_is_built_are_the_formulas() {
    assert!(near(volume("box(10, 20, 30)"), 6000.0, 1e-12));
    assert!(near(volume("box(10, 20, 30, true)"), 6000.0, 1e-12));
    assert!(near(volume("cylinder(5, 12)"), PI * 25.0 * 12.0, 1e-12));
    assert!(near(
        volume("cone(8, 3, 10)"),
        PI * 10.0 / 3.0 * (64.0 + 24.0 + 9.0),
        1e-12
    ));
    assert!(near(
        volume("sphere(12.5)"),
        4.0 / 3.0 * PI * 12.5_f64.powi(3),
        1e-12
    ));
    assert!(near(
        volume("torus(20, 4)"),
        2.0 * PI * PI * 20.0 * 16.0,
        1e-12
    ));
    assert!(near(
        volume("tube(10, 7, 25)"),
        PI * (100.0 - 49.0) * 25.0,
        1e-12
    ));
    // a bar from one point to another: its section times how far it is
    assert!(near(
        volume("rod([0, 0, 0], [30, -40, 50], 5)"),
        PI * 25.0 * (900.0_f64 + 1600.0 + 2500.0).sqrt(),
        1e-12
    ));
    assert!(near(
        volume("beam([0, 0, 0], [250, 0, 175], 40, 120)"),
        40.0 * 120.0 * (250.0_f64.powi(2) + 175.0_f64.powi(2)).sqrt(),
        1e-12
    ));
    // a profile pushed up, tapered outward by an angle: a frustum
    assert!(near(
        volume("circle(7).extrude(20)"),
        PI * 49.0 * 20.0,
        1e-12
    ));
    let r2 = 15.0 + 25.0 * 8.0_f64.to_radians().tan();
    assert!(near(
        volume("circle(15).extrude(25, 8)"),
        PI * 25.0 / 3.0 * (225.0 + 15.0 * r2 + r2 * r2),
        1e-9
    ));
    assert!(near(
        volume("regular(6, 10).extrude(8)"),
        3.0 * 3.0_f64.sqrt() / 2.0 * 100.0 * 8.0,
        1e-9
    ));
    // a profile turned about an axis: the area times the way its middle travels (Pappus)
    assert!(near(
        volume("rect(10, 20, false).move(15, 0).revolve(360, \"y\")"),
        2.0 * PI * 20.0 * 200.0,
        1e-9
    ));
    assert!(near(
        volume("rect(10, 20, false).move(15, 0).revolve(90)"),
        0.25 * 2.0 * PI * 20.0 * 200.0,
        1e-9
    ));
    // the defaults: centred, a full turn, about y
    assert!(near(
        volume("rect(10, 20, false).move(15, 0).revolve()"),
        2.0 * PI * 20.0 * 200.0,
        1e-9
    ));
    let r = build("result(rect(10, 20).extrude(1));").bbox().unwrap();
    assert!(
        near(r[0], -5.0, 1e-6) && near(r[3], 5.0, 1e-6) && near(r[1], -10.0, 1e-6),
        "{r:?}"
    );
    let full = build("result(cylinder(3, 20).move(25, 0, 0).repeat_around(8));")
        .bbox()
        .unwrap();
    assert!(
        near(full[0], -28.0, 1e-6)
            && near(full[3], 28.0, 1e-6)
            && near(full[1], -28.0, 1e-6)
            && near(full[4], 28.0, 1e-6),
        "{full:?}"
    );
    let turned = build("result(rect(10, 20, false).move(15, 0).revolve());")
        .bbox()
        .unwrap();
    assert!(
        near(turned[0], -25.0, 1e-6)
            && near(turned[3], 25.0, 1e-6)
            && near(turned[2], -25.0, 1e-6)
            && turned[1].abs() < 1e-6
            && near(turned[4], 20.0, 1e-6),
        "{turned:?}"
    );
    // carried along a straight path, and along a helix (its length is the hypotenuse of a turn)
    assert!(near(
        volume("circle(5).sweep(path([[0, 0, 0], [0, 0, 100]]))"),
        PI * 25.0 * 100.0,
        1e-9
    ));
    let turns = 60.0 / 20.0;
    let length = ((2.0 * PI * 30.0 * turns).powi(2) + 60.0_f64.powi(2)).sqrt();
    assert!(near(
        volume("circle(3).sweep(helix(30, 20, 60))"),
        PI * 9.0 * length,
        2e-3
    ));
}

#[test]
fn what_is_done_to_a_solid_changes_what_it_should() {
    let b = |s: &str| build(&format!("result({s});"));
    let v = |s: &str| b(s).volume().unwrap();
    let bbox = |s: &str| b(s).bbox().unwrap();
    // moving and turning keep the volume
    assert!(near(v("box(10, 20, 30).rotate(\"z\", 90)"), 6000.0, 1e-12));
    let r = bbox("box(10, 20, 30).rotate(\"z\", 90)");
    assert!(near(r[3] - r[0], 20.0, 1e-6) && near(r[4] - r[1], 10.0, 1e-6));
    // a mirror in yz puts what was at +x at -x
    let m = bbox("box(10, 20, 30).move(5, 0, 0).mirror(\"yz\")");
    assert!(near(m[0], -15.0, 1e-6) && near(m[3], -5.0, 1e-6), "{m:?}");
    let about = bbox("box(10, 20, 30).mirror(\"yz\", [50, 0, 0])");
    assert!(
        near(about[0], 90.0, 1e-6) && near(about[3], 100.0, 1e-6),
        "{about:?}"
    );
    // scale cubes the volume; about a point it keeps that point where it is
    assert!(near(
        v("box(10, 20, 30).scale(2.5)"),
        6000.0 * 15.625,
        1e-12
    ));
    let s = bbox("box(10, 20, 30).scale(0.5, [10, 20, 30])");
    assert!(
        near(s[3], 10.0, 1e-6) && near(s[4], 20.0, 1e-6) && near(s[5], 30.0, 1e-6),
        "{s:?}"
    );
    // the middle of the box goes where it is sent
    let to = b("box(10, 20, 30).move_to(100, 50, 0)").centre().unwrap();
    assert!(
        near(to[0], 100.0, 1e-9) && near(to[1], 50.0, 1e-9) && to[2].abs() < 1e-9,
        "{to:?}"
    );
    // moving by fewer numbers moves by 0 in the rest
    let one = bbox("box(1, 1, 1).move(5)");
    assert!(near(one[0], 5.0, 1e-6) && one[1].abs() < 1e-6);
    let two = bbox("box(1, 1, 1).move(5, 7)");
    assert!(near(two[1], 7.0, 1e-6) && two[2].abs() < 1e-6);
    // copies
    assert!(near(
        v("cylinder(5, 30).repeat(5, 20)"),
        5.0 * PI * 25.0 * 30.0,
        1e-9
    ));
    assert_eq!(
        b("cylinder(5, 30).repeat(5, 20)")
            .shape
            .unwrap()
            .properties()
            .unwrap()
            .solids,
        5
    );
    assert!(
        near(v("box(10, 10, 10).repeat(4, 10)"), 4000.0, 1e-9),
        "copies that touch are one body"
    );
    assert!(
        near(v("box(5, 5, 5).repeat(1.9, 10)"), 125.0, 1e-9),
        "a count of 1.9 is 1"
    );
    assert!(
        near(
            v("cylinder(3, 20).move(25, 0, 0).repeat_around(8)"),
            8.0 * PI * 9.0 * 20.0,
            1e-9
        ),
        "a full turn does not double up"
    );
    assert_eq!(
        b("cylinder(3, 20).move(25, 0, 0).repeat_around(8)")
            .shape
            .unwrap()
            .properties()
            .unwrap()
            .solids,
        8
    );
    assert_eq!(
        b("cylinder(3, 20).move(25, 0, 0).repeat_around(5, \"z\", 90)")
            .shape
            .unwrap()
            .properties()
            .unwrap()
            .solids,
        5
    );
    let arc = bbox("cylinder(3, 20).move(25, 0, 0).repeat_around(5, \"z\", 90)");
    // from (25, 0) round to (0, 25), each copy 3 across
    assert!(
        near(arc[0], -3.0, 1e-6)
            && near(arc[1], -3.0, 1e-6)
            && near(arc[3], 28.0, 1e-6)
            && near(arc[4], 28.0, 1e-6),
        "{arc:?}"
    );
    // putting together and taking apart
    assert!(near(
        v("box(10, 10, 10) + box(10, 10, 10).move(5)"),
        1500.0,
        1e-9
    ));
    assert!(near(
        v("box(10, 10, 10) - box(10, 10, 10).move(5)"),
        500.0,
        1e-9
    ));
    assert!(near(
        v("box(10, 10, 10) & box(10, 10, 10).move(5)"),
        500.0,
        1e-9
    ));
    assert!(near(
        v("union([box(10, 10, 10), [box(10, 10, 10).move(5), box(10, 10, 10).move(10)]])"),
        2000.0,
        1e-9
    ));
    assert!(near(
        v("box(10, 10, 10).fuse(box(10, 10, 10).move(5))"),
        1500.0,
        1e-9
    ));
    assert!(near(
        v("box(30, 30, 30).cut([box(10, 10, 10), box(10, 10, 10).move(20, 20, 20)])"),
        27000.0 - 2000.0,
        1e-9
    ));
    // a rounded or cut edge takes away at most a prism along each edge (the corners, where
    // three meet, take away less than three of them)
    let edges = 4.0 * (30.0 + 20.0 + 10.0);
    let fillet = v("box(30, 20, 10).fillet(2)");
    assert!(
        fillet < 6000.0 && fillet > 6000.0 - (1.0 - PI / 4.0) * 4.0 * edges,
        "{fillet}"
    );
    let chamfer = v("box(30, 20, 10).chamfer(1)");
    assert!(
        chamfer < 6000.0 && chamfer > 6000.0 - 0.5 * edges,
        "{chamfer}"
    );
}

#[test]
fn an_empty_solid_stays_empty_and_joins_to_what_it_is_joined_to() {
    let host = RhaiHost::new(Limits::code_feature());
    sf_kernel::init();
    let nothing = host.build_solid("result(union([]));", &[]).unwrap();
    assert!(nothing.solid.is_none());
    let joined = host
        .build_solid("let a = union([]); result(a + box(1, 2, 3));", &[])
        .unwrap();
    assert!(near(joined.solid.unwrap().volume().unwrap(), 6.0, 1e-12));
    let cut = host
        .build_solid("let a = union([]); result(a - box(1, 2, 3));", &[])
        .unwrap();
    assert!(cut.solid.is_none());
    let kept = host
        .build_solid("let a = union([]); result(box(1, 2, 3) - a);", &[])
        .unwrap();
    assert!(near(kept.solid.unwrap().volume().unwrap(), 6.0, 1e-12));
    assert!(near(
        host.build_solid("let a = union([]); result(a.move(1, 2, 3));", &[])
            .unwrap()
            .solid
            .map_or(0.0, |s| s.volume().unwrap()),
        0.0,
        1e-12
    ));
}

#[test]
fn a_script_hands_back_its_solid_with_result_or_in_body() {
    sf_kernel::init();
    let host = RhaiHost::new(Limits::code_feature());
    let r = host
        .build_solid("result(box(1, 1, 1)); result(box(2, 2, 2));", &[])
        .unwrap();
    assert!(
        near(r.solid.unwrap().volume().unwrap(), 8.0, 1e-12),
        "the last one counts"
    );
    let b = host.build_solid("let body = box(1, 2, 3);", &[]).unwrap();
    assert!(near(b.solid.unwrap().volume().unwrap(), 6.0, 1e-12));
    let both = host
        .build_solid("let body = box(1, 1, 1); result(box(3, 1, 1));", &[])
        .unwrap();
    assert!(
        near(both.solid.unwrap().volume().unwrap(), 3.0, 1e-12),
        "result wins"
    );
    assert!(host.build_solid("let x = 1;", &[]).unwrap().solid.is_none());
    let logged = host
        .build_solid(
            "print(\"hello\"); log(\"n\", 3); result(box(1, 1, 1));",
            &[],
        )
        .unwrap();
    assert_eq!(logged.log, ["hello", "n 3"]);
    // variables the host gives are in scope
    let vars = vec![("width".to_owned(), sf_script::Value::Float(7.0))];
    let w = host
        .build_solid("result(box(width, 1, 1));", &vars)
        .unwrap();
    assert!(near(w.solid.unwrap().volume().unwrap(), 7.0, 1e-12));
}

#[test]
fn what_cannot_be_built_is_refused_with_the_old_words_and_the_line() {
    for (source, said) in [
        ("result(tube(5, 7, 10));", "inner radius must be smaller"),
        ("result(tube(5, 5, 10));", "inner radius must be smaller"),
        (
            "result(rod([1, 2, 3], [1, 2, 3], 2));",
            "the two ends are the same point",
        ),
        ("result(circle(0));", "a circle needs a positive radius"),
        (
            "result(polygon([[0, 0], [1, 1]]));",
            "three points at least",
        ),
        ("result(regular(2, 5));", "three sides at least"),
        ("result(path([[0, 0, 0]]));", "two points at least"),
        (
            "result(helix(0, 5, 5));",
            "positive radius, pitch and height",
        ),
        (
            "result(cylinder(5, 10, \"w\"));",
            "an axis is 'x', 'y' or 'z', not 'w'",
        ),
        (
            "result(cylinder(5, 10, [0, 0, 0]));",
            "an axis cannot be zero length",
        ),
        (
            "result(box(1, 1, 1).mirror(\"ab\"));",
            "a mirror plane is 'xy', 'yz' or 'xz'",
        ),
        (
            "result(box(10, 10, 10) - box(20, 20, 20, true));",
            "removed all material",
        ),
        ("result(box(1, 2));", "box"),
        ("result(box(\"a\", 1, 1));", "a number was expected"),
        ("result(rod(1, [0, 0, 1], 1));", "a list was expected"),
        ("result(rod([0, 1], [0, 0, 1], 1));", "three numbers"),
        ("let a = 1;\nresult(circle(5).sweep(a));", "sweep"),
    ] {
        let e = refused(source);
        assert!(e.contains(said), "{source}: {e}");
    }
    let e = refused("let a = 1;\nlet b = 2;\nresult(circle(0));");
    assert!(e.starts_with("line 3: "), "{e}");
}

#[test]
fn a_script_is_stopped_before_the_kernel_is_asked_for_what_no_machine_could_do() {
    for (source, said) in [
        (
            "result(box(1, 1, 1).repeat(10001, 2));",
            "more than a script may make",
        ),
        (
            "result(box(1, 1, 1).repeat_around(10001));",
            "more than a script may make",
        ),
        ("result(helix(10, 1, 5000));", "more than 1000 turns"),
        (
            "let pts = []; for i in 0..100001 { pts.push([i, i % 2]); } result(polygon(pts).extrude(1));",
            "too large",
        ),
    ] {
        let e = refused(source);
        assert!(e.contains(said), "{source}: {e}");
    }
}

#[test]
fn a_fillet_that_does_not_fit_says_so() {
    let e = refused("result(box(30, 20, 10).fillet(12));");
    assert!(e.contains("a fillet of 12 would not fit"), "{e}");
    let e = refused("result(box(30, 20, 10).chamfer(12));");
    assert!(e.contains("a chamfer of 12 would not fit"), "{e}");
}

#[test]
fn an_outline_or_a_path_of_more_points_than_a_script_may_use_is_refused_by_the_toolkit_itself() {
    use sf_script::geometry as geo;
    sf_kernel::init();
    let many: Vec<[f64; 2]> = (0..=geo::MAX_POINTS)
        .map(|i| [i as f64, (i % 2) as f64])
        .collect();
    assert!(
        geo::polygon(&many)
            .unwrap_err()
            .contains("more than a script may use")
    );
    let path: Vec<[f64; 3]> = (0..=geo::MAX_POINTS)
        .map(|i| [i as f64, 0.0, 0.0])
        .collect();
    assert!(
        geo::path(&path, 0.0)
            .unwrap_err()
            .contains("more than a script may use")
    );
    assert!(
        geo::regular(geo::MAX_POINTS as i64 + 1, 1.0)
            .unwrap_err()
            .contains("more than a script may use")
    );
}
