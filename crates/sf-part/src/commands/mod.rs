//! The part's commands: making a part, adding and editing features, rebuilding
//! and measuring, parameters. They work on the JSON the part file keeps and
//! never keep a second copy of it.

mod add;
mod bend_body;
mod combine;
mod derive;
mod edit;
mod emboss;
mod face_edit;
pub mod family;
mod fields;
mod frame;
pub mod mass_cmd;
pub mod materials;
mod mesh_cmd;
mod model;
mod mould;
mod params;
mod plastic;
mod query;
pub mod render_env;
pub mod render_light;
pub mod render_look;
pub mod render_real;
mod rib;
mod scale;
mod sheet_cut;
mod sheetmetal;
mod sketch;
mod sketch_edit;
mod sketch_image;
pub mod space_sketch;
mod state;
mod surface_cmd;
mod surfaces;
pub mod template;
mod threads;
mod types;
mod view;
mod view_display;
mod view_pick;
mod view_section;
mod weld;
pub mod workgeo_cmd;

use sf_core::command::CommandRegistry;

pub use fields::{FeatureFields, Picks};
pub use model::{
    At, Direction, EdgeFilter, EdgeType, FaceFilter, FaceKind, Facing, PartShape, Pick,
    resolve_edges, resolve_faces,
};
pub use query::new_part_model;
pub use sketch::info_value as sketch_info_value;
pub use state::{
    PartCache, depends_on, feature_id, feature_type, features, find, part_id, rebuilt,
};
pub use types::{Expr, FeatureRef, Operation};
pub use view::{
    RenderInput, Section, ViewName, cut_open, part_bodies, render_placed, render_placed_in,
};
pub use view_display::{DisplayLink, install as install_display};
pub use view_section::{
    CutAxis, CutCaps, CutCombine, CutKeep, CutPlane, STYLES as VIEW_STYLES, SectionSpec,
    ViewLookLink, ViewLookState, cut_with, install as install_view_look,
};

/// Add the part commands to a registry.
pub fn register(r: &mut CommandRegistry) {
    query::register(r);
    mass_cmd::register(r);
    add::register(r);
    mesh_cmd::register(r);
    combine::register(r);
    rib::register(r);
    weld::register(r);
    frame::register(r);
    plastic::register(r);
    mould::register(r);
    emboss::register(r);
    face_edit::register(r);
    scale::register(r);
    derive::register(r);
    template::register(r);
    bend_body::register(r);
    family::register(r);
    edit::register(r);
    params::register(r);
    sketch::register(r);
    sketch_edit::register(r);
    sketch_image::register(r);
    space_sketch::register(r);
    model::register(r);
    surfaces::register(r);
    materials::register(r);
    surface_cmd::register(r);
    sheetmetal::register(r);
    sheet_cut::register(r);
    threads::register(r);
    view::register(r);
    view_pick::register(r);
    view_display::register(r);
    view_section::register(r);
    render_real::register(r);
    workgeo_cmd::register(r);
}
