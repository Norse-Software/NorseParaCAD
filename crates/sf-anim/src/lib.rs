//! Animation (F14.4): a timeline with keyframes that is stored in the document and played
//! through the ordinary commands. The model is in [`model`] (pure data and arithmetic), the
//! store in [`store`] (`extra/animation.json`), the commands in [`commands`]; call
//! [`commands::register`] beside the other modules.

pub mod commands;
pub mod model;
pub mod store;
