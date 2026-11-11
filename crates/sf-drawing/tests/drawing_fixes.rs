#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Seven faults found in a real session with drawings, each checked against numbers worked out
//! here from the part's measurements and the rules of drawing, not from the program's own output:
//!
//! 1. a section of a plan was drawn upside down;
//! 2. a model point on a section was mapped with the parent's frame, so every height came out the
//!    same and a dimension read 0;
//! 3. the arrows of a section's cut line lay along the line instead of across it;
//! 4. a dimension point snapped to where a round (R2) starts, 2 mm short of the corner it meant;
//! 5. the title block panel did not show what `drawing.set_field` had written;
//! 6. a long part number ran into the next cell of the title block;
//! 7. a surface texture symbol on an upright edge had a bar as long as its words are wide,
//!    standing up beside the edge like a leader that leads nowhere.
//!
//! The plate is 60 x 40 x 10 (x, y, z) with its lower left corner at the origin and a blind hole
//! of 10 mm across and 4 mm deep drilled up from its underside (z = 0 to 4) at (30, 20).

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, Scene, text_width};

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-fixes-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir);
        Bench { r, s }
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn save(&mut self, file: &str) {
        self.ok("document.save", json!({"path": file, "overwrite": true}));
    }

    /// The plate with its blind hole, saved as plate.sforge.
    fn plate(&mut self, hole_at: [f64; 2]) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": hole_at, "radius": 5.0}),
        );
        self.ok(
            "feature.add_hole",
            json!({"sketch_id": sk, "diameter": 10, "through": false, "depth": 4}),
        );
        self.save("plate.sforge");
    }

    fn view(&mut self, args: Value) -> i64 {
        self.ok("drawing.add_view", args)["view"].as_i64().unwrap()
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }

    fn info(&mut self) -> Value {
        self.ok("drawing.info", json!({}))
    }

    /// The size the sheet says a view has.
    fn size_of(&mut self, view: i64) -> (f64, f64) {
        let info = self.info();
        let v = info["sheets"][0]["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(view))
            .unwrap()
            .clone();
        (
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
        )
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// A drawing of the plate: its front view at (100, 150) with the plan below it at (100, 60).
fn front_and_plan(b: &mut Bench, hole_at: [f64; 2]) -> (i64, i64) {
    b.plate(hole_at);
    b.ok("drawing.new", json!({"title": "Plate"}));
    let front = b.view(
        json!({"kind": "base", "file": "plate.sforge", "orientation": "front",
                              "scale": 1, "at": [100, 150], "display": "hidden"}),
    );
    let plan = b.view(
        json!({"kind": "projected", "parent": front, "side": "below",
                             "at": [100, 60], "display": "visible"}),
    );
    (front, plan)
}

/// The points of the open paths drawn in the box `x0..x1` by `y0..y1` of the sheet.
fn path_points(scene: &Scene, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(f64, f64)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, .. } => Some(points.clone()),
            _ => None,
        })
        .flatten()
        .filter(|p| p.0 > x0 && p.0 < x1 && p.1 > y0 && p.1 < y1)
        .collect()
}

// ------------------------------------------------------------------ 1 and 2: the section

#[test]
fn a_section_of_a_plan_stands_with_the_top_of_the_part_up() {
    let mut b = Bench::new("upright");
    let (_, plan) = front_and_plan(&mut b, [30.0, 20.0]);
    // across the middle of the plan, left to right, through the hole's centre (30, 20)
    let section = b.view(
        json!({"kind": "section", "parent": plan, "cut": [-40, 0, 40, 0],
                                "at": [300, 60]}),
    );
    // 10 high (z) and 60 wide (x), whichever way it is turned
    let (w, h) = b.size_of(section);
    assert!(near(w, 60.0) && near(h, 10.0), "{w} x {h}");
    // the section is 10 high, drawn from y 55 to 65 on the sheet. The blind hole is drilled up from
    // the underside: its cavity is the lower 4 mm, 55 to 59, and the walls of the hole
    // (5 mm either side of the middle) climb 4 mm from the bottom, not from the top.
    let scene = b.scene();
    let wall: Vec<f64> = path_points(&scene, 270.0, 54.0, 330.0, 66.0)
        .into_iter()
        .filter(|p| near(p.0, 295.0) || near(p.0, 305.0))
        .map(|p| p.1)
        .collect();
    assert!(!wall.is_empty(), "no hole wall drawn");
    for y in &wall {
        assert!(
            near(*y, 55.0) || near(*y, 59.0),
            "the hole's wall reaches {y}: the cavity is at the top, the section is upside down"
        );
    }
}

