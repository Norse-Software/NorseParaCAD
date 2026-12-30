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
    /// A part or a drawing (a picture of it).
    PartOrDrawing,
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
            Needs::PartOrDrawing => matches!(kind, DocKind::Part | DocKind::Drawing),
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
            Needs::PartOrDrawing => "Needs a part or a drawing: open or make one",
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
        | "Sheet Cut"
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
        | "Export STL" => Needs::Part,
        // the 3D picture of a part, or a drawing sheet
        "Export PNG" => Needs::PartOrDrawing,
        // a part, or an assembly as a STEP product structure
        "Export STEP" => Needs::PartOrAssembly,
        "Stress check" | "Draft Analysis" | "Curvature" | "Min Radius" | "Wall Thickness" => {
            Needs::Part
        }
        // the natural frequencies of the part as a beam (wave 6)
        "Frequencies" => Needs::Part,
        // a tolerance stack-up is typed in its window: a part or an assembly may be in front
        "Tolerance Stack" => Needs::PartOrAssembly,
        "Part Family" => Needs::Part,
        "Assembly Variants" => Needs::Assembly,
        "Document Properties" => Needs::PartOrAssembly,
        "Print File" => Needs::PartOrAssembly,
        "Drawing Standards" => Needs::Drawing,
        "Variant" | "Change Size" | "Similar Part" | "Representations" | "Simplify" => {
            Needs::Assembly
        }
        "Move Body" | "Material" | "Appearance" | "Measure" | "Mass Properties" | "Section"
        | "Section Analysis" | "Render" | "Animate" | "Saved Views" => Needs::PartOrAssembly,
        // the Look tab (F14.3)
        "Lights" | "Environment" | "Camera" => Needs::PartOrAssembly,
        // the Assembly tab
        "Place" | "Ground" | "Drag" | "Mate" | "Flush" | "Angle" | "Tangent" | "Insert"
        | "Pattern" | "Copy" | "Mirror Parts" | "Replace" | "Replace All" | "Joint"
        | "Interference" | "Bill of Materials" => Needs::Assembly,
        "Parallel" | "Perpendicular" | "Distance" | "Symmetric" | "Gear" | "Rack" | "Drive"
        | "Conflicts" | "Flexible" | "Path" | "Cam" | "Adaptive" | "Motion" | "Bolt" => {
            Needs::Assembly
        }
        // the drawing tools of the Manage tab
        "Base View" | "Projected" | "Section View" | "Detail View" | "Auxiliary View"
        | "Parts List" | "Balloon" | "Dimension" | "Angular" | "Radius" | "Diameter" | "Note"
        | "Centre Mark" | "Auto Centre Marks" | "Centre Line" | "Hole Note"
        | "Chamfer Dimension" | "Baseline" | "Chain" | "Ordinate" | "Hole Table"
        | "Leader Note" | "Import Table" | "Edit Table" | "Revision Table" | "Custom Table"
        | "Export PDF" | "Export SVG" | "Print Drawing" => Needs::Drawing,
        "Surface Texture" | "Weld Symbol" | "Edge Symbol" | "Feature Frame" | "Datum Feature"
        | "Datum Target" | "Broken View" | "Crop View" | "Broken-out Section" | "Shading"
        | "Exploded View" | "Hatching" | "Section Parts" | "Edge Display" => Needs::Drawing,
        "Flat Pattern View" | "Bend Table" | "Assembly Steps" => Needs::Drawing,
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
            | "Sheet Cut"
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
        | "New" | "Open" | "Save" | "Save As" | "Import" | "Export STEP" | "Export STL"
        | "Export DXF" | "Export PNG" | "Export PDF" | "Export SVG" => Do::Local,
        // the wireframe, in the Sculpt and View tabs (and the Z key)
        "Wireframe" => Do::Local,
        "Visual Style" => Do::Local,
        // on the session
        "Box" => primitive("box", 40.0, 30.0, 20.0),
        "Cylinder" => primitive("cylinder", 10.0, 30.0, 0.0),
        "Sphere" => primitive("sphere", 15.0, 0.0, 0.0),
        "Cone" => primitive("cone", 15.0, 5.0, 30.0),
        "Torus" => primitive("torus", 20.0, 5.0, 0.0),
        "Mass Properties" => Do::Local,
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
        | "Sheet Cut"
        | "Form"
        | "Convert to Sheet Metal"
        | "Sheet Styles" => Do::Local,
        // the Sculpt tab (F14.2): windows, brushes and the sculpt.* commands
        "Create Sculpt" | "Draw" | "Smooth" | "Pinch" | "Inflate" | "Flatten" | "Grab" | "Mask"
        | "Layers" | "Heat map" | "Stretched areas" | "Re-bake" | "Retarget" | "Loose anchors"
        | "Voxel Remesh" | "Resize frame" | "Health & Export" => Do::Local,
        "Place" | "Ground" => Do::Local,
        "Pattern" | "Copy" | "Mirror Parts" | "Replace" | "Replace All" | "Joint" => Do::Local,
        "Mate" | "Flush" | "Angle" | "Tangent" | "Insert" => Do::Local,
        "Parallel" | "Perpendicular" | "Distance" | "Symmetric" | "Gear" | "Rack" | "Drive"
        | "Conflicts" | "Flexible" | "Path" | "Cam" | "Adaptive" | "Motion" | "Bolt" => Do::Local,
        "Base View" | "Projected" | "Section View" | "Detail View" | "Auxiliary View"
        | "Parts List" | "Balloon" | "Dimension" | "Angular" | "Radius" | "Diameter" | "Note"
        | "Centre Mark" | "Auto Centre Marks" | "Centre Line" | "Hole Note"
        | "Chamfer Dimension" | "Baseline" | "Chain" | "Ordinate" | "Hole Table"
        | "Leader Note" | "Import Table" | "Edit Table" | "Revision Table" | "Custom Table" => {
            Do::Local
        }
        "Surface Texture" | "Weld Symbol" | "Edge Symbol" | "Feature Frame" | "Datum Feature"
        | "Datum Target" | "Broken View" | "Crop View" | "Broken-out Section" | "Shading"
        | "Exploded View" | "Hatching" | "Section Parts" | "Edge Display" => Do::Local,
        "Flat Pattern View" | "Bend Table" | "Assembly Steps" => Do::Local,
        "Sheet" | "Tool" | "Nest" | "Toolpath" => Do::Local,
        "Machining" | "Machine Setup" | "Tool Library" | "Facing" | "Pocket"
        | "Adaptive Clearing" | "Contour" | "Drilling" | "Trace" | "Parallel Finish"
        | "Waterline Finish" | "Trochoidal Slot" | "Simulate" | "Post Process" => Do::Local,
        // the sheet's cuts as G-code: a dialog of the machining windows (cam.sheet_post)
        "G-code" => Do::Local,
        "Rules" => Do::Local,
        "Document Properties" => Do::Local,
        "Print File" => Do::Local,
        "Drawing Standards" => Do::Local,
        "Part Family" | "Assembly Variants" | "Variant" | "Change Size" | "Similar Part"
        | "Representations" | "Simplify" => Do::Local,
        // the saved views and user cameras of the document: their window sends the view.* commands
        "Saved Views" => Do::Local,
        // the Look tab: its window sends the look.* commands
        "Lights" | "Environment" | "Camera" => Do::Local,
        // the indicative stress check (F17): its window sends the analysis.* commands
        "Stress check" => Do::Local,
        // natural frequencies and tolerance stack-up (wave 6): their windows send analysis.*
        "Frequencies" | "Tolerance Stack" => Do::Local,
        // the shape analysis (draft, curvature, smallest radius, wall thickness): their windows send the inspect.* commands
        "Draft Analysis" | "Curvature" | "Min Radius" | "Wall Thickness" => Do::Local,
        "Catalogue" => Do::Local,
        "Own Catalogue" => Do::Local,
        "Scripts" => Do::Local,
        // files among files, and macros: their windows send the document.* and macro.* commands
        "Save a Copy" | "Pack and Go" | "References" | "Document History" | "Record Macro"
        | "Stop Recording" | "Play Macro" | "Macros" => Do::Local,
        // the Project window sends the project.* commands
        "Project" => Do::Local,
        // the Print Drawing window sends drawing.print_plan and drawing.print
        "Print Drawing" => Do::Local,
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
        return format!("{}: {message}", failure_phrase(name));
    }
    let r = &result["result"];
    // a shape drawn with the constraints inferred while drawing says what became of them
    if let Some(s) = crate::sketchinfer::said(&command_phrase(name), &r["inferred"]) {
        return s;
    }
    // a new dimension that would have over-constrained the sketch only reports
    if name == "sketch.constrain" && r["made_reference"] == json!(true) {
        return crate::sketchui::OVER_TO_REFERENCE.into();
    }
    // a new dimension kept driving in the place of the constraints it repeated or fought
    if name == "sketch.constrain"
        && let Some(said) = crate::overconstrain::replaced_words(r)
    {
        return said;
    }
    // what a command did, but with something to say about it: the first thing it said
    if let Some(w) = result["warnings"][0].as_str() {
        if let Some(plain) = script_wait_words(w) {
            return plain;
        }
        return format!("{}. Note: {w}", command_phrase(name));
    }
    match name {
        "part.measure" => {
            let b = &r["bodies"][0];
            if b.is_null() {
                let system = sf_core::units::UnitSystem::of(r["units"].as_str().unwrap_or("mm"));
                return crate::meshui::measured(r, system)
                    .unwrap_or_else(|| "Mass Properties: nothing to measure".into());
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
        "assembly.interference" => crate::assemblyui::overlap_report(r),
        "assembly.bom" => {
            let n = r["rows"].as_array().map_or(0, Vec::len);
            format!("Bill of materials: {n} line(s)")
        }
        "document.open" => "Opened".into(),
        "example.open" => "Opened a copy of the example".into(),
        "document.save" => format!("Saved {}", r["path"].as_str().unwrap_or("")),
        "document.close" => "Closed".into(),
        "document.activate" => "Document shown".into(),
        "part.new" | "assembly.new" | "drawing.new" | "cam.new" => "Made a new document".into(),
        "feature.add_import" => "Brought the file in".into(),
        "feature.add_mesh" => crate::meshui::brought_in(r),
        "part.export_step" | "assembly.export_step" | "part.export_mesh" => {
            crate::exportui::written(name, r)
        }
        "view.save_image" | "drawing.export_png" | "drawing.export_pdf" | "drawing.export_svg"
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
        other => command_phrase(other),
    }
}

/// Plain words for commands whose generated phrase would read poorly, or where a more exact one
/// can be given: the name, what the status line says when it worked ("View added"), and the action
/// it says after "Could not" when it did not ("add the view"). The command names stay in the log and in the agent's world; the status line is
/// for the person at the window.
const PHRASES: &[(&str, &str, &str)] = &[
    ("drawing.add_view", "View added", "add the view"),
    ("drawing.set_view", "View changed", "change the view"),
    (
        "drawing.set_properties",
        "Drawing properties saved",
        "save the drawing properties",
    ),
    (
        "drawing.set_annotation",
        "Annotation changed",
        "change the annotation",
    ),
    ("drawing.set_break", "Break changed", "change the break"),
    ("drawing.set_crop", "Crop changed", "change the crop"),
    (
        "drawing.set_shading",
        "Shading changed",
        "change the shading",
    ),
    (
        "drawing.update",
        "Drawing brought up to date",
        "bring the drawing up to date",
    ),
    (
        "drawing.add_standard_views",
        "Standard views added",
        "add the standard views",
    ),
    (
        "drawing.add_broken_out_section",
        "Broken-out section added",
        "add the broken-out section",
    ),
    (
        "drawing.add_gdt_frame",
        "Tolerance frame added",
        "add the tolerance frame",
    ),
    (
        "feature.add_mould_split",
        "Mould split made",
        "make the mould split",
    ),
    (
        "feature.add_workplane",
        "Work plane added",
        "add the work plane",
    ),
    (
        "feature.add_work_axis",
        "Work axis added",
        "add the work axis",
    ),
    (
        "feature.add_work_point",
        "Work point added",
        "add the work point",
    ),
    (
        "feature.add_ucs",
        "Coordinate system added",
        "add the coordinate system",
    ),
    (
        "feature.add_code",
        "Code feature added",
        "add the code feature",
    ),
    ("feature.add_face_edit", "Face changed", "change the face"),
    (
        "feature.add_sheet_base",
        "Sheet base added",
        "add the sheet base",
    ),
    (
        "feature.add_sheet_cutout",
        "Sheet cut-out added",
        "add the sheet cut-out",
    ),
    (
        "feature.add_sheet_cut",
        "Sheet cut added",
        "add the sheet cut",
    ),
    (
        "feature.add_sheet_form",
        "Sheet form added",
        "add the sheet form",
    ),
    (
        "feature.convert_to_sheet_metal",
        "Converted to sheet metal",
        "convert the part to sheet metal",
    ),
    ("feature.get", "Feature read", "read the feature"),
    (
        "feature.template_delete",
        "Template deleted",
        "delete the template",
    ),
    (
        "feature.template_list",
        "Templates listed",
        "list the templates",
    ),
    ("part.set_title", "Title set", "set the title"),
    ("part.surfaces", "Surfaces listed", "list the surfaces"),
    (
        "part.clear_surface",
        "Surface finish cleared",
        "clear the surface finish",
    ),
    (
        "part.set_surface",
        "Surface finish set",
        "set the surface finish",
    ),
    (
        "part.import_texture",
        "Texture brought in",
        "bring in the texture",
    ),
    (
        "part.nc",
        "Machining program made",
        "make the machining program",
    ),
    (
        "sheet.nc",
        "Machining program made",
        "make the machining program",
    ),
    (
        "sheetmetal.flat_pattern",
        "Flat pattern made",
        "make the flat pattern",
    ),
    (
        "sheetmetal.export_dxf",
        "Flat pattern written",
        "write the flat pattern",
    ),
    (
        "sheetmetal.deduction_set",
        "Bend deduction set",
        "set the bend deduction",
    ),
    (
        "sheetmetal.deduction_remove",
        "Bend deductions cleared",
        "clear the bend deductions",
    ),
    (
        "sheetmetal.style_set",
        "Sheet style set",
        "set the sheet style",
    ),
    ("sculpt.create", "Sculpt made", "make the sculpt"),
    (
        "sculpt.rebake",
        "Sculpt baked again",
        "bake the sculpt again",
    ),
    ("sculpt.remesh", "Sculpt remeshed", "remesh the sculpt"),
    (
        "sculpt.stroke",
        "Brush stroke made",
        "make the brush stroke",
    ),
    ("print.check", "Print check done", "check the print"),
    ("print.export", "Print file written", "write the print file"),
    ("script.check", "Rules checked", "check the rules"),
    ("script.help", "Help shown", "show the help"),
    (
        "script.status",
        "Rules status read",
        "read the rules status",
    ),
    ("cam.simulate", "Simulation made", "make the simulation"),
    ("cam.toolpath", "Toolpath made", "make the toolpath"),
    ("cam.post", "Program made", "make the program"),
    ("cam.sheet_post", "Program made", "make the program"),
    ("update.check", "Update checked", "check for updates"),
    ("update.install", "Update installed", "install the update"),
    (
        "view.render_realistic",
        "Picture rendered",
        "render the picture",
    ),
    ("catalog.make", "Part made", "make the part"),
    ("catalog.list", "Catalogue read", "read the catalogue"),
    ("catalog.dimensions", "Sizes read", "read the sizes"),
    (
        "document.set_read_only",
        "Read-only setting changed",
        "change the read-only setting",
    ),
    (
        "document.set_state",
        "State of the document changed",
        "change the state of the document",
    ),
    ("document.set_user_name", "Name set", "set the name"),
    ("document.pack", "Files packed", "pack the files"),
    (
        "document.recover",
        "Document recovered",
        "recover the document",
    ),
    (
        "document.update_references",
        "References brought up to date",
        "bring the references up to date",
    ),
    (
        "document.revision_save",
        "Revision saved",
        "save the revision",
    ),
    (
        "document.revision_open",
        "Revision opened",
        "open the revision",
    ),
    (
        "document.revision_restore",
        "Revision restored",
        "restore the revision",
    ),
    (
        "session.begin_group",
        "Started a group of steps",
        "start the group of steps",
    ),
    (
        "session.end_group",
        "Ended the group of steps",
        "end the group of steps",
    ),
];

/// The English word for what a command did, from the first word of its name.
fn past_of(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "add" => "added",
        "set" => "set",
        "remove" => "removed",
        "update" => "updated",
        "export" => "written",
        "move" => "moved",
        "save" => "saved",
        "delete" => "deleted",
        "create" => "made",
        "place" => "placed",
        "assign" => "set",
        "use" => "chosen",
        "rename" => "renamed",
        "replace" => "replaced",
        "import" => "brought in",
        "link" => "linked",
        "unlink" => "unlinked",
        "refresh" => "refreshed",
        "clear" => "cleared",
        "open" => "opened",
        "activate" => "shown",
        "list" | "get" | "info" => "read",
        "drive" => "driven",
        _ => return None,
    })
}

