#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The commands of F9 step 6 over MCP: an agent puts two parts on a sheet, looks at the
//! layout and the cuts, makes them overlap and is told, mends it, exports DXF, changes a part
//! and finds the toolpath following.
//!
//! The brief:
//!
//! > A plate 100 x 60 x 6 (its width a parameter, `w`) and a bar 40 x 20 x 6. Cut both from
//! > stock 300 x 200 x 6 with a 6 mm tool and a 10 mm clamp margin. Lay them out, look, put the
//! > bar on top of the plate to see what is said, put it back, write the DXF. Then make the
//! > plate 120 wide.

mod common;

use base64::Engine as _;
use common::{Client, png_size, raw_call, scratch};
use serde_json::{Value, json};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn part_of<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {info}"))
}

fn extent(dxf: &str, key: &str) -> [f64; 2] {
    let lines: Vec<&str> = dxf.lines().collect();
    let at = lines.iter().position(|l| *l == key).unwrap();
    [
        lines[at + 2].parse().unwrap(),
        lines[at + 4].parse().unwrap(),
    ]
}

fn count(dxf: &str, kind: &str) -> usize {
    let lines: Vec<&str> = dxf.lines().collect();
    lines
        .chunks(2)
        .filter(|c| c[0] == "0" && c.get(1) == Some(&kind))
        .count()
}

