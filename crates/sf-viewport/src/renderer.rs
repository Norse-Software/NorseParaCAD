//! The viewport itself: bodies uploaded once, drawn with depth, 4x multisampling and edge
//! lines into a texture the caller gives, and a second pass that tells which face or edge of
//! which body is at a pixel.

use std::collections::{BTreeMap, BTreeSet};

use bytemuck::{Pod, Zeroable};
use sf_render::{Camera, Projection};
use wgpu::util::DeviceExt as _;

use crate::cutview::{Caps, Combine, MAX_PLANES, MAX_UNCUT, SectionView};
use crate::model::{
    Body, Element, Highlight, Mark, Pick, Projection as TexProjection, Section, Surface,
    TextureImage, V3,
};
use crate::style::{Adjacency, Eye, FaceDraw, HiddenDraw, VisualStyle};

pub const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Uint;
const MAX_MARKS: usize = 64;
const NONE: u32 = u32::MAX;
/// Above this many triangles in view the wire shows only the creases (see `WireInfo`).
pub const WIRE_CAP_TRIANGLES: usize = 400_000;
/// The creases shown instead of the full wire: the angle between two triangles that meet.
pub const WIRE_CREASE_DEGREES: f32 = 30.0;

/// How the surfaces are drawn: plain, with the edges of the triangles over them, or the edges
/// alone over dark faces (hidden lines stay hidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WireMode {
    #[default]
    Shaded,
    ShadedWire,
    WireOnly,
}

impl WireMode {
    /// The next one: shaded, shaded with wire, wire only, and round again.
    pub fn next(self) -> WireMode {
        match self {
            WireMode::Shaded => WireMode::ShadedWire,
            WireMode::ShadedWire => WireMode::WireOnly,
            WireMode::WireOnly => WireMode::Shaded,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            WireMode::Shaded => "shaded",
            WireMode::ShadedWire => "shaded_wire",
            WireMode::WireOnly => "wire_only",
        }
    }

    pub fn from_key(key: &str) -> Option<WireMode> {
        [WireMode::Shaded, WireMode::ShadedWire, WireMode::WireOnly]
            .into_iter()
            .find(|m| m.key() == key)
    }

    /// What the person reads.
    pub fn label(self) -> &'static str {
        match self {
            WireMode::Shaded => "Shaded",
            WireMode::ShadedWire => "Shaded with wire",
            WireMode::WireOnly => "Wire only",
        }
    }
}

/// The colours the view draws with besides the bodies' own: the ground it is cleared to is given
/// to `draw`; these are the lines and the marks. The window sets them from its theme
/// (`sf-gui` `theme::Tokens::view_colours`); the default is what the view always drew.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewColours {
    /// The edges of the bodies.
    pub edge: [f32; 3],
    /// A selected face is tinted towards this (70 %), a selected edge drawn in it.
    pub selected: [f32; 3],
    /// The same for what is under the pointer (50 %).
    pub hover: [f32; 3],
    /// The triangle edges in the wire-only mode.
    pub wire: [f32; 3],
}

impl Default for ViewColours {
    fn default() -> Self {
        ViewColours {
            edge: [0.12, 0.2, 0.55],
            selected: [1.0, 0.55, 0.1],
            hover: [0.3, 0.7, 1.0],
            wire: [0.62, 0.82, 1.0],
        }
    }
}

impl ViewColours {
    /// The colours from sRGB bytes.
    pub fn from_rgb(edge: [u8; 3], selected: [u8; 3], hover: [u8; 3], wire: [u8; 3]) -> Self {
        let f = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
        ViewColours {
            edge: f(edge),
            selected: f(selected),
            hover: f(hover),
            wire: f(wire),
        }
    }

    fn rows(&self, ground: Option<([f32; 3], [f32; 3])>) -> [[f32; 4]; 6] {
        let r = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        let (top, bottom) = ground.unwrap_or_default();
        let mut t = r(top);
        t[3] = if ground.is_some() { 1.0 } else { 0.0 };
        [
            r(self.edge),
            r(self.selected),
            r(self.hover),
            r(self.wire),
            t,
            r(bottom),
        ]
    }
}

