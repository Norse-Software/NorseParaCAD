#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The export formats, each written by the program and read again by something that is not the
//! writer: `sf_io::readback` (small readers made from the file formats), or the program's own
//! importer. Expected numbers are worked by hand: a box of 10 x 20 x 30 mm has the volume
//! 6000 mm3, the area 2 (10 x 20 + 10 x 30 + 20 x 30) = 2200 mm2 and, as a mesh, 12 triangles
//! and 8 corners. The refusals say what failed, which file and what to do.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_io::readback::{read_3mf, read_dxf, read_pdf, read_png, read_stl, read_svg};

fn box_part(c: &mut Client) {
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30, "origin": [0, 0, 0]}),
    );
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-12)
}

fn message(e: &Value) -> String {
    format!(
        "{} | {}",
        e["message"].as_str().unwrap(),
        e["hint"].as_str().unwrap_or("")
    )
}

#[test]
fn a_box_as_binary_and_text_stl_is_twelve_triangles_and_6000_cubic_millimetres() {
    let dir = scratch("rt-stl");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    box_part(&mut c);
    let bin = c.ok("part_export_mesh", json!({"path": "box"}));
    assert_eq!(bin["triangles"], 12);
    assert_eq!(bin["watertight"], true);
    let ascii = c.ok(
        "part_export_mesh",
        json!({"path": "box-text", "ascii": true}),
    );
    assert_eq!(ascii["ascii"], true);
    for (file, want_ascii) in [("box.stl", false), ("box-text.stl", true)] {
        let info = read_stl(&std::fs::read(dir.join(file)).unwrap()).unwrap();
        assert_eq!(info.ascii, want_ascii, "{file}");
        assert_eq!(info.triangles, 12, "{file}");
        assert_eq!(info.corners, 8, "{file}");
        assert!(near(info.volume, 6000.0, 1e-5), "{file}: {}", info.volume);
        assert!(near(info.area, 2200.0, 1e-5), "{file}: {}", info.area);
        for k in 0..3 {
            assert!(info.min[k].abs() < 1e-5, "{file} min {:?}", info.min);
        }
        assert!(
            near(info.max[0], 10.0, 1e-6)
                && near(info.max[1], 20.0, 1e-6)
                && near(info.max[2], 30.0, 1e-6),
            "{file} max {:?}",
            info.max
        );
    }
    // binary: 84 bytes and 50 for each of the 12 triangles
    assert_eq!(
        std::fs::metadata(dir.join("box.stl")).unwrap().len(),
        84 + 50 * 12
    );
}

#[test]
fn a_tolerance_in_millimetres_decides_how_many_triangles_a_cylinder_gets() {
    let dir = scratch("rt-tol");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    // radius 10, height 20: volume pi r^2 h = 6283.185...
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    );
    let exact = std::f64::consts::PI * 100.0 * 20.0;
    let mut last = 0usize;
    let mut volumes = Vec::new();
    for tol in [1.0, 0.01, 0.001] {
        let r = c.ok(
            "part_export_mesh",
            json!({"path": format!("cyl-{tol}"), "tolerance": tol}),
        );
        assert!(
            near(r["deflection_mm"].as_f64().unwrap(), tol, 1e-12),
            "{r}"
        );
        let info = read_stl(&std::fs::read(dir.join(format!("cyl-{tol}.stl"))).unwrap()).unwrap();
        assert_eq!(info.triangles, r["triangles"].as_u64().unwrap() as usize);
        assert!(
            info.triangles > last,
            "tolerance {tol}: {} triangles after {last}",
            info.triangles
        );
        last = info.triangles;
        // a mesh inside a cylinder is smaller than the cylinder, by about the sagitta share:
        // never more than 2 * tol / r of the volume (here a generous bound)
        assert!(info.volume <= exact * 1.000_01, "{tol}: {}", info.volume);
        assert!(
            info.volume >= exact * (1.0 - 3.0 * tol / 10.0),
            "{tol}: {}",
            info.volume
        );
        volumes.push(info.volume);
    }
    assert!(
        volumes[0] < volumes[2],
        "a finer mesh is closer to the cylinder: {volumes:?}"
    );
    assert!(near(volumes[2], exact, 1e-3), "{volumes:?}");
    // outside the range is refused with the way out
    let e = c.err("part_export_mesh", json!({"path": "x", "tolerance": 50}));
    assert_eq!(e["code"], "invalid_input");
    assert!(message(&e).contains("0.001 to 5"), "{e}");
}

