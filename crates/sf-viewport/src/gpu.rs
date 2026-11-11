//! Finding a Vulkan device without a window, for pictures made offscreen and for tests.

/// Which kind of adapter to ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// A graphics card, if there is one.
    Hardware,
    /// The CPU's Vulkan (lavapipe): slow, but there on every machine that has the driver.
    Software,
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub info: wgpu::AdapterInfo,
}

pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

/// Every Vulkan adapter, with what kind it is.
pub fn adapters() -> Vec<wgpu::Adapter> {
    pollster::block_on(instance().enumerate_adapters(wgpu::Backends::VULKAN))
}

impl Gpu {
    /// A device of the kind asked for, or `None` if there is none.
    pub fn request(prefer: Prefer) -> Option<Gpu> {
        let wanted = |t: wgpu::DeviceType| match prefer {
            Prefer::Software => t == wgpu::DeviceType::Cpu,
            Prefer::Hardware => matches!(
                t,
                wgpu::DeviceType::DiscreteGpu
                    | wgpu::DeviceType::IntegratedGpu
                    | wgpu::DeviceType::VirtualGpu
            ),
        };
        let adapter = adapters()
            .into_iter()
            .find(|a| wanted(a.get_info().device_type))?;
        Gpu::from_adapter(&adapter)
    }

    pub fn from_adapter(adapter: &wgpu::Adapter) -> Option<Gpu> {
        let info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        Some(Gpu {
            device,
            queue,
            info,
        })
    }
}
