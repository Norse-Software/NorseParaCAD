#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Times the viewport on the excavator on every Vulkan adapter: how long the kernel takes to
//! mesh it, how long the upload takes, how long a frame takes to draw (with 4x multisampling
//! and edges), and how long picking takes. `cargo run --release -p sf-viewport --example
//! bench [-- --json] [--size 1920x1080]`.

use std::path::Path;
use std::time::Instant;

use serde_json::json;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_viewport::{Body, Gpu, OrbitCamera, Viewport, adapters};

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

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let as_json = args.iter().any(|a| a == "--json");
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.split_once('x'))
        .map_or((1920, 1080), |(w, h)| {
            (w.parse().unwrap(), h.parse().unwrap())
        });

    sf_kernel::init();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("sf-viewport-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(
        &root.join("oracle/examples/excavator"),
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
    let placed = sf_assembly::commands::placed_bodies(&mut s, None).unwrap();

    let t = Instant::now();
    let bodies: Vec<Body> = placed
        .iter()
        .enumerate()
        .map(|(i, (n, shape))| Body::from_shape(i as u32, n, [200, 120, 60], 1, shape).unwrap())
        .collect();
    let mesh_ms = ms(t);
    let triangles: usize = bodies.iter().map(Body::triangle_count).sum();
    let edges: usize = bodies.iter().map(|b| b.edges.len()).sum();
    let _ = std::fs::remove_dir_all(&dir);

    let mut rows = Vec::new();
    for adapter in adapters() {
        let Some(gpu) = Gpu::from_adapter(&adapter) else {
            continue;
        };
        let mut vp = Viewport::new(
            gpu.device.clone(),
            gpu.queue.clone(),
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let t = Instant::now();
        vp.sync(&bodies);
        vp.wait_idle();
        let upload_ms = ms(t);

        let bounds = sf_viewport::bounds_of(&bodies);
        let mut orbit = OrbitCamera::default();
        orbit.fit(bounds.unwrap(), f64::from(size.0) / f64::from(size.1), 1.1);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let frame = |vp: &mut Viewport, orbit: &mut OrbitCamera| {
            orbit.orbit(3.0, 0.0, 0.01);
            let cam = orbit.camera_for(bounds);
            let mut enc = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            vp.draw(&mut enc, &view, size, &cam, [238, 240, 244]);
            gpu.queue.submit([enc.finish()]);
        };
        for _ in 0..5 {
            frame(&mut vp, &mut orbit);
        }
        vp.wait_idle();
        // one frame at a time, waiting for each: the time a frame takes
        let mut each = Vec::new();
        for _ in 0..60 {
            let t = Instant::now();
            frame(&mut vp, &mut orbit);
            vp.wait_idle();
            each.push(ms(t));
        }
        // many frames queued, waiting once: what the card can do
        let t = Instant::now();
        for _ in 0..120 {
            frame(&mut vp, &mut orbit);
        }
        vp.wait_idle();
        let queued_ms = ms(t) / 120.0;

        let mut picks = Vec::new();
        for i in 0..30 {
            let cam = orbit.camera_for(bounds);
            let t = Instant::now();
            let _ = vp.pick(size, &cam, size.0 / 2 + i, size.1 / 2, 3);
            picks.push(ms(t));
        }
        let info = adapter.get_info();
        let frame_ms = median(&mut each);
        rows.push(json!({
            "adapter": info.name, "type": format!("{:?}", info.device_type), "driver": info.driver,
            "size": [size.0, size.1], "upload_ms": upload_ms,
            "frame_ms_median": frame_ms, "fps_one_at_a_time": 1000.0 / frame_ms,
            "frame_ms_queued": queued_ms, "fps_queued": 1000.0 / queued_ms,
            "pick_ms_median": median(&mut picks),
        }));
    }
    let report = json!({"bodies": bodies.len(), "triangles": triangles, "edges": edges, "mesh_ms": mesh_ms, "adapters": rows});
    if as_json {
        println!("{report}");
    } else {
        println!(
            "excavator: {} bodies, {triangles} triangles, {edges} edges; kernel meshing {mesh_ms:.0} ms",
            bodies.len()
        );
        for row in report["adapters"].as_array().unwrap() {
            println!("{}", serde_json::to_string_pretty(row).unwrap());
        }
    }
}