#[test]
fn a_section_across_a_plan_keeps_z_up_when_the_cut_runs_up_the_paper_too() {
    let mut b = Bench::new("upright2");
    let (_, plan) = front_and_plan(&mut b, [30.0, 20.0]);
    // up the middle of the plan: the plane holds z and y. The section is 40 wide (y) by 10 high.
    let section = b.view(
        json!({"kind": "section", "parent": plan, "cut": [0, -30, 0, 30],
                                "at": [300, 60]}),
    );
    let (w, h) = b.size_of(section);
    assert!(
        near(w, 40.0) && near(h, 10.0),
        "{w} x {h}: turned on its side"
    );
}

#[test]
fn a_model_point_on_a_section_is_read_with_the_sections_own_directions() {
    let mut b = Bench::new("modelpoints");
    let (_, plan) = front_and_plan(&mut b, [30.0, 20.0]);
    let section = b.view(
        json!({"kind": "section", "parent": plan, "cut": [-40, 0, 40, 0],
                                "at": [300, 60]}),
    );
    // the underside and the top of the plate at the hole: 10 mm apart
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": section, "kind": "linear",
               "points": [{"model": [30.0, 20.0, 0.0]}, {"model": [30.0, 20.0, 10.0]}],
               "offset": [20, 0]}),
    );
    assert_eq!(r["dimension"]["caption"], "10", "{r}");
    // and the length across it, whichever way round the section shows x
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": section, "kind": "linear",
               "points": [{"model": [0.0, 20.0, 10.0]}, {"model": [60.0, 20.0, 10.0]}],
               "offset": [0, 12]}),
    );
    assert_eq!(r["dimension"]["caption"], "60", "{r}");
}

#[test]
fn a_model_point_on_an_auxiliary_view_is_read_with_the_views_own_directions() {
    // the same mistake for a view turned square to an edge: its parent's directions were used.
    // An edge at 0 degrees on the front view (along x) gives a view looking along z: a plan.
    let mut b = Bench::new("aux");
    let (front, _) = front_and_plan(&mut b, [30.0, 20.0]);
    let aux = b.view(json!({"kind": "auxiliary", "parent": front, "angle": 0, "at": [300, 150]}));
    // across the plate, 40 mm in y, which a view looking along y cannot show as a length
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": aux, "kind": "linear",
               "points": [{"model": [30.0, 0.0, 5.0]}, {"model": [30.0, 40.0, 5.0]}],
               "offset": [20, 0]}),
    );
    assert_eq!(r["dimension"]["caption"], "40", "{r}");
}

// ------------------------------------------------------------------ 3: the arrows

