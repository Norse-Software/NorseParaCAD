#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tooltips: every button has a short line and a longer one in plain English, hovering shows
//! the short line with the reminder about the mouse wheel, and pressing the wheel shows the longer.

use std::collections::HashSet;

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{CONSTRAINTS, Tool, constraint_label};
use sf_gui::tips::{HINT, TIPS, tip};
use sf_mcp::gate::WriteLevel;

/// Every button there is, by the key of its tip.
fn buttons() -> HashSet<String> {
    let mut keys: HashSet<String> = HashSet::new();
    keys.extend(sf_gui::massui::TIP_KEYS.iter().map(|k| (*k).to_owned()));
    for tab in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt", "Sketch", "Print",
        "Surface", "Design", "Look",
    ] {
        for g in ribbon::groups(tab) {
            for it in g.items {
                keys.insert(it.key.to_owned());
            }
        }
    }
    for key in sf_gui::dialogicons::TIP_KEYS {
        keys.insert(key.to_owned());
    }
    // the other work features, under the arrow of the Plane button
    keys.insert(ribbon::DROP_KEY.to_owned());
    for (label, _) in ribbon::drop_down("Plane") {
        keys.insert((*label).to_owned());
    }
    // the 3D sketch, under the arrow of Start 2D Sketch, and the controls of its window
    keys.insert(ribbon::SKETCH_DROP_KEY.to_owned());
    // the other conic sections, under the arrow of Circle in the Sketch tab (their keys are the
    // sketch tools', below)
    keys.insert(ribbon::CONIC_DROP_KEY.to_owned());
    // the centre rectangle and the other arcs, under the arrows of Rectangle and Arc
    keys.insert(ribbon::RECT_DROP_KEY.to_owned());
    keys.insert(ribbon::ARC_DROP_KEY.to_owned());
    // the other slots, under the arrow of Slot (their keys are the sketch tools', below)
    keys.insert(ribbon::SLOT_DROP_KEY.to_owned());
    for (label, _) in ribbon::drop_down("Slot") {
        keys.insert(ribbon::drop_entry_key(label).to_owned());
    }
    // the tools that set one kind of size, under the arrow of the Sketch tab's Dimension (they
    // left the strip in the regrouping of the tab and keep their own tips)
    keys.insert(ribbon::DIMENSION_DROP_KEY.to_owned());
    for (label, _) in ribbon::DIMENSION_ENTRIES {
        keys.insert(ribbon::drop_entry_key(label).to_owned());
    }
    for (label, _) in ribbon::drop_down("Start 2D Sketch") {
        keys.insert((*label).to_owned());
    }
    keys.extend(sf_gui::spacesketch::tip_keys());
    // machining a part: the button, its arrow and entries, the fields and the window's buttons
    keys.extend(sf_gui::machineui::tip_keys());
    keys.extend(sf_gui::gpumem::tip_keys());
    // the sectors and the middle circle of the radial quick menu, and the headings of the tabs
    keys.extend(sf_gui::quickmenu::tip_keys());
    // the right-click menus of the 3D view and the Model tree, and the setting of the ring
    keys.extend(sf_gui::contextmenu::tip_keys());
    // the constraint rows' Edit button and menu, and the Adaptive dialog's fields
    keys.extend(sf_gui::asmconstraint::tip_keys());
    keys.extend(sf_gui::printtools::tip_keys());
    for tab in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt", "Surface", "Design",
        "Sketch", "Print", "Look",
    ] {
        keys.insert(format!("tab:{tab}"));
    }
    // the Look window (F14.3)
    keys.extend(sf_gui::lookui::tip_keys());
    // the symbol windows of a drawing, and the fields of the view-option windows
    keys.extend(sf_gui::drawingsymbols::tip_keys());
    keys.extend(sf_gui::drawingmarkup::tip_keys());
    keys.extend(sf_gui::viewstylespecs::tip_keys());
    // more planes and the caps of the Section window, and the Visual Style window
    keys.extend(sf_gui::sectionstyleui::tip_keys());
    keys.extend(sf_gui::presentspecs::tip_keys());
    for k in [
        ribbon::SYMBOLS_DROP_KEY,
        ribbon::TOLERANCE_DROP_KEY,
        ribbon::VIEW_OPTIONS_DROP_KEY,
    ] {
        keys.insert(k.to_owned());
    }
    for button in ["Surface Texture", "Feature Frame", "Broken View"] {
        for (label, _) in ribbon::drop_down(button) {
            keys.insert((*label).to_owned());
        }
    }
    for (ft, fs) in [
        (
            "view:break",
            &["view", "axis", "from", "to", "gap", "remove"][..],
        ),
        (
            "view:crop",
            &["view", "shape", "box", "centre", "radius"][..],
        ),
        (
            "view:brokenout",
            &[
                "parent", "shape", "box", "centre", "radius", "depth", "hatch",
            ][..],
        ),
        (
            "view:shading",
            &["view", "orientation", "display", "shaded"][..],
        ),
        (
            "view:exploded",
            &[
                "file",
                "explosion",
                "t",
                "orientation",
                "scale",
                "display",
                "shaded",
                "balloons",
                "trails",
            ][..],
        ),
    ] {
        for f in fs {
            keys.insert(format!("field:{ft}.{f}"));
        }
    }
    // the rest of the sheet-metal tools, under the arrows of Flange and Sheet Base
    keys.insert(ribbon::SHEET_DROP_KEY.to_owned());
    for button in ["Flange", "Sheet Base"] {
        for (label, _) in ribbon::drop_down(button) {
            keys.insert((*label).to_owned());
        }
    }
    for k in [
        "Undo",
        "Redo",
        "Orthographic",
        "Grid",
        "Bigger interface",
        "Smaller interface",
        "What is this?",
        "More buttons",
    ] {
        keys.insert(k.to_owned());
    }
    for t in Tool::ALL {
        keys.insert(format!("sketch:{}", t.label()));
    }
    for c in CONSTRAINTS {
        keys.insert(format!("sketch:{}", constraint_label(c)));
    }
    for k in [
        "Finish Sketch",
        "Construction",
        "Auto-constrain",
        "Snap to grid",
        "Apply offset",
        "Offset inside",
        "Offset outside",
        "Offset left",
        "Offset right",
        "Mirror about X axis",
        "Mirror about Y axis",
        "Keep originals",
        "Major radius",
        "Minor radius",
        "Reference dimension",
        "Driving dimension",
        "Delete conflicting constraint",
        "Text bold",
        "Text italic",
        "Image scale",
        "Image remove",
    ] {
        keys.insert(format!("sketch:{k}"));
    }
    for k in [
        "OK",
        "Cancel",
        "Add selected edge",
        "Add selected face",
        "Refresh derived",
        "Use selected face",
        "Use selected",
        "Browse",
    ] {
        keys.insert(format!("dialog:{k}"));
    }
    keys.insert("agent:Always allow".to_owned());
    for k in [
        "New view",
        "Remove view",
        "Add step",
        "Automatic",
        "Play",
        "Remove step",
        "Draw a trail",
        "Show trails",
    ] {
        keys.insert(format!("explode:{k}"));
    }
    for k in [
        "Apply",
        "Apply texture",
        "Import image",
        "Remove look",
        "Use colour",
        "Pick colour",
    ] {
        keys.insert(format!("appearance:{k}"));
    }
    for k in [
        "Edit pattern",
        "Apply pattern",
        "Remove pattern",
        "Add pair",
        "New joint",
        "Remove joint",
        "Drive constraint",
        "Show conflicts",
        "Leave out",
    ] {
        keys.insert(format!("assembly:{k}"));
    }
    for k in [
        "Collision detection",
        "Contact set only",
        "Play",
        "Reverse",
        "Stop",
    ] {
        keys.insert(format!("drive:{k}"));
    }
    // the Motion window
    keys.extend(sf_gui::motionui::tip_keys());
    keys.extend(sf_gui::boltui::tip_keys());
    keys.insert("bom:Structured".to_owned());
    keys.extend(sf_gui::bomui::tip_keys());
    for k in [
        "Design Views",
        "Positions",
        "Levels of Detail",
        "Choose",
        "Activate",
        "Delete",
        "Name",
        "New",
        "Shown",
        "Colour",
        "Value",
        "Level",
        "Hole limit",
        "Close",
    ] {
        keys.insert(format!("reps:{k}"));
    }
    // the Saved Views window
    for k in [
        "Home",
        "Fit",
        "Set home",
        "Reset home",
        "Choose",
        "Restore",
        "Make home",
        "Delete",
        "Rename field",
        "Rename",
        "Name",
        "Save",
        "Camera name",
        "Eye",
        "Target",
        "Field of view",
        "Perspective",
        "Use screen",
        "Make camera",
        "Close",
    ] {
        keys.insert(format!("views:{k}"));
    }
    for k in [
        "Add row",
        "Remove row",
        "Remove column",
        "Remove feature",
        "Remove material",
        "Add column",
        "Add feature",
        "Add component",
        "Add material",
        "On",
        "Material",
        "Activate",
    ] {
        keys.insert(format!("family:{k}"));
    }
    keys.insert("params:Part Family".to_owned());
    keys.insert("params:Assembly Variants".to_owned());
    for k in [
        "Group",
        "Kind",
        "Make a part",
        "Add to assembly",
        "Source",
        "Results",
        "Search",
        "Size",
        "Length",
        "Thread",
    ] {
        keys.insert(format!("catalogue:{k}"));
    }
    for k in [
        "module",
        "module_series",
        "teeth",
        "pressure_angle",
        "shift",
        "face_width",
        "bore",
        "bore_chamfer",
        "hub_diameter",
        "hub_length",
        "keyway",
        "helix_angle",
        "hand",
        "rim_diameter",
        "back",
        "wire_diameter",
        "mean_diameter",
        "active_coils",
        "free_length",
        "ends",
        "shear_modulus",
        "initial_tension",
        "body_coils",
        "leg1",
        "leg2",
        "youngs_modulus",
        "chain_pitch",
        "roller_diameter",
        "tooth_width",
        "tip_diameter",
    ] {
        keys.insert(format!("catalogue:param:{k}"));
    }
    for k in [
        "Select tangent edges",
        "Select all edges of this face",
        "Select all faces of this body",
        "Selection filter",
        "Box select",
        "Select other",
        "Select other item",
        "Select other close",
    ] {
        keys.insert(format!("view:{k}"));
    }
    for k in [
        "Update the views",
        "Stop the tool",
        "Add a sheet",
        "Standard views",
        "Finish",
        "Apply tolerance",
        "Move table",
        "Remove table",
        "Add row",
        "Remove row",
        "Add column",
        "Remove column",
    ] {
        keys.insert(format!("drawing:{k}"));
    }
    for k in [
        "Agent panel",
        "Copy MCP json",
        "Copy Claude Code command",
        "Copy MCP command",
        "Navigation cube",
        "Change key",
        "Reset keys",
        "Reset key",
        "Radial menu",
        "Show Print",
        "Tools",
    ] {
        keys.insert(format!("settings:{k}"));
    }
    for k in ["New rule", "Save", "Check", "Run", "Remove"] {
        keys.insert(format!("rules:{k}"));
    }
    for k in [
        "Replace",
        "Update",
        "Pack",
        "Read-only",
        "Set name",
        "Save revision",
        "Open revision",
        "Restore revision",
    ] {
        keys.insert(format!("files:{k}"));
    }
    for k in ["Ask", "Play", "Rename", "Delete", "Save", "Discard"] {
        keys.insert(format!("macros:{k}"));
    }
    for k in ["Save", "Dont save", "Dont save any", "Cancel"] {
        keys.insert(format!("quit:{k}"));
    }
    keys.extend(sf_gui::diagnostics::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::theme::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::dialogshell::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::messages::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::sketchproblems::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::floating::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::cmdsearch::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::updateui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::sketchinfer::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::sketch3d::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::mouse3d::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::exportui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::measureui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::meshui::TIP_KEYS.map(str::to_owned));
    for k in ["Pick", "Recover all", "Recover selected", "Discard"] {
        keys.insert(format!("recover:{k}"));
    }
    // the small file windows, the crosses that take a row out, the agent card, the menus of the
    // model tree and the view, and the small buttons of panels (P2 design gaps)
    keys.extend(sf_gui::documents::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::paramwin::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::propsui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::slicerui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::printfileui::CHOICES.map(|c| c.2.to_owned()));
    keys.insert("printfile:Replace".to_owned());
    keys.extend(sf_gui::dwgstdui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::assemblyui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::assemblyops::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::owncatalogueui::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::printdrawing::TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::shell::TREE_TIP_KEYS.map(str::to_owned));
    keys.extend(sf_gui::customize::TIP_KEYS.map(str::to_owned));
    for k in [
        "cam:Remove part",
        "agent:Stop agent",
        "agent:Allow",
        "agent:Refuse",
        "agent:Stop allowing",
        "agent:level:Nothing",
        "agent:level:Ask every time",
        "agent:level:Ask for removals",
        "agent:level:The same",
        "agent:level:This document: nothing",
        "agent:level:This document: ask every time",
        "agent:level:This document: ask for removals",
        "view:Hide selected",
        "view:Show all",
        "view:Clear selection",
        "view:Fit Selection",
        "params:Rename",
        "params:Unlink",
        "params:Remove",
        "params:Add",
        "params:Name",
        "params:Insert",
        "files:Parent folder",
        "files:Folder path",
        "files:Grid",
        "files:List",
        "files:Show hidden",
        "files:New folder",
        "files:File type",
        "files:Create folder",
        "files:OK",
        "files:Cancel",
        "files:Cancel folder",
        "sketch:Pick plane",
        "scripts:Allow document",
        "scripts:Allow folder",
        "material:Use own",
    ] {
        keys.insert(k.to_owned());
    }
    keys.insert("settings:Autosave".to_owned());
    keys.insert("settings:Autosave minutes".to_owned());
    for k in [
        "sheet_flange.parent",
        "sheet_contour.sketch_id",
        "sheet_contour.relief",
        "sheet_corner.kind",
        "sheet_corner.gap",
        "sheet_corner.relief",
        "sheet_corner.relief_size",
        "sheet_corner.flange1",
        "sheet_cutout.flange",
        "sheet_cutout.y_start",
        "sheet_cutout.length",
        "sheet_cut.sketch_id",
        "sheet_form.kind",
        "sheet_form.height",
        "sheet_form.angle",
        "sheet_convert.open_face",
        "sheet_convert.corner_gap",
        "component:resize_standard.component",
        "component:resize_standard.size",
        "component:resize_standard.length",
        "component:similar_standard.component",
        "component:similar_standard.kind",
        "component:similar_standard.size",
        "component:similar_standard.length",
        "assembly:simplify.mode",
        "assembly:simplify.hole_limit",
        "assembly:simplify.path",
        "constraint:path.a",
        "constraint:path.b",
        "constraint:path.offset",
        "constraint:cam.a",
        "constraint:cam.b",
        "constraint:cam.offset",
    ] {
        keys.insert(format!("field:{k}"));
    }
    for k in [
        "Smallest radius",
        "K small",
        "K middle",
        "K large",
        "Relief width",
        "Relief depth",
        "Apply",
        "Reset to factory",
        "Close",
    ] {
        keys.insert(format!("styles:{k}"));
    }
    for k in [
        "Multi-value",
        "Link",
        "Import CSV",
        "Refresh links",
        "Properties",
    ] {
        keys.insert(format!("params:{k}"));
    }
    for k in [
        "Name",
        "Value",
        "Add value",
        "File",
        "CSV file",
        "Names",
        "Property name",
        "Property value",
        "OK",
        "Cancel",
        "Set",
        "Close",
    ] {
        keys.insert(format!("paramwin:{k}"));
    }
    for k in [
        "sheet_flange.relief",
        "sheet_flange.relief_width",
        "sheet_flange.relief_depth",
        "sheet_hem.kind",
        "sheet_hem.gap_angle",
        "sheet_hem.radius",
        "extrude.extent",
        "extrude.distance2",
        "extrude.taper2",
        "shell.direction",
        "shell.walls",
        "shell.thick_faces",
        "shell.thick_thickness",
        "fillet.kind",
        "fillet.side_face1",
        "fillet.middle_face",
        "fillet.side_face2",
        "fillet.face1",
        "fillet.face2",
        "combine.target",
        "combine.tools",
        "combine.operation",
        "combine.keep_tools",
        "rib.thickness",
        "rib.placement",
        "rib.direction",
        "rib.extent",
        "emboss.face",
        "emboss.depth",
        "emboss.mode",
        "scale.mode",
        "scale.about",
        "scale.limit",
        "scale.limit_side",
        "sweep.turn",
        "sweep.twist",
        "sweep.guide_id",
        "sweep.guide_mode",
        "thread.tolerance_class",
        "face_edit:move.distance",
        "face_edit:split.by",
        "face_edit:rotate.axis_edge",
        "face_edit:rotate.angle",
        "bend_body.radius",
        "bend_body.angle",
        "bend_body.other_side",
        "bend_body.flip",
        "workplane.kind",
        "workplane.p1",
        "workplane.about_axis",
        "workplane.at",
        "workplane.plane1",
        "work_axis.mode",
        "work_axis.edge",
        "work_axis.at",
        "work_point.mode",
        "work_point.distance",
        "work_point.from_end",
        "ucs.origin",
        "ucs.x_dir",
        "ucs.y_dir",
        "pattern.mode",
        "pattern.path_id",
        "pattern.spread",
        "pattern.orientation",
        "pattern.points_id",
        "pattern.reference",
        "pattern.placement",
        "pattern.about",
        "pattern.count1",
        "pattern.source",
        "pattern.faces",
        "loft.rails",
        "loft.rail1",
        "loft.rail2",
        "loft.continuity",
        "loft.smoothing",
        "loft.start",
        "loft.start_direction",
        "loft.start_weight",
        "loft.end",
        "loft.end_direction",
        "loft.end_weight",
        "template_save.features",
        "template_save.name",
        "template_save.description",
        "template_save.lift",
        "template.template",
        "template.name",
        "derived.source",
        "derived.scale",
        "derived.scale_x",
        "derived.mirror",
        "derived.auto_refresh",
    ] {
        keys.insert(format!("field:{k}"));
    }
    // the options of holes and threads (P2 holes and threads)
    for k in [
        "hole.drill_point",
        "hole.point_angle",
        "hole.left_hand",
        "hole.starts",
        "thread.left_hand",
        "thread.starts",
    ] {
        keys.insert(format!("field:{k}"));
    }
    // where a hole goes, a tapered hole, a depth to the tip; a wrapped emboss (wave 2, agent 2.3)
    for k in [
        "hole.placement",
        "hole.face",
        "hole.edge1",
        "hole.distance1",
        "hole.edge2",
        "hole.distance2",
        "hole.point",
        "hole.depth_to",
        "hole.taper",
        "emboss.wrap",
    ] {
        keys.insert(format!("field:{k}"));
    }
    // every field of the welding, frame, plastic-part and mould dialogs has a tip of its own
    for spec in sf_gui::designspecs::DESIGN_SPECS {
        for fs in spec.fields {
            keys.insert(format!("field:{}.{}", spec.feature_type, fs.key));
        }
    }
    for k in [
        "Show unfolded",
        "Show folded",
        "Save DXF",
        "Close",
        "Deduction radius",
        "Deduction angle",
        "Deduction value",
        "Set deduction",
        "Clear deductions",
    ] {
        keys.insert(format!("sheet:{k}"));
    }
    for k in [
        "Make film",
        "Browse sound",
        "Choose file",
        "Replace film",
        "Cancel film",
        "Film size",
        "Film preset",
        "Preset name",
        "Save preset",
        "Delete preset",
    ] {
        keys.insert(format!("video:{k}"));
    }
    keys.insert("video:Edit film".to_owned());
    keys.insert("video:Publish".to_owned());
    for k in [
        "Film file",
        "Preset",
        "Keep preset",
        "Use preset",
        "Source",
        "Source path",
        "Source time",
        "Title",
        "Subtitle",
        "Text place",
        "Fit",
        "Width",
        "Height",
        "Thumbnail file",
        "Replace",
        "Make thumbnail",
        "Summary",
        "Chapters",
        "Parts",
        "Parameters",
        "Make description",
        "Description text",
        "Close",
    ] {
        keys.insert(format!("pub:{k}"));
    }
    for k in [
        "Tab",
        "Track row",
        "Add track",
        "Remove track",
        "Clip row",
        "Clip file",
        "Add clip",
        "Use last film",
        "Clip earlier",
        "Clip later",
        "Remove clip",
        "Clip path",
        "Clip volume",
        "Trim start",
        "Trim end",
        "Transition",
        "Transition length",
        "Clip start",
        "Clip brightness",
        "Clip contrast",
        "Clip saturation",
        "Split time",
        "Split",
        "Track corner",
        "Track size",
        "Track opacity",
        "Track volume",
        "Mute track",
        "Overlay kind",
        "Add overlay",
        "Remove overlay",
        "Overlay row",
        "Overlay file",
        "Overlay text",
        "Overlay corner",
        "Overlay band",
        "Overlay size",
        "Overlay opacity",
        "Overlay from",
        "Overlay to",
        "Subtitle lines",
        "Sound file",
        "Add sound",
        "Remove sound",
        "Sound row",
        "Sound volume",
        "Sound offset",
        "Sound fade in",
        "Sound fade out",
        "Film brightness",
        "Film contrast",
        "Film saturation",
        "Film file",
        "Replace film",
        "Check film",
        "Render film",
        "Cancel film",
        "Close",
    ] {
        keys.insert(format!("edit:{k}"));
    }
    keys.insert("anim:Timeline window".to_owned());
    for k in [
        "Key",
        "Easing",
        "Remove key",
        "Key time",
        "Move key",
        "Copy key",
        "Copy here",
        "Shift by",
        "Shift row",
        "Smooth",
        "Constant speed",
        "Cut camera",
        "Cut here",
        "Remove cut",
        "Rename to",
        "Rename",
        "New kind",
        "New name",
        "New value",
        "New position",
        "New turn",
        "Put key",
        "Close",
    ] {
        keys.insert(format!("tl:{k}"));
    }
    for k in [
        "New",
        "Delete",
        "Set timing",
        "Show",
        "Add key",
        "Key sun",
        "Key exposure",
        "Remove key",
        "Remove track",
        "Timeline",
        "Key marker",
        "Orbit path",
        "Play",
        "Loop",
        "Fit",
        "Close",
    ] {
        keys.insert(format!("anim:{k}"));
    }
    for k in [
        "Render",
        "Quick look",
        "Replace frames",
        "Render frames",
        "Save PNG",
        "Close",
        "Ground",
        "Shadows",
        "Reflections",
        "Dark corners",
        "Lighting",
        "Sun direction",
        "Sun height",
        "Sun strength",
        "Sun softness",
        "Sky strength",
        "Exposure",
        "Add light",
        "Remove light",
        "Light position",
        "Light strength",
    ] {
        keys.insert(format!("render:{k}"));
    }
    keys.insert("Display".to_owned());
    for k in [
        "Perspective",
        "Orthographic",
        "Field of view",
        "Floor",
        "Shadow",
        "Shadow strength",
        "Light direction",
        "Light height",
        "Reflection",
        "Sky",
        "Sky light",
        "Close",
    ] {
        keys.insert(format!("display:{k}"));
    }
    for k in [
        "Create",
        "Cancel",
        "Skin frame",
        "Resolution",
        "Radius",
        "Depth",
        "Strength",
        "Falloff",
        "Cut in",
        "Stop at surfaces",
        "Symmetry X",
        "Symmetry Y",
        "Symmetry Z",
        "Radial count",
        "Stop sculpting",
        "Invert mask",
        "Clear mask",
        "Show layer",
        "Stretch mode",
        "Keep depth",
        "Keep proportions",
        "Free",
        "Layer weight",
        "Add layer",
        "Rename layer",
        "Delete layer",
        "Stretch limit",
        "Re-bake area",
        "Re-bake all",
        "Retarget area",
        "Retarget all",
        "Remesh",
        "Reattach",
        "Reattach all",
        "Delete anchors",
        "Frame size",
        "Apply sizes",
        "Run check",
        "Show overhangs",
        "Show thin walls",
        "Export STL",
        "Export 3MF",
        "Export OBJ",
        "Export GLB",
    ] {
        keys.insert(format!("sculpt:{k}"));
    }
    for k in [
        "Plate tab",
        "Add plate",
        "Remove plate",
        "Body plate",
        "Export all plates",
        "Plates menu",
        "Print tools menu",
    ] {
        keys.insert(format!("print:{k}"));
    }
    for k in ["Add a part", "Lay out again"] {
        keys.insert(format!("cam:{k}"));
    }
    for k in [
        "Material",
        "Support kind",
        "Add support",
        "Load kind",
        "Load size",
        "Direction",
        "Add load",
        "Remove",
        "Run",
        "Show colour map",
        "Close",
        "Body",
        "Beam axis",
        "Buckling K",
        "Two supports",
        "Save report",
        "Method",
        "Element size",
        "Node limit",
        "Cancel",
        "Progress",
        "Contact",
        "Body material",
        "Contact gap",
        "Hold sideways",
        "Friction coefficient",
    ] {
        keys.insert(format!("stress:{k}"));
    }
    // the Frequencies and Tolerance Stack windows of the Inspect tab (wave 6)
    for k in [
        "Material",
        "Fix selected face",
        "Pin selected face",
        "Modes",
        "Pieces",
        "Mode",
        "Show mode shape",
        "Animate",
        "Amplitude",
        "Run",
        "Close",
        "Save report",
    ] {
        keys.insert(format!("freq:{k}"));
    }
    for k in [
        "Name",
        "Nominal",
        "Upper",
        "Lower",
        "Direction",
        "Distribution",
        "Remove",
        "Add dimension",
        "Lower limit",
        "Upper limit",
        "Monte Carlo",
        "Histogram",
        "Run",
        "Close",
        "Save report",
    ] {
        keys.insert(format!("stack:{k}"));
    }
    // the shape-analysis windows of the Inspect tab
    for k in [
        "Pull direction",
        "Use selected face",
        "Pull both ways",
        "Required draft",
        "Upper limit",
        "Curvature mode",
        "Stripes",
        "Stripe direction",
        "List radii below",
        "Minimum wall",
        "Show colours",
        "Run",
    ] {
        keys.insert(format!("inspect:{k}"));
    }
    // the Print window (F16, preview)
    for k in [
        "Apply plate",
        "On plate",
        "Slot",
        "Role",
        "Place",
        "Turn X",
        "Turn Y",
        "Turn Z",
        "Reset turn",
        "Slot colour",
        "File written as",
        "Region mode",
        "Region slot",
        "Region body",
        "Region from",
        "Region to",
        "Region angle",
        "Region depth",
        "Brush radius",
        "Brush paint",
        "Brush erase",
        "Brush new region",
        "Paint more",
        "Add Region",
        "Remove Region",
        "Show on plate",
        "Use sculpt shape",
        "Zero gap",
        "Interface slot",
        "Tab Placement",
        "Tab Support",
        "Tab Colour",
        "Tab Check",
        "Object row",
        "Remove raft",
        "Remove cavity",
        "Show supports",
        "Show overhang",
        "Print supports",
        "Mouse ears",
        "Ear chamfer",
        "Brim switch",
        "Brim mode",
        "Checkerboard relief",
        "Stress breakers",
        "Corrugated walls",
        "Chamfer with brim",
        "Zero-gap supports",
        "Anti-warp raft",
        "Velcro raft",
        "Overhang angle",
        "Suggest gap",
        "Support types",
        "Suggest supports",
        "Remove all supports",
        "Shark Fin",
        "Thumbtack",
        "Mouse Ear",
        "Pillar",
        "Brim",
        "Support Comb",
        "Tunnel Block",
        "Sprue Ear",
        "Tree",
        "Comb switch",
        "Tunnel switch",
        "Sprue switch",
        "Tree switch",
        "Support removal",
        "Fin angle",
        "Include support",
        "Zero-gap support",
        "Support row",
        "Remove support",
        "Support gap",
        "Support size",
        "Support slot",
        "Slit width",
        "Slit height",
        "Slit start height",
        "Square size",
        "Checkerboard wall",
        "Breaker diameter",
        "Breaker count",
        "Breaker bottom margin",
        "Breaker top margin",
        "Breaker wall",
        "Breaker positions",
        "Groove depth",
        "Groove width",
        "Groove pitch",
        "Groove shortest wall",
        "Groove end margin",
        "Groove start height",
        "Groove top margin",
        "Groove wall",
        "Groove side",
        "Reset cavity",
        "Preview slice",
        "Layer preview",
        "Layer slider",
        "Layer height",
        "First layer height",
        "Apply layers",
        "Layer ghost",
        "Show cuts",
        "Cuts mode",
        "Section height",
        "Show bed",
        "Bed profile",
        "Bed shape",
        "Bed front edge",
        "Bed name",
        "Save bed",
        "Delete bed",
    ] {
        keys.insert(format!("print:{k}"));
    }
    for k in [
        "Open...",
        "New Part",
        "New Assembly",
        "New CAM Sheet",
        "Part",
        "Assembly",
        "CAM Sheet",
        "Drawing",
        "Project",
        "Recent file",
        "Quick start",
        "Example angle_bracket",
        "Example flange",
        "Example sheet_box",
        "Example hinge",
        "Example bracket",
    ] {
        keys.insert(format!("home:{k}"));
    }
    keys.insert("Materials".to_owned());
    for k in [
        "Search",
        "Make",
        "Aim",
        "Paint",
        "Copy",
        "Name",
        "Density",
        "Youngs",
        "Poisson",
        "Yield",
        "Tensile",
        "Expansion",
        "Conductivity",
        "Heat",
        "Colour",
        "Roughness",
        "Metal",
        "Pattern",
        "Pattern size",
        "Keep",
        "Delete",
    ] {
        keys.insert(format!("materials:{k}"));
    }
    // the Project window (projectui.rs)
    for k in [
        "Name",
        "Folder",
        "Make",
        "Path",
        "Open",
        "Recent",
        "Forget",
        "Close",
        "Remove",
        "Open part",
        "Add folder",
        "Add",
        "Material",
        "Set material",
    ] {
        keys.insert(format!("project:{k}"));
    }
    keys
}

