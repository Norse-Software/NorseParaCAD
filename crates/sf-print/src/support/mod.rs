//! Supports as real bodies (F16.4, F16.5, F16.6 and F16.10a, b, d): kept in the print
//! recipe as parameters (kind, place, contact, gap, sizes), made against the model as it stands
//! on the plate whenever they are used, and exported as objects with the role `support`.
//!
//! * [`model`]: the parameters (shark fin, thumbtack, mouse ear, pillar, brim, comb, tunnel
//!   block, sprue ear, tree) and their limits;
//! * [`pad`]: the brim's modes single pad (with the word "Remove") and mouse ears;
//! * [`comb`], [`tunnel`] (contoured blocks of upright columns, [`columns`]), [`sprue`],
//!   [`tree`]: the kinds of F16.10c, e, d (second kind) and F16.8 / F16.10f;
//! * [`build`]: the geometry of each kind against the placed model, keeping the gap;
//! * [`suggest`]: the half-automatic proposal from the overhangs and the sharp bottom corners;
//! * [`clearance`]: exact distances between a support and the model;
//! * [`mesh`], [`geom`]: closed meshes from slabs, posts and walls, and the plane geometry;
//! * the commands `print.support_*` in [`commands`].

pub mod build;
pub mod clearance;
pub mod columns;
pub mod comb;
pub mod commands;
pub mod geom;
pub mod interface;
pub mod mesh;
pub mod model;
pub mod pad;
pub mod sprue;
pub mod suggest;
pub mod tree;
pub mod tunnel;
