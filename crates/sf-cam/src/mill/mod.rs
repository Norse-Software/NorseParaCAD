//! Machining a part (2.5D milling, drilling and a parallel finishing pass): the tool radius taken
//! off by exact offsets, a tool library, work coordinates, post-processors for five dialects and a
//! height-map simulation. See docs/CAM.md.

pub mod adaptive;
pub mod commands;
pub mod geom;
pub mod model;
pub mod plan;
pub mod post;
pub mod program;
pub mod sim;
pub mod tools;
pub mod trochoid;
pub mod waterline;