/// What the status line says after a command that has nothing to report, in words for the person
/// at the window: a phrase from the table above, or one built from the command's name
/// (`feature.add_mould_split` becomes "Mould split added", `weld.report` becomes "Report done").
/// Never the dotted name itself.
pub fn command_phrase(name: &str) -> String {
    if let Some((_, p, _)) = PHRASES.iter().find(|(n, _, _)| *n == name) {
        return (*p).to_owned();
    }
    let rest = name.split_once('.').map_or(name, |(_, r)| r);
    let (first, tail) = rest.split_once('_').unwrap_or((rest, ""));
    let (object, done) = match past_of(first) {
        Some(past) if !tail.is_empty() => (tail.replace('_', " "), past.to_owned()),
        Some(past) => (String::new(), past.to_owned()),
        None => (rest.replace('_', " "), "done".to_owned()),
    };
    let mut s = if object.is_empty() {
        let ns = name.split_once('.').map_or("", |(n, _)| n);
        format!("{ns} {done}")
    } else {
        format!("{object} {done}")
    };
    if let Some(c) = s.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    s
}

/// The English action for a verb at the start of a command name, as after "Could not".
fn base_of(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "add" => "add",
        "set" | "assign" => "set",
        "remove" => "remove",
        "update" => "update",
        "export" => "write",
        "move" => "move",
        "save" => "save",
        "delete" => "delete",
        "create" => "make",
        "place" => "place",
        "use" => "choose",
        "rename" => "rename",
        "replace" => "replace",
        "import" => "bring in",
        "link" => "link",
        "unlink" => "unlink",
        "refresh" => "refresh",
        "clear" => "clear",
        "open" => "open",
        "activate" => "show",
        "list" | "get" | "info" => "read",
        "drive" => "drive",
        _ => return None,
    })
}

