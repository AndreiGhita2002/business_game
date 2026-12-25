use std::collections::BTreeMap;

use content::Materials;
use glam::{Vec2, Vec3, Vec4};
use sim::{CELL_SIZE, CellPos, SEA_FLOOR, Terrain};
use wgpu::util::DeviceExt;

use crate::far;
use crate::globals::{CASCADES, Globals, MAX_HIGHLIGHTED, SHADOW_SIZE, cascades, daylight, sun_direction};
use crate::ground::Ground;
use crate::models::MOST_QUADS;
use crate::pipelines::{Pipelines, bind};
use crate::targets::{DEPTH, Targets};
use crate::timing::Timing;
use crate::{Camera, Frustum, Gpu, Look, ModelId, ModelStore, Placed};

/// Parts of the world with a colour over them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlight {
    /// Each one's corner and size, in voxels
    pub areas: Vec<(Vec2, Vec2)>,
    pub colour: [f32; 3],
}

impl Highlight {
    pub fn cells(cells: impl IntoIterator<Item = CellPos>, colour: [f32; 3]) -> Highlight {
        let size = CELL_SIZE as f32;
        let area = |c: CellPos| (Vec2::new(c.x as f32, c.y as f32) * size, Vec2::splat(size));
        Highlight { areas: cells.into_iter().map(area).collect(), colour }
    }
}

/// A place with nothing in it but the frame's models and a floor of squares,
/// one a voxel, at height 0. For building models in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Studio {
    /// The colour behind everything, in linear light
    pub backdrop: [f32; 3],
}

/// Everything that is different about one picture.
pub struct Frame<'a> {
    pub camera: Camera,
    pub look: Look,
    /// Seconds, for everything that moves by itself
    pub time: f32,
    /// Voxels a second
    pub wind: Vec2,
    /// How far the clouds have been blown
    pub drift: Vec2,
    pub water_level: u16,
    pub models: &'a [(ModelId, Placed)],
    pub highlight: Option<&'a Highlight>,
    pub grid: bool,
    /// How long may be spent on new ground meshes, in seconds
    pub mesh_budget: f32,
    /// Leave the world out
    pub studio: Option<Studio>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub ground_pieces: u32,
    pub ground_quads: u32,
    pub models: u32,
    pub model_quads: u32,
    /// Plants far away, a quad each
    pub billboards: u32,
    pub shadow_quads: u32,
    /// Ground meshes still to be made
    pub waiting: usize,
}

/// A buffer that is written whole every frame, and grows when it has to.
struct Growing {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
}

impl Growing {
    fn new(gpu: &Gpu, usage: wgpu::BufferUsages, size: u64) -> Growing {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer =
            gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        Growing { buffer, usage }
    }

    fn write(&mut self, gpu: &Gpu, bytes: &[u8]) {
        if bytes.len() as u64 > self.buffer.size() {
            *self = Growing::new(gpu, self.usage, (bytes.len() as u64).next_power_of_two());
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytes);
    }
}

/// A run of one model in the instance buffer.
struct Batch {
    first_vertex: i32,
    indices: u32,
    instances: std::ops::Range<u32>,
}

pub struct Renderer {
    pipelines: Pipelines,
    pub models: ModelStore,
    ground: Ground,
    /// For the world and for the studio, so that both can be drawn in one frame
    views: [View; 2],
    globals: wgpu::Buffer,
    materials: wgpu::Buffer,
    indices: wgpu::Buffer,
    model_vertices: wgpu::Buffer,
    /// Every plant's pictures, for where it is far away
    billboards: wgpu::BindGroup,
    placed: Growing,
    corners: Growing,
    shadow_layers: [wgpu::TextureView; CASCADES],
    shadow_maps: wgpu::TextureView,
    shadow_groups: Vec<wgpu::BindGroup>,
    noise: wgpu::TextureView,
    smooth: wgpu::Sampler,
    repeating: wgpu::Sampler,
    comparing: wgpu::Sampler,
    timing: Option<Timing>,
    pub stats: Stats,
}

/// The pictures that an image of one size is made in.
struct View {
    targets: Targets,
    groups: Option<Groups>,
}

/// Made again whenever something they name is.
struct Groups {
    world: wgpu::BindGroup,
    cloud: wgpu::BindGroup,
    air: wgpu::BindGroup,
    bright: wgpu::BindGroup,
    /// One picture of the bloom each
    bloom: Vec<wgpu::BindGroup>,
    develop: wgpu::BindGroup,
    soften: wgpu::BindGroup,
}

