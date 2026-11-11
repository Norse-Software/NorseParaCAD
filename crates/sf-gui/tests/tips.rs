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
    for tab in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt", "Sketch", "Print",
        "Surface", "Design",
    ] {
        for g in ribbon::groups(tab) {
            for it in g.items {
                keys.insert(it.key.to_owned());
            }
        }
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
    keys.extend(sf_gui::printtools::tip_keys());
    for tab in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt", "Surface", "Design",
        "Sketch", "Print",
    ] {
        keys.insert(format!("tab:{tab}"));
    }
    // the symbol windows of a drawing, and the fields of the view-option windows
    keys.extend(sf_gui::drawingsymbols::tip_keys());
    keys.extend(sf_gui::drawingmarkup::tip_keys());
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
    keys.insert("bom:Structured".to_owned());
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
    for k in ["Add row", "Remove row", "Remove column", "Activate"] {
        keys.insert(format!("family:{k}"));
    }
    keys.insert("params:Part Family".to_owned());
    for k in [
        "Group",
        "Make a part",
        "Add to assembly",
        "Source",
        "Results",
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
    ] {
        keys.insert(format!("view:{k}"));
    }
    for k in [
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
        "Navigation cube",
        "Change key",
        "Reset keys",
        "Radial menu",
        "Show Print",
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
    keys.extend(sf_gui::updateui::TIP_KEYS.map(str::to_owned));
    for k in ["Pick", "Recover all", "Recover selected", "Discard"] {
        keys.insert(format!("recover:{k}"));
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
    // every field of the welding, frame, plastic-part and mould dialogs has a tip of its own
    for spec in sf_gui::designspecs::DESIGN_SPECS {
        for fs in spec.fields {
            keys.insert(format!("field:{}.{}", spec.feature_type, fs.key));
        }
    }
    for k in ["Show unfolded", "Show folded", "Save DXF", "Close"] {
        keys.insert(format!("sheet:{k}"));
    }
    for k in [
        "Make film",
        "Browse sound",
        "Choose file",
        "Replace film",
        "Cancel film",
        "Film size",
    ] {
        keys.insert(format!("video:{k}"));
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
    ] {
        keys.insert(format!("home:{k}"));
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
    h.get_by_label("Select a line.");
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
