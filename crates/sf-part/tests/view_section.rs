#![allow(clippy::unwrap_used, clippy::expect_used)]
//! view.section and view.style. The part is a box 20 x 10 x 5 from the origin; what a cut leaves
//! and the area of each cap are worked out here by hand from the box's sides, not from the code
//! under test.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_part::commands::ViewLookLink;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    let made = r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"a": 20, "b": 10, "c": 5}),
        )
        .0;
    assert_eq!(made["ok"], json!(true), "{made}");
    (r, s)
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn close(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or(f64::NAN);
    assert!((a - b).abs() < 1e-6 * b.max(1.0), "{a} vs {b}");
}

#[test]
fn one_plane_leaves_the_near_part_and_a_cap_of_the_cross_section() {
    let (r, mut s) = setup();
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": [{"axis": "x", "position": 8}]}),
        )
        .0;
    let res = ok(&out);
    let b = &res["bodies"][0];
    close(&b["volume"], 20.0 * 10.0 * 5.0);
    // x from 0 to 8 stays: 8 x 10 x 5
    close(&b["kept_volume"], 8.0 * 10.0 * 5.0);
    assert_eq!(b["state"], "cut");
    // the cap is the y-z section, 10 x 5
    close(&b["caps"][0]["area"], 50.0);
    // the window is told
    let st = s.ext::<ViewLookLink>().get();
    assert!(st.asked_section);
    assert_eq!(st.section.unwrap().planes.len(), 1);
    // keep above instead: 12 x 10 x 5, the same cap
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": [{"axis": "x", "position": 8, "keep": "above"}]}),
        )
        .0;
    let b = &ok(&out)["bodies"][0];
    close(&b["kept_volume"], 12.0 * 10.0 * 5.0);
    close(&b["caps"][0]["area"], 50.0);
}

#[test]
fn a_quarter_cut_takes_only_what_both_planes_take() {
    let (r, mut s) = setup();
    let planes = json!([{"axis": "x", "position": 8}, {"axis": "y", "position": 4}]);
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": planes, "combine": "all", "caps": "hatch"}),
        )
        .0;
    let b = &ok(&out)["bodies"][0];
    // taken away: x 8 to 20, y 4 to 10: 12 x 6 x 5 = 360 of 1000
    close(&b["kept_volume"], 1000.0 - 12.0 * 6.0 * 5.0);
    // cap on x = 8 where y > 4: 6 x 5; on y = 4 where x > 8: 12 x 5
    close(&b["caps"][0]["area"], 30.0);
    close(&b["caps"][1]["area"], 60.0);
    // any: only x < 8 and y < 4 stays: 8 x 4 x 5; caps 4 x 5 and 8 x 5
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": planes, "combine": "any"}),
        )
        .0;
    let b = &ok(&out)["bodies"][0];
    close(&b["kept_volume"], 8.0 * 4.0 * 5.0);
    close(&b["caps"][0]["area"], 20.0);
    close(&b["caps"][1]["area"], 40.0);
    // three planes, all: an eighth corner (x > 8, y > 4, z > 2) goes: 12 x 6 x 3
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": [{"axis": "x", "position": 8}, {"axis": "y", "position": 4},
                {"axis": "z", "position": 2}], "combine": "all"}),
        )
        .0;
    let b = &ok(&out)["bodies"][0];
    close(&b["kept_volume"], 1000.0 - 12.0 * 6.0 * 3.0);
    // cap on z = 2 where x > 8 and y > 4: 12 x 6
    close(&b["caps"][2]["area"], 72.0);
}

#[test]
fn a_body_left_whole_is_not_cut_and_off_takes_the_cut_away() {
    let (r, mut s) = setup();
    let name = ok(&r
        .call(
            &mut s,
            "view.section",
            json!({"planes": [{"axis": "z", "position": 1}]}),
        )
        .0)["bodies"][0]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = r
        .call(
            &mut s,
            "view.section",
            json!({"planes": [{"axis": "z", "position": 1}], "uncut": [name]}),
        )
        .0;
    let b = &ok(&out)["bodies"][0];
    assert_eq!(b["state"], "uncut");
    close(&b["kept_volume"], 1000.0);
    assert_eq!(
        s.ext::<ViewLookLink>().get().section.unwrap().uncut,
        vec![name]
    );
    let out = r.call(&mut s, "view.section", json!({"off": true})).0;
    assert!(ok(&out)["section"].is_null());
    assert!(s.ext::<ViewLookLink>().get().section.is_none());
}

#[test]
fn bad_sections_are_refused() {
    let (r, mut s) = setup();
    let five: Vec<Value> = (0..5)
        .map(|i| json!({"axis": "x", "position": i}))
        .collect();
    for args in [
        json!({"planes": []}),
        json!({"planes": five}),
        json!({"planes": [{"axis": "w", "position": 1}]}),
        json!({"planes": [{"axis": "x", "position": 1}], "hatch_mm": 0}),
    ] {
        let out = r.call(&mut s, "view.section", args.clone()).0;
        assert_eq!(out["ok"], json!(false), "{args} {out}");
    }
}

#[test]
fn view_style_sets_and_says_the_style() {
    let (r, mut s) = setup();
    let out = r.call(&mut s, "view.style", json!({})).0;
    let res = ok(&out);
    assert_eq!(res["style"], "shaded_edges");
    assert_eq!(res["styles"].as_array().unwrap().len(), 8);
    assert!(!s.ext::<ViewLookLink>().get().asked_style);
    let out = r
        .call(
            &mut s,
            "view.style",
            json!({"style": "hidden_line", "outline": true}),
        )
        .0;
    assert_eq!(ok(&out)["style"], "hidden_line");
    let st = s.ext::<ViewLookLink>().get();
    assert!(st.asked_style && st.outline);
    let bad = r.call(&mut s, "view.style", json!({"style": "cartoon"})).0;
    assert_eq!(bad["ok"], json!(false));
    let bad = r.call(&mut s, "view.style", json!({"xray_opacity": 2})).0;
    assert_eq!(bad["ok"], json!(false));
}