/// The filled heads on the sheet: (tip, the middle of the base).
fn arrow_heads(scene: &Scene) -> Vec<((f64, f64), (f64, f64))> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Polygon {
                points,
                brush: Some(_),
                ..
            } if points.len() == 3 => {
                let base = (
                    (points[1].0 + points[2].0) / 2.0,
                    (points[1].1 + points[2].1) / 2.0,
                );
                Some((points[0], base))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_arrows_of_a_cut_line_point_across_it_towards_the_half_that_is_kept() {
    let mut b = Bench::new("arrows");
    // a hole in the right half (x 45) only
    b.plate([45.0, 20.0]);
    b.ok("drawing.new", json!({"title": "Plate"}));
    let front = b.view(
        json!({"kind": "base", "file": "plate.sforge", "orientation": "front",
                              "scale": 1, "at": [100, 150], "display": "visible"}),
    );
    // a vertical cut through the middle of the plate; the half that is looked at is the right one
    let section = b.view(
        json!({"kind": "section", "parent": front, "cut": [0, -20, 0, 20],
                                "at": [250, 150], "display": "hidden"}),
    );
    let scene = b.scene();
    let heads: Vec<_> = arrow_heads(&scene)
        .into_iter()
        .filter(|(tip, _)| tip.0 > 95.0 && tip.0 < 135.0 && tip.1 > 120.0 && tip.1 < 180.0)
        .collect();
    assert_eq!(heads.len(), 2, "one at each end of the cut line: {heads:?}");
    for (tip, base) in &heads {
        let (dx, dy) = (tip.0 - base.0, tip.1 - base.1);
        // square to the line (which runs up the sheet): no climb, and pointing to the right
        assert!(
            dy.abs() < 1e-6,
            "the arrow climbs along the line: {dx} {dy}"
        );
        assert!(dx > 1.0, "the arrow points away from the kept half: {dx}");
    }
    // the kept half is the right one: the hole there (x 45) is seen in the section as hidden lines
    let dashed = scene.items.iter().any(|i| match i {
        Item::Path { points, pen, .. } if !pen.dash.is_empty() => {
            points.iter().any(|p| p.0 > 225.0 && p.0 < 275.0)
        }
        Item::Line { a, pen, .. } if !pen.dash.is_empty() => a.0 > 225.0 && a.0 < 275.0,
        _ => false,
    });
    assert!(
        dashed,
        "the hole of the right half is not seen in section {section}"
    );
}

#[test]
fn the_arrows_of_a_horizontal_cut_point_down_the_sheet_when_the_line_runs_to_the_right() {
    let mut b = Bench::new("arrows2");
    let (front, _) = front_and_plan(&mut b, [30.0, 20.0]);
    b.view(json!({"kind": "section", "parent": front, "cut": [-35, 0, 35, 0], "at": [250, 150]}));
    let heads: Vec<_> = arrow_heads(&b.scene())
        .into_iter()
        .filter(|(tip, _)| tip.0 > 55.0 && tip.0 < 145.0 && tip.1 > 120.0 && tip.1 < 180.0)
        .collect();
    assert_eq!(heads.len(), 2);
    for (tip, base) in &heads {
        let (dx, dy) = (tip.0 - base.0, tip.1 - base.1);
        assert!(dx.abs() < 1e-6 && dy < -1.0, "{dx} {dy}");
    }
}

// ------------------------------------------------------------------ 4: the snap

#[test]
fn a_point_clicked_where_a_round_corner_would_be_is_not_pulled_to_where_the_round_starts() {
    let mut b = Bench::new("snap");
    // a 40 x 40 x 14 block with its upper right edge (along y) rounded R2
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    b.ok(
        "feature.add_fillet",
        json!({"radius": 2.0, "edges": [{"near": [40.0, 20.0, 14.0]}]}),
    );
    b.save("block.sforge");
    b.ok("drawing.new", json!({"title": "Block"}));
    let front = b.view(
        json!({"kind": "base", "file": "block.sforge", "orientation": "front",
                              "scale": 1, "at": [100, 150]}),
    );
    // in the view the block spans x -20..20, y -7..7. The upper right corner is rounded: its
    // round runs from (20, 5) to (18, 7). The click is on the right-hand face 0.2 mm below where the
    // corner would be: 1.8 mm from the round's lower end and 2.0 from its upper one.
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": front, "kind": "linear",
               "points": [{"at": [20.0, -7.0]}, {"at": [20.0, 6.8]}], "offset": [10, 0]}),
    );
    // the height of the block is 14: the lower end is a corner (it snaps to it), the upper one
    // stays where it was clicked, 13.8 up from the bottom: the end of the round is no corner
    let caption = r["dimension"]["caption"].as_str().unwrap().to_owned();
    assert_eq!(caption, "13.8", "{r}");
    // a click at a real corner still lands on it, from 2 mm off
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": front, "kind": "linear",
               "points": [{"at": [-18.0, -5.5]}, {"at": [-20.0, 6.0]}], "offset": [-10, 0]}),
    );
    assert!(r["dimension"]["anchored"] == json!(true), "{r}");
    assert_eq!(r["dimension"]["caption"], "14", "{r}");
}

