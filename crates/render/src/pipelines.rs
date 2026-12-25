use bytemuck::Zeroable;
use voxel::Vertex;

use crate::far::{COLOURS, FACINGS, FarPlant};
use crate::models::Placed;
use crate::targets::{DEPTH, DEVELOPED, SAMPLES, SCENE};

const COMMON: &str = include_str!("shaders/common.wgsl");
const LIGHTING: &str = include_str!("shaders/lighting.wgsl");
const HEIGHTS: &str = include_str!("shaders/heights.wgsl");
const PLACING: &str = include_str!("shaders/placing.wgsl");

/// The heights shader needs to know some of the numbers on this side.
pub fn heights_source() -> String {
    format!("const HEIGHT_LEVELS: i32 = {};\nconst SEA_FLOOR: u32 = {};\n{HEIGHTS}", voxel::LEVELS, sim::SEA_FLOOR)
}

pub struct Pipelines {
    pub world: wgpu::BindGroupLayout,
    pub shadow: wgpu::BindGroupLayout,
    pub air: wgpu::BindGroupLayout,
    pub cloud: wgpu::BindGroupLayout,
    pub finish: wgpu::BindGroupLayout,
    pub paint: wgpu::BindGroupLayout,
    pub halve: wgpu::BindGroupLayout,
    pub far_plants: wgpu::BindGroupLayout,

    pub paint_colours: wgpu::RenderPipeline,
    pub paint_facings: wgpu::RenderPipeline,
    pub halve_colours: wgpu::RenderPipeline,
    pub halve_facings: wgpu::RenderPipeline,
    pub far: wgpu::RenderPipeline,
    pub cast_shadow: wgpu::RenderPipeline,
    pub ground: wgpu::RenderPipeline,
    pub models: wgpu::RenderPipeline,
    pub clouds: wgpu::RenderPipeline,
    pub draw_air: wgpu::RenderPipeline,
    pub bright: wgpu::RenderPipeline,
    pub smaller: wgpu::RenderPipeline,
    pub larger: wgpu::RenderPipeline,
    pub develop: wgpu::RenderPipeline,
    pub soften: wgpu::RenderPipeline,
}

use wgpu::{
    BindingType as B, SamplerBindingType, ShaderStages as S, TextureSampleType as T, TextureViewDimension as D,
};

fn layout(device: &wgpu::Device, label: &str, entries: &[(S, B)]) -> wgpu::BindGroupLayout {
    let entries: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, (visibility, ty))| wgpu::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: *visibility,
            ty: *ty,
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries })
}

fn buffer(ty: wgpu::BufferBindingType) -> B {
    B::Buffer { ty, has_dynamic_offset: false, min_binding_size: None }
}

fn texture(sample_type: T, view_dimension: D, multisampled: bool) -> B {
    B::Texture { sample_type, view_dimension, multisampled }
}

pub fn bind<const N: usize>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: [wgpu::BindingResource; N],
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .into_iter()
        .enumerate()
        .map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

/// What is different between two pipelines here.
struct Shape<'a> {
    label: &'a str,
    module: &'a wgpu::ShaderModule,
    vertex: &'a str,
    fragment: Option<(&'a str, wgpu::TextureFormat, Option<wgpu::BlendState>)>,
    groups: &'a [&'a wgpu::BindGroupLayout],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    depth: Option<wgpu::DepthStencilState>,
    samples: u32,
    /// How see-through a pixel is decides how many of its samples it fills
    alpha_to_coverage: bool,
}

