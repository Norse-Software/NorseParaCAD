#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A section through an assembly: every part is there whatever it runs into, neighbours are
//! hatched unlike each other and stay as they are from one update to the next, and fasteners are
//! drawn whole. The sizes and areas are worked out here from the parts: a housing 40 x 40 x 14
//! with a hole 5 across through its middle, and a screw with a shank 6 across and 20 long under a
//! head 10 across and 6 high, screwed in to the head.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::Projection;

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_drawing::commands::register(&mut r);
    r
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-secasm-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench {
            r: registry(),
            s,
            dir,
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn fails(&mut self, name: &str, args: Value, says: &str) {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name}: {v}");
        assert!(v.to_string().contains(says), "{name}: {v}");
    }

    fn save_as(&mut self, file: &str) {
        let doc = self.s.active().unwrap().to_owned();
        self.ok("document.save", json!({"path": file, "overwrite": true}));
        self.ok("document.close", json!({"doc": doc}));
    }

    /// Boxes and cylinders (`[kind, a, b, c, x, y, z, operation]`) as a part file.
    fn part(&mut self, file: &str, solids: Value) {
        self.ok("part.new", json!({}));
        self.solids(solids);
        self.save_as(file);
    }

    fn solids(&mut self, solids: Value) {
        for p in solids.as_array().unwrap() {
            self.ok(
                "feature.add_primitive",
                json!({"kind": p[0], "a": p[1], "b": p[2], "c": p[3], "origin": [p[4], p[5], p[6]],
                       "operation": p[7]}),
            );
        }
    }

    fn housing(&mut self) {
        self.part(
            "housing.sforge",
            json!([
                ["box", 40, 40, 14, 0, 0, 0, "join"],
                ["cylinder", 2.5, 20, 1, 20, 20, -3, "cut"]
            ]),
        );
    }

    /// The screw, stamped as the catalogue stamps what it makes; its head stands on z = 0.
    fn screw(&mut self) {
        self.ok("part.new", json!({}));
        self.solids(json!([
            ["cylinder", 3, 20, 1, 0, 0, -20, "join"],
            ["cylinder", 5, 6, 1, 0, 0, 0, "join"]
        ]));
        self.s.document_mut(None).unwrap().model.insert(
            "catalogue".into(),
            json!({"kind": "iso4762", "size": "M6", "length": 20, "thread": "cosmetic"}),
        );
        self.save_as("screw.sforge");
    }

    /// `[file, x, y, z]` placed in an assembly.
    fn assembly(&mut self, file: &str, placed: Value) {
        self.ok("assembly.new", json!({}));
        for p in placed.as_array().unwrap() {
            self.ok(
                "assembly.place",
                json!({"path": p[0], "position": [p[1], p[2], p[3]]}),
            );
        }
        self.save_as(file);
    }

    /// A drawing with a top view of a file and a section across it on this line.
    fn section(&mut self, file: &str, cut: [f64; 4]) -> i64 {
        self.ok("drawing.new", json!({"title": "Cut", "size": "A3"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": file, "orientation": "top", "scale": 1,
                   "at": [120, 200], "name": "Top"}),
        );
        self.another(cut, "S")
    }

    fn another(&mut self, cut: [f64; 4], name: &str) -> i64 {
        self.ok(
            "drawing.add_view",
            json!({"kind": "section", "parent": "Top", "cut": cut, "at": [120, 90], "name": name}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    fn view(&mut self, id: i64) -> Value {
        let info = self.ok("drawing.info", json!({}));
        let views = info["sheets"][0]["views"].as_array().unwrap();
        views.iter().find(|v| v["id"] == json!(id)).unwrap().clone()
    }

    fn size(&mut self, id: i64) -> (f64, f64) {
        let v = self.view(id);
        (
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
        )
    }

    /// The lines of a view, as the drawing keeps them.
    fn lines(&mut self, id: i64) -> Projection {
        let kept = &self.s.entry(None).unwrap().1.doc.extra["cache.json"];
        sf_drawing::cache_from_json(kept)[&id].clone()
    }

    /// The parts the plane goes through: name and `cut` or `whole`.
    fn parts(&mut self, id: i64) -> Vec<(String, String)> {
        let mut p: Vec<(String, String)> = self.view(id)["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (text(&p["name"]), text(&p["state"])))
            .collect();
        p.sort();
        p
    }

    /// How each component is hatched: its name, and its angles and spacing in words.
    fn hatches(&mut self, id: i64) -> Vec<(String, String)> {
        let r = self.ok("drawing.set_hatch", json!({"view": id}));
        let mut h: Vec<(String, String)> = r["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                (
                    text(&g["component"]),
                    format!("{} {} {}", g["pattern"], g["angles"], g["spacing"]),
                )
            })
            .collect();
        h.sort();
        h.dedup();
        h
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn pairs(l: &[(&str, &str)]) -> Vec<(String, String)> {
    l.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// The area inside the cut loops of one part (outer loops less their holes).
fn hatched_area(p: &Projection, part: &str) -> f64 {
    let n = p.parts.iter().position(|c| c.name == part).unwrap();
    let area = |l: &[(f64, f64)]| {
        (0..l.len())
            .map(|i| {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            .abs()
            / 2.0
    };
    // (the parts here have no hole inside a cut face)
    p.of_kind("cut")
        .iter()
        .zip(&p.cut_of)
        .filter(|(_, o)| **o == n)
        .map(|(l, _)| area(&l.points))
        .sum()
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
}

const ACROSS: [f64; 4] = [-30.0, 0.0, 30.0, 0.0];

#[test]
fn a_screw_in_its_tapped_hole_and_the_housing_are_both_in_the_section() {
    let mut b = Bench::new("screw");
    b.housing();
    b.screw();
    b.assembly(
        "asm.sforge",
        json!([["housing.sforge", 0, 0, 0], ["screw.sforge", 20, 20, 14]]),
    );
    let s = b.section("asm.sforge", ACROSS);
    // from the tip of the screw at -6 to the top of its head at 20, and the housing 40 wide
    assert!(close(b.size(s), (40.0, 26.0)), "{:?}", b.size(s));
    assert_eq!(
        b.parts(s),
        pairs(&[("housing:1", "cut"), ("screw:1", "whole")])
    );
    // the screw goes over the hole: the housing is hatched up to 3 from the axis on both sides
    let p = b.lines(s);
    let got = hatched_area(&p, "housing:1");
    assert!((got - 34.0 * 14.0).abs() < 1e-3, "{got}");
    assert_eq!(hatched_area(&p, "screw:1"), 0.0);
    // and no line of the hole is drawn inside the screw (the middle of the paper is x = 0)
    for l in p.lines.iter().filter(|l| l.kind == "visible") {
        for w in l.points.windows(2) {
            let m = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
            // (between the ends of the shank: 0.5 above the tip, 0.5 below the head)
            assert!(
                m.0.abs() > 2.99 || m.1 < -12.5 || m.1 > 6.5,
                "a line inside the shank: {:?}",
                l.points
            );
        }
    }

    // cut open as any part, the screw is hatched too, unlike the housing
    b.ok(
        "drawing.set_section_parts",
        json!({"view": s, "fasteners": "cut"}),
    );
    assert_eq!(
        b.parts(s),
        pairs(&[("housing:1", "cut"), ("screw:1", "cut")])
    );
    let p = b.lines(s);
    assert!(close(b.size(s), (40.0, 26.0)));
    let got = hatched_area(&p, "housing:1");
    assert!((got - 34.0 * 14.0).abs() < 1e-3, "{got}");
    let got = hatched_area(&p, "screw:1");
    assert!((got - (6.0 * 20.0 + 10.0 * 6.0)).abs() < 1e-3, "{got}");
    let h = b.hatches(s);
    assert_eq!(h.len(), 2, "{h:?}");
    assert_ne!(h[0].1, h[1].1);

    // one undo takes that back
    b.ok("session.undo", json!({}));
    assert_eq!(b.parts(s)[1].1, "whole");
}

#[test]
fn beside_the_screw_the_housing_is_whole_and_the_screw_is_behind_it_or_taken_away() {
    let mut b = Bench::new("beside");
    b.housing();
    b.screw();
    b.assembly(
        "asm.sforge",
        json!([["housing.sforge", 0, 0, 0], ["screw.sforge", 20, 20, 14]]),
    );
    // cut from left to right 8 above the middle: what is below the line is kept, screw and all
    let s = b.section("asm.sforge", [-30.0, 8.0, 30.0, 8.0]);
    assert!(close(b.size(s), (40.0, 26.0)), "{:?}", b.size(s));
    assert_eq!(b.parts(s), pairs(&[("housing:1", "cut")]));
    let got = hatched_area(&b.lines(s), "housing:1");
    assert!((got - 40.0 * 14.0).abs() < 1e-3, "{got}");
    // from right to left: the slice without the screw
    let s = b.another([30.0, 8.0, -30.0, 8.0], "T");
    assert!(close(b.size(s), (40.0, 14.0)), "{:?}", b.size(s));
}

#[test]
fn parts_that_overlap_without_being_fasteners_are_both_drawn_and_both_hatched() {
    let mut b = Bench::new("overlap");
    b.housing();
    b.part(
        "rod.sforge",
        json!([["cylinder", 3, 20, 1, 0, 0, 0, "join"]]),
    );
    b.assembly(
        "asm.sforge",
        json!([["housing.sforge", 0, 0, 0], ["rod.sforge", 20, 20, -2]]),
    );
    let s = b.section("asm.sforge", ACROSS);
    assert!(close(b.size(s), (40.0, 20.0)), "{:?}", b.size(s));
    let p = b.lines(s);
    // nothing says which gives way, so the clash is shown: each its own full cut face
    let (h, r) = (hatched_area(&p, "housing:1"), hatched_area(&p, "rod:1"));
    assert!((h - 35.0 * 14.0).abs() < 1e-3, "{h}");
    assert!((r - 6.0 * 20.0).abs() < 1e-3, "{r}");
}

#[test]
fn hatching_stops_at_the_outline_of_a_part_left_whole_in_front_of_it() {
    let mut b = Bench::new("shadow");
    // a plate with a hole 6 across and a pin that fills it
    b.part(
        "plate.sforge",
        json!([
            ["box", 40, 40, 14, 0, 0, 0, "join"],
            ["cylinder", 3, 20, 1, 20, 20, -3, "cut"]
        ]),
    );
    b.part(
        "pin.sforge",
        json!([["cylinder", 3, 20, 1, 0, 0, 0, "join"]]),
    );
    b.assembly(
        "asm.sforge",
        json!([["plate.sforge", 0, 0, 0], ["pin.sforge", 20, 20, -3]]),
    );
    // Cut 1 from the pin's axis. The hole is 2 sqrt(9 - 1) wide there; the pin, seen whole, covers
    // 6 when its axis is in front of the plane and only what the plane takes of it when behind.
    let slot = 2.0 * 8.0_f64.sqrt();
    let s = b.section("asm.sforge", [-30.0, -1.0, 30.0, -1.0]);
    for (id, wide) in [(s, 6.0), (b.another([-30.0, 1.0, 30.0, 1.0], "T"), slot)] {
        b.ok(
            "drawing.set_section_parts",
            json!({"view": id, "whole": ["pin:1"]}),
        );
        assert_eq!(b.parts(id)[0], ("pin:1".into(), "whole".into()));
        let got = hatched_area(&b.lines(id), "plate:1");
        let want = (40.0 - wide) * 14.0;
        assert!((got - want).abs() < 0.05, "{got}, not {want}");
    }
}

#[test]
fn a_cut_goes_where_its_line_is_drawn_in_a_model_that_is_not_the_same_all_round() {
    let mut b = Bench::new("place");
    // a plate 100 long with a tower 60 high on its first 20
    b.part(
        "tower.sforge",
        json!([
            ["box", 100, 20, 5, 0, 0, 0, "join"],
            ["box", 20, 20, 60, 0, 0, 0, "join"]
        ]),
    );
    b.assembly("asm.sforge", json!([["tower.sforge", 0, 0, 0]]));
    for file in ["tower.sforge", "asm.sforge"] {
        // 35 left of the middle of the paper is x = 15, through the tower; 10 left is x = 40
        let s = b.section(file, [-35.0, -20.0, -35.0, 20.0]);
        assert!(close(b.size(s), (20.0, 60.0)), "{file}: {:?}", b.size(s));
        assert!(b.view(s)["error"].is_null());
        let area = |p: &Projection| {
            p.of_kind("cut")
                .iter()
                .map(|l| {
                    let y =
                        |f: fn(f64, f64) -> f64, i: f64| l.points.iter().map(|q| q.1).fold(i, f);
                    y(f64::max, f64::MIN) - y(f64::min, f64::MAX)
                })
                .fold(0.0, f64::max)
        };
        // the cut face is as high as the tower, not only the view
        let high = area(&b.lines(s));
        assert!((high - 60.0).abs() < 1e-3, "{file}: {high}");
        let t = b.another([-10.0, -20.0, -10.0, 20.0], "T");
        let high = area(&b.lines(t));
        assert!((high - 5.0).abs() < 1e-3, "{file}: {high}");
    }
}

/// Three plates side by side, each 20 x 20 x 10.
fn row(b: &mut Bench) -> i64 {
    for f in ["a", "b", "c", "d"] {
        b.part(
            &format!("{f}.sforge"),
            json!([["box", 20, 20, 10, 0, 0, 0, "join"]]),
        );
    }
    b.assembly(
        "row.sforge",
        json!([
            ["a.sforge", 0, 0, 0],
            ["b.sforge", 20, 0, 0],
            ["c.sforge", 40, 0, 0]
        ]),
    );
    b.section("row.sforge", [-50.0, 0.0, 50.0, 0.0])
}

#[test]
fn neighbours_are_hatched_unlike_each_other_and_stay_so_when_the_assembly_changes() {
    let mut b = Bench::new("row");
    let s = row(&mut b);
    b.ok("document.save", json!({"path": "sheet.sforge"}));
    let drawing = b.s.active().unwrap().to_owned();
    let first = b.hatches(s);
    let of = |h: &[(String, String)], n: &str| {
        let all: Vec<&String> = h.iter().filter(|(c, _)| c == n).map(|(_, x)| x).collect();
        assert_eq!(all.len(), 1, "{n} in {h:?}");
        all[0].clone()
    };
    assert_ne!(of(&first, "a:1"), of(&first, "b:1"));
    assert_ne!(of(&first, "b:1"), of(&first, "c:1"));

    // without a, whose hatch b would have had if they were given out afresh; and a back again
    for (hidden, there) in [
        (true, vec!["b:1", "c:1"]),
        (false, vec!["a:1", "b:1", "c:1"]),
    ] {
        b.ok("document.open", json!({"path": "row.sforge"}));
        b.ok(
            "assembly.hide",
            json!({"components": ["a:1"], "hidden": hidden}),
        );
        b.save_as("row.sforge");
        b.ok("document.activate", json!({"doc": drawing}));
        b.ok("drawing.update", json!({}));
        let now = b.hatches(s);
        assert_eq!(now.len(), there.len(), "{now:?}");
        for n in there {
            assert_eq!(of(&now, n), of(&first, n), "{n}, a hidden: {hidden}");
        }
    }

    // a plate put in front of the others, and b made higher
    b.ok("document.open", json!({"path": "row.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "d.sforge", "position": [-20, 0, 0]}),
    );
    b.save_as("row.sforge");
    b.part("b.sforge", json!([["box", 20, 20, 18, 0, 0, 0, "join"]]));
    b.ok("document.activate", json!({"doc": drawing}));
    b.ok("drawing.update", json!({}));
    assert!(close(b.size(s), (80.0, 18.0)), "{:?}", b.size(s));
    let later = b.hatches(s);
    for n in ["a:1", "b:1", "c:1"] {
        assert_eq!(of(&later, n), of(&first, n), "{n}");
    }
    assert_ne!(of(&later, "d:1"), of(&later, "a:1"));

    // another section of the same assembly shows each part the same way
    let t = b.another([-50.0, 3.0, 50.0, 3.0], "T");
    assert_eq!(b.hatches(t), later);

    // and so does one that goes through b alone (10 right of the middle of the four)
    let u = b.another([10.0, -20.0, 10.0, 20.0], "U");
    let alone = b.hatches(u);
    assert_eq!(alone, vec![("b:1".to_owned(), of(&later, "b:1"))]);
    // a break taken out of the middle leaves each piece with the hatch of its part
    b.ok(
        "drawing.set_break",
        json!({"view": t, "axis": "horizontal", "from": -5, "to": 5}),
    );
    assert_eq!(b.hatches(t), later);

    // saved, closed and opened again it is the same
    b.ok("document.save", json!({}));
    b.ok("document.close", json!({"doc": drawing}));
    b.ok("document.open", json!({"path": "sheet.sforge"}));
    assert_eq!(b.hatches(s), later);
    b.ok("drawing.update", json!({"all": true}));
    assert_eq!(b.hatches(s), later);
}

#[test]
fn a_hatch_a_person_chose_wins_over_the_ones_that_tell_parts_apart() {
    let mut b = Bench::new("own");
    let s = row(&mut b);
    let before = b.hatches(s);
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": s, "component": "b:1", "pattern": "cross", "angle": 20, "scale": 2}),
    );
    let mine = r["regions"][1].clone();
    assert_eq!(mine["component"], "b:1");
    assert_eq!(mine["angles"], json!([20.0, 110.0]), "{r}");
    assert!((mine["spacing"].as_f64().unwrap() - 5.0).abs() < 1e-9);
    b.ok("drawing.update", json!({"all": true}));
    let after = b.hatches(s);
    assert_eq!((&after[0], &after[2]), (&before[0], &before[2]));
    assert!(after[1].1.contains("[20.0,110.0]"), "{after:?}");
    // a region's own goes before its component's
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": s, "region": 2, "pattern": "steel", "angle": 60}),
    );
    assert_eq!(r["regions"][1]["angles"], json!([60.0]), "{r}");
    // all alike when that is asked for
    let r = b.ok(
        "drawing.set_hatch",
        json!({"view": s, "reset": true, "components": "same"}),
    );
    for g in r["regions"].as_array().unwrap() {
        assert_eq!(g["angles"], json!([45.0]), "{r}");
        assert_eq!(g["spacing"], json!(2.5));
    }
    b.fails(
        "drawing.set_hatch",
        json!({"view": s, "component": "z:1", "angle": 5}),
        "There is no component `z:1`",
    );
}

#[test]
fn a_component_that_cannot_be_had_is_named_and_the_rest_is_drawn() {
    let mut b = Bench::new("missing");
    let s = row(&mut b);
    std::fs::remove_file(b.dir.join("b.sforge")).unwrap();
    let v = b.call("drawing.update", json!({"all": true}));
    assert_eq!(v["ok"], json!(true), "{v}");
    let says = v["result"]["report"]["warnings"].to_string();
    assert!(
        says.contains("b:1 is left out") && says.contains("not found"),
        "{v}"
    );
    assert!(v["warnings"].to_string().contains("b:1"), "{v}");
    assert_eq!(b.parts(s), pairs(&[("a:1", "cut"), ("c:1", "cut")]));
    assert!(close(b.size(s), (60.0, 10.0)), "{:?}", b.size(s));
    // it is still said when the drawing is only looked at
    assert!(b.view(s)["warnings"].to_string().contains("b:1"));
    let r = b.ok("drawing.info", json!({}));
    assert!(
        r["report"]["message"].as_str().unwrap().contains("b:1"),
        "{r}"
    );
}

#[test]
fn fasteners_in_a_sub_assembly_are_whole_lengthwise_cut_across_and_named_one_by_one() {
    let mut b = Bench::new("nested");
    b.housing();
    b.screw();
    b.assembly(
        "sub.sforge",
        json!([["housing.sforge", 0, 0, 0], ["screw.sforge", 20, 20, 14]]),
    );
    b.assembly("top.sforge", json!([["sub.sforge", 100, 0, 0]]));
    let s = b.section("top.sforge", ACROSS);
    assert!(close(b.size(s), (40.0, 26.0)), "{:?}", b.size(s));
    let (h, w) = ("sub:1/housing:1", "sub:1/screw:1");
    assert_eq!(b.parts(s), pairs(&[(h, "cut"), (w, "whole")]));
    // the sub-assembly named: everything in it; a part in it named goes before it
    b.ok(
        "drawing.set_section_parts",
        json!({"view": s, "cut": ["sub:1"]}),
    );
    assert_eq!(b.parts(s), pairs(&[(h, "cut"), (w, "cut")]));
    let r = b.ok(
        "drawing.set_section_parts",
        json!({"view": s, "whole": "screw:1"}),
    );
    assert_eq!(r["always_whole"], json!([w]));
    assert_eq!(r["always_cut"], json!(["sub:1"]));
    assert_eq!(b.parts(s), pairs(&[(h, "cut"), (w, "whole")]));

    // a plane across the shank: the screw is cut like the rest and shows as a disc 6 across
    b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "top.sforge", "orientation": "front", "scale": 1,
               "at": [300, 200], "name": "Front"}),
    );
    let t = b.ok(
        "drawing.add_view",
        // (the view goes from -6 to 20, so its middle is 7)
        json!({"kind": "section", "parent": "Front", "cut": [-30, 0, 30, 0], "at": [300, 90], "name": "Q"}),
    )["view"]
        .as_i64()
        .unwrap();
    assert_eq!(b.parts(t), pairs(&[(h, "cut"), (w, "cut")]));
    let disc = hatched_area(&b.lines(t), w);
    let want = std::f64::consts::PI * 9.0;
    assert!((disc - want).abs() < 0.02 * want, "{disc}, not {want}");
}

#[test]
fn a_section_made_before_there_were_rules_cuts_everything_and_a_part_keeps_its_plain_file() {
    let mut b = Bench::new("old");
    b.housing();
    b.screw();
    b.assembly(
        "asm.sforge",
        json!([["housing.sforge", 0, 0, 0], ["screw.sforge", 20, 20, 14]]),
    );
    let s = b.section("asm.sforge", ACROSS);
    // as an older program saved it: no rules on the view
    let m = &mut b.s.document_mut(None).unwrap().model;
    for v in m["sheets"][0]["views"].as_array_mut().unwrap() {
        v.as_object_mut().unwrap().remove("section_parts");
    }
    b.ok("drawing.update", json!({"all": true}));
    assert_eq!(
        b.parts(s),
        pairs(&[("housing:1", "cut"), ("screw:1", "cut")])
    );
    // a part's own section says nothing of parts, in the view or in its lines
    let s = b.section("housing.sforge", ACROSS);
    assert!(b.view(s)["parts"].is_null());
    let kept = b.s.entry(None).unwrap().1.doc.extra["cache.json"]["views"][s.to_string()].clone();
    for key in ["parts", "cut_of", "warnings"] {
        assert!(kept.get(key).is_none(), "{key}");
    }
    b.fails(
        "drawing.set_section_parts",
        json!({"view": s, "fasteners": "cut"}),
        "shows a part",
    );
    let doc = b.s.entry(None).unwrap().1.doc.model["sheets"][0]["views"].to_string();
    assert!(!doc.contains("section_parts"), "{doc}");
}

#[test]
fn a_broken_out_section_and_a_detail_show_the_parts_as_the_section_does() {
    let mut b = Bench::new("local");
    b.housing();
    b.screw();
    b.assembly(
        "asm.sforge",
        json!([["housing.sforge", 0, 0, 0], ["screw.sforge", 20, 20, 14]]),
    );
    let s = b.section("asm.sforge", ACROSS);
    b.ok(
        "drawing.set_section_parts",
        json!({"view": s, "fasteners": "cut"}),
    );
    let there = b.hatches(s);
    // a detail of the hole: the same two parts, hatched as in the section
    let d = b.ok(
        "drawing.add_view",
        json!({"kind": "detail", "parent": "S", "centre": [0, 0], "radius": 6, "scale": 2, "at": [300, 90]}),
    )["view"]
        .as_i64()
        .unwrap();
    let p = b.lines(d);
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.cut_of.len(), p.of_kind("cut").len());
    let slots = |p: &Projection| {
        let mut l: Vec<(String, usize)> =
            p.parts.iter().map(|c| (c.name.clone(), c.slot)).collect();
        l.sort();
        l
    };
    assert_eq!(slots(&p), slots(&b.lines(s)));
    assert_eq!(there.len(), 2);

    // from the front, a window 20 x 10 about the middle of the housing, cut at half depth
    b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "asm.sforge", "orientation": "front", "scale": 1,
               "at": [300, 200], "name": "Front"}),
    );
    let w = b.ok(
        "drawing.add_broken_out_section",
        json!({"parent": "Front", "shape": "rect", "box": [-10, -5, 10, 5], "depth": 20}),
    )["view"]
        .as_i64()
        .unwrap();
    assert_eq!(
        b.parts(w),
        pairs(&[("housing:1", "cut"), ("screw:1", "whole")])
    );
    // the paper's middle is z = 7, so the window is z 2 to 12: housing either side of the shank
    let got = hatched_area(&b.lines(w), "housing:1");
    assert!((got - (20.0 - 6.0) * 10.0).abs() < 1e-3, "{got}");
}
