//! The ray march in the shaders against the one in Rust.

use glam::Vec3;
use render::{Gpu, heights_source, read_back};
use sim::{CELL_SIZE, Rng, Simulation, WorldSettings};
use voxel::{HeightMap, LEVELS};
use wgpu::util::DeviceExt;

const RAYS: usize = 4096;

#[test]
fn the_shader_hits_what_the_processor_hits() {
    let instance = Gpu::instance();
    let Ok((_, gpu)) = pollster::block_on(Gpu::request(&instance, None)) else {
        eprintln!("skipped: there is no GPU here");
        return;
    };
    // The middle of a full-sized world, where numbers are large and all but
    // the island is left unwritten, as in the game
    let sim = Simulation::new(&WorldSettings::new(11));
    let corner = (sim.terrain().size().0 / 2 - 512) as f32;
    let map = HeightMap::new(sim.terrain());
    let mut rng = Rng::new(9, 9);
    let mut number = |low: f32, high: f32| low + (high - low) * (rng.next_u32() as f32 / u32::MAX as f32);
    let rays: Vec<[[f32; 4]; 2]> = (0..RAYS)
        .map(|_| {
            let o = [corner + number(-40.0, 1060.0), corner + number(-40.0, 1060.0), number(5.0, 130.0), 0.0];
            let d = Vec3::new(number(-1.0, 1.0), number(-1.0, 1.0), number(-0.6, 0.6)).normalize();
            [o, d.extend(0.0).to_array()]
        })
        .collect();

    let source = format!(
        "@group(0) @binding(0) var ground_heights: texture_2d<u32>;
         @group(0) @binding(1) var<storage, read> rays: array<array<vec4<f32>, 2>>;
         @group(0) @binding(2) var<storage, read_write> hits: array<vec4<f32>>;
         {}
         @compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
             let h = march(rays[id.x][0].xyz, rays[id.x][1].xyz, 400.0, 512);
             hits[id.x] = vec4<f32>(h.t, vec2<f32>(h.column), select(0.0, 1.0, h.on_top));
         }}",
        heights_source()
    );
    let d = &gpu.device;
    let (w, h) = map.size();
    let texture = d.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        mip_level_count: LEVELS as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (c, l) in sim.terrain().land().flat_map(|(c, _)| (0..LEVELS).map(move |l| (c, l))) {
        let size = CELL_SIZE as u32 >> l;
        let origin = wgpu::Origin3d { x: c.x as u32 * size, y: c.y as u32 * size, z: 0 };
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo { mip_level: l as u32, origin, ..texture.as_image_copy() },
            bytemuck::cast_slice(map.level(c, l).unwrap()),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 2), rows_per_image: None },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
    }
    let input = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&rays),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let make = |usage| {
        d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: RAYS as u64 * 16,
            usage,
            mapped_at_creation: false,
        })
    };
    let output = make(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let back = make(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let view = texture.create_view(&Default::default());
    let resources = [wgpu::BindingResource::TextureView(&view), input.as_entire_binding(), output.as_entire_binding()];
    let entries: Vec<_> = resources
        .into_iter()
        .enumerate()
        .map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource })
        .collect();
    let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut encoder = d.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(RAYS as u32 / 64, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &back, 0, RAYS as u64 * 16);
    gpu.queue.submit([encoder.finish()]);

    let bytes = read_back(&gpu, &back);
    let (mut hits, mut differ) = (0, 0);
    for (i, [o, d]) in rays.iter().enumerate() {
        let h: [f32; 4] = bytemuck::pod_read_unaligned(&bytes[i * 16..][..16]);
        let ours = map.cast(Vec3::from_slice(o), Vec3::from_slice(d), 400.0);
        hits += ours.is_some() as usize;
        let same = match ours {
            None => h[0] < 0.0,
            Some(a) => (a.t - h[0]).abs() < 0.05 && [a.x as f32, a.y as f32] == [h[1], h[2]],
        };
        differ += !same as usize;
    }
    assert!(hits > RAYS / 5, "{hits}");
    // Rounding may send a ray past the very corner of a column on one of them
    assert!(differ <= RAYS / 200, "{differ} of {RAYS} differ");
}
