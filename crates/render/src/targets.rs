//! The pictures a frame is made in, which all change with the window's size.

pub const SCENE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const DEVELOPED: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const SAMPLES: u32 = 4;
const BLOOMS: usize = 5;

pub struct Targets {
    pub size: [u32; 2],
    pub scene_samples: wgpu::TextureView,
    pub scene: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    pub clouds: wgpu::TextureView,
    pub air: wgpu::TextureView,
    pub bloom: Vec<wgpu::TextureView>,
    pub developed: wgpu::TextureView,
}

impl Targets {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Targets {
        let make = |label, size: [u32; 2], format, samples| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let smaller = |by: u32| size.map(|v| v.div_ceil(by));
        Targets {
            size,
            scene_samples: make("scene samples", size, SCENE, SAMPLES),
            scene: make("scene", size, SCENE, 1),
            depth: make("depth", size, DEPTH, SAMPLES),
            clouds: make("clouds", smaller(2), SCENE, 1),
            air: make("air", size, SCENE, 1),
            bloom: (1..=BLOOMS).map(|i| make("bloom", smaller(1 << i), SCENE, 1)).collect(),
            developed: make("developed", size, DEVELOPED, 1),
        }
    }
}
