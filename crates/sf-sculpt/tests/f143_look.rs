#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Look of a document (F14.3) through its commands: `look.set` keeps the parts it is given
//! and leaves the others, `clear` takes parts away, `look.clear` all of it, undo brings it back,
//! a save keeps it, and bad values are refused in plain words. The camera copied from a saved
//! view is worked out by hand: a view at distance 300 towards (1, -1, 1) from the target has
//! its eye 300 / sqrt 3 = 173.2050807568877 along each axis from it, and a parallel view of
//! 40 degrees shows 2 * 300 * tan 20 deg = 600 * 0.36397023426620234 mm top to bottom.

mod cmd_common;

use cmd_common::{Rig, close, num, scratch};
use serde_json::{Value, json};

fn look(rig: &mut Rig) -> Value {
    rig.ok("look.get", json!({}))
}

fn put_views(rig: &mut Rig) {
    rig.s.document_mut(None).unwrap().model.insert(
        "views".into(),
        json!({"items": [
            {"name": "Corner", "target": [10.0, 20.0, 5.0], "distance": 300.0,
             "towards": [1.0, -1.0, 1.0], "up": [0.0, 0.0, 1.0], "perspective": true,
             "fov_deg": 35.0, "user_camera": false},
            {"name": "Flat", "target": [0.0, 0.0, 0.0], "distance": 300.0,
             "towards": [0.0, -2.0, 0.0], "up": [0.0, 0.0, 1.0], "perspective": false,
             "fov_deg": 40.0, "user_camera": false},
        ]}),
    );
}

#[test]
fn a_look_keeps_what_it_is_given_and_leaves_the_rest() {
    let mut rig = Rig::new();
    let empty = look(&mut rig);
    assert_eq!(empty["look"], json!({}));
    assert_eq!(empty["set"], json!([]));
    let r = rig.ok(
        "look.set",
        json!({"lighting": {"preset": "Studio", "exposure": 1.5},
               "environment": {"generated": "dusk", "intensity": 2, "rotation_deg": 45},
               "background": "#FFEEDD", "ground": false}),
    );
    assert_eq!(
        r["changed"],
        json!(["lighting", "environment", "background", "ground"])
    );
    let l = look(&mut rig);
    assert_eq!(
        l["set"],
        json!(["lighting", "environment", "background", "ground"])
    );
    assert_eq!(
        l["look"]["lighting"],
        json!({"preset": "studio", "exposure": 1.5})
    );
    assert_eq!(
        l["look"]["environment"],
        json!({"generated": "dusk", "intensity": 2.0, "rotation_deg": 45.0})
    );
    assert_eq!(l["look"]["background"], "#ffeedd");
    assert_eq!(l["look"]["ground"], json!(false));
    // a second call changes one part only
    rig.ok("look.set", json!({"ground": true}));
    let l = look(&mut rig);
    assert_eq!(l["look"]["ground"], json!(true));
    assert_eq!(l["look"]["lighting"]["preset"], "studio");
    // clear takes parts away; look.clear all of it, and undo brings it back
    rig.ok("look.set", json!({"clear": ["environment", "background"]}));
    let l = look(&mut rig);
    assert_eq!(l["set"], json!(["lighting", "ground"]));
    let before = l["look"].clone();
    assert_eq!(rig.ok("look.clear", json!({}))["removed"], json!(true));
    assert_eq!(look(&mut rig)["look"], json!({}));
    rig.undo();
    assert_eq!(look(&mut rig)["look"], before);
}