/// What the status line says when a command failed, before the reason: "Could not open the
/// document", "Could not remove the parameter", "Could not add foo bar". A phrase from the table
/// above, or one built from the command's name. Never the dotted name itself.
pub fn failure_phrase(name: &str) -> String {
    if let Some((_, _, f)) = PHRASES.iter().find(|(n, _, _)| *n == name) {
        return format!("Could not {f}");
    }
    let (ns, rest) = name.split_once('.').unwrap_or(("", name));
    let words = |s: &str| s.replace('_', " ");
    let (first, tail) = rest.split_once('_').unwrap_or((rest, ""));
    let what = match base_of(first) {
        Some(v) if !tail.is_empty() => format!("{v} {}", words(tail)),
        Some(v) => {
            let noun = match ns {
                "param" => "parameter",
                "" => "item",
                n => n,
            };
            format!("{v} the {}", words(noun))
        }
        None if ns.is_empty() => format!("run {}", words(rest)),
        None => format!("run {} {}", words(ns), words(rest)),
    };
    format!("Could not {what}")
}

/// Whether the status line holds only what `command_phrase` says for a sketch command (the
/// sketch may then put its freedom there).
pub fn is_sketch_phrase(status: &str) -> bool {
    SKETCH_COMMANDS
        .iter()
        .any(|c| command_phrase(&format!("sketch.{c}")) == status)
}