fn material_bytes(materials: &Materials) -> Vec<[f32; 8]> {
    let mut all = vec![[0.0; 8]; 256];
    for (id, m) in materials.iter() {
        let [r, g, b] = m.colour;
        all[id.0 as usize] = [r, g, b, m.vary, m.roughness, m.reflectance, m.metal as u8 as f32, m.glow];
    }
    // What the ground texture says where nothing was written to it
    all[0] = all[sim::Material::SeaBed as usize + 1];
    all
}

impl Renderer {
    pub fn new(gpu: &Gpu, output: wgpu::TextureFormat, materials: &Materials, terrain: &Terrain) -> Renderer {
        let device = &gpu.device;
        let pipelines = Pipelines::new(device, output);
        let models = ModelStore::new(materials);
        let init = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
        };
        let quads: Vec<u32> = (0..MOST_QUADS as u32).flat_map(|q| [0, 1, 2, 2, 1, 3].map(|i| q * 4 + i)).collect();
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadows = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow maps"),
            size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: CASCADES as u32 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_layers = std::array::from_fn(|i| {
            shadows.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: i as u32,
                array_layer_count: Some(1),
                ..Default::default()
            })
        });
        let shadow_groups = (0..CASCADES as u32)
            .map(|i| {
                let which = init("cascade", bytemuck::cast_slice(&[i, 0, 0, 0]), wgpu::BufferUsages::UNIFORM);
                bind(device, &pipelines.shadow, [globals.as_entire_binding(), which.as_entire_binding()])
            })
            .collect();
        const NOISE: u32 = 64;
        let noise = device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("noise"),
                size: wgpu::Extent3d { width: NOISE, height: NOISE, depth_or_array_layers: NOISE },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &crate::noise::volume(NOISE as usize),
        );
        let sampler = |address, compare| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare,
                ..Default::default()
            })
        };
        let clamp = wgpu::AddressMode::ClampToEdge;
        let storage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let materials = init("materials", bytemuck::cast_slice(&material_bytes(materials)), storage);
        let indices = init("indices", bytemuck::cast_slice(&quads), wgpu::BufferUsages::INDEX);
        let model_vertices = init("models", bytemuck::cast_slice(models.vertices()), wgpu::BufferUsages::VERTEX);
        let mut renderer = Renderer {
            billboards: far::paint(gpu, &pipelines, &models, &materials, &model_vertices, &indices),
            ground: Ground::new(gpu, terrain),
            views: std::array::from_fn(|_| View { targets: Targets::new(device, [1, 1]), groups: None }),
            materials,
            indices,
            model_vertices,
            placed: Growing::new(gpu, wgpu::BufferUsages::VERTEX, 1 << 16),
            corners: Growing::new(gpu, wgpu::BufferUsages::VERTEX, 1 << 12),
            shadow_layers,
            shadow_maps: shadows.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            shadow_groups,
            noise: noise.create_view(&Default::default()),
            smooth: sampler(clamp, None),
            repeating: sampler(wgpu::AddressMode::Repeat, None),
            comparing: sampler(clamp, Some(wgpu::CompareFunction::LessEqual)),
            timing: Timing::new(gpu),
            stats: Stats::default(),
            pipelines,
            models,
            globals,
        };
        renderer.plant_all(gpu, terrain);
        renderer
    }

    fn plant_all(&mut self, gpu: &Gpu, terrain: &Terrain) {
        let cells: Vec<CellPos> = terrain.land().map(|(c, _)| c).collect();
        self.ground.plant(gpu, terrain, &cells, &self.models);
    }

    /// Another world altogether.
    pub fn set_terrain(&mut self, gpu: &Gpu, terrain: &Terrain) {
        self.ground = Ground::new(gpu, terrain);
        self.views.iter_mut().for_each(|v| v.groups = None);
        self.plant_all(gpu, terrain);
    }

    /// The same world, in which these cells have changed.
    pub fn update_cells(&mut self, gpu: &Gpu, terrain: &Terrain, cells: &[CellPos]) {
        self.ground.update(gpu, terrain, cells);
        self.ground.plant(gpu, terrain, cells, &self.models);
    }

    /// The materials file, read again.
    pub fn set_materials(&mut self, gpu: &Gpu, materials: &Materials) {
        gpu.queue.write_buffer(&self.materials, 0, bytemuck::cast_slice(&material_bytes(materials)));
        let (vertices, indices) = (&self.model_vertices, &self.indices);
        self.billboards = far::paint(gpu, &self.pipelines, &self.models, &self.materials, vertices, indices);
    }

    /// Adds a figure, or puts it in place of the one that had its name.
    pub fn set_figure(&mut self, gpu: &Gpu, name: &str, figure: voxel::Figure, materials: &Materials) {
        self.models.insert(name, figure, materials);
        self.send_models(gpu);
    }

    pub fn remove_figure(&mut self, gpu: &Gpu, name: &str) {
        self.models.remove(name);
        self.send_models(gpu);
    }

    /// Every figure at once, in place of all there were.
    pub fn set_library(&mut self, gpu: &Gpu, library: voxel::Library, materials: &Materials) {
        self.models.set_library(library, materials);
        self.send_models(gpu);
    }

    fn send_models(&mut self, gpu: &Gpu) {
        self.model_vertices = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("models"),
            contents: bytemuck::cast_slice(self.models.vertices()),
            usage: wgpu::BufferUsages::VERTEX,
        });
    }

    /// The heights the picture was drawn from, for finding what is under the
    /// mouse.
    pub fn heights(&self) -> &voxel::HeightMap {
        &self.ground.heights
    }

    fn make_groups(&self, gpu: &Gpu, t: &Targets) -> Groups {
        use wgpu::BindingResource::{Sampler, TextureView};
        let (p, device) = (&self.pipelines, &gpu.device);
        let heights = self.ground.height_texture.create_view(&Default::default());
        let ground = self.ground.material_texture.create_view(&Default::default());
        // The bloom is only for the last step, but the layout has a place for it
        let finish = |picture, bloom| {
            let globals = self.globals.as_entire_binding();
            bind(device, &p.finish, [globals, TextureView(picture), Sampler(&self.smooth), TextureView(bloom)])
        };
        let other = &t.scene;
        Groups {
            world: bind(
                device,
                &p.world,
                [
                    self.globals.as_entire_binding(),
                    self.materials.as_entire_binding(),
                    TextureView(&heights),
                    TextureView(&ground),
                    TextureView(&self.shadow_maps),
                    Sampler(&self.comparing),
                    TextureView(&self.noise),
                    Sampler(&self.repeating),
                ],
            ),
            cloud: bind(device, &p.cloud, [TextureView(&t.depth)]),
            air: bind(device, &p.air, [TextureView(&t.scene), TextureView(&t.depth), TextureView(&t.clouds)]),
            bright: finish(&t.air, other),
            bloom: t.bloom.iter().map(|b| finish(b, other)).collect(),
            develop: finish(&t.air, &t.bloom[0]),
            soften: finish(&t.developed, other),
        }
    }

    /// Draws the world into `output`, which is `size` pixels. `terrain` is the
    /// one it was last given.
    pub fn draw(&mut self, gpu: &Gpu, terrain: &Terrain, output: &wgpu::TextureView, size: [u32; 2], frame: &Frame) {
        let look = &frame.look;
        let inner = size.map(|v| ((v as f32 * look.resolution.clamp(0.25, 1.0)) as u32).max(8));
        let studio = frame.studio.is_some();
        let which = studio as usize;
        if self.views[which].targets.size != inner {
            self.views[which] = View { targets: Targets::new(&gpu.device, inner), groups: None };
        }
        if self.views[which].groups.is_none() {
            self.views[which].groups = Some(self.make_groups(gpu, &self.views[which].targets));
        }

        let camera = &frame.camera;
        let matrix = camera.matrix(size[0] as f32 / size[1] as f32);
        let frustum = Frustum::new(matrix);
        let sun = sun_direction(look);
        let water = if studio { 0.0 } else { frame.water_level as f32 };
        let cascades = cascades(camera, sun, water);
        self.stats = Stats {
            waiting: match studio {
                true => 0,
                false => self.ground.mesh(gpu, terrain, camera.position, Some(&frustum), frame.mesh_budget),
            },
            ..Stats::default()
        };
        gpu.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals(frame, matrix, cascades, terrain, inner)));

        // Everything placed goes in one buffer: first what the camera sees,
        // then what each cascade does
        let mut placed: Vec<Placed> = Vec::new();
        let mut batches = Vec::with_capacity(1 + CASCADES);
        batches.push(self.gather(&frustum, camera.position, far::FAR, true, frame, &mut placed));
        for c in cascades {
            // The furthest trees' shadows are smaller than a texel
            batches.push(self.gather(&Frustum::new(c), camera.position, 1800.0, false, frame, &mut placed));
        }
        self.placed.write(gpu, bytemuck::cast_slice(&placed));
        self.stats.models = batches[0].iter().map(|b| b.instances.len() as u32).sum();
        let quads = |b: &[Batch]| b.iter().map(|b| b.indices / 6 * b.instances.len() as u32).sum::<u32>();
        self.stats.model_quads = quads(&batches[0]);
        self.stats.shadow_quads = batches[1..].iter().map(|b| quads(b)).sum();

        let far_plants: Vec<_> = self.ground.far_plants(&frustum, camera.position).take_while(|_| !studio).collect();
        self.stats.billboards = far_plants.iter().map(|f| f.1).sum();
        let seen: Vec<_> = self.ground.seen(&frustum).take_while(|_| !studio).collect();
        self.stats.ground_pieces = seen.len() as u32;
        self.stats.ground_quads = seen.iter().map(|s| s.2 / 6).sum();
        let corners: Vec<[f32; 2]> = seen.iter().map(|s| s.0).collect();
        self.corners.write(gpu, bytemuck::cast_slice(&corners));

        let view = &self.views[which];
        let (p, t, groups) = (&self.pipelines, &view.targets, view.groups.as_ref().unwrap());
        // About what the haze is, as the edges of things blend into it
        let behind = frame.studio.map_or(daylight(look.sun_elevation).2, |s| Vec3::from(s.backdrop));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let draw_models = |pass: &mut wgpu::RenderPass, batches: &[Batch]| {
            pass.set_vertex_buffer(0, self.model_vertices.slice(..));
            pass.set_vertex_buffer(1, self.placed.buffer.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for b in batches {
                pass.draw_indexed(0..b.indices, b.first_vertex, b.instances.clone());
            }
        };

        let mut watch = self.timing.as_mut().map(|t| t.frame());
        let mut timed = |name| watch.as_mut().and_then(|w| w.pass(name));
        for (i, layer) in self.shadow_layers.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows"),
                depth_stencil_attachment: Some(depth_attachment(layer, 1.0)),
                timestamp_writes: timed("shadows"),
                ..Default::default()
            });
            pass.set_pipeline(&p.cast_shadow);
            pass.set_bind_group(0, &self.shadow_groups[i], &[]);
            draw_models(&mut pass, &batches[i + 1]);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("solid"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.scene_samples,
                    depth_slice: None,
                    resolve_target: Some(&t.scene),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(colour(behind)), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(depth_attachment(&t.depth, 0.0)),
                timestamp_writes: timed("solid"),
                ..Default::default()
            });
            pass.set_bind_group(0, &groups.world, &[]);
            pass.set_pipeline(&p.ground);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            if !seen.is_empty() {
                pass.set_vertex_buffer(1, self.corners.buffer.slice(..));
            }
            for (i, (_, vertices, indices)) in seen.iter().enumerate() {
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw_indexed(0..*indices, 0, i as u32..i as u32 + 1);
            }
            pass.set_pipeline(&p.models);
            draw_models(&mut pass, &batches[0]);
            pass.set_pipeline(&p.far);
            pass.set_bind_group(1, &self.billboards, &[]);
            for (plants, count) in far_plants {
                pass.set_vertex_buffer(0, plants.slice(..));
                pass.draw(0..6, 0..*count);
            }
        }

        let mut whole = |label, view: &wgpu::TextureView, keep: bool, pipeline, binds: &[&wgpu::BindGroup]| {
            let load = if keep { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::BLACK) };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                timestamp_writes: timed(label),
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            for (i, group) in binds.iter().enumerate() {
                pass.set_bind_group(i as u32, *group, &[]);
            }
            pass.draw(0..3, 0..1);
        };
        if !studio {
            whole("clouds", &t.clouds, false, &p.clouds, &[&groups.world, &groups.cloud]);
        }
        whole("air", &t.air, false, &p.draw_air, &[&groups.world, &groups.air]);
        whole("bright", &t.bloom[0], false, &p.bright, &[&groups.bright]);
        for i in 1..t.bloom.len() {
            whole("smaller", &t.bloom[i], false, &p.smaller, &[&groups.bloom[i - 1]]);
        }
        for i in (1..t.bloom.len()).rev() {
            whole("larger", &t.bloom[i - 1], true, &p.larger, &[&groups.bloom[i]]);
        }
        whole("develop", &t.developed, false, &p.develop, &[&groups.develop]);
        whole("soften", output, false, &p.soften, &[&groups.soften]);
        if let Some(t) = &mut self.timing {
            t.resolve(&mut encoder);
        }
        gpu.queue.submit([encoder.finish()]);
        if let Some(t) = &mut self.timing {
            t.collect();
        }
    }

    /// Milliseconds the GPU spent on each kind of pass, a few frames ago.
    /// Empty where the GPU does not say.
    pub fn pass_times(&self) -> Vec<(&'static str, f32)> {
        self.timing.as_ref().map(|t| t.milliseconds()).unwrap_or_default()
    }

    /// Sorts what `frustum` sees by model and appends it to `placed`.
    fn gather(
        &self,
        frustum: &Frustum,
        eye: Vec3,
        reach: f32,
        // Plants in full however far they are, as only a shadow can do without
        whole_plants: bool,
        frame: &Frame,
        placed: &mut Vec<Placed>,
    ) -> Vec<Batch> {
        let mut sorted = BTreeMap::<(i32, u32), Vec<Placed>>::new();
        let others = frame.models.iter().filter(|(id, p)| {
            let around = Vec3::splat(self.models.radius(*id) * p.size());
            frustum.sees(p.position() - around, p.position() + around)
        });
        let plants = self.ground.plants(frustum, reach, eye).take_while(|_| frame.studio.is_none());
        let plants = plants.map(|p| (p, whole_plants));
        for ((id, p), whole) in plants.chain(others.map(|p| (p, false))) {
            let distance = if whole { 0.0 } else { eye.distance(p.position()) / p.size() };
            let detail = self.models.detail(*id, distance);
            sorted.entry(detail).or_default().push(*p);
        }
        sorted
            .into_iter()
            .filter(|((_, indices), _)| *indices > 0)
            .map(|((first_vertex, indices), all)| {
                let start = placed.len() as u32;
                placed.extend(all);
                Batch { first_vertex, indices, instances: start..placed.len() as u32 }
            })
            .collect()
    }
}