#[test]
fn every_button_has_a_short_and_a_longer_tip_and_no_tip_is_left_without_a_button() {
    let buttons = buttons();
    let have: HashSet<&str> = TIPS.iter().map(|(k, _, _)| *k).collect();
    assert_eq!(have.len(), TIPS.len(), "a key is there twice");
    let mut missing: Vec<&String> = buttons
        .iter()
        .filter(|b| !have.contains(b.as_str()))
        .collect();
    missing.sort();
    assert!(missing.is_empty(), "buttons with no tip: {missing:?}");
    let mut extra: Vec<&str> = have
        .iter()
        .filter(|k| !buttons.contains(**k))
        .copied()
        .collect();
    extra.sort_unstable();
    assert!(extra.is_empty(), "tips with no button: {extra:?}");
}

#[test]
fn the_words_are_short_and_plain() {
    for (key, short, long) in TIPS {
        assert!(
            short.ends_with('.') && short.len() >= 8 && short.len() <= 60,
            "{key}: short line {short:?}"
        );
        assert!(
            long.ends_with('.') && long.len() >= 50 && long.len() <= 330,
            "{key}: long line is {} long",
            long.len()
        );
        assert!(long.len() > short.len(), "{key}: the long line says more");
        let sentences = long.matches(". ").count() + 1;
        assert!(sentences <= 4, "{key}: {sentences} sentences");
        assert!(!long.contains("  ") && !long.contains('\n'), "{key}");
        // the longer line is not the short one said again
        assert_ne!(
            short.trim_end_matches('.').to_lowercase(),
            long.trim_end_matches('.').to_lowercase(),
            "{key}"
        );
    }
    assert_eq!(tip("Extrude").unwrap().0, "Push a sketch out into a solid.");
    assert!(tip("nonsense").is_none());
}

fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    h
}

fn centre(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect()
        .center()
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn hovering_a_button_shows_its_short_tip_and_the_reminder_and_the_wheel_shows_the_long_one() {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let at = centre(&h, "Extrude");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label("Push a sketch out into a solid.");
    h.get_by_label(HINT);
    let long = tip("Extrude").unwrap().1;
    assert!(
        h.query_by_label(long).is_none(),
        "the long text waits for the wheel"
    );
    // the wheel pressed over the button opens the long text, and the reminder goes
    middle(&mut h, at);
    h.run_steps(4);
    h.get_by_label(long);
    assert!(h.query_by_label(HINT).is_none());
    // it stays while the pointer stays
    h.run_steps(4);
    h.get_by_label(long);
    // the wheel again puts it away
    middle(&mut h, at);
    h.run_steps(4);
    assert!(h.query_by_label(long).is_none());
    // (as with every tip, it comes back when the pointer moves)
    h.hover_at(at + egui::vec2(1.0, 0.0));
    h.run_steps(4);
    h.get_by_label(HINT);
    middle(&mut h, at);
    h.run_steps(4);
    h.get_by_label(long);
    // and goes when the pointer leaves; another button starts with the short text
    let other = centre(&h, "Revolve");
    h.hover_at(other);
    h.run_steps(4);
    assert!(h.query_by_label(long).is_none());
    h.get_by_label(tip("Revolve").unwrap().0);
    h.get_by_label(HINT);
    // back on the first, it is short again (the wheel opened it once)
    h.hover_at(at);
    h.run_steps(4);
    assert!(h.query_by_label(long).is_none());
    // the wheel does not press the button
    assert!(
        !h.state().shell.status.starts_with("Extrude"),
        "{}",
        h.state().shell.status
    );
}

#[test]
fn a_button_that_cannot_be_used_has_a_tip_too() {
    let mut h = window();
    // the assembly buttons are grey on a part
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
    let at = centre(&h, "Redo");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(tip("Redo").unwrap().0);
    h.get_by_label(HINT);
}

#[test]
fn the_quick_bar_and_the_sketch_buttons_have_tips_and_a_constraint_that_does_not_fit_says_why() {
    let mut h = window();
    // (the whole Sketch tab is in the ribbon only in a window this wide; in a narrower one the
    // groups that do not fit are in the menu)
    h.set_size(egui::vec2(2000.0, 900.0));
    h.run_steps(2);
    let at = centre(&h, "Fit");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(tip("Fit").unwrap().0);
    // in a sketch
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    let t = std::time::Instant::now();
    while !h
        .state()
        .shell
        .sketch
        .as_ref()
        .is_some_and(|s| s.view.is_some())
    {
        assert!(t.elapsed().as_secs() < 15);
        std::thread::sleep(std::time::Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
    let at = centre(&h, "Horizontal");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(tip("sketch:Horizontal").unwrap().0);
    middle(&mut h, at);
    h.run_steps(4);
    h.get_by_label(tip("sketch:Horizontal").unwrap().1);
    let line = h.get_by_label("Line").rect().center();
    h.hover_at(line);
    h.run_steps(4);
    h.get_by_label(tip("sketch:Line").unwrap().0);
}

#[test]
fn the_reminder_says_exactly_what_was_asked_for() {
    assert_eq!(HINT, "Press mousewheel for extended tooltips");
}

/// What marks a button's tip in the lines after it: the tip call itself, the tipped button of
/// `tips`, the shell's cross (it carries its own tip), and the helper the sculpt windows wrap
/// `tips::on` in.
const TIPPED: [&str; 4] = ["tips::on", "tips::button", "remove_button", "tipped("];

/// How many lines after a button its tip may come.
const TIP_REACH: usize = 20;

/// Buttons the source scan lets through, each with why: (file, words on the button's line).
const UNTIPPED_ALLOWED: [(&str, &str, &str); 7] = [
    // made-up rows that make the key list long for the scrolling tests (Settings > Keys,
    // `EXTRA_KEY_ROWS_ID`): nobody sees them
    (
        "settingsui.rs",
        "let _ = ui.button(\"none\");",
        "made-up rows of a test",
    ),
    (
        "settingsui.rs",
        "ui.add_enabled(false, egui::Button::new(\"Reset\"));",
        "made-up rows of a test",
    ),
    // helpers whose callers put the tip on what they give back
    (
        "dialogshell.rs",
        "let r = ui.add_enabled(enabled, egui::Button::new(label));",
        "primary_button and secondary_button: the caller adds the tip",
    ),
    (
        "tips.rs",
        "let r = ui.add_enabled(enabled, egui::Button::new(label));",
        "tips::button itself",
    ),
    (
        "theme/panel.rs",
        "egui::Button::new(if open",
        "the tree's arrow: the model tree tips it (tree:Expand, tree:Collapse)",
    ),
    // areas other agents own, left open for them (docs/WAVES-2026-11-21.md, "P2 design gaps")
    (
        "featureui.rs",
        "let x = ui.small_button(\"x\");",
        "featureui.rs (the Hole dialog) is another agent's area",
    ),
    (
        "messages.rs",
        "egui::Button::new(RichText::new(label).color(t.text))",
        "messages.rs is another agent's area",
    ),
];

/// Is this line a button being made (not a radio button, a menu button or a helper's name)?
fn makes_a_button(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("//") || t.starts_with("fn ") || t.starts_with("pub fn ") {
        return false;
    }
    if t.contains(".button(") || t.contains(".small_button(") {
        return true;
    }
    // `Button::new(` itself, not `RadioButton::new(` or `MenuButton::new(`
    let mut from = 0;
    while let Some(i) = t[from..].find("Button::new(") {
        let at = from + i;
        let before = t[..at].chars().last();
        if !before.is_some_and(char::is_alphanumeric) {
            return true;
        }
        from = at + 1;
    }
    false
}

fn source_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            source_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The rule "every button has a tip", for the buttons the walking tests do not reach (inside
/// dialogs, side panels and context menus): every button made in `src` has a tip within a few
/// lines of it, or is on the short list above with its reason. Fails with every offender, file
/// and line.
#[test]
fn every_button_in_the_source_has_a_tip_near_it() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&src, &mut files);
    files.sort();
    let mut bad = Vec::new();
    let mut allowed_used = HashSet::new();
    for f in &files {
        let rel = f
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(f).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            // the unit tests at the end of a file make no buttons for people
            if line.contains("#[cfg(test)]") {
                break;
            }
            if !makes_a_button(line) {
                continue;
            }
            let end = (i + TIP_REACH).min(lines.len());
            if lines[i..end]
                .iter()
                .any(|l| TIPPED.iter().any(|m| l.contains(m)))
            {
                continue;
            }
            if let Some(k) = UNTIPPED_ALLOWED
                .iter()
                .position(|(file, words, _)| rel == *file && line.contains(words))
            {
                allowed_used.insert(k);
                continue;
            }
            bad.push(format!("{rel}:{}: {}", i + 1, line.trim()));
        }
    }
    assert!(
        bad.is_empty(),
        "{} buttons with no tip (tips::on with a key in tips_data.rs):\n{}",
        bad.len(),
        bad.join("\n")
    );
    // an exception of ours that is no longer needed is taken off the list (those in other
    // agents' areas may go at any time)
    let stale: Vec<&str> = UNTIPPED_ALLOWED
        .iter()
        .enumerate()
        .filter(|(k, (_, _, why))| {
            !allowed_used.contains(k)
                && !why.contains("another agent's area")
                && !why.contains("made-up rows")
        })
        .map(|(_, (file, _, _))| *file)
        .collect();
    assert!(
        stale.is_empty(),
        "exceptions that match no button now: {stale:?}"
    );
}