/// What the last picture drew of the wire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WireInfo {
    /// Triangles of all bodies in view.
    pub triangles: usize,
    /// Too many triangles for every edge: only the creases (and the borders of the faces) are drawn.
    pub reduced: bool,
    /// Line segments drawn.
    pub lines: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameData {
    view_proj: [[f32; 4]; 4],
    right: [f32; 4],
    up: [f32; 4],
    fwd: [f32; 4],
    /// xyz the eye, w 1 for a perspective view
    eye: [f32; 4],
    /// the section's planes: xyz normal, w offset (`cutview`)
    planes: [[f32; 4]; MAX_PLANES],
    /// x planes in use, y 1 when every plane must take a point, z caps (0 open, 1 filled,
    /// 2 hatched), w the first body + 1 that only dresses the view (0 none)
    cut: [u32; 4],
    /// rgb the colour of the caps, w 1 for each body's own colour
    cap: [f32; 4],
    /// x x-ray opacity (0 off), y opacity of hidden edges, z dash cell in pixels, w hatch spacing
    look: [f32; 4],
    /// the bodies (number + 1) the cut leaves whole, four to a row
    uncut: [[u32; 4]; MAX_UNCUT / 4],
    flags: [u32; 4],
    marks: [[u32; 4]; MAX_MARKS],
    /// edge, selected, hover, wire (`ViewColours`)
    colours: [[f32; 4]; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BodyData {
    colour: [f32; 4],
    ids: [u32; 4],
    place: [f32; 4],
    shade: [f32; 4],
    /// the box round the body, a little larger (a cap is only drawn inside it)
    lo: [f32; 4],
    hi: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FaceVertex {
    position: [f32; 3],
    normal: [f32; 3],
    face: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct EdgeVertex {
    position: [f32; 3],
    edge: u32,
    /// Millimetres along the edge from its start (the dashes of a hidden edge follow it).
    along: f32,
}

/// A run of faces next to each other in the index buffer that look the same.
struct Batch {
    start: u32,
    end: u32,
    bind: wgpu::BindGroup,
    transparent: bool,
}

struct GpuBody {
    revision: u64,
    colour: [u8; 3],
    /// The surfaces the batches were made from.
    look: (Option<Surface>, BTreeMap<u32, Surface>),
    faces: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    /// Where each face's indices are: face number, first, one past the last.
    ranges: Vec<(u32, u32, u32)>,
    batches: Vec<Batch>,
    /// The textures the batches use.
    textures: Vec<u64>,
    edges: wgpu::Buffer,
    edge_count: u32,
    /// For the edges: plain, with the body's number.
    bind: wgpu::BindGroup,
    bounds: Option<(V3, V3)>,
    /// The vertices and triangles as they went to the card, for the wire (made when it is first
    /// asked for, not at every upload).
    cpu: (Vec<FaceVertex>, Vec<u32>),
    wire: Option<Wire>,
    /// The edges between triangles, for the outline (made when it is first asked for).
    adjacency: Option<Adjacency>,
}

/// The triangle edges of a body as a line list over its face vertices.
struct Wire {
    reduced: bool,
    buffer: wgpu::Buffer,
    count: u32,
}

struct Targets {
    size: (u32, u32),
    colour: wgpu::TextureView,
    depth: wgpu::TextureView,
    id: wgpu::Texture,
    id_view: wgpu::TextureView,
    id_depth: wgpu::TextureView,
}

/// What `sync` did with the bodies it was given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub added: Vec<u32>,
    pub replaced: Vec<u32>,
    /// Only the surface changed: redrawn with no upload of faces or edges.
    pub restyled: Vec<u32>,
    pub removed: Vec<u32>,
    pub unchanged: Vec<u32>,
}

/// How much has gone to the card so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub body_uploads: u64,
    pub bytes_uploaded: u64,
    /// Uploads of a body that kept its triangles (a brush stroke on a skin): only the vertices
    /// that changed were written into the buffers the card already held.
    pub partial_uploads: u64,
    /// Textures sent to the card (one per image number, until no body uses it).
    pub texture_uploads: u64,
}

pub struct Viewport {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    frame_buffer: wgpu::Buffer,
    frame_bind: wgpu::BindGroup,
    body_layout: wgpu::BindGroupLayout,
    face_pipeline: wgpu::RenderPipeline,
    ground_pipeline: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    wire_pipeline: wgpu::RenderPipeline,
    face_id_pipeline: wgpu::RenderPipeline,
    edge_id_pipeline: wgpu::RenderPipeline,
    /// The inside of a body seen through a cut, painted as the cap.
    cap_pipeline: wgpu::RenderPipeline,
    /// Faces that only hide what is behind them.
    face_hide_pipeline: wgpu::RenderPipeline,
    /// Edges behind the faces, dashed and faint.
    hidden_edge_pipeline: wgpu::RenderPipeline,
    outline_pipeline: wgpu::RenderPipeline,
    bodies: BTreeMap<u32, GpuBody>,
    textures: BTreeMap<u64, wgpu::TextureView>,
    sampler: wgpu::Sampler,
    blank: wgpu::TextureView,
    targets: Option<Targets>,
    section: Option<SectionView>,
    style: VisualStyle,
    /// Draw the outline of every body (the style `Outline` draws it too).
    outline: bool,
    /// How faint x-ray faces are (1 solid).
    xray_opacity: f32,
    /// Bodies numbered from this on dress the view (a floor, a shadow): never cut or outlined.
    plain_from: Option<u32>,
    marks: Vec<Highlight>,
    show_edges: bool,
    wire_mode: WireMode,
    wire_cap: usize,
    wire_info: WireInfo,
    colours: ViewColours,
    /// The gradient ground (top, bottom), or the flat clear colour.
    ground: Option<([f32; 3], [f32; 3])>,
    ground_bind: Option<wgpu::BindGroup>,
    pub stats: Stats,
}

fn depth_state(write: bool, compare: wgpu::CompareFunction, bias: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(compare),
        stencil: wgpu::StencilState::default(),
        bias: if bias {
            // faces lie a little behind their own edges
            wgpu::DepthBiasState {
                constant: 4,
                slope_scale: 2.0,
                clamp: 0.0,
            }
        } else {
            wgpu::DepthBiasState::default()
        },
    }
}

fn row(v: [f64; 3], w: f64) -> [f64; 4] {
    [v[0], v[1], v[2], w]
}

fn scaled(r: [f64; 4], s: f64) -> [f64; 4] {
    r.map(|x| x * s)
}

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The matrix that takes a world point to clip space, for the CPU renderer's camera: the same
/// projection, so the same pixel. Depth is 0 at the near plane and 1 at the far.
fn view_proj(cam: &Camera, aspect: f64) -> [[f32; 4]; 4] {
    let (r, u, f) = cam.basis();
    let vr = row(r, -dot3(r, cam.eye));
    let vu = row(u, -dot3(u, cam.eye));
    let vf = row(f, -dot3(f, cam.eye));
    let span = cam.far - cam.near;
    let rows: [[f64; 4]; 4] = match cam.projection {
        Projection::Orthographic => {
            let h = cam.ortho_height;
            let mut z = scaled(vf, 1.0 / span);
            z[3] -= cam.near / span;
            [
                scaled(vr, 2.0 / (h * aspect)),
                scaled(vu, 2.0 / h),
                z,
                [0.0, 0.0, 0.0, 1.0],
            ]
        }
        Projection::Perspective { fov_deg } => {
            let t = (fov_deg.to_radians() / 2.0).tan();
            let mut z = scaled(vf, cam.far / span);
            z[3] -= cam.far * cam.near / span;
            [scaled(vr, 1.0 / (t * aspect)), scaled(vu, 1.0 / t), z, vf]
        }
    };
    // columns for the shader
    let mut m = [[0.0_f32; 4]; 4];
    for (c, col) in m.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = rows[r][c] as f32;
        }
    }
    m
}

fn texture_descriptor(label: &str, size: (u32, u32), mips: u32) -> wgpu::TextureDescriptor<'_> {
    wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }
}