const SKETCH_COMMANDS: &[&str] = &[
    "add_arc",
    "add_arc_slot",
    "add_arc_slot_three_points",
    "add_arc_tangent",
    "add_arc_three_points",
    "add_circle",
    "add_ellipse",
    "add_elliptic_arc",
    "add_hyperbola",
    "add_line",
    "add_parabola",
    "add_point",
    "add_polygon",
    "add_polyline",
    "add_rectangle",
    "add_rectangle_center",
    "add_slot",
    "add_space_arc",
    "add_space_line",
    "add_space_point",
    "add_space_spline",
    "add_spline",
    "add_text",
    "add_underlay",
    "chamfer",
    "constrain",
    "constrain_space",
    "copy",
    "extend",
    "fillet",
    "import_dxf",
    "info",
    "mirror",
    "move",
    "move_point",
    "move_space_point",
    "new",
    "new_space",
    "offset",
    "pattern_circular",
    "pattern_linear",
    "project_edges",
    "remove_constraint",
    "remove_entity",
    "remove_space_entity",
    "remove_underlay",
    "rotate",
    "scale",
    "scale_underlay",
    "set_dimension",
    "set_driving",
    "set_text",
    "set_underlay",
    "space_info",
    "split",
    "trim",
    "underlay_data",
];
