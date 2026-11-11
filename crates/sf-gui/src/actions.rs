//! What each button of the ribbon does. A button does one of three things: something in the
//! window itself (a view, a panel, a theme), a command on the session (the same command an agent
//! can call), or it says that it is not made yet and in which step of the plan it will be. Nothing
//! is left that only looks like a button.

use serde_json::{Value, json};
use sf_core::model::DocKind;

/// What a document must be for a command to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// A part the session holds.
    Part,
    /// An assembly the session holds.
    Assembly,
    /// The session itself.
    Session,
    /// A part or an assembly (a view, a measure, a material ...).
    PartOrAssembly,
    /// A drawing.
    Drawing,
    /// A drawing or a cutting sheet.
    DrawingOrCam,
    /// A cutting sheet.
    Cam,
}

impl Needs {
    /// Whether a document of this kind is one the button works on.
    pub fn allows(self, kind: DocKind) -> bool {
        match self {
            Needs::Session => true,
            Needs::Part => kind == DocKind::Part,
            Needs::Assembly => kind == DocKind::Assembly,
            Needs::PartOrAssembly => matches!(kind, DocKind::Part | DocKind::Assembly),
            Needs::Drawing => kind == DocKind::Drawing,
            Needs::DrawingOrCam => matches!(kind, DocKind::Drawing | DocKind::Cam),
            Needs::Cam => kind == DocKind::Cam,
        }
    }

    /// Why a button is grey when the document in front is of another kind.
    pub fn reason(self) -> &'static str {
        match self {
            Needs::Session => "Needs the session",
            Needs::Part => "Needs a part: open or make one",
            Needs::Assembly => "Needs an assembly: open or make one",
            Needs::PartOrAssembly => "Needs a part or an assembly: open or make one",
            Needs::Drawing => "Needs a drawing: open or make one",
            Needs::DrawingOrCam => "Needs a drawing or a cutting sheet: open or make one",
            Needs::Cam => "Needs a cutting sheet: open or make one",
        }
    }
}

/// The kind of document a ribbon button works on, when it works on one kind only. Buttons that
/// work anywhere (file, view, settings) are not here.
pub fn needs_of(label: &str) -> Option<Needs> {
    Some(match label {
        // the 3D Model tab, the Sculpt tab and what only a part has
        "Start 2D Sketch"
        | "Start 3D Sketch"
        | "Extrude"
        | "Revolve"
        | "Sweep"
        | "Loft"
        | "Import"
        | "Box"
        | "Cylinder"
        | "Sphere"
        | "Cone"
        | "Coil"
        | "Torus"
        | "Code"
        | "Hole"
        | "Fillet"
        | "Chamfer"
        | "Shell"
        | "Draft"
        | "Split"
        | "Thicken"
        | "Combine"
        | "Rib"
        | "Emboss"
        | "Scale"
        | "Delete Face"
        | "Move Face"
        | "Replace Face"
        | "Split Face"
        | "Patch"
        | "Copy Surface"
        | "Extend Surface"
        | "Trim Surface"
        | "Stitch"
        | "Thicken Surface"
        | "Surface Sweep"
        | "Thread"
        | "Plane"
        | "Work Axis"
        | "Work Point"
        | "UCS"
        | "Plane from 3 Points"
        | "Angle Plane"
        | "Tangent Plane"
        | "Mid-plane"
        | "Rectangular Pattern"
        | "Circular Pattern"
        | "Mirror"
        | "Sheet Base"
        | "Flange"
        | "Hem"
        | "Contour Flange"
        | "Corner"
        | "Cut-out"
        | "Form"
        | "Convert to Sheet Metal"
        | "Sheet Styles"
        | "Bend"
        | "Unfold"
        | "Weld"
        | "Weld Prep"
        | "Weld Report"
        | "Frame"
        | "Cut List"
        | "Boss"
        | "Rest"
        | "Snap Hook"
        | "Lip"
        | "Groove"
        | "Vent"
        | "Mould Split"
        | "Mould Report"
        | "Save Template"
        | "Insert Template"
        | "Derive Part"
        | "Mass Properties"
        | "Export STEP"
        | "Export PNG" => Needs::Part,
        "Stress check" | "Draft Analysis" | "Curvature" | "Min Radius" | "Wall Thickness" => {
            Needs::Part
        }
        "Part Family" => Needs::Part,
        "Variant" | "Change Size" | "Similar Part" | "Representations" | "Simplify" => {
            Needs::Assembly
        }
        "Move Body" | "Material" | "Appearance" | "Measure" | "Section" | "Section Analysis"
        | "Render" | "Animate" => Needs::PartOrAssembly,
        // the Assembly tab
        "Place" | "Ground" | "Drag" | "Mate" | "Flush" | "Angle" | "Tangent" | "Insert"
        | "Pattern" | "Copy" | "Mirror Parts" | "Replace" | "Replace All" | "Joint"
        | "Interference" | "Bill of Materials" => Needs::Assembly,
        "Parallel" | "Perpendicular" | "Distance" | "Symmetric" | "Gear" | "Rack" | "Drive"
        | "Conflicts" | "Flexible" | "Path" | "Cam" => Needs::Assembly,
        // the drawing tools of the Manage tab
        "Base View" | "Projected" | "Section View" | "Detail View" | "Auxiliary View"
        | "Parts List" | "Balloon" | "Dimension" | "Angular" | "Radius" | "Diameter" | "Note"
        | "Centre Mark" | "Auto Centre Marks" | "Centre Line" | "Hole Note"
        | "Chamfer Dimension" | "Baseline" | "Chain" | "Ordinate" | "Hole Table"
        | "Revision Table" | "Custom Table" | "Export PDF" | "Export SVG" => Needs::Drawing,
        "Surface Texture" | "Weld Symbol" | "Edge Symbol" | "Feature Frame" | "Datum Feature"
        | "Datum Target" | "Broken View" | "Crop View" | "Broken-out Section" | "Shading"
        | "Exploded View" => Needs::Drawing,
        "Export DXF" => Needs::DrawingOrCam,
        // the cutting sheet
        "Sheet" | "Tool" | "Nest" | "Toolpath" | "G-code" => Needs::Cam,
        // machining a part (its windows send the cam.* commands of the part)
        "Machining" | "Machine Setup" | "Tool Library" | "Facing" | "Pocket"
        | "Adaptive Clearing" | "Contour" | "Drilling" | "Trace" | "Parallel Finish"
        | "Waterline Finish" | "Trochoidal Slot" | "Simulate" | "Post Process" => Needs::Part,
        _ => return None,
    })
}

