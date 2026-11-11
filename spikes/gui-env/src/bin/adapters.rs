//! Which Vulkan adapters wgpu finds, and whether each can draw and be read back.
//! `adapters` lists them; `adapters --json` writes one line of JSON for tools/gui-env.sh.

fn main() {
    let json = std::env::args().any(|a| a == "--json");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    let mut rows = Vec::new();
    for adapter in adapters {
        let info = adapter.get_info();
        let drew = draw_and_read_back(&adapter);
        rows.push((info.name.clone(), format!("{:?}", info.device_type), info.driver.clone(), drew));
    }
    if json {
        let items: Vec<String> = rows
            .iter()
            .map(|(n, t, d, ok)| format!("{{\"name\":{n:?},\"type\":{t:?},\"driver\":{d:?},\"draws\":{ok}}}"))
            .collect();
        println!("[{}]", items.join(","));
    } else {
        for (n, t, d, ok) in &rows {
            println!("{n}  [{t}]  driver {d}  draws and reads back: {ok}");
        }
        if rows.is_empty() {
            println!("no Vulkan adapter found");
        }
    }
}

/// Clear a small texture to a colour on this adapter and read it back.
fn draw_and_read_back(adapter: &wgpu::Adapter) -> bool {
    let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) else {
        return false;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 64 * 4 * 64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: 1.0, g: 0.5, b: 0.0, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64 * 4), rows_per_image: Some(64) },
        },
        wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let Ok(data) = slice.get_mapped_range() else {
        return false;
    };
    data[0] == 255 && (data[1] as i32 - 128).abs() <= 1 && data[2] == 0
}