// ------------------------------------------------------------------ 5: the title block panel

#[test]
fn a_field_written_with_set_field_is_what_the_panel_reads_as_well() {
    let mut b = Bench::new("panel");
    let (_, _) = front_and_plan(&mut b, [30.0, 20.0]);
    for (k, v) in [
        ("Drawing.Author", "Demo"),
        ("Drawing.Company", "Example Works"),
        ("Drawing.Date", "2026-11-09"),
    ] {
        b.ok("drawing.set_field", json!({"name": k, "value": v}));
    }
    let info = b.info();
    // what the window's panel lists (info.properties) says what the block says
    assert_eq!(info["properties"]["Author"], "Demo", "{info}");
    assert_eq!(info["properties"]["Company"], "Example Works");
    assert_eq!(info["properties"]["Date"], "2026-11-09");
    let said: Vec<String> = b
        .scene()
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    for w in ["Demo", "Example Works", "2026-11-09"] {
        assert!(
            said.iter().any(|t| t == w),
            "{w} is not in the block: {said:?}"
        );
    }
    // a change made in the panel (set_properties) replaces it, and an empty answer takes it back
    b.ok("drawing.set_properties", json!({"author": "Someone Else"}));
    let said: Vec<String> = b
        .scene()
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(said.iter().any(|t| t == "Someone Else"), "{said:?}");
    assert!(!said.iter().any(|t| t == "Demo"));
    b.ok(
        "drawing.set_field",
        json!({"name": "Drawing.Author", "value": ""}),
    );
    assert_eq!(b.info()["properties"]["Author"], "");
}

// ------------------------------------------------------------------ 6: text in the cells

/// The text of the title block's part number: where it starts, how tall, what it says.
fn part_number(scene: &Scene, text: &str) -> Option<((f64, f64), f64, String)> {
    scene.items.iter().find_map(|i| match i {
        Item::Text {
            text: t,
            at,
            height,
            ..
        } if t.starts_with(text) => Some((*at, *height, t.clone())),
        _ => None,
    })
}

#[test]
fn a_part_number_longer_than_its_cell_is_shrunk_to_fit_it_and_a_short_one_is_left_alone() {
    let mut b = Bench::new("cells");
    let (_, _) = front_and_plan(&mut b, [30.0, 20.0]);
    // the standard block is 180 wide, set 10 in from the right of the 420 sheet: its lower left
    // cell (the part number) is 45 wide: x 230 to 275 on the sheet
    let (cell_left, cell_right) = (230.0, 275.0);
    b.ok(
        "drawing.set_field",
        json!({"name": "Model.PartNumber", "value": "BH-0150"}),
    );
    let (at, height, _) = part_number(&b.scene(), "BH-0150").unwrap();
    assert!(
        near(height, 5.0),
        "a number that fits keeps its size: {height}"
    );
    assert!(at.0 + text_width("BH-0150", height, true) < cell_right);
    for long in [
        "BH-0150-REV-C-LONGNAME-77",
        "ASSEMBLY-BEARING-HOUSING-0150-REV-C-ISSUE-4",
    ] {
        b.ok(
            "drawing.set_field",
            json!({"name": "Model.PartNumber", "value": long}),
        );
        let (at, height, shown) = part_number(&b.scene(), "BH-0150-")
            .or_else(|| part_number(&b.scene(), "ASSEMBLY"))
            .unwrap();
        let end = at.0 + text_width(&shown, height, true);
        assert!(at.0 >= cell_left, "{at:?}");
        assert!(
            end < cell_right,
            "{shown} runs to {end}, past the cell's {cell_right}"
        );
        // (still legible; and what does not fit even then is cut short, said with an ellipsis)
        assert!(height >= 5.0 * 0.5, "{height}");
        assert!(shown == long || shown.ends_with('\u{2026}'), "{shown}");
    }
}

// ------------------------------------------------------------------ 7: the surface symbol

