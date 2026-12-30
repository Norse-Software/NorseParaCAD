//! Drawings (F8): sheets of views generated from parts and assemblies the drawing does not own,
//! with the dimensions, balloons, parts lists and title blocks written on them.
//!
//! A drawing refers to its models by path and keeps the lines it generated from them (a cache)
//! with a hash of each file, so it can be opened and printed without loading a model, and says
//! so when the cache has gone stale.

mod annotate;
mod circles;
pub mod commands;
pub mod cutparts;
mod dxf;
mod fields;
pub mod flatview;
mod follow;
pub mod fx;
mod generate;
mod hatch;
pub mod hlr;
mod holes;
mod layout;
mod model;
mod paint;
mod pdf;
mod pins;
mod png;
mod printlayout;
mod projection;
pub mod richnote;
pub mod richtext;
mod scene;
pub mod standards;
mod svg;
pub mod symbols;
pub mod tables;
mod text;
pub mod threads;
pub mod viewstyle;

pub use annotate::{
    BalloonTarget, default_columns, nearest_corner, projected_vertices, row_for_key,
    rows_for_document, snap,
};
pub use dxf::sheet_dxf;
pub use fields::{Context, REST_ROUGHNESS, civil, properties_for, resolve_field, today};
pub use generate::{
    DrawingReport, Generator, State, ViewState, auxiliary_orientation, cache_of,
    clip_loop_to_circle, clip_to_circle, file_hash, model_properties, orientation_of,
    portable_hashes, portable_key, projected_orientation, resolved_orientation, state_from_cache,
};
pub use hatch::{Hatch, Point, Segment, hatch_for_material, hatch_lines, hatch_patterns};
pub use layout::{
    LABEL_ROOM, SCALES, SHEET_ORDER, SHEET_SIZES, ThreeViews, VIEW_GAP, fit_scale, scale_text,
    sheet_extent, three_view_layout,
};
pub use model::{
    ALIGNED, ANGULAR, AUXILIARY, Annotation, BALLOON, BASE, BROKEN_OUT, Border, CENTRE_MARK,
    CENTRELINE, CUSTOM_TABLE, Caption, DETAIL, DIAMETER, DIMENSIONS, Drawing, FIRST_ANGLE,
    HOLE_TABLE, LANDSCAPE, LEADER, LINEAR, NOTE, ORDINATE, PORTRAIT, PROJECTED, PROMPTED, PROPERTY,
    PROPERTY_KEYS, PartsList, RADIUS, REVISION_TABLE, SECTION, STATIC, Sheet, Style, THIRD_ANGLE,
    TOL_DEVIATION, TOL_FIT, TOL_FIT_LIMITS, TOL_LIMITS, TOL_SYMMETRIC, Table, TextField,
    TitleBlock, Tolerance, VISIBLE_ONLY, View, WITH_HIDDEN, default_styles, standard_title_block,
};
pub use paint::{PAPER, PAPER_EDGE, PaintOptions, SELECTED, SICK, STALE, paint, row_value};
pub use pdf::to_pdf;
pub use png::to_png;
pub use printlayout::{
    PagePlan, PrintScale, PrintSetup, Turn, paper_named, parse_range, parse_scale, plan_page,
    to_pdf_printed,
};
pub use projection::{
    BREAK, CUT, Cache, CutPart, HIDDEN, OUTLINE, Polyline, Projection, SMOOTH, Shade, Trail,
    VISIBLE, cache_from_json, cache_to_json,
};
pub use scene::{Item, Mark, Pen, Pt, Scene};
pub use svg::to_svg;
pub use text::{cap_ratio, font_size, shown, start_x, text_width};
