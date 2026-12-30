#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! What the viewport tests share: a software Vulkan device, the models, and the CPU renderer
//! pictures they are compared with.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::json;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_render::{Camera, Options, Scene, render};
use sf_viewport::{Body, Gpu, OrbitCamera, Prefer, Viewport};

pub const WHITE: [u8; 3] = [255, 255, 255];

pub const PALETTE: [[u8; 3]; 6] = [
    [200, 120, 60],
    [60, 140, 200],
    [90, 170, 90],
    [190, 80, 120],
    [150, 150, 60],
    [120, 90, 190],
];

/// The CPU's Vulkan. A machine without it fails these tests: they are not skipped.
pub fn software() -> Gpu {
    Gpu::request(Prefer::Software).expect(
        "no software Vulkan device (lavapipe): install vulkan-swrast; the viewport tests need it",
    )
}

pub fn viewport(gpu: &Gpu) -> Viewport {
    Viewport::new(gpu.device.clone(), gpu.queue.clone(), wgpu_format())
}

pub fn wgpu_format() -> wgpu::TextureFormat {
    wgpu::TextureFormat::Rgba8Unorm
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

/// The 48 components of the excavator, standing where the assembly puts them.
pub fn excavator() -> &'static Vec<Body> {
    static CELL: OnceLock<Vec<Body>> = OnceLock::new();
    CELL.get_or_init(|| {
        sf_kernel::init();
        let dir =
            std::env::temp_dir().join(format!("sf-viewport-excavator-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        copy_dir(
            &root().join("oracle/examples/excavator"),
            &dir.join("excavator"),
        );
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        let opened = r.call(
            &mut s,
            "document.open",
            json!({"path": "excavator/Excavator.adat"}),
        );
        assert_eq!(opened.0["ok"], json!(true), "{}", opened.0);
        let placed = sf_assembly::commands::placed_bodies(&mut s, None).expect("placed bodies");
        assert_eq!(placed.len(), 48);
        let bodies = placed
            .iter()
            .enumerate()
            .map(|(i, (name, shape))| {
                Body::from_shape(i as u32, name, PALETTE[i % PALETTE.len()], 1, shape).unwrap()
            })
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        bodies
    })
}

pub fn bucket() -> Body {
    excavator()
        .iter()
        .find(|b| b.name.starts_with("Bucket") && !b.name.starts_with("Bucket "))
        .unwrap_or_else(|| {
            panic!(
                "no bucket among {:?}",
                excavator().iter().map(|b| &b.name).collect::<Vec<_>>()
            )
        })
        .clone()
}

/// A few simple solids, one body each.
pub fn solids() -> Vec<(&'static str, Vec<Body>)> {
    sf_kernel::init();
    let make = |name: &str, shape: sf_kernel::Shape| {
        vec![Body::from_shape(0, name, PALETTE[0], 1, &shape).unwrap()]
    };
    vec![
        (
            "box",
            make(
                "box",
                sf_kernel::box_shape(30.0, 20.0, 10.0, [0.0; 3], false).unwrap(),
            ),
        ),
        (
            "cylinder",
            make(
                "cylinder",
                sf_kernel::cylinder(8.0, 25.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap(),
            ),
        ),
        (
            "sphere",
            make("sphere", sf_kernel::sphere(12.0, [0.0; 3]).unwrap()),
        ),
    ]
}

pub fn scene_of(bodies: &[Body], edges: bool) -> Scene {
    let mut scene = Scene::default();
    for b in bodies {
        b.add_to_scene(&mut scene, edges);
    }
    scene
}

pub fn cpu_options(size: (u32, u32)) -> Options {
    Options {
        width: size.0,
        height: size.1,
        background: WHITE,
        gradient: false,
        background_bottom: None,
        supersample: 2,
        label_scale: 1,
    }
}

/// A camera that sees all the bodies from the given direction.
pub fn camera_for(
    bodies: &[Body],
    view: sf_render::StandardView,
    perspective: bool,
    size: (u32, u32),
) -> (OrbitCamera, Camera) {
    let bounds = sf_viewport::bounds_of(bodies).expect("something to see");
    let mut orbit = OrbitCamera {
        perspective,
        ..OrbitCamera::default()
    };
    orbit.look_from(view);
    orbit.fit(bounds, f64::from(size.0) / f64::from(size.1), 1.1);
    let cam = orbit.camera_for(Some(bounds));
    (orbit, cam)
}

/// The CPU renderer's picture as RGB bytes.
pub fn cpu_picture(bodies: &[Body], cam: &Camera, size: (u32, u32)) -> Vec<[u8; 3]> {
    let image = render(&scene_of(bodies, false), cam, &cpu_options(size)).unwrap();
    image.rgb.as_chunks::<3>().0.to_vec()
}

/// The GPU's picture as RGB.
pub fn gpu_picture(vp: &mut Viewport, cam: &Camera, size: (u32, u32)) -> Vec<[u8; 3]> {
    let rgba = vp.render_rgba(size, cam, WHITE);
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// Write a picture as PNG when `SF_DUMP` names a folder: for looking at a failure.
pub fn dump(name: &str, pic: &[[u8; 3]], size: (u32, u32)) {
    let Ok(dir) = std::env::var("SF_DUMP") else {
        return;
    };
    let file = std::fs::File::create(Path::new(&dir).join(format!("{name}.png"))).unwrap();
    let mut enc = png::Encoder::new(file, size.0, size.1);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let flat: Vec<u8> = pic.iter().flatten().copied().collect();
    enc.write_header().unwrap().write_image_data(&flat).unwrap();
}

// ------------------------------------------------------------ a reference for picking

use sf_render::Projection;

pub struct Projector {
    cam: Camera,
    r: [f64; 3],
    u: [f64; 3],
    f: [f64; 3],
    size: (f64, f64),
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Projector {
    pub fn new(cam: &Camera, size: (u32, u32)) -> Projector {
        let (r, u, f) = cam.basis();
        Projector {
            cam: *cam,
            r,
            u,
            f,
            size: (f64::from(size.0), f64::from(size.1)),
        }
    }

    /// Pixel position (x right, y down) and depth along the view direction.
    pub fn project(&self, p: [f64; 3]) -> Option<(f64, f64, f64)> {
        let rel = [0, 1, 2].map(|i| p[i] - self.cam.eye[i]);
        let (x, y, z) = (dot(rel, self.r), dot(rel, self.u), dot(rel, self.f));
        let aspect = self.size.0 / self.size.1;
        match self.cam.projection {
            Projection::Orthographic => {
                let h = self.cam.ortho_height;
                Some((
                    (x / (h * aspect) + 0.5) * self.size.0,
                    (0.5 - y / h) * self.size.1,
                    z,
                ))
            }
            Projection::Perspective { fov_deg } => {
                if z <= self.cam.near * 0.5 {
                    return None;
                }
                let t = (fov_deg.to_radians() / 2.0).tan();
                Some((
                    (x / (2.0 * z * t * aspect) + 0.5) * self.size.0,
                    (0.5 - y / (2.0 * z * t)) * self.size.1,
                    z,
                ))
            }
        }
    }
}

/// Who is at each pixel centre, found by a plain CPU z-buffer with no GPU in it: body number
/// and face number of the nearest triangle, and its depth.
pub struct IdImage {
    pub size: (u32, u32),
    pub who: Vec<Option<(u32, u32)>>,
    pub depth: Vec<f64>,
}

pub fn reference_ids(bodies: &[Body], cam: &Camera, size: (u32, u32)) -> IdImage {
    let proj = Projector::new(cam, size);
    let perspective = matches!(cam.projection, Projection::Perspective { .. });
    let n = (size.0 * size.1) as usize;
    let mut who = vec![None; n];
    let mut depth = vec![f64::INFINITY; n];
    for b in bodies {
        for (face_no, face) in b.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            for t in face.indices.as_chunks::<3>().0 {
                let at = |i: u32| {
                    let k = i as usize * 3;
                    proj.project([
                        face.positions[k],
                        face.positions[k + 1],
                        face.positions[k + 2],
                    ])
                };
                let (Some(a), Some(bb), Some(c)) = (at(t[0]), at(t[1]), at(t[2])) else {
                    continue;
                };
                let area = (bb.0 - a.0) * (c.1 - a.1) - (bb.1 - a.1) * (c.0 - a.0);
                if area.abs() < 1e-12 {
                    continue;
                }
                let x0 = a.0.min(bb.0).min(c.0).floor().max(0.0) as i64;
                let x1 = a.0.max(bb.0).max(c.0).ceil().min(f64::from(size.0) - 1.0) as i64;
                let y0 = a.1.min(bb.1).min(c.1).floor().max(0.0) as i64;
                let y1 = a.1.max(bb.1).max(c.1).ceil().min(f64::from(size.1) - 1.0) as i64;
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                        let l0 = ((bb.0 - px) * (c.1 - py) - (bb.1 - py) * (c.0 - px)) / area;
                        let l1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
                        let l2 = 1.0 - l0 - l1;
                        if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                            continue;
                        }
                        let z = if perspective {
                            let s = l0 / a.2 + l1 / bb.2 + l2 / c.2;
                            1.0 / s
                        } else {
                            l0 * a.2 + l1 * bb.2 + l2 * c.2
                        };
                        let i = (y as u32 * size.0 + x as u32) as usize;
                        if z < depth[i] {
                            depth[i] = z;
                            who[i] = Some((b.id, face_no as u32));
                        }
                    }
                }
            }
        }
    }
    IdImage { size, who, depth }
}

/// A repeatable run of numbers.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