#[test]
fn a_3mf_says_its_unit_and_keeps_the_size_and_the_colour() {
    let dir = scratch("rt-3mf");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    box_part(&mut c);
    // the plain 3MF: millimetres, 12 triangles
    c.ok(
        "part_export_mesh",
        json!({"path": "plain", "format": "3mf"}),
    );
    let plain = read_3mf(&std::fs::read(dir.join("plain.3mf")).unwrap()).unwrap();
    assert_eq!(
        (plain.unit.as_str(), plain.triangles, plain.corners),
        ("millimeter", 12, 8)
    );
    assert!(near(plain.volume, 6000.0, 1e-9), "{}", plain.volume);
    assert!(plain.colours.is_empty());
    // inches and a colour
    let r = c.ok(
        "part_export_mesh",
        json!({"path": "inch", "format": "3mf", "units": "inch", "colour": "#2e86c1"}),
    );
    assert_eq!(r["unit"], "inch");
    let inch = read_3mf(&std::fs::read(dir.join("inch.3mf")).unwrap()).unwrap();
    assert_eq!(inch.unit, "inch");
    assert_eq!(inch.colours, vec!["#2E86C1".to_owned()]);
    // 10 / 25.4 = 0.3937008 inch, 20 / 25.4 = 0.7874016, 30 / 25.4 = 1.1811024
    for (k, want) in [0.393_700_787, 0.787_401_575, 1.181_102_362]
        .into_iter()
        .enumerate()
    {
        assert!(near(inch.max[k], want, 1e-8), "{k}: {:?}", inch.max);
    }
    // and 6000 mm3 is 6000 / 25.4^3 = 0.366145 cubic inch
    assert!(
        near(inch.volume, 6000.0 / 25.4_f64.powi(3), 1e-8),
        "{}",
        inch.volume
    );
    // centimetres
    c.ok(
        "part_export_mesh",
        json!({"path": "cm", "format": "3mf", "units": "cm"}),
    );
    let cm = read_3mf(&std::fs::read(dir.join("cm.3mf")).unwrap()).unwrap();
    assert!(
        near(cm.volume, 6.0, 1e-9),
        "6000 mm3 is 6 cm3: {}",
        cm.volume
    );
}

#[test]
fn what_an_stl_cannot_hold_and_what_is_not_a_unit_or_colour_is_refused_with_a_way_out() {
    let dir = scratch("rt-refuse");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    box_part(&mut c);
    let e = c.err("part_export_mesh", json!({"path": "a", "units": "inch"}));
    assert_eq!(e["code"], "unsupported_option");
    assert!(
        message(&e).contains("no unit") && message(&e).contains("3mf"),
        "{e}"
    );
    let e = c.err(
        "part_export_mesh",
        json!({"path": "a", "colour": "#ff0000"}),
    );
    assert_eq!(e["code"], "unsupported_option");
    assert!(
        message(&e).contains("colour") && message(&e).contains("3MF"),
        "{e}"
    );
    let e = c.err(
        "part_export_mesh",
        json!({"path": "a", "format": "3mf", "units": "furlong"}),
    );
    assert_eq!(e["code"], "invalid_input");
    assert!(
        message(&e).contains("furlong") && message(&e).contains("Use mm"),
        "{e}"
    );
    let e = c.err(
        "part_export_mesh",
        json!({"path": "a", "format": "3mf", "colour": "red"}),
    );
    assert_eq!(e["code"], "invalid_input");
    assert!(message(&e).contains("#rrggbb"), "{e}");
    assert!(!dir.join("a.stl").exists() && !dir.join("a.3mf").exists());
}

