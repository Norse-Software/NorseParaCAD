//! A window that does nothing but be a window: it is made, it is drawn in (a colour, through
//! wgpu on Vulkan), and every event it gets is written to standard output as a line of JSON, so
//! a script can send keys and mouse and see what arrived. Which platform the window is on
//! (Wayland or X) and the scale it was given are the first lines.
//!
//!     window [--seconds N] [--size WxH]

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::Key;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

struct App {
    until: Instant,
    size: (u32, u32),
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
}

fn say(kind: &str, extra: &str) {
    println!("{{\"event\":\"{kind}\"{}{extra}}}", if extra.is_empty() { "" } else { "," });
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("gui-env")
            .with_inner_size(PhysicalSize::new(self.size.0, self.size.1));
        let window = Arc::new(event_loop.create_window(attrs).expect("a window"));
        let platform = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Wayland(_)) => "wayland",
            Ok(RawWindowHandle::Xlib(_)) | Ok(RawWindowHandle::Xcb(_)) => "x11",
            _ => "other",
        };
        let size = window.inner_size();
        say(
            "created",
            &format!("\"platform\":\"{platform}\",\"scale\":{},\"width\":{},\"height\":{}", window.scale_factor(), size.width, size.height),
        );
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(window.clone()).expect("a surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("an adapter");
        say("adapter", &format!("\"name\":{:?}", adapter.get_info().name));
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("a configuration");
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);
        self.gpu = Some(Gpu { surface, device, queue, config });
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                say("close", "");
                event_loop.exit();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => say("scale", &format!("\"scale\":{scale_factor}")),
            WindowEvent::Resized(size) => {
                say("resized", &format!("\"width\":{},\"height\":{}", size.width, size.height));
                if let Some(g) = &mut self.gpu {
                    g.config.width = size.width.max(1);
                    g.config.height = size.height.max(1);
                    g.surface.configure(&g.device, &g.config);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let text = match &event.logical_key {
                    Key::Character(c) => c.to_string(),
                    other => format!("{other:?}"),
                };
                let state = if event.state == ElementState::Pressed { "down" } else { "up" };
                say("key", &format!("\"state\":\"{state}\",\"key\":{text:?}"));
            }
            WindowEvent::Ime(ime) => say("ime", &format!("\"ime\":{:?}", format!("{ime:?}"))),
            WindowEvent::CursorEntered { .. } => say("pointer_enter", ""),
            WindowEvent::CursorMoved { position, .. } => say("pointer", &format!("\"x\":{:.1},\"y\":{:.1}", position.x, position.y)),
            WindowEvent::MouseInput { state, button, .. } => say("button", &format!("\"state\":\"{state:?}\",\"button\":\"{button:?}\"")),
            WindowEvent::MouseWheel { delta, .. } => say("wheel", &format!("\"delta\":{:?}", format!("{delta:?}"))),
            WindowEvent::RedrawRequested => {
                if let Some(g) = &self.gpu {
                    if let wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) = g.surface.get_current_texture() {
                        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let mut encoder = g.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                        {
                            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: None,
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &view,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.8, g: 0.2, b: 0.1, a: 1.0 }),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            });
                        }
                        g.queue.submit([encoder.finish()]);
                        g.queue.present(frame);
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if Instant::now() >= self.until {
            say("done", "");
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100)));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seconds = args.iter().position(|a| a == "--seconds").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(10u64);
    let size = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((640, 480));
    let event_loop = EventLoop::new().expect("an event loop");
    let mut app = App { until: Instant::now() + Duration::from_secs(seconds), size, window: None, gpu: None };
    event_loop.run_app(&mut app).expect("the loop");
}