/// Why a command that makes CAD geometry is grey while the Print tab is in front.
pub const PRINT_TAB_WHY: &str = "Switch to the 3D Model tab";

/// The commands that make or change CAD geometry (a sketch, a solid, a feature): they belong to
/// the 3D Model tab. They are grey in the Print tab, wherever they are reached from (the ribbon,
/// the radial quick menu, "Repeat last"), see `Shell::why_grey` and `Shell::run_command`.
pub fn creates_cad(label: &str) -> bool {
    matches!(
        label,
        "Start 2D Sketch"
            | "Start 3D Sketch"
            | "Extrude"
            | "Revolve"
            | "Sweep"
            | "Loft"
            | "Box"
            | "Cylinder"
            | "Sphere"
            | "Cone"
            | "Coil"
            | "Torus"
            | "Code"
            | "Hole"
            | "Fillet"
            | "Chamfer"
            | "Shell"
            | "Draft"
            | "Split"
            | "Thicken"
            | "Combine"
            | "Rib"
            | "Emboss"
            | "Scale"
            | "Delete Face"
            | "Move Face"
            | "Replace Face"
            | "Split Face"
            | "Patch"
            | "Copy Surface"
            | "Extend Surface"
            | "Trim Surface"
            | "Stitch"
            | "Thicken Surface"
            | "Surface Sweep"
            | "Thread"
            | "Plane"
            | "Work Axis"
            | "Work Point"
            | "UCS"
            | "Plane from 3 Points"
            | "Angle Plane"
            | "Tangent Plane"
            | "Mid-plane"
            | "Rectangular Pattern"
            | "Circular Pattern"
            | "Mirror"
            | "Move Body"
            | "Insert Template"
            | "Derive Part"
            | "Sheet Base"
            | "Flange"
            | "Hem"
            | "Contour Flange"
            | "Corner"
            | "Cut-out"
            | "Form"
            | "Convert to Sheet Metal"
            | "Bend"
            | "Unfold"
            | "Weld"
            | "Weld Prep"
            | "Frame"
            | "Boss"
            | "Rest"
            | "Snap Hook"
            | "Lip"
            | "Groove"
            | "Vent"
            | "Mould Split"
    )
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Happens in the window.
    Local,
    /// A command on the session, with the arguments the button gives it.
    Command {
        name: &'static str,
        args: Value,
        needs: Needs,
    },
    /// Not made yet: the step of the plan (`F10.n`) it comes in.
    Later(&'static str),
}

fn cmd(name: &'static str, args: Value, needs: Needs) -> Do {
    Do::Command { name, args, needs }
}

fn primitive(kind: &str, a: f64, b: f64, c: f64) -> Do {
    cmd(
        "feature.add_primitive",
        json!({"kind": kind, "a": a, "b": b, "c": c}),
        Needs::Part,
    )
}

/// What the button with this (English) label does.
pub fn action(label: &str) -> Option<Do> {
    Some(match label {
        // in the window
        "Fit" | "Front" | "Top" | "Right" | "Iso" | "Show edges" | "Dark theme" | "Light theme"
        | "Bigger" | "Smaller" | "Reset size" | "Properties panel" | "Agent panel"
        | "SpaceMouse" | "Edition" | "Settings" | "About" | "Keyboard shortcuts" | "Exit"
        | "Parameters" | "Orthographic" | "Material" | "Appearance" | "Start 2D Sketch"
        | "Start 3D Sketch" | "Drag" | "Grid" | "Measure" | "Section" | "Section Analysis"
        | "New" | "Open" | "Save" | "Save As" | "Import" | "Export STEP" | "Export DXF"
        | "Export PNG" | "Export PDF" | "Export SVG" => Do::Local,
        // the wireframe, in the Sculpt and View tabs (and the Z key)
        "Wireframe" => Do::Local,
        // on the session
        "Box" => primitive("box", 40.0, 30.0, 20.0),
        "Cylinder" => primitive("cylinder", 10.0, 30.0, 0.0),
        "Sphere" => primitive("sphere", 15.0, 0.0, 0.0),
        "Cone" => primitive("cone", 15.0, 5.0, 30.0),
        "Torus" => primitive("torus", 20.0, 5.0, 0.0),
        "Mass Properties" => cmd("part.measure", json!({}), Needs::Part),
        "Interference" => cmd("assembly.interference", json!({}), Needs::Assembly),
        "Bill of Materials" => cmd("assembly.bom", json!({}), Needs::Assembly),
        "Undo" => cmd("session.undo", json!({}), Needs::Session),
        "Redo" => cmd("session.redo", json!({}), Needs::Session),
        // the plan
        "New Drawing" => cmd("drawing.new", json!({}), Needs::Session),
        "Extrude"
        | "Code"
        | "Revolve"
        | "Sweep"
        | "Loft"
        | "Hole"
        | "Fillet"
        | "Chamfer"
        | "Draft"
        | "Split"
        | "Thicken"
        | "Combine"
        | "Rib"
        | "Emboss"
        | "Scale"
        | "Delete Face"
        | "Move Face"
        | "Replace Face"
        | "Split Face"
        | "Patch"
        | "Copy Surface"
        | "Extend Surface"
        | "Trim Surface"
        | "Stitch"
        | "Thicken Surface"
        | "Surface Sweep"
        | "Shell"
        | "Thread"
        | "Coil"
        | "Move Body"
        | "Plane"
        | "Work Axis"
        | "Work Point"
        | "UCS"
        | "Plane from 3 Points"
        | "Angle Plane"
        | "Tangent Plane"
        | "Mid-plane"
        | "Rectangular Pattern"
        | "Circular Pattern"
        | "Mirror"
        | "Save Template"
        | "Insert Template"
        | "Derive Part" => Do::Local,
        // welds, frames, plastic parts and moulds: their windows send the feature.add_… commands
        "Weld" | "Weld Prep" | "Frame" | "Boss" | "Rest" | "Snap Hook" | "Lip" | "Groove"
        | "Vent" | "Mould Split" => Do::Local,
        // the reports: a line on the status bar from what the command says
        "Weld Report" => cmd("weld.report", json!({}), Needs::Part),
        "Cut List" => cmd("frame.cut_list", json!({}), Needs::Part),
        "Mould Report" => cmd("mould.report", json!({}), Needs::Part),
        // the sheet-metal windows (F13.9)
        "Sheet Base" | "Flange" | "Hem" | "Bend" | "Unfold" | "Render" | "Animate" => Do::Local,
        "Contour Flange"
        | "Corner"
        | "Cut-out"
        | "Form"
        | "Convert to Sheet Metal"
        | "Sheet Styles" => Do::Local,
        // the Sculpt tab (F14.2): windows, brushes and the sculpt.* commands
        "Create Sculpt" | "Draw" | "Smooth" | "Pinch" | "Inflate" | "Flatten" | "Grab" | "Mask"
        | "Layers" | "Heat map" | "Stretched areas" | "Re-bake" | "Retarget" | "Loose anchors"
        | "Resize frame" | "Health & Export" => Do::Local,
        "Place" | "Ground" => Do::Local,
        "Pattern" | "Copy" | "Mirror Parts" | "Replace" | "Replace All" | "Joint" => Do::Local,
        "Mate" | "Flush" | "Angle" | "Tangent" | "Insert" => Do::Local,
        "Parallel" | "Perpendicular" | "Distance" | "Symmetric" | "Gear" | "Rack" | "Drive"
        | "Conflicts" | "Flexible" | "Path" | "Cam" => Do::Local,
        "Base View" | "Projected" | "Section View" | "Detail View" | "Auxiliary View"
        | "Parts List" | "Balloon" | "Dimension" | "Angular" | "Radius" | "Diameter" | "Note"
        | "Centre Mark" | "Auto Centre Marks" | "Centre Line" | "Hole Note"
        | "Chamfer Dimension" | "Baseline" | "Chain" | "Ordinate" | "Hole Table"
        | "Revision Table" | "Custom Table" => Do::Local,
        "Surface Texture" | "Weld Symbol" | "Edge Symbol" | "Feature Frame" | "Datum Feature"
        | "Datum Target" | "Broken View" | "Crop View" | "Broken-out Section" | "Shading"
        | "Exploded View" => Do::Local,
        "Sheet" | "Tool" | "Nest" | "Toolpath" => Do::Local,
        "Machining" | "Machine Setup" | "Tool Library" | "Facing" | "Pocket"
        | "Adaptive Clearing" | "Contour" | "Drilling" | "Trace" | "Parallel Finish"
        | "Waterline Finish" | "Trochoidal Slot" | "Simulate" | "Post Process" => Do::Local,
        // the sheet's cuts as G-code: a dialog of the machining windows (cam.sheet_post)
        "G-code" => Do::Local,
        "Rules" => Do::Local,
        "Part Family" | "Variant" | "Change Size" | "Similar Part" | "Representations"
        | "Simplify" => Do::Local,
        // the indicative stress check (F17): its window sends the analysis.* commands
        "Stress check" => Do::Local,
        // the shape analysis (draft, curvature, smallest radius, wall thickness): their windows send the inspect.* commands
        "Draft Analysis" | "Curvature" | "Min Radius" | "Wall Thickness" => Do::Local,
        "Catalogue" => Do::Local,
        "Scripts" => Do::Local,
        // files among files, and macros: their windows send the document.* and macro.* commands
        "Save a Copy" | "Pack and Go" | "References" | "Document History" | "Record Macro"
        | "Stop Recording" | "Play Macro" | "Macros" => Do::Local,
        _ => return None,
    })
}

/// What the session says about scripts that wait to be allowed, in words for the person using the
/// window (the session's own words name commands and a flag, for the agent that reads them).
/// `None` for any other text.
pub fn script_wait_words(text: &str) -> Option<String> {
    const ALLOW: &str = "Press Allow the rules to let them run.";
    if text.contains("has rules, which do not run until") {
        return Some(format!(
            "This file has rules: small programs that check or change the model. They stay switched off until you allow them. {ALLOW}"
        ));
    }
    if text.contains("scripts do not run until") {
        return Some(format!(
            "This file has rules, and they stay switched off until you allow them. {ALLOW}"
        ));
    }
    if let Some((name, _)) = text.split_once(" is code, and code does not run until") {
        return Some(format!(
            "{name} is made by a small program in the file, which stays switched off until you allow it. {ALLOW}"
        ));
    }
    None
}

/// A short line for the status bar from what a command answered.
pub fn said(name: &str, result: &Value) -> String {
    if result["ok"] != json!(true) {
        let e = &result["error"];
        let message = e["message"]
            .as_str()
            .or(e["code"].as_str())
            .unwrap_or("failed");
        if let Some(plain) = script_wait_words(message) {
            return plain;
        }
        return format!("{name}: {message}");
    }
    let r = &result["result"];
    // a new dimension that would have over-constrained the sketch only reports
    if name == "sketch.constrain" && r["made_reference"] == json!(true) {
        return crate::sketchui::OVER_TO_REFERENCE.into();
    }
    // what a command did, but with something to say about it: the first thing it said
    if let Some(w) = result["warnings"][0].as_str() {
        if let Some(plain) = script_wait_words(w) {
            return plain;
        }
        return format!("{name}: {w}");
    }
    match name {
        "part.measure" => {
            let b = &r["bodies"][0];
            if b.is_null() {
                return "Mass Properties: nothing to measure".into();
            }
            format!(
                "{}: volume {:.0} mm³, area {:.0} mm², mass {:.1} g",
                b["name"].as_str().unwrap_or("Body"),
                b["volume"].as_f64().unwrap_or(0.0),
                b["area"]
                    .as_f64()
                    .or(b["surface_area"].as_f64())
                    .unwrap_or(0.0),
                b["mass_g"].as_f64().or(b["mass"].as_f64()).unwrap_or(0.0)
            )
        }
        "assembly.interference" => {
            crate::assemblyui::overlap_summary(&crate::assemblyui::overlaps_from(r))
        }
        "assembly.bom" => {
            let n = r["rows"].as_array().map_or(0, Vec::len);
            format!("Bill of materials: {n} line(s)")
        }
        "document.open" => "Opened".into(),
        "document.save" => format!("Saved {}", r["path"].as_str().unwrap_or("")),
        "document.close" => "Closed".into(),
        "document.activate" => "Document shown".into(),
        "part.new" | "assembly.new" | "drawing.new" | "cam.new" => "Made a new document".into(),
        "feature.add_import" => "Brought the file in".into(),
        "part.export_step" | "view.save_image" | "drawing.export_pdf" | "drawing.export_svg"
        | "drawing.export_dxf" | "cam.export_dxf" => {
            format!("Wrote {}", r["path"].as_str().unwrap_or("the file"))
        }
        "script.allow" => "The rules of this file may run".into(),
        "param.set" => "Parameter set".into(),
        "param.remove" => "Parameter removed".into(),
        "param.rename" => "Parameter renamed".into(),
        "feature.suppress" => "Done".into(),
        "feature.remove" => "Deleted".into(),
        "feature.template_save" => {
            format!("Saved the template {}", r["name"].as_str().unwrap_or(""))
        }
        "feature.template_insert" => format!(
            "Inserted {} ({} features)",
            r["group"].as_str().unwrap_or("the template"),
            r["features"].as_array().map_or(0, Vec::len)
        ),
        "part.derive" => "Derived a part from the file".into(),
        "part.derive_refresh" => "Read the source part again".into(),
        "feature.move" => "Moved".into(),
        "feature.update" => "Feature changed".into(),
        "part.rollback" => "Rolled back".into(),
        "part.set_material" => format!("Made of {}", r["material"].as_str().unwrap_or("")),
        "part.set_appearance" => "Appearance set".into(),
        "session.undo" => "Undone".into(),
        "session.redo" => "Done again".into(),
        "weld.report" => {
            let n = r["welds"].as_array().map_or(0, Vec::len);
            format!(
                "Welds: {n}, {:.0} mm\u{b3} of weld metal, {:.3} kg",
                r["total_volume"].as_f64().unwrap_or(0.0),
                r["total_mass_kg"].as_f64().unwrap_or(0.0)
            )
        }
        "frame.cut_list" => format!(
            "Cut list: {} piece(s) in {} line(s), {:.0} mm in all, {:.2} kg",
            r["pieces"].as_u64().unwrap_or(0),
            r["rows"].as_array().map_or(0, Vec::len),
            r["total_length"].as_f64().unwrap_or(0.0),
            r["total_mass_kg"].as_f64().unwrap_or(0.0)
        ),
        "mould.report" => match r["moulds"].as_array().and_then(|l| l.last()) {
            Some(m) => format!(
                "Mould: {} face(s) with low draft, {} undercut, worst draft {}",
                m["faces_low_draft"].as_u64().unwrap_or(0),
                m["faces_undercut"].as_u64().unwrap_or(0),
                m["worst_draft"]
                    .as_f64()
                    .map_or("none".to_owned(), |d| format!("{d:.1}\u{b0}"))
            ),
            None => "Mould: there is no mould split in this part".to_owned(),
        },
        "feature.add_primitive" => format!(
            "Added a {}",
            r["feature"]["kind"].as_str().unwrap_or("solid")
        ),
        other => format!("{other}: done"),
    }
}
