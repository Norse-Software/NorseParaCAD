//! The commands of the sculpt (F14.1): everything the Sculpt tab does is one of these, so an
//! agent can do the same. Call [`register`] beside the other modules.
//!
//! The sculpts live inside the document (see `store`): a command changes them as part of its
//! own undo step, a save writes them into the project file, and a file without them still opens.
//!
//! The commands: `sculpt.create`, `sculpt.delete`, `sculpt.list`; `sculpt.layer_add`,
//! `sculpt.layer_remove`, `sculpt.layer_rename`, `sculpt.layer_set_weight`,
//! `sculpt.layer_set_visible`, `sculpt.layer_set_mode`; `sculpt.stroke`, `sculpt.strokes`;
//! `sculpt.resize_frame`; `sculpt.loose_list`, `sculpt.loose_reattach`, `sculpt.loose_delete`;
//! `sculpt.rebake`, `sculpt.retarget`, `sculpt.remesh`, `sculpt.voxel_remesh`; `sculpt.mesh`, `sculpt.health`; `sculpt.mask_set`, `sculpt.heat`.

mod edit;
pub mod live;
mod query;
pub mod store;

use sf_core::command::{CommandKind, CommandRegistry};

const MODULE: &str = "sculpt";

/// Add the sculpt commands.
pub fn register(r: &mut CommandRegistry) {
    // the Look of the document (F14.3): `look.get`, `look.set`, `look.clear`
    crate::look::register(r);
    r.add(
        MODULE,
        "sculpt.create",
        CommandKind::Write,
        "Make a sculpt in a document: a skin (a closed mesh) hung on a parametric frame, a box, a cylinder around Z or a sphere (`shape`), or a real body of the part (`frame`: {\"kind\": \"body\", \"body\": \"Body1\"}; the skin then follows the body when the part is rebuilt), with `resolution` cells along an edge. The sculpt has no layers yet; add them with sculpt.layer_add and shape them with sculpt.stroke. Example: {\"name\": \"vase\", \"shape\": \"cylinder\", \"radius\": 30, \"height\": 80, \"resolution\": 24}.",
        edit::create,
    );
    r.add(
        MODULE,
        "sculpt.delete",
        CommandKind::Write,
        "Delete a sculpt with all its layers. It can be undone. Example: {\"sculpt\": \"vase\"}.",
        edit::delete,
    );
    r.mark_destructive("sculpt.delete");
    r.add(
        MODULE,
        "sculpt.list",
        CommandKind::Read,
        "List the sculpts of a document with their frame, resolution, number of points and triangles, volume and layers (mode, weight, visibility, number of offsets, strokes and loose offsets). Example: {}.",
        query::list,
    );
    r.add(
        MODULE,
        "sculpt.layer_add",
        CommandKind::Write,
        "Add an empty sculpt layer. The mode says what the layer does when the frame changes size: `keep_depth` (an emboss keeps its depth in millimetres), `keep_proportions` (it grows with the frame) or `free` (it is frozen). Example: {\"name\": \"dents\", \"mode\": \"keep_proportions\", \"weight\": 0.8}.",
        edit::layer_add,
    );
    r.add(
        MODULE,
        "sculpt.layer_remove",
        CommandKind::Write,
        "Remove a layer with its offsets and strokes. It can be undone. Example: {\"layer\": \"dents\"}.",
        edit::layer_remove,
    );
    r.mark_destructive("sculpt.layer_remove");
    r.add(
        MODULE,
        "sculpt.layer_rename",
        CommandKind::Write,
        "Give a layer another name (unique in the sculpt). Example: {\"layer\": \"dents\", \"new_name\": \"hail\"}.",
        edit::layer_rename,
    );
    r.add(
        MODULE,
        "sculpt.layer_set_weight",
        CommandKind::Write,
        "Set how much of a layer is applied, from 0 (none) to 1 (all). Example: {\"layer\": \"dents\", \"weight\": 0.5}.",
        edit::layer_set_weight,
    );
    r.add(
        MODULE,
        "sculpt.layer_set_visible",
        CommandKind::Write,
        "Show or hide a layer. A hidden layer keeps its strokes but is not part of the shape. Example: {\"layer\": \"dents\", \"visible\": false}.",
        edit::layer_set_visible,
    );
    r.add(
        MODULE,
        "sculpt.layer_set_mode",
        CommandKind::Write,
        "Change what a layer does when the frame changes size: `keep_depth`, `keep_proportions` or `free`. The shape does not jump; the mode matters at the next change of the frame. Example: {\"layer\": \"dents\", \"mode\": \"free\"}.",
        edit::layer_set_mode,
    );
    r.add(
        MODULE,
        "sculpt.stroke",
        CommandKind::Write,
        "Make a round brush stroke on a layer: push the skin along its normal by `depth` millimetres at the centre, falling off smoothly to nothing at `radius`. The centre is a place on the frame in its parameters (`centre`, e.g. [0.5, 0.5, 1] for the middle of a box's top face) or a world `point` (also called `at_point`); a `drag` vector also moves the area sideways. `brush` picks the kind (`draw`, `smooth`, `pinch`, `inflate`, `flatten`, `grab`), the fall-off (`smooth`, `linear`, `sharp`, `constant`) and the strength; `symmetry` repeats the stroke at mirror images (`mirror`: x, y, z) and turns (`radial`). Points with a mask of 0 (sculpt.mask_set) are not touched. The stroke is stored in parameter terms, so it can be replayed on a changed frame (sculpt.retarget). Answers with the change of volume. Example: {\"layer\": \"dents\", \"centre\": [0.5, 0.5, 1], \"radius\": 8, \"depth\": -2}.",
        edit::stroke,
    );
    r.add(
        MODULE,
        "sculpt.strokes",
        CommandKind::Write,
        "Make many brush strokes in one command (1 to 5000): one undo step and one rebuild, so it is much faster than one sculpt.stroke per stroke. `strokes` is a list; each item has the fields of sculpt.stroke without `doc` and `sculpt` (`layer`, `centre` or `point`, `radius`, `depth`, `drag`, `brush`, `symmetry`). They are made in order, each on the result of the one before. If one is wrong nothing is made and the error names its number (from 0). Answers with the sculpt summary and `strokes`: count, affected anchors, volume change. Example: {\"strokes\": [{\"layer\": \"dents\", \"point\": [30, 20, 10], \"radius\": 3, \"depth\": 1}, {\"layer\": \"dents\", \"point\": [34, 20, 10], \"radius\": 3, \"depth\": 1}]}.",
        edit::strokes,
    );
    r.add(
        MODULE,
        "sculpt.mask_set",
        CommandKind::Write,
        "Paint the mask of a layer. The mask is a factor from 0 to 1 per point that strokes multiply their effect with: 0 protects a point (a stroke does nothing there), 1 is free (the default). `set` sets it inside a ball (`centre` or `point`, and `radius`, optional `falloff`, default a hard edge) or everywhere to `value` (default 0); `invert` turns every point to 1 minus its mask; `clear` removes the mask. Example: {\"layer\": \"dents\", \"action\": \"set\", \"point\": [20, 20, 10], \"radius\": 8, \"value\": 0}.",
        edit::mask_set,
    );
    r.add(
        MODULE,
        "sculpt.resize_frame",
        CommandKind::Write,
        "Change the size of the frame (and, if wanted, which faces it has); the sculpt follows by stretching. Answers with the stretch heat map in summary: the largest ratio an edge of the skin was stretched by, and how many points are above `threshold`; and with the offsets that became loose because the face they were on is gone. A sculpt on a body cannot be resized here (`not_for_a_body`): change the body through `param.set` or `feature.update` and the skin follows. Example: {\"width\": 80, \"threshold\": 1.5}.",
        edit::resize_frame,
    );
    r.add(
        MODULE,
        "sculpt.heat",
        CommandKind::Read,
        "The stretch heat map: how much the skin has been stretched against the frame the layers were made on. Answers with a summary (largest and mean ratio, points above `threshold`) and the hottest points with their anchor, ratio and position. 1 is untouched, 2 means an edge is twice (or half) as long. Re-baking or retargeting the whole sculpt makes the present frame the reference. Example: {\"threshold\": 1.5, \"limit\": 50}.",
        query::heat,
    );
    r.add(
        MODULE,
        "sculpt.loose_list",
        CommandKind::Read,
        "List the loose offsets: those whose place on the frame has gone (a face was removed). They are not part of the shape until re-attached. Example: {\"layer\": \"dents\"}.",
        edit::loose_list,
    );
    r.add(
        MODULE,
        "sculpt.loose_reattach",
        CommandKind::Write,
        "Move loose offsets onto the nearest point of the skin that still exists, adding to what is there. One anchor (from sculpt.loose_list, with `layer`), or all of them. Example: {\"layer\": \"dents\"}.",
        edit::loose_reattach,
    );
    r.add(
        MODULE,
        "sculpt.loose_delete",
        CommandKind::Write,
        "Delete every loose offset of a layer, or of all layers. It can be undone. Example: {}.",
        edit::loose_delete,
    );
    r.mark_destructive("sculpt.loose_delete");
    r.add(
        MODULE,
        "sculpt.rebake",
        CommandKind::Write,
        "Declare the stretched shape the truth for an area (or the whole sculpt): the shape does not change, but a later sculpt.retarget leaves that area alone. The area is a ball (`centre` or `point`, and `radius`) or everything. Example: {\"layer\": \"dents\", \"centre\": [0.5, 0.5, 1], \"radius\": 20}.",
        edit::rebake,
    );
    r.add(
        MODULE,
        "sculpt.retarget",
        CommandKind::Write,
        "Throw the stretched result away for an area (or the whole sculpt) and replay the stored strokes on the frame as it is now, so an 8 mm brush is an 8 mm brush again. The area is a ball (`centre` or `point`, and `radius`) or everything. Example: {\"layer\": \"dents\"}.",
        edit::retarget,
    );
    r.add(
        MODULE,
        "sculpt.remesh",
        CommandKind::Write,
        "Make the skin finer or coarser; the layers are carried over by position, loose offsets are dropped. Example: {\"resolution\": 32}.",
        edit::remesh,
    );
    r.add(
        MODULE,
        "sculpt.voxel_remesh",
        CommandKind::Write,
        "Voxel remesh a sculpt on a body: a new, even skin over the volume the sculpt encloses now, so parts that overlap or were pushed into each other become one volume with no walls inside. The shape stays (within a voxel) and every layer is carried over. `resolution` is the voxels along the longest side (4 to 192; default: the cells of the skin now). Example: {\"resolution\": 64}.",
        edit::voxel_remesh,
    );
    r.add(
        MODULE,
        "sculpt.mesh",
        CommandKind::Session,
        "The evaluated shape (the frame plus the visible layers) as a triangle mesh: counts, volume, area and bounding box. With `path` it also writes the mesh as STL, 3MF, OBJ (with a .mtl file) or glTF binary (GLB), inside the project folder. A file that exists is refused (`file_exists`) unless `overwrite` is true. `material` ({name, colour [r, g, b] 0 to 1, metallic, roughness}) sets the look in an OBJ (.mtl) or GLB. Example: {\"path\": \"vase.stl\"}.",
        query::mesh,
    );
    r.mark_writes_files("sculpt.mesh");
    r.add(
        MODULE,
        "sculpt.health",
        CommandKind::Read,
        "Check the evaluated mesh for printing: watertight, winding, self-crossings, degenerate triangles, shells, volume and area; the thinnest wall and how many triangles are thinner than `min_wall`; and the overhangs that need support. `thin_triangles` and `overhang_triangles` list the triangle numbers (indices into the triangles of sculpt.mesh, the same order as `SculptView::triangles`; `thin_triangles` is null when the thickness check was left out). Example: {\"min_wall\": 1.2, \"max_overhang_angle\": 45}.",
        query::health_report,
    );
}