#[test]
fn an_agent_cuts_two_parts_from_a_sheet_and_finds_the_toolpath_following() {
    let dir = scratch("cam");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    let plate_doc = c.ok("part_new", json!({"title": "Plate"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "w", "expression": 100}));
    c.ok("feature_add_primitive", json!({"a": "w", "b": 60, "c": 6}));
    c.ok("document_save", json!({"path": "plate"}));
    c.ok("part_new", json!({"title": "Bar"}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 20, "c": 6}));
    c.ok("document_save", json!({"path": "bar"}));

    let sheet = c.ok("cam_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // a part is not a sheet
    assert_eq!(
        c.err("cam_info", json!({"doc": plate_doc}))["code"],
        "not_a_cam_sheet"
    );
    // nonsense in the stock is refused and says why
    let bad = c.err("cam_set_sheet", json!({"doc": sheet, "width": -5}));
    assert_eq!(bad["code"], "invalid_input", "{bad}");
    c.ok(
        "cam_set_sheet",
        json!({"doc": sheet, "width": 300, "height": 200, "thickness": 6, "margin": 10}),
    );
    c.ok("cam_set_tool", json!({"doc": sheet, "diameter": 6}));
    let first = c.ok(
        "cam_add_part",
        json!({"doc": sheet, "path": "plate.sforge"}),
    );
    assert_eq!(first["name"], "plate:1");
    c.ok("cam_add_part", json!({"doc": sheet, "path": "bar.sforge"}));

    // laid out on the first free spot: inside the margin and the tool's radius, a gap of 1.5
    // tool diameters between them. A part is centred on its own box, so its position is the
    // corner plus half its size.
    let info = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(info["report"]["ok"], true, "{info}");
    let plate = part_of(&info, "plate:1");
    let bar = part_of(&info, "bar:1");
    let (px, py) = (
        plate["position"][0].as_f64().unwrap(),
        plate["position"][1].as_f64().unwrap(),
    );
    assert!(
        near(px, 10.0 + 3.0 + 50.0) && near(py, 10.0 + 3.0 + 30.0),
        "{plate}"
    );
    let bx = bar["position"][0].as_f64().unwrap();
    assert!(near(bx, 13.0 + 100.0 + 9.0 + 20.0), "{bar}");
    assert!(
        near(bar["position"][1].as_f64().unwrap(), 13.0 + 10.0),
        "{bar}"
    );
    assert_eq!(info["cuts"].as_array().unwrap().len(), 2, "{info}");
    assert!(near(plate["size"]["width"].as_f64().unwrap(), 100.0));
    assert_eq!(plate["loops"][0]["side"], "outside");
    let used = info["used_percent"].as_f64().unwrap();
    assert!(
        near(used, 100.0 * (100.0 * 60.0 + 40.0 * 20.0) / (300.0 * 200.0)),
        "{used}"
    );

    // look at it
    let r = raw_call(&mut c, "cam_render", json!({"doc": sheet}));
    assert_eq!(r["isError"], json!(false), "{r}");
    let blocks = r["content"].as_array().unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(png_size(&png), (900, 600));
    assert_eq!(
        r["structuredContent"]["result"]["parts_drawn"],
        json!(["Sheet", "plate:1", "bar:1"])
    );

    // the bar put on top of the plate: told, and the file is refused
    c.ok(
        "cam_move_part",
        json!({"doc": sheet, "part": "bar:1", "position": [90, 50]}),
    );
    let crowded = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(crowded["report"]["ok"], false, "{crowded}");
    assert!(
        crowded["report"]["message"]
            .as_str()
            .unwrap()
            .contains("overlap"),
        "{crowded}"
    );
    assert_eq!(part_of(&crowded, "bar:1")["by_hand"], true);
    let refused = c.err("cam_export_dxf", json!({"doc": sheet, "path": "nest"}));
    assert_eq!(refused["code"], "incomplete_nest", "{refused}");
    assert!(!dir.join("nest.dxf").exists());

    // put back, and written
    c.ok(
        "cam_move_part",
        json!({"doc": sheet, "part": "bar:1", "position": [142, 23]}),
    );
    let out = c.ok("cam_export_dxf", json!({"doc": sheet, "path": "nest"}));
    assert_eq!(out["cuts"], 2);
    assert!(
        out["layers"]
            .as_array()
            .unwrap()
            .contains(&json!("CUT_OUTER"))
    );
    let text = std::fs::read_to_string(dir.join("nest.dxf"))
        .unwrap()
        .replace("\r\n", "\n");
    // each outline is four lines and four corner arcs, the tool's radius out from the part
    assert_eq!(
        (count(&text, "LINE"), count(&text, "ARC")),
        (8, 8),
        "{text}"
    );
    let (lo, hi) = (extent(&text, "$EXTMIN"), extent(&text, "$EXTMAX"));
    assert!(near(lo[0], 10.0) && near(lo[1], 10.0), "{lo:?}");
    assert!(
        near(hi[0], 142.0 + 20.0 + 3.0) && near(hi[1], 43.0 + 30.0 + 3.0),
        "{hi:?}"
    );
    // an existing file is not replaced by accident
    assert_eq!(
        c.err("cam_export_dxf", json!({"doc": sheet, "path": "nest"}))["code"],
        "file_exists"
    );
    c.ok(
        "cam_export_dxf",
        json!({"doc": sheet, "path": "nest", "overwrite": true}),
    );
    // nor one outside the project
    assert_eq!(
        c.err("cam_export_dxf", json!({"doc": sheet, "path": "../nest"}))["code"],
        "outside_project"
    );

    // cut the plate's outline on the inside of the line: 6 mm smaller
    c.ok(
        "cam_set_side",
        json!({"doc": sheet, "part": "plate:1", "loop": "outer", "side": "inside"}),
    );
    let inner = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(part_of(&inner, "plate:1")["loops"][0]["side"], "inside");
    c.ok(
        "cam_set_side",
        json!({"doc": sheet, "part": "plate:1", "loop": "outer", "side": "default"}),
    );
    let back = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(part_of(&back, "plate:1")["loops"][0]["side"], "outside");
    let wrong = c.err(
        "cam_set_side",
        json!({"doc": sheet, "part": "plate:1", "loop": "hole@1,2", "side": "inside"}),
    );
    assert_eq!(wrong["code"], "unknown_loop", "{wrong}");

    // the plate made wider in its own part (the sheet was asked just now, so the old answer is
    // there to be wrongly reused): the sheet follows the next time it is asked
    c.ok("cam_info", json!({"doc": sheet}));
    c.ok("document_activate", json!({"doc": plate_doc}));
    c.ok("param_set", json!({"name": "w", "expression": 120}));
    c.ok("document_save", json!({"path": "plate", "overwrite": true}));
    let wider = c.ok("cam_info", json!({"doc": sheet}));
    assert!(
        near(
            part_of(&wider, "plate:1")["size"]["width"]
                .as_f64()
                .unwrap(),
            120.0
        ),
        "{wider}"
    );

    // a flat face of a part, and a sketch, on file
    let face = c.ok(
        "dxf_export_face",
        json!({"doc": plate_doc, "face": {"where": {"facing": "top"}}, "path": "plate-top"}),
    );
    assert_eq!(face["entities"], 4);
    let top = std::fs::read_to_string(dir.join("plate-top.dxf")).unwrap();
    assert!(top.contains("\r\n"));
    // a suppressed part leaves the sheet
    c.ok(
        "cam_set_part",
        json!({"doc": sheet, "part": "bar:1", "suppressed": true}),
    );
    let one = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(one["cuts"].as_array().unwrap().len(), 1);
    c.ok("cam_remove_part", json!({"doc": sheet, "part": "bar:1"}));
    assert_eq!(
        c.err(
            "cam_move_part",
            json!({"doc": sheet, "part": "bar:1", "position": [1, 1]})
        )["code"],
        "unknown_part"
    );
}