#[test]
fn a_step_file_comes_back_as_the_same_solid_and_names_what_it_holds() {
    let dir = scratch("rt-step");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    box_part(&mut c);
    c.ok("part_export_step", json!({"path": "box"}));
    let text = std::fs::read_to_string(dir.join("box.step")).unwrap();
    // read by hand: the header, one closed shell with six faces, one solid
    assert!(text.starts_with("ISO-10303-21;") && text.trim_end().ends_with("END-ISO-10303-21;"));
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP").count(), 1);
    assert_eq!(text.matches("ADVANCED_FACE").count(), 6);
    // the program's own importer
    c.ok("part_new", json!({}));
    c.ok("feature_add_import", json!({"path": "box.step"}));
    let m = c.ok("part_measure", json!({}));
    assert!(
        near(m["bodies"][0]["volume"].as_f64().unwrap(), 6000.0, 1e-6),
        "{m}"
    );
    // inches change the unit word, not the solid
    c.ok(
        "part_export_step",
        json!({"path": "box-in", "units": "inch"}),
    );
    let inch = std::fs::read_to_string(dir.join("box-in.step")).unwrap();
    assert!(
        inch.contains("INCH") || inch.contains("inch"),
        "unit named in the file"
    );
}

#[test]
fn a_file_that_cannot_be_written_says_what_failed_which_file_and_what_to_do() {
    let dir = scratch("rt-errors");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // nothing to write yet
    c.ok("part_new", json!({}));
    for (tool, args) in [
        ("part_export_mesh", json!({"path": "none"})),
        ("part_export_step", json!({"path": "none"})),
    ] {
        let e = c.err(tool, args);
        assert_eq!(e["code"], "nothing_to_export", "{tool}");
        let m = message(&e);
        assert!(
            m.contains("nothing to write") && m.contains("no body"),
            "{tool}: {m}"
        );
        assert!(m.contains("Add a feature"), "{tool}: {m}");
    }
    box_part(&mut c);
    // a folder that is not there (inside the project, so the path itself is allowed)
    for (tool, args, what, ext) in [
        (
            "part_export_mesh",
            json!({"path": "nowhere/a.stl"}),
            "STL",
            "a.stl",
        ),
        (
            "part_export_mesh",
            json!({"path": "nowhere/a.3mf", "format": "3mf"}),
            "3MF",
            "a.3mf",
        ),
        (
            "part_export_step",
            json!({"path": "nowhere/a.step"}),
            "STEP",
            "a.step",
        ),
    ] {
        let e = c.err(tool, args);
        assert_eq!(e["code"], "file_error", "{tool}: {e}");
        let m = message(&e);
        assert!(m.contains(what) && m.contains(ext), "{m}");
        assert!(
            m.contains("folder does not exist") && m.contains("Create the folder"),
            "{m}"
        );
    }
    // a name that is a folder
    std::fs::create_dir_all(dir.join("taken.stl")).unwrap();
    let e = c.err(
        "part_export_mesh",
        json!({"path": "taken.stl", "overwrite": true}),
    );
    assert_eq!(e["code"], "file_error");
    assert!(message(&e).contains("is a folder"), "{e}");
    // a file that is there is not replaced unless said
    c.ok("part_export_mesh", json!({"path": "once"}));
    let e = c.err("part_export_mesh", json!({"path": "once"}));
    assert_eq!(e["code"], "file_exists");
    assert!(message(&e).contains("overwrite: true"), "{e}");
}

