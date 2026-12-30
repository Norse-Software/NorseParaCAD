//! The 3D viewport, in plain `wgpu` and with no window toolkit in it. It is given a device, a
//! queue and a texture to draw in; it holds bodies (faces as triangles, edges as lines) on the
//! card, draws them with depth, 4x multisampling and edge lines, tells which face or edge of
//! which body is under a pixel, cuts a model open with up to four planes (with the cut faces
//! filled or hatched), draws it in a visual style (hidden edges dashed, outline, x-ray,
//! wireframe), and lights up what is selected. The camera is the one the CPU renderer (`sf-render`) uses, so the two pictures of
//! a scene can be compared pixel by pixel.

pub mod cutview;
mod gpu;
mod model;
mod orbit;
mod renderer;
pub mod select;
pub mod style;

pub use cutview::{Caps, ClipPlane, Combine, SectionView};
pub use gpu::{Gpu, Prefer, adapters, instance};
pub use model::{
    Body, Element, Highlight, Hit, Mark, Pick, Projection, Section, Surface, TextureImage, V3,
    bounds_of, pick_cpu, ray_hit,
};
pub use orbit::{OrbitCamera, Step, smoothstep, turn};
pub use renderer::{
    SAMPLES, Stats, SyncReport, ViewColours, Viewport, WIRE_CAP_TRIANGLES, WIRE_CREASE_DEGREES,
    WireInfo, WireMode,
};
pub use style::VisualStyle;