fn pipeline(device: &wgpu::Device, s: Shape) -> wgpu::RenderPipeline {
    let groups: Vec<_> = s.groups.iter().map(|g| Some(*g)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(s.label),
        bind_group_layouts: &groups,
        immediate_size: 0,
    });
    let targets = s
        .fragment
        .map(|(_, format, blend)| [Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })]);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(s.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: s.module,
            entry_point: Some(s.vertex),
            compilation_options: Default::default(),
            buffers: s.buffers,
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: s.depth.is_some().then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: s.depth,
        multisample: wgpu::MultisampleState {
            count: s.samples,
            alpha_to_coverage_enabled: s.alpha_to_coverage,
            ..Default::default()
        },
        fragment: s.fragment.map(|(entry, _, _)| wgpu::FragmentState {
            module: s.module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: targets.as_ref().unwrap(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Pipelines {
    pub fn new(device: &wgpu::Device, output: wgpu::TextureFormat) -> Pipelines {
        let both = S::VERTEX_FRAGMENT;
        let uniform = buffer(wgpu::BufferBindingType::Uniform);
        let flat = |filterable| texture(T::Float { filterable }, D::D2, false);
        let whole = texture(T::Uint, D::D2, false);
        let filtering = B::Sampler(SamplerBindingType::Filtering);
        let depths = texture(T::Depth, D::D2, true);

        let world = layout(
            device,
            "world",
            &[
                (both, uniform),
                (S::FRAGMENT, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
                (S::FRAGMENT, whole),
                (S::FRAGMENT, whole),
                (S::FRAGMENT, texture(T::Depth, D::D2Array, false)),
                (S::FRAGMENT, B::Sampler(SamplerBindingType::Comparison)),
                (S::FRAGMENT, texture(T::Float { filterable: true }, D::D3, false)),
                (S::FRAGMENT, filtering),
            ],
        );
        let shadow = layout(device, "shadow", &[(S::VERTEX, uniform), (S::VERTEX, uniform)]);
        let air = layout(device, "air", &[(S::FRAGMENT, flat(true)), (S::FRAGMENT, depths), (S::FRAGMENT, flat(true))]);
        let cloud = layout(device, "cloud", &[(S::FRAGMENT, depths)]);
        let finish = layout(
            device,
            "finish",
            &[(S::FRAGMENT, uniform), (S::FRAGMENT, flat(true)), (S::FRAGMENT, filtering), (S::FRAGMENT, flat(true))],
        );

        let paint = layout(
            device,
            "paint",
            &[(S::FRAGMENT, buffer(wgpu::BufferBindingType::Storage { read_only: true })), (S::VERTEX, uniform)],
        );
        let halve = layout(device, "halve", &[(S::FRAGMENT, flat(true))]);
        let far_plants = layout(
            device,
            "far plants",
            &[(S::VERTEX, uniform), (S::FRAGMENT, flat(true)), (S::FRAGMENT, flat(true)), (S::FRAGMENT, filtering)],
        );

        let module = |label, parts: &[&str]| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(parts.join("\n").into()),
            })
        };
        let heights = heights_source();
        let lit = [COMMON, LIGHTING, &heights];
        let solid = module("solid", &[&lit[..], &[PLACING, include_str!("shaders/solid.wgsl")]].concat());
        let air_module = module("air", &[&lit[..], &[include_str!("shaders/air.wgsl")]].concat());
        let cloud_module = module("clouds", &[&lit[..], &[include_str!("shaders/clouds.wgsl")]].concat());
        let shadow_module = module("shadow", &[COMMON, PLACING, include_str!("shaders/shadow.wgsl")]);
        let finish_module = module("finish", &[COMMON, include_str!("shaders/finish.wgsl")]);

        let views = crate::far::views_source();
        let paint_module = module("paint", &[COMMON, &views, include_str!("shaders/paint.wgsl")]);
        let far_module = module("far", &[&lit[..], &[PLACING, &views, include_str!("shaders/far.wgsl")]].concat());

        let vertex = Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Uint16x4],
        });
        let corner = Some(wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![1 => Float32x2],
        });
        let placed = Some(wgpu::VertexBufferLayout {
            array_stride: size_of_val(&Placed::zeroed()) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32],
        });
        let far_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<FarPlant>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32],
        })];
        let paint_buffers = [vertex.clone()];
        let ground_buffers = [vertex.clone(), corner];
        let model_buffers = [vertex, placed];
        let depth = |compare, bias| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias,
            })
        };
        let nearer = depth(wgpu::CompareFunction::Greater, Default::default());

        let screen = |label, module, groups, vertex, fragment, format, blend| {
            pipeline(
                device,
                Shape {
                    label,
                    module,
                    vertex,
                    fragment: Some((fragment, format, blend)),
                    groups,
                    buffers: &[],
                    depth: None,
                    samples: 1,
                    alpha_to_coverage: false,
                },
            )
        };
        let finish_only = [&finish];
        let last = |label, fragment, format, blend| {
            screen(label, &finish_module, &finish_only[..], "finish_vertex", fragment, format, blend)
        };
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let solid_shape = |label, vertex, fragment, buffers| Shape {
            label,
            module: &solid,
            vertex,
            fragment: Some((fragment, SCENE, None)),
            groups: &[],
            buffers,
            depth: nearer.clone(),
            samples: SAMPLES,
            alpha_to_coverage: false,
        };
        let world_only = [&world];

        let paint_only = [&paint];
        let halve_only = [&halve];
        let painting = |label, fragment, format| {
            pipeline(
                device,
                Shape {
                    module: &paint_module,
                    fragment: Some((fragment, format, None)),
                    groups: &paint_only,
                    samples: 1,
                    ..solid_shape(label, "paint_vertex", fragment, &paint_buffers)
                },
            )
        };
        let halving = |label, format| {
            screen(label, &paint_module, &halve_only[..], "halve_vertex", "halve_fragment", format, None)
        };

        Pipelines {
            paint_colours: painting("paint colours", "paint_colour", COLOURS),
            paint_facings: painting("paint facings", "paint_facing", FACINGS),
            halve_colours: halving("halve colours", COLOURS),
            halve_facings: halving("halve facings", FACINGS),
            far: pipeline(
                device,
                Shape {
                    module: &far_module,
                    groups: &[&world, &far_plants],
                    alpha_to_coverage: true,
                    ..solid_shape("far", "far_vertex", "far_fragment", &far_buffers)
                },
            ),
            cast_shadow: pipeline(
                device,
                Shape {
                    label: "cast shadow",
                    module: &shadow_module,
                    vertex: "shadow_vertex",
                    fragment: None,
                    groups: &[&shadow],
                    buffers: &model_buffers,
                    depth: depth(
                        wgpu::CompareFunction::Less,
                        wgpu::DepthBiasState { constant: 1, slope_scale: 1.5, clamp: 0.0 },
                    ),
                    samples: 1,
                    alpha_to_coverage: false,
                },
            ),
            ground: pipeline(
                device,
                Shape {
                    groups: &world_only,
                    ..solid_shape("ground", "ground_vertex", "ground_fragment", &ground_buffers)
                },
            ),
            models: pipeline(
                device,
                Shape {
                    groups: &world_only,
                    ..solid_shape("models", "model_vertex", "model_fragment", &model_buffers)
                },
            ),
            clouds: screen(
                "clouds",
                &cloud_module,
                &[&world, &cloud][..],
                "cloud_vertex",
                "cloud_fragment",
                SCENE,
                None,
            ),
            draw_air: screen("air", &air_module, &[&world, &air][..], "air_vertex", "air_fragment", SCENE, None),
            bright: last("bright", "bright_fragment", SCENE, None),
            smaller: last("smaller", "smaller_fragment", SCENE, None),
            larger: last("larger", "larger_fragment", SCENE, Some(wgpu::BlendState { color: add, alpha: add })),
            develop: last("develop", "develop_fragment", DEVELOPED, None),
            soften: last("soften", "soften_fragment", output, None),
            world,
            shadow,
            air,
            cloud,
            finish,
            paint,
            halve,
            far_plants,
        }
    }
}
