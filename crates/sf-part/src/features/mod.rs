//! The features, one module each. A feature is read from its JSON and builds
//! into the context; nothing is written back.

mod bend_body;
mod code;
mod coil;
mod combine;
pub(crate) mod derived;
mod draft;
mod emboss;
mod extent;
mod extrude;
mod face_edit;
mod fillet_variants;
pub(crate) mod frame;
pub(crate) mod hole;
mod import_shape;
pub(crate) mod loft;
mod mesh;
mod mirror;
mod modify;
mod mould;
mod mould_parting;
mod move_body;
mod pattern;
mod pattern_ext;
mod plane_ex;
mod plastic;
mod primitive;
mod revolve;
mod rib;
mod scale;
mod sheet_cut;
pub(crate) mod sheet_flat;
pub(crate) mod sheetmetal;
mod shell_variants;
mod sketch;
mod space_sketch;
mod split;
mod surface;
mod sweep;
mod thicken;
mod thread;
mod ucs;
mod v3;
mod weld;
mod weld_curved;
mod work_axis;
mod work_point;
mod workplane;

use serde_json::Value;

use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::Fields;

/// Every feature type the old program knew. A type outside this list was
/// dropped when a file was opened; one inside it that this version cannot build
/// yet is reported as an error on that feature, not dropped.
pub(crate) const KNOWN_TYPES: &[&str] = &[
    "sketch",
    "workplane",
    "extrude",
    "revolve",
    "sweep",
    "loft",
    "hole",
    "primitive",
    "import",
    "fillet",
    "chamfer",
    "shell",
    "mirror",
    "pattern",
    "move",
    "code",
    "thread",
    "coil",
    "sheet_base",
    "sheet_flange",
    "sheet_hem",
    "sheet_bend",
    "sheet_contour",
    "sheet_corner",
    "sheet_cutout",
    "sheet_form",
    "sheet_cut",
    "draft",
    "split",
    "thicken",
    "combine",
    "surface",
    "rib",
    "emboss",
    "face_edit",
    "scale",
    "bend_body",
    "derived",
    "work_axis",
    "work_point",
    "ucs",
    "space_sketch",
    "weld",
    "frame",
    "plastic",
    "mould_split",
    "mesh",
];

pub(crate) struct Header<'a> {
    pub id: i64,
    pub name: &'a str,
}

pub(crate) fn build(kind: &str, head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    match kind {
        "sketch" => sketch::build(head, f, ctx),
        "space_sketch" => space_sketch::build(head, f, ctx),
        "workplane" => workplane::build(head, f, ctx),
        "primitive" => primitive::build(head, f, ctx),
        "extrude" => extrude::build(head, f, ctx),
        "revolve" => revolve::build(head, f, ctx),
        "hole" => hole::build(head, f, ctx),
        "import" => import_shape::build(head, f, ctx),
        "sweep" => sweep::build(head, f, ctx),
        "loft" => loft::build(head, f, ctx),
        "move" => move_body::build(head, f, ctx),
        "mirror" => mirror::build(head, f, ctx),
        "pattern" => pattern::build(head, f, ctx),
        "code" => code::build(head, f, ctx),
        "thread" => thread::build(head, f, ctx),
        "coil" => coil::build(head, f, ctx),
        "sheet_base" => sheetmetal::build_base(head, f, ctx),
        "sheet_flange" => sheetmetal::build_flange(head, f, ctx),
        "sheet_hem" => sheetmetal::build_hem(head, f, ctx),
        "sheet_bend" => sheetmetal::build_bend(head, f, ctx),
        "sheet_contour" => sheetmetal::build_contour(head, f, ctx),
        "sheet_corner" => sheetmetal::build_corner(head, f, ctx),
        "sheet_cutout" => sheetmetal::build_cutout(head, f, ctx),
        "sheet_form" => sheetmetal::build_form(head, f, ctx),
        "sheet_cut" => sheet_cut::build(head, f, ctx),
        "fillet" => fillet_variants::build(head, f, ctx),
        "chamfer" => modify::chamfer(head, f, ctx),
        "shell" => shell_variants::build(head, f, ctx),
        "draft" => draft::build(head, f, ctx),
        "split" => split::build(head, f, ctx),
        "thicken" => thicken::build(head, f, ctx),
        "combine" => combine::build(head, f, ctx),
        "surface" => surface::build(head, f, ctx),
        "rib" => rib::build(head, f, ctx),
        "emboss" => emboss::build(head, f, ctx),
        "face_edit" => face_edit::build(head, f, ctx),
        "scale" => scale::build(head, f, ctx),
        "bend_body" => bend_body::build(head, f, ctx),
        "derived" => derived::build(head, f, ctx),
        "work_axis" => work_axis::build(head, f, ctx),
        "work_point" => work_point::build(head, f, ctx),
        "ucs" => ucs::build(head, f, ctx),
        "weld" => weld::build(head, f, ctx),
        "frame" => frame::build(head, f, ctx),
        "plastic" => plastic::build(head, f, ctx),
        "mould_split" => mould::build(head, f, ctx),
        "mesh" => mesh::build(head, f, ctx),
        other => fail(format!(
            "{}: a {other} feature cannot be built by this version yet",
            head.name
        )),
    }
}

#[allow(dead_code)]
pub(crate) fn field<'a>(f: &'a Fields, key: &str) -> Option<&'a Value> {
    f.get(key)
}

/// The body a feature's tool is aimed at: the one named, or the one it meets.
pub(crate) fn body_to_cut(
    ctx: &BuildContext,
    f: &Fields,
    tool: &sf_kernel::Shape,
) -> Option<usize> {
    let name = crate::fields::text(f, "body_name", "");
    let named = if name.is_empty() {
        None
    } else {
        ctx.body_named(&name)
    };
    named
        .or_else(|| ctx.touching(tool))
        .or_else(|| ctx.bodies.iter().position(crate::Body::valid))
}