#[test]
fn a_saved_views_camera_is_copied_with_its_eye_worked_out() {
    let mut rig = Rig::new();
    put_views(&mut rig);
    assert_eq!(look(&mut rig)["saved_views"], json!(["Corner", "Flat"]));
    rig.ok("look.set", json!({"camera_view": "Corner"}));
    let l = look(&mut rig);
    let c = &l["look"]["camera"];
    let k = 173.205_080_756_887_7;
    close(num(&c["eye"][0]), 10.0 + k, 1e-9, "eye x");
    close(num(&c["eye"][1]), 20.0 - k, 1e-9, "eye y");
    close(num(&c["eye"][2]), 5.0 + k, 1e-9, "eye z");
    assert_eq!(c["target"], json!([10.0, 20.0, 5.0]));
    assert_eq!(c["fov_deg"], json!(35.0));
    assert!(c.get("ortho_height").is_none(), "{c}");
    assert_eq!(l["look"]["camera_name"], "Corner");
    // a parallel view: the eye 300 along -Y (the direction's length does not count) and the
    // height its 40 degrees show at the target
    rig.ok("look.set", json!({"camera_view": "Flat"}));
    let c = look(&mut rig)["look"]["camera"].clone();
    assert_eq!(c["eye"], json!([0.0, -300.0, 0.0]));
    close(
        num(&c["ortho_height"]),
        600.0 * 0.363_970_234_266_202_34,
        1e-9,
        "ortho height",
    );
    // a camera given in full replaces it and forgets the saved view's name
    rig.ok(
        "look.set",
        json!({"camera": {"eye": [1, 2, 3], "target": [0, 0, 0]}}),
    );
    let l = look(&mut rig);
    assert_eq!(
        l["look"]["camera"],
        json!({"eye": [1.0, 2.0, 3.0], "target": [0.0, 0.0, 0.0], "up": [0.0, 0.0, 1.0], "fov_deg": 35.0})
    );
    assert!(l["look"].get("camera_name").is_none());
    let e = rig.err("look.set", json!({"camera_view": "Nowhere"}));
    assert_eq!(e["code"], "unknown_view");
    assert!(e["hint"].as_str().unwrap().contains("Corner, Flat"), "{e}");
}

#[test]
fn bad_values_are_refused_and_nothing_is_kept() {
    let mut rig = Rig::new();
    for (args, words) in [
        (json!({"lighting": {"preset": "disco"}}), "lighting.preset"),
        (
            json!({"lighting": {"sun": {"azimuth_deg": 400}}}),
            "azimuth_deg",
        ),
        (
            json!({"lighting": {"sun": {"elevation_deg": -5}}}),
            "elevation_deg",
        ),
        (json!({"lighting": {"exposure": 5}}), "exposure"),
        (json!({"lighting": {"sky_intensity": 4.5}}), "sky_intensity"),
        (
            json!({"lighting": {"sun": {"colour": [300, 0, 0]}}}),
            "colour",
        ),
        (
            json!({"lighting": {"lights": [{"kind": "spot", "position": [0, 0, 9]}]}}),
            "needs a target",
        ),
        (
            json!({"lighting": {"lights": [{"kind": "laser", "position": [0, 0, 9]}]}}),
            "point or spot",
        ),
        (
            json!({"lighting": {"lights": [
                {"kind": "point", "position": [0, 0, 1]}, {"kind": "point", "position": [0, 0, 2]},
                {"kind": "point", "position": [0, 0, 3]}, {"kind": "point", "position": [0, 0, 4]},
                {"kind": "point", "position": [0, 0, 5]}]}}),
            "at most 4",
        ),
        (
            json!({"environment": {"generated": "noon"}}),
            "studio, day or dusk",
        ),
        (json!({"environment": {"path": "sky.png"}}), ".hdr"),
        (json!({"environment": {}}), "needs a sky"),
        (
            json!({"environment": {"generated": "day", "path": "a.hdr"}}),
            "not both",
        ),
        (
            json!({"environment": {"generated": "day", "intensity": 101}}),
            "intensity",
        ),
        (json!({"background": "purple"}), "background"),
        (
            json!({"camera": {"eye": [1, 1, 1], "target": [1, 1, 1]}}),
            "line of sight",
        ),
        (
            json!({"camera": {"eye": [0, 0, 9], "target": [0, 0, 0], "fov_deg": 200}}),
            "fov_deg",
        ),
        (json!({"clear": ["sound"]}), "clear takes"),
        (json!({}), "Nothing to set"),
    ] {
        let e = rig.err("look.set", args.clone());
        let m = e["message"].as_str().unwrap();
        assert!(m.contains(words), "{args}: {m}");
    }
    assert_eq!(look(&mut rig)["look"], json!({}));
}

#[test]
fn a_saved_project_keeps_its_look() {
    let dir = scratch("look");
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    rig.ok(
        "look.set",
        json!({"lighting": {"preset": "custom", "sun": {"azimuth_deg": 90, "elevation_deg": 30},
                            "lights": [{"kind": "spot", "position": [0, -50, 80], "target": [0, 0, 0], "cone_deg": 30}]},
               "camera": {"eye": [100, -100, 80], "target": [0, 0, 0], "fov_deg": 28}}),
    );
    let kept = look(&mut rig)["look"].clone();
    rig.ok("document.save", json!({"path": "looked.sforge"}));
    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "looked.sforge"}));
    assert_eq!(look(&mut other)["look"], kept);
    let _ = std::fs::remove_dir_all(&dir);
}
