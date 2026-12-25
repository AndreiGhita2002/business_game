/// The device everything is drawn with, on whichever backend was found.
#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_name: String,
}

impl Gpu {
    pub fn instance() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())
    }

    /// Picks an adapter that can draw to `surface`, or any adapter when there
    /// is none. The error is a sentence that can be shown to the player.
    pub async fn request(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<(wgpu::Adapter, Gpu), String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("No usable GPU was found ({e})."))?;

        // The WebGPU defaults, which every browser that has WebGPU offers.
        // Asking for no more keeps the native and web builds on equal terms.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("game"),
                required_limits: wgpu::Limits::default(),
                // Only for measuring. The game is the same without it.
                required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("The GPU refused to start ({e})."))?;

        let adapter_name = adapter.get_info().name;
        Ok((adapter, Gpu { device, queue, adapter_name }))
    }
}
