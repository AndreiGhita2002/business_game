//! Billboards: every plant painted once from all sides, and shown as one flat
//! picture of itself wherever it is far away.

use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::models::PLANTS;
use crate::pipelines::{Pipelines, bind};
use crate::targets::DEPTH;
use crate::{Gpu, ModelId, ModelStore, Placed};

const AZIMUTHS: u32 = 8;
/// Degrees over the horizon. The game is mostly seen from above, so most are
/// steep, where a plant's picture also changes the most.
const HEIGHTS: [f32; 6] = [8.0, 27.0, 42.0, 55.0, 68.0, 84.0];
const ELEVATIONS: u32 = HEIGHTS.len() as u32;
const VIEWS: u32 = AZIMUTHS * ELEVATIONS;
/// Pixels across one picture. About two to a voxel, so that the largest needs
/// no smoothing of its edges.
const TILE: u32 = 64;
/// Down to two pixels a picture. Any smaller and neighbours would mix.
const LEVELS: u32 = 6;
pub const COLOURS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const FACINGS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// From how far away plants are billboards. There is nothing between those and
/// the whole model, as coarser voxels turn a snowy pine into a green lump.
pub const FAR: f32 = 520.0;

/// One of them, as the GPU reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FarPlant {
    /// Where the model's own corner goes
    at: [f32; 3],
    /// The model, then two bits of quarter turns, then whether it sways
    what: u32,
}

impl FarPlant {
    pub fn new(id: ModelId, placed: &Placed, quarters: u8, sways: bool) -> FarPlant {
        let what = id.index() as u32 | (quarters as u32 & 3) << 8 | (sways as u32) << 10;
        FarPlant { at: placed.position().to_array(), what }
    }
}

/// What the shaders have to know of the numbers here.
pub fn views_source() -> String {
    let heights = HEIGHTS.map(|h| format!("{:?}", h.to_radians())).join(", ");
    format!(
        "const AZIMUTHS: u32 = {AZIMUTHS}u;\nconst ELEVATIONS: u32 = {ELEVATIONS}u;\nconst PLANTS: u32 = {PLANTS}u;\n\
         const HEIGHTS = array<f32, {ELEVATIONS}>({heights});\n{}",
        include_str!("shaders/views.wgsl")
    )
}

/// The pictures, ready to be drawn with.
pub fn paint(
    gpu: &Gpu,
    pipelines: &Pipelines,
    models: &ModelStore,
    materials: &wgpu::Buffer,
    vertices: &wgpu::Buffer,
    indices: &wgpu::Buffer,
) -> wgpu::BindGroup {
    use wgpu::BindingResource::{Sampler, TextureView};
    let device = &gpu.device;
    let shapes: Vec<[f32; 4]> = models.plants().map(|(middle, radius)| middle.extend(radius).to_array()).collect();
    let shapes = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("plant shapes"),
        contents: bytemuck::cast_slice(&shapes),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let group = bind(device, &pipelines.paint, [materials.as_entire_binding(), shapes.as_entire_binding()]);
    let size = wgpu::Extent3d { width: VIEWS * TILE, height: PLANTS * TILE, depth_or_array_layers: 1 };
    let texture = |label, format, levels| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    };
    let depth = texture("paint depth", DEPTH, 1).create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    // Empty places face nowhere, which has to be in the middle of the range
    let nowhere = wgpu::Color { r: 0.5, g: 0.5, b: 0.5, a: 0.0 };
    let kinds = [
        ("plant colours", COLOURS, &pipelines.paint_colours, &pipelines.halve_colours, wgpu::Color::TRANSPARENT),
        ("plant facings", FACINGS, &pipelines.paint_facings, &pipelines.halve_facings, nowhere),
    ];
    let [colours, facings] = kinds.map(|(label, format, paint, halve, clear)| {
        let picture = texture(label, format, LEVELS);
        let level = |l| {
            picture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: l,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &level(0),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(paint);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            for plant in 0..PLANTS {
                let (first, count) = models.whole(plant as usize);
                pass.draw_indexed(0..count, first, plant * VIEWS..(plant + 1) * VIEWS);
            }
        }
        for l in 1..LEVELS {
            let larger = bind(device, &pipelines.halve, [TextureView(&level(l - 1))]);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("halve"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &level(l),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(halve);
            pass.set_bind_group(0, &larger, &[]);
            pass.draw(0..3, 0..1);
        }
        picture.create_view(&Default::default())
    });
    gpu.queue.submit([encoder.finish()]);
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    bind(
        device,
        &pipelines.far_plants,
        [shapes.as_entire_binding(), TextureView(&colours), TextureView(&facings), Sampler(&sampler)],
    )
}

/// The quarter turns a plant is placed with.
pub fn quarter_turn(quarters: u8) -> Quat {
    Quat::from_axis_angle(Vec3::Z, (quarters & 3) as f32 * std::f32::consts::FRAC_PI_2)
}