#[test]
fn a_sketch_as_dxf_comes_back_with_the_same_lines_and_circles() {
    let dir = scratch("rt-dxf-sketch");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [30, 20]}),
    );
    c.ok(
        "sketch_add_circle",
        json!({"sketch": sk, "center": [15, 10], "radius": 4}),
    );
    let w = c.ok("dxf_export_sketch", json!({"sketch": sk, "path": "plate"}));
    assert_eq!(w["entities"], 5, "{w}");
    // read by hand: four lines, one circle, the layers it declares are the layers it uses
    let info = read_dxf(&std::fs::read_to_string(dir.join("plate.dxf")).unwrap()).unwrap();
    assert_eq!(info.version, "AC1009");
    assert_eq!((info.count("LINE"), info.count("CIRCLE")), (4, 1));
    for (_, layer) in info.entities.keys() {
        assert!(
            info.layers_declared.contains(layer),
            "layer {layer} used but not declared"
        );
    }
    // the program's own importer reads the same
    let sk2 = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    let got = c.ok(
        "sketch_import_dxf",
        json!({"sketch": sk2, "path": "plate.dxf"}),
    );
    assert_eq!(
        (got["lines"].as_u64(), got["circles"].as_u64()),
        (Some(4), Some(1)),
        "{got}"
    );
}

/// A drawing of the 10 x 20 x 30 box on an A3 sheet.
fn drawing(c: &mut Client, dir: &std::path::Path) -> String {
    box_part(c);
    c.ok("document_save", json!({"path": "block"}));
    assert!(dir.join("block.sforge").exists());
    let d = c.ok("drawing_new", json!({"title": "Block", "size": "A3"}));
    let doc = d["doc"].as_str().unwrap().to_owned();
    let v = c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "block.sforge"}),
    );
    assert_eq!(v["views"].as_array().unwrap().len(), 4, "{v}");
    doc
}