#[test]
fn a_surface_symbol_on_an_upright_edge_has_no_bar_that_leads_nowhere_and_its_words_do_not_overlap()
{
    let mut b = Bench::new("stray");
    let (front, _) = front_and_plan(&mut b, [30.0, 20.0]);
    let before = b.scene();
    // the left edge of the front view: x = -30, 10 high
    let r = b.ok(
        "drawing.add_surface_texture",
        json!({"view": front, "at": [-30.0, 0.0], "ra": 3.2, "method": "ground",
               "allowance": 0.5}),
    );
    assert_eq!(r["edge"]["angle"].as_f64().unwrap().round(), 90.0, "{r}");
    let after = b.scene();
    // the lines the symbol added
    let mut longest = 0.0_f64;
    for i in &after.items {
        if let Item::Line { a, b: e, pen } = i
            && near(pen.width, 0.25)
            && !before.items.contains(i)
        {
            longest = longest.max((a.0 - e.0).hypot(a.1 - e.1));
        }
    }
    // the biggest piece of the symbol is the closing line of its triangle, 3 text heights tall
    // at 60 degrees: 2 x 3 h / tan 60; nothing is longer, whatever the words say
    let h = 3.5;
    let closing = 2.0 * 3.0 * h / 3.0_f64.sqrt();
    assert!(
        longest <= closing + 1e-6,
        "a line of {longest} mm, the triangle's side is {closing}"
    );
    // the words stand clear of one another and of the symbol's lines
    let boxes: Vec<(String, (f64, f64, f64, f64))> = after
        .items
        .iter()
        .filter(|i| !before.items.contains(i))
        .filter_map(|i| match i {
            Item::Text {
                text,
                at,
                height,
                align,
                bold,
                ..
            } => {
                let x0 = sf_drawing::start_x(text, at.0, *height, *bold, align);
                Some((
                    text.clone(),
                    (
                        x0,
                        at.1,
                        x0 + text_width(text, *height, *bold),
                        at.1 + height,
                    ),
                ))
            }
            _ => None,
        })
        .collect();
    assert!(boxes.len() >= 3, "{boxes:?}");
    for (n, (ta, a)) in boxes.iter().enumerate() {
        for (tb, c) in boxes.iter().skip(n + 1) {
            let meet = a.0 < c.2 && c.0 < a.2 && a.1 < c.3 && c.1 < a.3;
            assert!(!meet, "{ta} {a:?} stands on {tb} {c:?}");
        }
    }
}

#[test]
fn a_surface_symbol_that_faces_down_has_its_words_under_the_line_that_carries_them() {
    let mut b = Bench::new("down");
    let (front, _) = front_and_plan(&mut b, [30.0, 20.0]);
    let before = b.scene();
    // on the bottom edge of the front view, turned half way round
    b.ok(
        "drawing.add_surface_texture",
        json!({"view": front, "at": [0.0, -5.0], "ra": 3.2, "method": "ground", "quarter_turns": 2}),
    );
    let after = b.scene();
    let new: Vec<&Item> = after
        .items
        .iter()
        .filter(|i| !before.items.contains(i))
        .collect();
    // the long horizontal line is the one the words belong to
    let bar = new
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, .. } if near(a.1, b.1) => Some((a.0.min(b.0), a.0.max(b.0), a.1)),
            _ => None,
        })
        .max_by(|p, q| (p.1 - p.0).total_cmp(&(q.1 - q.0)))
        .expect("the line the words stand on");
    let mut words = 0;
    for i in &new {
        if let Item::Text {
            text,
            at,
            height,
            align,
            bold,
            ..
        } = i
        {
            words += 1;
            let x0 = sf_drawing::start_x(text, at.0, *height, *bold, align);
            let x1 = x0 + text_width(text, *height, *bold);
            // under the line (the symbol hangs from the edge, so the line is at its lower end),
            // within its length, and close to it
            assert!(
                at.1 + height <= bar.2 + 1e-6,
                "{text} is not under the line {bar:?}"
            );
            assert!(at.1 >= bar.2 - 3.0 * height, "{text} is far below the line");
            assert!(
                x0 >= bar.0 - 1e-6 && x1 <= bar.1 + 1e-6,
                "{text} {x0}..{x1} outside {bar:?}"
            );
        }
    }
    assert_eq!(words, 2);
}