fn depth_attachment(view: &wgpu::TextureView, clear: f32) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store }),
        stencil_ops: None,
    }
}

fn colour(c: Vec3) -> wgpu::Color {
    wgpu::Color { r: c.x as f64, g: c.y as f64, b: c.z as f64, a: 1.0 }
}

fn globals(
    frame: &Frame,
    matrix: glam::Mat4,
    cascades: [glam::Mat4; CASCADES],
    terrain: &Terrain,
    size: [u32; 2],
) -> Globals {
    let look = &frame.look;
    let (sun_light, zenith, horizon) = daylight(look.sun_elevation);
    let (w, h) = terrain.size();
    let (sw, sh) = (size[0] as f32, size[1] as f32);
    let none = Highlight::default();
    let highlight = frame.highlight.unwrap_or(&none);
    let mut areas = [Vec4::ZERO; MAX_HIGHLIGHTED];
    for (to, (corner, size)) in areas.iter_mut().zip(&highlight.areas) {
        *to = Vec4::new(corner.x, corner.y, size.x, size.y);
    }
    Globals {
        view_projection: matrix,
        unproject: matrix.inverse(),
        cascades,
        camera: frame.camera.position.extend(frame.time),
        sun: sun_direction(look).extend(((look.sun_elevation + 1.0) / 4.0).clamp(0.0, 1.0)),
        sun_light: sun_light.extend(0.0),
        zenith: zenith.extend(0.0),
        horizon: horizon.extend(0.0),
        world: Vec4::new(w as f32, h as f32, frame.water_level as f32 - 0.3, SEA_FLOOR as f32),
        wind: Vec4::new(frame.wind.x, frame.wind.y, (frame.wind.length() / 16.0).min(1.0), 0.0),
        clouds: Vec4::new(frame.drift.x, frame.drift.y, look.cloud_cover, look.cloud_height),
        screen: Vec4::new(sw, sh, 1.0 / sw, 1.0 / sh),
        // Haze lies low, so there is less of it to look through from high up
        fog: Vec4::new(look.fog_start + frame.camera.position.z * 1.4, look.fog_density, look.exposure, 0.0),
        options: [
            frame.studio.is_some() as u32,
            (look.clouds && frame.studio.is_none()) as u32,
            highlight.areas.len() as u32,
            frame.grid as u32,
        ],
        highlight: Vec3::from(highlight.colour).extend(0.55),
        studio: Vec3::from(frame.studio.map_or([0.0; 3], |s| s.backdrop)).extend(0.0),
        areas,
    }
}