/// The next smaller picture of a texture: each texel the mean of up to four.
fn halve(rgba: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let xs = [(2 * x).min(w - 1), (2 * x + 1).min(w - 1)];
            let ys = [(2 * y).min(h - 1), (2 * y + 1).min(h - 1)];
            for c in 0..4 {
                let sum: u32 = ys
                    .iter()
                    .flat_map(|&yy| xs.iter().map(move |&xx| (xx, yy)))
                    .map(|(xx, yy)| u32::from(rgba[((yy * w + xx) * 4 + c) as usize]))
                    .sum();
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    (out, nw, nh)
}

/// The surface a face has: its own, else the body's.
fn surface_of(body: &Body, face: u32) -> Option<&Surface> {
    body.face_surfaces.get(&face).or(body.surface.as_ref())
}

fn usable(s: &Surface) -> Option<&TextureImage> {
    s.texture.as_deref().filter(|t| t.is_valid())
}

fn body_data(body: &Body, surface: Option<&Surface>, bounds: Option<(V3, V3)>) -> BodyData {
    let ids = |projection: u32| [body.id + 1, projection, 0, 0];
    let (lo, hi) = match bounds {
        Some((lo, hi)) => {
            let pad = 1e-3 + 0.01 * (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
            (
                [lo[0] - pad, lo[1] - pad, lo[2] - pad, 0.0].map(|v| v as f32),
                [hi[0] + pad, hi[1] + pad, hi[2] + pad, 0.0].map(|v| v as f32),
            )
        }
        None => ([0.0; 4], [-1.0, -1.0, -1.0, 0.0]),
    };
    let Some(s) = surface else {
        return BodyData {
            colour: [
                f32::from(body.colour[0]) / 255.0,
                f32::from(body.colour[1]) / 255.0,
                f32::from(body.colour[2]) / 255.0,
                1.0,
            ],
            ids: ids(0),
            place: [10.0, 0.0, 0.0, 0.0],
            shade: [0.0; 4],
            lo,
            hi,
        };
    };
    let textured = usable(s).is_some();
    // a texture has the body's colour only when the surface names one
    let rgb = match (s.colour, textured) {
        (Some(c), _) => c,
        (None, true) => [255; 3],
        (None, false) => body.colour,
    };
    let unit = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let scale = if s.scale_mm.is_finite() && s.scale_mm > 1e-9 {
        s.scale_mm
    } else {
        10.0
    };
    BodyData {
        colour: [
            f32::from(rgb[0]) / 255.0,
            f32::from(rgb[1]) / 255.0,
            f32::from(rgb[2]) / 255.0,
            unit(s.opacity),
        ],
        ids: ids(match s.projection {
            TexProjection::Planar => 0,
            TexProjection::Box => 1,
            TexProjection::Cylindrical => 2,
        }),
        place: [
            scale as f32,
            s.rotation_deg.to_radians() as f32,
            s.offset_mm[0] as f32,
            s.offset_mm[1] as f32,
        ],
        shade: [
            unit(s.gloss),
            unit(s.metallic),
            if textured { 1.0 } else { 0.0 },
            0.0,
        ],
        lo,
        hi,
    }
}

/// The line list of the triangle edges: three lines a triangle, or, when `creases_only`, those
/// where the two triangles that meet bend by more than `WIRE_CREASE_DEGREES` and those with
/// only one triangle (the border of a face or of a hole). Corners at the same place count as
/// one point, so a mesh with a vertex for each corner of each triangle gets its creases too.
fn wire_indices(verts: &[FaceVertex], indices: &[u32], creases_only: bool) -> Vec<u32> {
    let tris = indices.as_chunks::<3>().0;
    if !creases_only {
        let mut out = Vec::with_capacity(tris.len() * 6);
        for t in tris {
            out.extend([t[0], t[1], t[1], t[2], t[2], t[0]]);
        }
        return out;
    }
    let bits = |i: u32| verts[i as usize].position.map(f32::to_bits);
    let cos_limit = WIRE_CREASE_DEGREES.to_radians().cos();
    // an edge by its two end points, ordered; the first triangle's corners and normal
    type Key = ([u32; 3], [u32; 3]);
    let mut seen: std::collections::HashMap<Key, ([u32; 2], [f32; 3], bool)> =
        std::collections::HashMap::with_capacity(tris.len() * 2);
    let mut out = Vec::new();
    for t in tris {
        let p = t.map(|i| verts[i as usize].position);
        let (u, v) = (
            [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
            [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
        );
        let mut n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 0.0 {
            n = n.map(|x| x / l);
        }
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ka, kb) = (bits(a), bits(b));
            let key = if ka <= kb { (ka, kb) } else { (kb, ka) };
            match seen.entry(key) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(([a, b], n, false));
                }
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    let (ends, m, met) = e.get_mut();
                    if !*met {
                        *met = true;
                        if m[0] * n[0] + m[1] * n[1] + m[2] * n[2] < cos_limit {
                            out.extend(*ends);
                        }
                    }
                }
            }
        }
    }
    // an edge only one triangle has
    for (ends, _, met) in seen.values() {
        if !met {
            out.extend(*ends);
        }
    }
    out
}

fn v4(v: V3) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, 0.0]
}