#[test]
fn a_drawing_goes_out_as_dxf_with_a_layer_for_each_kind_of_line() {
    let dir = scratch("rt-dxf-drawing");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = drawing(&mut c, &dir);
    let w = c.ok(
        "drawing_export_dxf",
        json!({"doc": doc, "path": "sheet", "version": "r12"}),
    );
    let info = read_dxf(&std::fs::read_to_string(dir.join("sheet.dxf")).unwrap()).unwrap();
    assert_eq!(info.version, "AC1009");
    assert_eq!(info.units_code, Some(4), "millimetres");
    assert_eq!(
        w["entities"].as_u64().unwrap() as usize,
        info.entities.values().sum::<usize>()
    );
    // the visible edges of a box are lines on their own layer; the frame and title block on theirs
    assert!(info.on_layer("VIEW_VISIBLE") >= 12, "{:?}", info.entities);
    assert!(info.on_layer("BORDER") >= 4, "{:?}", info.entities);
    for (_, layer) in info.entities.keys() {
        assert!(
            info.layers_declared.contains(layer),
            "layer {layer} used but not declared"
        );
    }
    // the program's own importer reads the visible layer: as many lines as the file holds there
    c.ok("part_new", json!({}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    let got = c.ok(
        "sketch_import_dxf",
        json!({"sketch": sk, "path": "sheet.dxf", "layers": ["VIEW_VISIBLE"]}),
    );
    assert_eq!(
        got["lines"].as_u64().unwrap() as usize,
        info.count_on("LINE", "VIEW_VISIBLE"),
        "{got}"
    );
    // a version that is not written is refused, and nothing is left behind
    let e = c.err(
        "drawing_export_dxf",
        json!({"doc": doc, "path": "r2000", "version": "r2000"}),
    );
    assert_eq!(e["code"], "invalid_input");
    assert!(
        message(&e).contains("r2000") && message(&e).contains("r12"),
        "{e}"
    );
    assert!(!dir.join("r2000.dxf").exists());
}

#[test]
fn a_drawing_goes_out_as_pdf_svg_and_png_at_the_size_of_the_sheet() {
    let dir = scratch("rt-sheet");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = drawing(&mut c, &dir);
    // A3 landscape: 420 x 297 mm = 1190.55 x 841.89 points
    let p = c.ok("drawing_export_pdf", json!({"doc": doc, "path": "sheet"}));
    assert_eq!(p["pages"], 1);
    let pdf = read_pdf(&std::fs::read(dir.join("sheet.pdf")).unwrap()).unwrap();
    assert_eq!(pdf.pages, 1);
    assert!(pdf.xref_ok && pdf.has_vector_content);
    let b = pdf.media_boxes[0];
    assert!(
        near(b[2] - b[0], 420.0 * 72.0 / 25.4, 1e-4)
            && near(b[3] - b[1], 297.0 * 72.0 / 25.4, 1e-4),
        "{b:?}"
    );
    // SVG: 420 x 297 mm, the same view box, vector elements in it
    c.ok("drawing_export_svg", json!({"doc": doc, "path": "sheet"}));
    let svg = read_svg(&std::fs::read_to_string(dir.join("sheet.svg")).unwrap()).unwrap();
    assert_eq!((svg.width_mm, svg.height_mm), (420.0, 297.0));
    assert_eq!(svg.view_box[2..], [420.0, 297.0]);
    let strokes: usize = ["line", "path", "polyline"]
        .iter()
        .map(|k| svg.elements.get(*k).copied().unwrap_or(0))
        .sum();
    // a box has 12 edges; four views of it draw more than that
    assert!(strokes > 12, "{:?}", svg.elements);
    // PNG by dots to the inch: 300 dpi on 420 mm is 420 / 25.4 * 300 = 4960 pixels
    let r = c.ok(
        "drawing_export_png",
        json!({"doc": doc, "path": "dpi", "dpi": 300}),
    );
    let png = read_png(&std::fs::read(dir.join("dpi.png")).unwrap()).unwrap();
    assert_eq!((png.width, png.height), (4960, 3507), "{r}");
    assert!(near(png.dpi.unwrap(), 300.0, 1e-3), "{:?}", png.dpi);
    // PNG by width in pixels: 2000 wide, the resolution follows: 2000 / (420 / 25.4) = 120.95 dpi
    let r = c.ok(
        "drawing_export_png",
        json!({"doc": doc, "path": "wide", "width": 2000}),
    );
    let png = read_png(&std::fs::read(dir.join("wide.png")).unwrap()).unwrap();
    assert_eq!(png.width, 2000, "{r}");
    assert_eq!(png.height, (2000.0_f64 * 297.0 / 420.0) as u32, "{r}");
    assert!(
        near(png.dpi.unwrap(), 2000.0 * 25.4 / 420.0, 1e-3),
        "{:?}",
        png.dpi
    );
    // both at once is refused
    let e = c.err(
        "drawing_export_png",
        json!({"doc": doc, "path": "both", "width": 2000, "dpi": 100}),
    );
    assert_eq!(e["code"], "invalid_input");
    assert!(message(&e).contains("not both"), "{e}");
    let e = c.err(
        "drawing_export_png",
        json!({"doc": doc, "path": "huge", "dpi": 5000}),
    );
    assert!(message(&e).contains("25 to 1200"), "{e}");
}

#[test]
fn a_sheet_that_cannot_be_written_or_is_empty_says_so() {
    let dir = scratch("rt-sheet-errors");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let d = c.ok("drawing_new", json!({"title": "Empty", "size": "A4"}));
    let doc = d["doc"].as_str().unwrap().to_owned();
    // an empty sheet is written, with a warning that it holds nothing but the frame
    let raw = c.call("drawing_export_svg", json!({"doc": doc, "path": "empty"}));
    let text = raw["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains("no views yet"), "{text}");
    for (tool, ext, what) in [
        ("drawing_export_pdf", "pdf", "PDF"),
        ("drawing_export_svg", "svg", "SVG"),
        ("drawing_export_png", "png", "PNG"),
        ("drawing_export_dxf", "dxf", "DXF"),
    ] {
        let e = c.err(
            tool,
            json!({"doc": doc, "path": format!("nowhere/x.{ext}")}),
        );
        assert_eq!(e["code"], "file_error", "{tool}: {e}");
        let m = message(&e);
        assert!(m.contains(what) && m.contains(&format!("x.{ext}")), "{m}");
        assert!(
            m.contains("folder does not exist") && m.contains("Create the folder"),
            "{m}"
        );
    }
}
