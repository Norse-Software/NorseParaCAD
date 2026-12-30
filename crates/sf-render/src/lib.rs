//! Pictures of models, drawn on the CPU.
//!
//! This is the renderer that needs nothing: no GPU, no window, no OpenCASCADE. It
//! takes triangles, lines, markers and labels in world coordinates and a camera,
//! and gives an image. An agent that cannot see the screen asks for these, and
//! tests can check pixels. The GPU viewport of the application (F10) draws the
//! same scenes faster; the commands that ask for a picture do not change.
//!
//! The image is drawn at twice the size and averaged down, which smooths edges,
//! and the same input always gives the same bytes.

mod camera;
pub mod display;
mod font;
mod hdri;
pub mod pick;
mod raster;
mod scene;
pub mod trace;

pub use camera::{Camera, Projection, StandardView, fit_camera, standard_direction};
pub use hdri::{Hdri, MAX_HDRI_PIXELS, MAX_HDRI_SIDE};
pub use raster::{Image, Options, RenderError, render};
pub use scene::{Label, Marker, Polyline, Scene, Triangle};
pub use trace::{
    Background, Environment, Ground, Light, Lights, MAX_POINT_LIGHTS, MAX_SUNS, MAX_TRACE_SIDE,
    Mapping, Material, PointLight, RgbaImage, Texture, TraceOptions, TraceScene, TraceStats,
    TraceTriangle, encode_png_rgba, primary_ray, render_trace, render_trace_progress, tile_coord,
};

/// How many pixels of the number font a text takes, for checking a picture.
pub fn glyph_pixel_count(text: &str) -> usize {
    text.chars()
        .filter_map(font::glyph)
        .map(|rows| rows.iter().map(|r| r.count_ones() as usize).sum::<usize>())
        .sum()
}

/// The largest side of an image, in pixels.
pub const MAX_SIDE: u32 = 2048;

/// The image as PNG bytes.
pub fn encode_png(image: &Image) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| RenderError(e.to_string()))?;
    writer
        .write_image_data(&image.rgb)
        .map_err(|e| RenderError(e.to_string()))?;
    writer.finish().map_err(|e| RenderError(e.to_string()))?;
    Ok(out)
}