impl Viewport {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Viewport {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sf-viewport"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let uniform = |binding_label: &'static str| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(binding_label),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })
        };
        let frame_layout = uniform("frame");
        let body_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("body"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tile"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let blank = {
            let t = device.create_texture_with_data(
                &queue,
                &texture_descriptor("blank", (1, 1), 1),
                wgpu::util::TextureDataOrder::LayerMajor,
                &[255, 255, 255, 255],
            );
            t.create_view(&wgpu::TextureViewDescriptor::default())
        };
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sf-viewport"),
            bind_group_layouts: &[Some(&frame_layout), Some(&body_layout)],
            immediate_size: 0,
        });
        let frame_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: std::mem::size_of::<FrameData>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame_buffer.as_entire_binding(),
            }],
        });
        let face_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
        let edge_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Float32];
        let face_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<FaceVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &face_attrs,
        })];
        let edge_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<EdgeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &edge_attrs,
        })];
        // any pipeline: the depth test and the blending as given
        let make_with = |label: &str,
                         vs: &str,
                         fs: &str,
                         buffers: &[Option<wgpu::VertexBufferLayout>],
                         lines: bool,
                         target: wgpu::TextureFormat,
                         samples: u32,
                         depth: wgpu::DepthStencilState,
                         blend: Option<wgpu::BlendState>,
                         write_mask: wgpu::ColorWrites| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: if lines {
                        wgpu::PrimitiveTopology::LineList
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(depth),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target,
                        blend,
                        write_mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    lines: bool,
                    target: wgpu::TextureFormat,
                    samples: u32,
                    glass: bool| {
            let depth = if lines {
                depth_state(false, wgpu::CompareFunction::LessEqual, false)
            } else if glass {
                // A see-through face lying on a solid face (the parting face of a split
                // mould) has other triangles, so the two depths differ by a rounding in
                // every pixel, one way or the other: with the solid face's own bias and a
                // strict test that is speckle. Without the bias, and with less-or-equal, the
                // see-through face stands a few depth steps in front of a solid face in the
                // same place and is drawn over it everywhere; it writes no depth, so the
                // edges still meet the solid faces as before.
                depth_state(false, wgpu::CompareFunction::LessEqual, false)
            } else {
                depth_state(true, wgpu::CompareFunction::Less, true)
            };
            make_with(
                label,
                vs,
                fs,
                buffers,
                lines,
                target,
                samples,
                depth,
                glass.then_some(wgpu::BlendState::ALPHA_BLENDING),
                wgpu::ColorWrites::ALL,
            )
        };
        let cap_pipeline = make_with(
            "caps",
            "face_vs",
            "face_cap_fs",
            &face_buffers,
            false,
            format,
            SAMPLES,
            // the faces' own depth and bias: a cap is drawn where its face is the one in front
            depth_state(false, wgpu::CompareFunction::LessEqual, true),
            None,
            wgpu::ColorWrites::ALL,
        );
        let face_hide_pipeline = make_with(
            "faces that hide",
            "face_vs",
            "face_hide_fs",
            &face_buffers,
            false,
            format,
            SAMPLES,
            depth_state(true, wgpu::CompareFunction::Less, true),
            None,
            wgpu::ColorWrites::empty(),
        );
        let hidden_edge_pipeline = make_with(
            "hidden edges",
            "edge_vs",
            "edge_hidden_fs",
            &edge_buffers,
            true,
            format,
            SAMPLES,
            depth_state(false, wgpu::CompareFunction::Greater, false),
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
        );
        let outline_pipeline = make(
            "outline",
            "edge_vs",
            "outline_fs",
            &edge_buffers,
            true,
            format,
            SAMPLES,
            false,
        );
        let face_pipeline = make(
            "faces",
            "face_vs",
            "face_fs",
            &face_buffers,
            false,
            format,
            SAMPLES,
            false,
        );
        let ground_pipeline = make(
            "ground",
            "ground_vs",
            "ground_fs",
            &[],
            false,
            format,
            SAMPLES,
            true,
        );
        let glass_pipeline = make(
            "glass faces",
            "face_vs",
            "face_fs",
            &face_buffers,
            false,
            format,
            SAMPLES,
            true,
        );
        let edge_pipeline = make(
            "edges",
            "edge_vs",
            "edge_fs",
            &edge_buffers,
            true,
            format,
            SAMPLES,
            false,
        );
        let wire_pipeline = make(
            "wire",
            "wire_vs",
            "wire_fs",
            &face_buffers,
            true,
            format,
            SAMPLES,
            false,
        );
        let face_id_pipeline = make(
            "face ids",
            "face_vs",
            "face_id_fs",
            &face_buffers,
            false,
            ID_FORMAT,
            1,
            false,
        );
        let edge_id_pipeline = make(
            "edge ids",
            "edge_vs",
            "edge_id_fs",
            &edge_buffers,
            true,
            ID_FORMAT,
            1,
            false,
        );
        Viewport {
            device,
            queue,
            format,
            frame_buffer,
            frame_bind,
            body_layout,
            face_pipeline,
            ground_pipeline,
            glass_pipeline,
            edge_pipeline,
            wire_pipeline,
            face_id_pipeline,
            edge_id_pipeline,
            cap_pipeline,
            face_hide_pipeline,
            hidden_edge_pipeline,
            outline_pipeline,
            bodies: BTreeMap::new(),
            textures: BTreeMap::new(),
            sampler,
            blank,
            targets: None,
            section: None,
            style: VisualStyle::Shaded,
            outline: false,
            xray_opacity: 0.25,
            plain_from: None,
            marks: Vec::new(),
            show_edges: true,
            wire_mode: WireMode::Shaded,
            wire_cap: WIRE_CAP_TRIANGLES,
            colours: ViewColours::default(),
            ground: None,
            ground_bind: None,
            wire_info: WireInfo::default(),
            stats: Stats::default(),
        }
    }

    // ------------------------------------------------------------------ bodies

    fn upload(&mut self, body: &Body) {
        if self.rewrite(body) {
            return;
        }
        let (verts, indices, ranges, lines) = Self::vertices_of(body);
        let buffer = |label: &str, bytes: &[u8], usage: wgpu::BufferUsages| {
            // a buffer cannot be empty: give it room for one element that is never drawn
            let pad = [0u8; 32];
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: if bytes.is_empty() { &pad } else { bytes },
                    usage,
                })
        };
        let faces = buffer(
            "faces",
            bytemuck::cast_slice(&verts),
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let idx = buffer(
            "indices",
            bytemuck::cast_slice(&indices),
            wgpu::BufferUsages::INDEX,
        );
        let edges = buffer(
            "edges",
            bytemuck::cast_slice(&lines),
            wgpu::BufferUsages::VERTEX,
        );
        let bind = self.make_bind(&body_data(body, None, body.bounds()), None);
        let (batches, textures) = self.make_batches(body, &ranges);
        self.stats.body_uploads += 1;
        self.stats.bytes_uploaded += (verts.len() * std::mem::size_of::<FaceVertex>()
            + indices.len() * 4
            + lines.len() * std::mem::size_of::<EdgeVertex>())
            as u64;
        self.bodies.insert(
            body.id,
            GpuBody {
                revision: body.revision,
                colour: body.colour,
                look: (body.surface.clone(), body.face_surfaces.clone()),
                faces,
                indices: idx,
                index_count: indices.len() as u32,
                ranges,
                batches,
                textures,
                edges,
                edge_count: lines.len() as u32,
                bind,
                bounds: body.bounds(),
                cpu: (verts, indices),
                wire: None,
                adjacency: None,
            },
        );
        self.prune_textures();
    }

    /// Write only the vertices that changed into the buffers of the body the card holds, when
    /// the body kept its triangles, faces, look and colour and has no edges (the skin of a
    /// sculpt after a brush stroke). The buffers then hold what a full upload would put there.
    /// False (and nothing changed) when the body has to be uploaded in full.
    fn rewrite(&mut self, body: &Body) -> bool {
        let Some(g) = self.bodies.get_mut(&body.id) else {
            return false;
        };
        if !body.edges.is_empty()
            || g.edge_count != 0
            || g.colour != body.colour
            || g.look.0 != body.surface
            || g.look.1 != body.face_surfaces
            || g.cpu.0.is_empty()
        {
            return false;
        }
        // the same faces and triangles, read straight from the body (as `vertices_of` lays
        // them out) without making the lists again
        let (mut base, mut first, mut r) = (0usize, 0usize, 0usize);
        for (face_no, face) in body.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            let end = first + face.indices.len();
            if g.ranges.get(r) != Some(&(face_no as u32, first as u32, end as u32))
                || g.cpu.1.len() < end
            {
                return false;
            }
            let held = &g.cpu.1[first..end];
            let same = if base == 0 {
                held == face.indices.as_slice()
            } else {
                held.iter()
                    .zip(&face.indices)
                    .all(|(&got, &i)| got == base as u32 + i)
            };
            if !same {
                return false;
            }
            base += face.positions.len() / 3;
            first = end;
            r += 1;
        }
        if r != g.ranges.len() || base != g.cpu.0.len() || first != g.cpu.1.len() {
            return false;
        }
        // the vertices that changed, in runs; runs closer than this many vertices are one
        const GAP: usize = 16;
        let size = std::mem::size_of::<FaceVertex>();
        let mut written = 0u64;
        let mut run: Option<(usize, usize)> = None;
        let flush = |run: (usize, usize), g: &GpuBody, written: &mut u64| {
            let (a, b) = run;
            self.queue.write_buffer(
                &g.faces,
                (a * size) as u64,
                bytemuck::cast_slice(&g.cpu.0[a..=b]),
            );
            *written += ((b + 1 - a) * size) as u64;
        };
        let mut k = 0usize;
        for (face_no, face) in body.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            for (p, n) in face
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .zip(face.normals.as_chunks::<3>().0)
            {
                let v = FaceVertex {
                    position: [p[0] as f32, p[1] as f32, p[2] as f32],
                    normal: [n[0] as f32, n[1] as f32, n[2] as f32],
                    face: face_no as u32,
                };
                if bytemuck::bytes_of(&v) != bytemuck::bytes_of(&g.cpu.0[k]) {
                    g.cpu.0[k] = v;
                    run = match run {
                        Some((a, b)) if k <= b + GAP => Some((a, k)),
                        Some(done) => {
                            flush(done, g, &mut written);
                            Some((k, k))
                        }
                        None => Some((k, k)),
                    };
                }
                k += 1;
            }
        }
        if let Some(done) = run {
            flush(done, g, &mut written);
        }
        g.revision = body.revision;
        if written > 0 {
            g.bounds = body.bounds();
            // the wire of creases and the outline follow the positions
            g.wire = None;
            g.adjacency = None;
        }
        self.stats.body_uploads += 1;
        self.stats.partial_uploads += 1;
        self.stats.bytes_uploaded += written;
        true
    }

    /// The face vertices, indices, faces' index ranges and edge vertices of a body as they go to
    /// the card.
    #[allow(clippy::type_complexity)]
    fn vertices_of(
        body: &Body,
    ) -> (
        Vec<FaceVertex>,
        Vec<u32>,
        Vec<(u32, u32, u32)>,
        Vec<EdgeVertex>,
    ) {
        let mut verts: Vec<FaceVertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut ranges: Vec<(u32, u32, u32)> = Vec::new();
        for (face_no, face) in body.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            let base = verts.len() as u32;
            for (p, n) in face
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .zip(face.normals.as_chunks::<3>().0)
            {
                verts.push(FaceVertex {
                    position: [p[0] as f32, p[1] as f32, p[2] as f32],
                    normal: [n[0] as f32, n[1] as f32, n[2] as f32],
                    face: face_no as u32,
                });
            }
            let first = indices.len() as u32;
            indices.extend(face.indices.iter().map(|i| base + i));
            ranges.push((face_no as u32, first, indices.len() as u32));
        }
        let mut lines: Vec<EdgeVertex> = Vec::new();
        for (edge_no, e) in body.edges.iter().enumerate() {
            let mut along = 0.0_f64;
            for pair in e.windows(2) {
                let len = dot3(
                    [0, 1, 2].map(|k| pair[1][k] - pair[0][k]),
                    [0, 1, 2].map(|k| pair[1][k] - pair[0][k]),
                )
                .sqrt();
                for (p, at) in pair.iter().zip([along, along + len]) {
                    lines.push(EdgeVertex {
                        position: [p[0] as f32, p[1] as f32, p[2] as f32],
                        edge: edge_no as u32,
                        along: at as f32,
                    });
                }
                along += len;
            }
        }
        (verts, indices, ranges, lines)
    }

    fn make_bind(&self, data: &BodyData, texture: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("body"),
                contents: bytemuck::bytes_of(data),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("body"),
            layout: &self.body_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(texture.unwrap_or(&self.blank)),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// The texture on the card for an image, sent (with all its smaller sizes) the first time.
    fn texture_view(&mut self, image: &TextureImage) -> wgpu::TextureView {
        if let Some(v) = self.textures.get(&image.id) {
            return v.clone();
        }
        let mips = image.width.max(image.height).ilog2() + 1;
        let texture = self.device.create_texture(&texture_descriptor(
            "tile",
            (image.width, image.height),
            mips,
        ));
        let (mut level, mut w, mut h) = (image.rgba.clone(), image.width, image.height);
        for mip in 0..mips {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &level,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            if mip + 1 < mips {
                (level, w, h) = halve(&level, w, h);
            }
        }
        self.stats.texture_uploads += 1;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.textures.insert(image.id, view.clone());
        view
    }

    /// Group the faces, in the order they lie in the index buffer, into runs that look the same.
    fn make_batches(&mut self, body: &Body, ranges: &[(u32, u32, u32)]) -> (Vec<Batch>, Vec<u64>) {
        let mut runs: Vec<(u32, u32, Option<&Surface>)> = Vec::new();
        for &(face, start, end) in ranges {
            let s = surface_of(body, face);
            match runs.last_mut() {
                Some(last) if last.2 == s && last.1 == start => last.1 = end,
                _ => runs.push((start, end, s)),
            }
        }
        let mut used = BTreeSet::new();
        let mut batches = Vec::new();
        let bounds = body.bounds();
        for (start, end, s) in runs {
            let view = s.and_then(usable).map(|image| {
                used.insert(image.id);
                self.texture_view(image)
            });
            let data = body_data(body, s, bounds);
            batches.push(Batch {
                start,
                end,
                bind: self.make_bind(&data, view.as_ref()),
                transparent: data.colour[3] < 1.0,
            });
        }
        (batches, used.into_iter().collect())
    }

    /// Forget the textures no body uses any more.
    fn prune_textures(&mut self) {
        let used: BTreeSet<u64> = self
            .bodies
            .values()
            .flat_map(|b| b.textures.iter().copied())
            .collect();
        self.textures.retain(|id, _| used.contains(id));
    }

    /// How many textures are on the card.
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Make the viewport hold exactly these bodies. A body whose revision and colour are as
    /// before is not uploaded again (if its surface changed it is only restyled); one that is gone is dropped.
    pub fn sync(&mut self, bodies: &[Body]) -> SyncReport {
        let mut report = SyncReport::default();
        let keep: Vec<u32> = bodies.iter().map(|b| b.id).collect();
        let gone: Vec<u32> = self
            .bodies
            .keys()
            .copied()
            .filter(|id| !keep.contains(id))
            .collect();
        for id in gone {
            self.bodies.remove(&id);
            report.removed.push(id);
        }
        self.prune_textures();
        for b in bodies {
            match self.bodies.get(&b.id) {
                Some(g) if g.revision == b.revision && g.colour == b.colour => {
                    if g.look.0 == b.surface && g.look.1 == b.face_surfaces {
                        report.unchanged.push(b.id);
                    } else {
                        self.restyle(b);
                        report.restyled.push(b.id);
                    }
                }
                Some(_) => {
                    self.upload(b);
                    report.replaced.push(b.id);
                }
                None => {
                    self.upload(b);
                    report.added.push(b.id);
                }
            }
        }
        report
    }

    /// Take a new surface for a body that is held, without sending its faces or edges again.
    fn restyle(&mut self, body: &Body) {
        let Some(ranges) = self.bodies.get(&body.id).map(|g| g.ranges.clone()) else {
            return;
        };
        let (batches, textures) = self.make_batches(body, &ranges);
        if let Some(g) = self.bodies.get_mut(&body.id) {
            g.look = (body.surface.clone(), body.face_surfaces.clone());
            g.batches = batches;
            g.textures = textures;
        }
        self.prune_textures();
    }

    /// Add a body or replace the one with the same number, always uploading it.
    pub fn upsert(&mut self, body: &Body) {
        self.upload(body);
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let had = self.bodies.remove(&id).is_some();
        self.prune_textures();
        had
    }

    pub fn body_ids(&self) -> Vec<u32> {
        self.bodies.keys().copied().collect()
    }

    /// The box round everything held.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut out: Option<(V3, V3)> = None;
        for (lo, hi) in self.bodies.values().filter_map(|b| b.bounds) {
            out = Some(match out {
                None => (lo, hi),
                Some((l, h)) => (
                    [l[0].min(lo[0]), l[1].min(lo[1]), l[2].min(lo[2])],
                    [h[0].max(hi[0]), h[1].max(hi[1]), h[2].max(hi[2])],
                ),
            });
        }
        out
    }

    /// One plane, no caps (the plain section view).
    pub fn set_section(&mut self, section: Option<Section>) {
        self.section = section.map(SectionView::single);
    }

    /// A section view with up to four planes, caps and bodies left whole (`cutview`). `None`, or
    /// a view with no planes, shows everything.
    pub fn set_section_view(&mut self, view: Option<SectionView>) {
        self.section = view.filter(|v| !v.planes.is_empty());
    }

    pub fn section_view(&self) -> Option<&SectionView> {
        self.section.as_ref()
    }

    /// How faces and edges are drawn (`style`). Picking is not changed by it.
    pub fn set_visual_style(&mut self, style: VisualStyle) {
        self.style = style;
    }

    pub fn visual_style(&self) -> VisualStyle {
        self.style
    }

    /// Bodies numbered from `id` on only dress the view (a floor, a shadow, a reflection): the
    /// section does not cut them and they get no outline.
    pub fn set_plain_from(&mut self, id: Option<u32>) {
        self.plain_from = id;
    }

    /// Draw the outline (silhouette) of every body over the picture.
    pub fn set_outline(&mut self, on: bool) {
        self.outline = on;
    }

    /// How solid the faces of the x-ray style are, 0.05 to 1.
    pub fn set_xray_opacity(&mut self, opacity: f32) {
        self.xray_opacity = if opacity.is_finite() {
            opacity.clamp(0.05, 1.0)
        } else {
            0.25
        };
    }

    /// Draw the edge lines over the faces (they always count when picking).
    pub fn set_show_edges(&mut self, on: bool) {
        self.show_edges = on;
    }

    /// Shaded, shaded with the triangle edges over it, or the edges alone. Picking is not
    /// changed by it.
    pub fn set_wire_mode(&mut self, mode: WireMode) {
        self.wire_mode = mode;
    }

    pub fn wire_mode(&self) -> WireMode {
        self.wire_mode
    }

    /// The triangle count above which only creases are drawn (tests lower it).
    pub fn set_wire_cap(&mut self, triangles: usize) {
        self.wire_cap = triangles;
    }

    /// What the last picture drew of the wire (all zero while the mode is shaded).
    pub fn wire_info(&self) -> WireInfo {
        self.wire_info
    }

    /// Make the wire of every body that has none (or has the other kind), once the mode needs it.
    fn ensure_wire(&mut self) {
        if self.wire_mode == WireMode::Shaded {
            self.wire_info = WireInfo::default();
            return;
        }
        let triangles: usize = self.bodies.values().map(|b| b.cpu.1.len() / 3).sum();
        let reduced = triangles > self.wire_cap;
        let mut lines = 0;
        for b in self.bodies.values_mut() {
            if b.wire.as_ref().is_none_or(|w| w.reduced != reduced) {
                let idx = wire_indices(&b.cpu.0, &b.cpu.1, reduced);
                let bytes: &[u8] = bytemuck::cast_slice(&idx);
                let pad = [0u8; 8];
                let buffer = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("wire"),
                        contents: if bytes.is_empty() { &pad } else { bytes },
                        usage: wgpu::BufferUsages::INDEX,
                    });
                b.wire = Some(Wire {
                    reduced,
                    buffer,
                    count: idx.len() as u32,
                });
            }
            lines += b.wire.as_ref().map_or(0, |w| w.count as usize / 2);
        }
        self.wire_info = WireInfo {
            triangles,
            reduced,
            lines,
        };
    }

    /// At most 64 marks are shown (what is under the pointer and up to 63 things selected); the
    /// rest are ignored.
    /// The colours of the edges and the marks (the theme's); the next picture uses them.
    pub fn set_colours(&mut self, colours: ViewColours) {
        self.colours = colours;
    }

    pub fn colours(&self) -> ViewColours {
        self.colours
    }

    /// The ground as a gradient, from the colour at the top of the picture to the one at the
    /// bottom (sRGB bytes), drawn by `draw` before the bodies; `None` is the flat colour that
    /// `draw` is given. `render_rgba` (the pictures the tests read) always draws the flat one,
    /// so that a pixel of the ground is the colour that was asked for.
    pub fn set_ground(&mut self, ground: Option<([u8; 3], [u8; 3])>) {
        let f = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
        self.ground = ground.map(|(t, b)| (f(t), f(b)));
        if self.ground.is_some() && self.ground_bind.is_none() {
            // the ground pipeline shares the layout of the bodies and reads none of it
            self.ground_bind = Some(self.make_bind(&BodyData::zeroed(), None));
        }
    }

    /// The gradient set with [`Viewport::set_ground`], as sRGB bytes.
    pub fn ground(&self) -> Option<([u8; 3], [u8; 3])> {
        let b = |c: [f32; 3]| c.map(|v| (v * 255.0).round() as u8);
        self.ground.map(|(t, d)| (b(t), b(d)))
    }

    pub fn set_highlights(&mut self, marks: &[Highlight]) {
        self.marks = marks.iter().copied().take(MAX_MARKS).collect();
    }

    // ------------------------------------------------------------------ drawing

    fn targets(&mut self, size: (u32, u32)) -> &Targets {
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let make = |format, samples, usage| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
            let id = make(
                ID_FORMAT,
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            );
            self.targets = Some(Targets {
                size,
                colour: view(&make(
                    self.format,
                    SAMPLES,
                    wgpu::TextureUsages::RENDER_ATTACHMENT,
                )),
                depth: view(&make(
                    DEPTH,
                    SAMPLES,
                    wgpu::TextureUsages::RENDER_ATTACHMENT,
                )),
                id_view: view(&id),
                id,
                id_depth: view(&make(DEPTH, 1, wgpu::TextureUsages::RENDER_ATTACHMENT)),
            });
        }
        self.targets.as_ref().expect("just made")
    }

    fn write_frame(&self, cam: &Camera, size: (u32, u32)) {
        let aspect = f64::from(size.0) / f64::from(size.1.max(1));
        let (r, u, f) = cam.basis();
        let mut marks = [[0u32; 4]; MAX_MARKS];
        for (slot, m) in marks.iter_mut().zip(&self.marks) {
            let (kind, index) = match m.element {
                None => (0, NONE),
                Some(Element::Face(i)) => (1, i),
                Some(Element::Edge(i)) => (2, i),
            };
            let mode = match m.mark {
                Mark::Hover => 1,
                Mark::Selected => 2,
            };
            *slot = [m.body + 1, kind, index, mode];
        }
        let mut planes = [[0.0_f32; 4]; MAX_PLANES];
        let mut cut = [0u32; 4];
        let mut cap = [0.0_f32, 0.0, 0.0, 1.0];
        let mut uncut = [[0u32; 4]; MAX_UNCUT / 4];
        let mut hatch = 3.0_f32;
        if let Some(s) = &self.section {
            let used = s.used_planes();
            for (slot, p) in planes.iter_mut().zip(used) {
                *slot = [
                    p.normal[0] as f32,
                    p.normal[1] as f32,
                    p.normal[2] as f32,
                    p.offset as f32,
                ];
            }
            cut = [
                used.len() as u32,
                u32::from(s.combine == Combine::All),
                match s.caps {
                    Caps::Off => 0,
                    Caps::Colour => 1,
                    Caps::Hatch => 2,
                },
                self.plain_from.map_or(0, |id| id.saturating_add(1)),
            ];
            if let Some(c) = s.cap_colour {
                cap = [
                    f32::from(c[0]) / 255.0,
                    f32::from(c[1]) / 255.0,
                    f32::from(c[2]) / 255.0,
                    0.0,
                ];
            }
            for (k, id) in s.uncut.iter().take(MAX_UNCUT).enumerate() {
                uncut[k / 4][k % 4] = id + 1;
            }
            if s.hatch_mm.is_finite() && s.hatch_mm > 1e-3 {
                hatch = s.hatch_mm as f32;
            }
        }
        let xray = if self.style.faces() == FaceDraw::SeeThrough {
            self.xray_opacity
        } else {
            0.0
        };
        let perspective = matches!(cam.projection, Projection::Perspective { .. });
        let data = FrameData {
            view_proj: view_proj(cam, aspect),
            right: v4(r),
            up: v4(u),
            fwd: v4(f),
            eye: [
                cam.eye[0] as f32,
                cam.eye[1] as f32,
                cam.eye[2] as f32,
                if perspective { 1.0 } else { 0.0 },
            ],
            planes,
            cut,
            cap,
            look: [xray, 0.55, 5.0, hatch],
            uncut,
            flags: [
                u32::from(self.section.is_some()),
                self.marks.len() as u32,
                u32::from(self.format.is_srgb()),
                match self.wire_mode {
                    WireMode::Shaded => 0,
                    WireMode::ShadedWire => 1,
                    WireMode::WireOnly => 2,
                },
            ],
            marks,
            colours: self.colours.rows(self.ground),
        };
        self.queue
            .write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&data));
    }

    fn draw_bodies(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        faces: Option<(&wgpu::RenderPipeline, &wgpu::RenderPipeline)>,
        edges: Option<&wgpu::RenderPipeline>,
        wire: Option<&wgpu::RenderPipeline>,
    ) {
        pass.set_bind_group(0, &self.frame_bind, &[]);
        // solid faces first, then the see-through ones (which do not hide what is behind)
        let runs = faces.map(|(f, g)| [(f, false), (g, true)]);
        for (pipeline, transparent) in runs.into_iter().flatten() {
            pass.set_pipeline(pipeline);
            for b in self.bodies.values().filter(|b| b.index_count > 0) {
                pass.set_vertex_buffer(0, b.faces.slice(..));
                pass.set_index_buffer(b.indices.slice(..), wgpu::IndexFormat::Uint32);
                for batch in b.batches.iter().filter(|c| c.transparent == transparent) {
                    pass.set_bind_group(1, &batch.bind, &[]);
                    pass.draw_indexed(batch.start..batch.end, 0, 0..1);
                }
            }
        }
        if let Some(wire) = wire {
            pass.set_pipeline(wire);
            for b in self.bodies.values() {
                let Some(w) = b.wire.as_ref().filter(|w| w.count > 0) else {
                    continue;
                };
                pass.set_bind_group(1, &b.bind, &[]);
                pass.set_vertex_buffer(0, b.faces.slice(..));
                pass.set_index_buffer(w.buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..w.count, 0, 0..1);
            }
        }
        let Some(edges) = edges else { return };
        pass.set_pipeline(edges);
        for b in self.bodies.values().filter(|b| b.edge_count > 0) {
            pass.set_bind_group(1, &b.bind, &[]);
            pass.set_vertex_buffer(0, b.edges.slice(..));
            pass.draw(0..b.edge_count, 0..1);
        }
    }

    /// Draw into `target` (which must be a render attachment of the format the viewport was
    /// made for, of the given size). The picture is drawn multisampled and resolved into it.
    pub fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        cam: &Camera,
        background: [u8; 3],
    ) {
        self.write_frame(cam, size);
        self.ensure_wire();
        let outlines = self.outline_buffers(cam);
        self.targets(size);
        let t = self.targets.as_ref().expect("targets");
        let clear = |c: u8| {
            let v = f64::from(c) / 255.0;
            if self.format.is_srgb() {
                v.powf(2.2)
            } else {
                v
            }
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &t.colour,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: clear(background[0]),
                        g: clear(background[1]),
                        b: clear(background[2]),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let (Some(_), Some(bind)) = (self.ground, &self.ground_bind) {
            pass.set_bind_group(0, &self.frame_bind, &[]);
            pass.set_bind_group(1, bind, &[]);
            pass.set_pipeline(&self.ground_pipeline);
            pass.draw(0..3, 0..1);
        }
        let caps = self.section.as_ref().is_some_and(|s| s.caps != Caps::Off);
        let faces = match self.style.faces() {
            FaceDraw::Shaded => Some((&self.face_pipeline, &self.glass_pipeline)),
            FaceDraw::SeeThrough => Some((&self.glass_pipeline, &self.glass_pipeline)),
            FaceDraw::HideOnly => Some((&self.face_hide_pipeline, &self.face_hide_pipeline)),
            FaceDraw::Nothing => None,
        };
        self.draw_bodies(
            &mut pass,
            faces,
            (self.show_edges || self.style.edges()).then_some(&self.edge_pipeline),
            (self.wire_mode != WireMode::Shaded).then_some(&self.wire_pipeline),
        );
        if caps && self.style.faces() == FaceDraw::Shaded {
            pass.set_pipeline(&self.cap_pipeline);
            for b in self.bodies.values().filter(|b| b.index_count > 0) {
                pass.set_vertex_buffer(0, b.faces.slice(..));
                pass.set_index_buffer(b.indices.slice(..), wgpu::IndexFormat::Uint32);
                for batch in b.batches.iter().filter(|c| !c.transparent) {
                    pass.set_bind_group(1, &batch.bind, &[]);
                    pass.draw_indexed(batch.start..batch.end, 0, 0..1);
                }
            }
        }
        if self.style.hidden() == HiddenDraw::Dashed {
            pass.set_pipeline(&self.hidden_edge_pipeline);
            for b in self.bodies.values().filter(|b| b.edge_count > 0) {
                pass.set_bind_group(1, &b.bind, &[]);
                pass.set_vertex_buffer(0, b.edges.slice(..));
                pass.draw(0..b.edge_count, 0..1);
            }
        }
        if !outlines.is_empty() {
            pass.set_pipeline(&self.outline_pipeline);
            for (id, buffer, count) in &outlines {
                let Some(b) = self.bodies.get(id) else {
                    continue;
                };
                pass.set_bind_group(1, &b.bind, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
    }

    /// Whether the outline is drawn now.
    fn outline_on(&self) -> bool {
        self.outline || self.style.outline()
    }

    /// The outline of each body seen by the camera, as line lists on the card.
    fn outline_buffers(&mut self, cam: &Camera) -> Vec<(u32, wgpu::Buffer, u32)> {
        if !self.outline_on() {
            return Vec::new();
        }
        let eye = match cam.projection {
            Projection::Orthographic => Eye::Along(cam.basis().2),
            Projection::Perspective { .. } => Eye::At(cam.eye),
        };
        let mut out = Vec::new();
        let plain_from = self.plain_from;
        for (id, b) in &mut self.bodies {
            if plain_from.is_some_and(|p| *id >= p) {
                continue;
            }
            let adj = b.adjacency.get_or_insert_with(|| {
                let points: Vec<V3> = b.cpu.0.iter().map(|v| v.position.map(f64::from)).collect();
                let normals: Vec<V3> = b.cpu.0.iter().map(|v| v.normal.map(f64::from)).collect();
                Adjacency::of(&points, Some(&normals), b.cpu.1.as_chunks::<3>().0)
            });
            let lines: Vec<EdgeVertex> = adj
                .outline(eye)
                .iter()
                .flat_map(|e| {
                    e.map(|p| EdgeVertex {
                        position: p.map(|v| v as f32),
                        edge: NONE - 1,
                        along: 0.0,
                    })
                })
                .collect();
            if lines.is_empty() {
                continue;
            }
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("outline"),
                    contents: bytemuck::cast_slice(&lines),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            out.push((*id, buffer, lines.len() as u32));
        }
        out
    }

    /// Wait until everything given to the card has been done.
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    fn read_back(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        origin: (u32, u32),
        size: (u32, u32),
        bytes_per_pixel: u32,
    ) -> (wgpu::Buffer, u32) {
        let row = (size.0 * bytes_per_pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size: u64::from(row) * u64::from(size.1),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: origin.0,
                    y: origin.1,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(size.1),
                },
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
        (buffer, row)
    }

    fn map(
        &self,
        buffer: &wgpu::Buffer,
        row: u32,
        size: (u32, u32),
        bytes_per_pixel: u32,
    ) -> Vec<u8> {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().expect("mapped");
        let tight = (size.0 * bytes_per_pixel) as usize;
        let mut out = Vec::with_capacity(tight * size.1 as usize);
        for y in 0..size.1 as usize {
            out.extend_from_slice(&data[y * row as usize..y * row as usize + tight]);
        }
        out
    }

    /// The picture as RGBA bytes, drawn offscreen: `width * height * 4` of them, top row first.
    pub fn render_rgba(&mut self, size: (u32, u32), cam: &Camera, background: [u8; 3]) -> Vec<u8> {
        let ground = self.ground.take();
        let out = self.render_rgba_with_ground(size, cam, background);
        self.ground = ground;
        out
    }

    /// As [`Viewport::render_rgba`], but with the gradient ground when one is set (what the
    /// window shows); without one it is the same picture.
    pub fn render_rgba_with_ground(
        &mut self,
        size: (u32, u32),
        cam: &Camera,
        background: [u8; 3],
    ) -> Vec<u8> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.draw(&mut encoder, &view, size, cam, background);
        let (buffer, row) = self.read_back(&mut encoder, &texture, (0, 0), size, 4);
        self.queue.submit([encoder.finish()]);
        self.map(&buffer, row, size, 4)
    }

    /// What is at each pixel of a picture of this size: body number + 1 and the kind and index
    /// of the element (zero for empty). Used by tests; `pick` reads only what it needs.
    pub fn id_image(&mut self, size: (u32, u32), cam: &Camera) -> Vec<[u32; 2]> {
        self.write_frame(cam, size);
        self.id_pass(size);
        let t = self.targets.as_ref().expect("targets");
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let (buffer, row) = self.read_back(&mut encoder, &t.id, (0, 0), size, 8);
        self.queue.submit([encoder.finish()]);
        let bytes = self.map(&buffer, row, size, 8);
        bytemuck::cast_slice::<u8, u32>(&bytes)
            .as_chunks::<2>()
            .0
            .to_vec()
    }

    fn id_pass(&mut self, size: (u32, u32)) {
        self.targets(size);
        let t = self.targets.as_ref().expect("targets");
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ids"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.id_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.id_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.draw_bodies(
                &mut pass,
                Some((&self.face_id_pipeline, &self.face_id_pipeline)),
                Some(&self.edge_id_pipeline),
                None,
            );
        }
        self.queue.submit([encoder.finish()]);
    }

    /// What is under the pixel `(x, y)` (top left is 0, 0) of a picture of this size. An edge
    /// within `edge_radius` pixels wins over the face behind it, as a person aiming at a thin
    /// line expects; otherwise the face or edge exactly under the pixel.
    pub fn pick(
        &mut self,
        size: (u32, u32),
        cam: &Camera,
        x: u32,
        y: u32,
        edge_radius: u32,
    ) -> Option<Pick> {
        if x >= size.0 || y >= size.1 {
            return None;
        }
        self.write_frame(cam, size);
        self.id_pass(size);
        let r = edge_radius;
        let (x0, y0) = (x.saturating_sub(r), y.saturating_sub(r));
        let (x1, y1) = ((x + r).min(size.0 - 1), (y + r).min(size.1 - 1));
        let region = (x1 - x0 + 1, y1 - y0 + 1);
        let t = self.targets.as_ref().expect("targets");
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let (buffer, row) = self.read_back(&mut encoder, &t.id, (x0, y0), region, 8);
        self.queue.submit([encoder.finish()]);
        let bytes = self.map(&buffer, row, region, 8);
        let px: Vec<[u32; 2]> = bytemuck::cast_slice::<u8, u32>(&bytes)
            .as_chunks::<2>()
            .0
            .to_vec();
        let at = |px_x: u32, px_y: u32| px[((px_y - y0) * region.0 + (px_x - x0)) as usize];
        let decode = |v: [u32; 2]| -> Option<Pick> {
            if v[0] == 0 {
                return None;
            }
            let index = v[1] & 0x3fff_ffff;
            Some(Pick {
                body: v[0] - 1,
                element: if v[1] >> 30 == 1 {
                    Element::Face(index)
                } else {
                    Element::Edge(index)
                },
            })
        };
        // the nearest edge pixel in the square, then what is exactly under the pointer
        let mut best: Option<(u32, Pick)> = None;
        for py in y0..=y1 {
            for pxx in x0..=x1 {
                if let Some(
                    p @ Pick {
                        element: Element::Edge(_),
                        ..
                    },
                ) = decode(at(pxx, py))
                {
                    let d = (pxx as i64 - x as i64).pow(2) + (py as i64 - y as i64).pow(2);
                    if best.is_none_or(|(bd, _)| (d as u32) < bd) {
                        best = Some((d as u32, p));
                    }
                }
            }
        }
        best.map(|(_, p)| p).or_else(|| decode(at(x, y)))
    }
}