#[test]
fn a_sheet_follows_parameters_picks_its_cut_face_and_opens_the_old_programs_nest() {
    let dir = scratch("cam-more");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    // a block with a step: the largest flat face is not the one the thickness runs between
    c.ok("part_new", json!({"title": "Tile"}));
    c.ok("feature_add_primitive", json!({"a": 50, "b": 30, "c": 4}));
    c.ok("document_save", json!({"path": "tile"}));
    let sheet = c.ok("cam_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    // the stock and the tool are expressions over the sheet's own parameters
    c.ok(
        "param_set",
        json!({"doc": sheet, "name": "stock", "expression": 4}),
    );
    c.ok(
        "param_set",
        json!({"doc": sheet, "name": "cutter", "expression": 8}),
    );
    c.ok(
        "cam_set_sheet",
        json!({"doc": sheet, "width": 400, "height": 300, "thickness": "stock", "margin": 5}),
    );
    c.ok(
        "cam_set_tool",
        json!({"doc": sheet, "diameter": "cutter", "lead_length": 2}),
    );
    let added = c.ok(
        "cam_add_part",
        json!({"doc": sheet, "path": "tile.sforge", "name": "T"}),
    );
    assert_eq!(added["report"]["ok"], true, "{added}");
    let info = c.ok("cam_info", json!({"doc": sheet}));
    assert_eq!(info["tool"]["diameter"], 8.0, "{info}");
    assert_eq!(info["tool"]["lead_length"], 2.0);
    assert_eq!(info["sheet"]["thickness"], 4.0);
    let neg = c.err("cam_set_sheet", json!({"doc": sheet, "margin": -1}));
    assert_eq!(neg["code"], "invalid_input", "{neg}");
    let flat = c.err("cam_set_tool", json!({"doc": sheet, "diameter": 0}));
    assert_eq!(flat["code"], "invalid_input", "{flat}");
    // a part given a spot by hand stays when the next one is laid out
    let by_hand = c.ok(
        "cam_add_part",
        json!({"doc": sheet, "path": "tile.sforge", "name": "H", "position": [300, 200]}),
    );
    assert_eq!(part_of(&by_hand, "H")["position"], json!([300.0, 200.0]));
    let next = c.ok(
        "cam_add_part",
        json!({"doc": sheet, "path": "tile.sforge", "name": "N"}),
    );
    assert_eq!(
        part_of(&next, "H")["position"],
        json!([300.0, 200.0]),
        "{next}"
    );
    assert_eq!(
        part_of(&next, "T")["position"],
        part_of(&by_hand, "T")["position"]
    );
    c.ok("cam_remove_part", json!({"doc": sheet, "part": "H"}));
    c.ok("cam_remove_part", json!({"doc": sheet, "part": "N"}));
    // a name is taken once
    let again = c.err(
        "cam_add_part",
        json!({"doc": sheet, "path": "tile.sforge", "name": "T"}),
    );
    assert_eq!(again["code"], "name_taken");
    c.ok("cam_add_part", json!({"doc": sheet, "path": "tile.sforge"}));
    // the second sits a tool-and-a-half to the right of the first
    let info = c.ok("cam_info", json!({"doc": sheet}));
    let x = |n: &str| part_of(&info, n)["position"][0].as_f64().unwrap();
    assert!(near(x("tile:1") - x("T"), 50.0 + 1.5 * 8.0), "{info}");
    // a thicker stock is a warning about the stock, not an error
    c.ok(
        "param_set",
        json!({"doc": sheet, "name": "stock", "expression": 6}),
    );
    let thick = c.ok("cam_info", json!({"doc": sheet}));
    assert!(
        thick["report"]["warnings"].to_string().contains("mm thick"),
        "{thick}"
    );
    assert_eq!(thick["report"]["ok"], true);

    // the cut face picked by hand: the bottom, not the top
    let picked = c.ok(
        "cam_set_cut_face",
        json!({"doc": sheet, "part": "T", "face": {"where": {"facing": "bottom"}}}),
    );
    assert_eq!(
        part_of(&picked, "T")["cut_face"]["picked_by_hand"],
        true,
        "{picked}"
    );
    let not_flat = c.err("cam_set_cut_face", json!({"doc": sheet, "part": "T", "face": {"where": {"facing": "top"}, "type": "cylinder"}}));
    assert!(
        ["no_match", "invalid_input", "not_flat"].contains(&not_flat["code"].as_str().unwrap()),
        "{not_flat}"
    );
    let flipped = c.ok(
        "cam_set_part",
        json!({"doc": sheet, "part": "T", "flip": true}),
    );
    assert_eq!(
        part_of(&flipped, "T")["cut_face"]["flip"],
        true,
        "{flipped}"
    );
    // an assembly is not something to cut
    let asm = c.ok("assembly_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("document_save", json!({"doc": asm, "path": "asm"}));
    let no = c.err("cam_add_part", json!({"doc": sheet, "path": "asm.sforge"}));
    assert_eq!(no["code"], "not_cuttable", "{no}");

    // saved and opened again, it is the same sheet
    c.ok("document_save", json!({"doc": sheet, "path": "sheet"}));
    let again = c.ok("document_open", json!({"path": "sheet.sforge"}));
    let reopened = c.ok("cam_info", json!({"doc": again["doc"]}));
    assert_eq!(reopened["parts"].as_array().unwrap().len(), 2);
    assert_eq!(reopened["report"]["ok"], true, "{reopened}");

    // the old program's nest of the example, with its parts beside it
    let from = common::oracle("examples/plywood-tote");
    for f in [
        "Base.pdat",
        "End Panel.pdat",
        "Side Panel.pdat",
        "Tote Nest.cdat",
    ] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    let old = c.ok("document_open", json!({"path": "Tote Nest.cdat"}));
    let nest = c.ok("cam_info", json!({"doc": old["doc"]}));
    assert_eq!(nest["parts"].as_array().unwrap().len(), 5, "{nest}");
    assert_eq!(nest["report"]["ok"], true, "{nest}");
    assert_eq!(
        nest["cuts"].as_array().unwrap().len(),
        5 + 2 * 2 + 6 * 2,
        "{nest}"
    );
    let dxf = c.ok("cam_export_dxf", json!({"doc": old["doc"], "path": "tote"}));
    assert_eq!(dxf["cuts"], 21);

    // a sketch on file
    c.ok("part_new", json!({"title": "Drawn"}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}));
    let sid = sk["sketch"].clone();
    c.ok(
        "sketch_add_circle",
        json!({"sketch": sid, "center": [5, 5], "radius": 3}),
    );
    let w = c.ok("dxf_export_sketch", json!({"sketch": sid, "path": "drawn"}));
    assert_eq!(w["entities"], 1, "{w}");
    assert!(
        std::fs::read_to_string(dir.join("drawn.dxf"))
            .unwrap()
            .contains("CIRCLE")
    );
}
