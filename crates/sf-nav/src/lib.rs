//! What the old program's view cube and the buttons round it are: the 26 facets of the cube
//! with the shapes they have, how they land on the screen for a camera, which one is under a
//! pixel, and the arrows, the house, the far-side button and the menu button laid out round it.
//! No drawing here and no window: a front end paints what this gives and asks it what was hit.
//! Z is up.

pub mod cube;
pub mod nav;
pub mod overlay;

pub type V3 = [f64; 3];
