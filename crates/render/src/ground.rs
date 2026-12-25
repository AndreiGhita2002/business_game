use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use sim::{CELL_SIZE, CellPos, Terrain};
use voxel::{CHUNK, HeightMap, LEVELS, terrain_chunk};
use web_time::Instant;
use wgpu::util::DeviceExt;

use crate::{Frustum, Gpu, ModelId, ModelStore, Placed};

/// The land: its heights and materials as textures, a mesh for each piece of
/// it, and what grows there.
pub struct Ground {
    pub heights: HeightMap,
    pub height_texture: wgpu::Texture,
    pub material_texture: wgpu::Texture,
    pieces: BTreeMap<(i32, i32), Piece>,
}

struct Piece {
    low: Vec3,
    high: Vec3,
    /// How coarse the mesh is, or `None` before there is one
    step: Option<i32>,
    mesh: Option<(wgpu::Buffer, u32)>,
    /// Put where they go, ready to be copied into a frame
    plants: Vec<(ModelId, Placed)>,
}

fn step_for(distance: f32) -> i32 {
    match distance {
        ..420.0 => 1,
        ..950.0 => 2,
        ..2000.0 => 4,
        _ => 8,
    }
}

impl Ground {
    pub fn new(gpu: &Gpu, terrain: &Terrain) -> Ground {
        let (w, h) = terrain.size();
        let make = |label, format, levels: usize| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
                mip_level_count: levels as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let heights = HeightMap::new(terrain);
        let height_texture = make("heights", wgpu::TextureFormat::R16Uint, LEVELS);
        let material_texture = make("ground materials", wgpu::TextureFormat::R8Uint, 1);
        for l in 0..LEVELS {
            let size = [w as u32 >> l, h as u32 >> l];
            write(gpu, &height_texture, l, [0, 0], size, bytemuck::cast_slice(heights.level(l)));
        }
        let bed = vec![sim::Material::SeaBed as u8 + 1; (w * h) as usize];
        write(gpu, &material_texture, 0, [0, 0], [w as u32, h as u32], &bed);
        let mut ground = Ground { heights, height_texture, material_texture, pieces: BTreeMap::new() };
        terrain.land().for_each(|(c, _)| ground.take_cell(gpu, terrain, c));
        ground
    }

    /// Cells of land that are new, or not what they were.
    pub fn update(&mut self, gpu: &Gpu, terrain: &Terrain, cells: &[CellPos]) {
        for c in cells {
            self.heights.update(terrain, *c);
            for l in 0..LEVELS {
                let size = (CELL_SIZE >> l) as usize;
                let (x, y) = (c.x as usize * size, c.y as usize * size);
                let row = (self.heights.size().0 >> l) as usize;
                let level = self.heights.level(l);
                let part: Vec<u16> = (y..y + size).flat_map(|y| &level[y * row + x..][..size]).copied().collect();
                let size = [size as u32; 2];
                write(gpu, &self.height_texture, l, [x as u32, y as u32], size, bytemuck::cast_slice(&part));
            }
            self.take_cell(gpu, terrain, *c);
        }
        // What stood at the edge of open sea may have a neighbour now
        for ((x, y), piece) in &mut self.pieces {
            let near = |c: &CellPos| {
                let (cx, cy) = (c.x * CELL_SIZE, c.y * CELL_SIZE);
                (cx - CHUNK..=cx + CELL_SIZE).contains(x) && (cy - CHUNK..=cy + CELL_SIZE).contains(y)
            };
            if cells.iter().any(near) {
                piece.step = None;
            }
        }
    }

    fn take_cell(&mut self, gpu: &Gpu, terrain: &Terrain, c: CellPos) {
        let Some(cell) = terrain.cell(c) else { return };
        let ids: Vec<u8> = cell.materials().iter().map(|m| *m as u8 + 1).collect();
        let (x0, y0) = (c.x * CELL_SIZE, c.y * CELL_SIZE);
        write(gpu, &self.material_texture, 0, [x0 as u32, y0 as u32], [CELL_SIZE as u32; 2], &ids);
        for y in (0..CELL_SIZE).step_by(CHUNK as usize) {
            for x in (0..CELL_SIZE).step_by(CHUNK as usize) {
                let rows =
                    || (y..y + CHUNK).flat_map(|r| &cell.heights()[(r * CELL_SIZE + x) as usize..][..CHUNK as usize]);
                let tallest = *rows().max().unwrap() as f32;
                let corner = Vec3::new((x0 + x) as f32, (y0 + y) as f32, 0.0);
                self.pieces.insert(
                    (x0 + x, y0 + y),
                    Piece {
                        low: corner,
                        high: corner + Vec3::new(CHUNK as f32, CHUNK as f32, tallest),
                        step: None,
                        mesh: None,
                        plants: vec![],
                    },
                );
            }
        }
    }

    /// Puts the plants where they stand. Apart from the rest as it needs the
    /// models' pivots.
    pub fn plant(&mut self, terrain: &Terrain, cells: &[CellPos], models: &ModelStore) {
        for c in cells {
            let Some(cell) = terrain.cell(*c) else { continue };
            for p in cell.plants() {
                let (x, y) = (c.x * CELL_SIZE + p.x as i32, c.y * CELL_SIZE + p.y as i32);
                let Some(piece) = self.pieces.get_mut(&(x / CHUNK * CHUNK, y / CHUNK * CHUNK)) else { continue };
                let id = ModelStore::plant(p.species, p.variant);
                let stands = p.species != sim::PlantSpecies::Boulder && p.species != sim::PlantSpecies::Cactus;
                let at = Vec3::new(x as f32, y as f32, terrain.height(x, y) as f32);
                let turn = Quat::from_rotation_z((p.variant >> 6) as f32 * std::f32::consts::FRAC_PI_2);
                piece.plants.push((id, models.place(id, at, turn, if stands { 1.0 } else { 0.0 })));
                piece.high.z = piece.high.z.max(at.z + models.radius(id));
            }
        }
    }

    /// Makes meshes for what `eye` can see, nearest first, for `budget`
    /// seconds. Says how many are still to do.
    pub fn mesh(&mut self, gpu: &Gpu, terrain: &Terrain, eye: Vec3, frustum: Option<&Frustum>, budget: f32) -> usize {
        let start = Instant::now();
        let mut wanted: Vec<(bool, f32, (i32, i32), i32)> = self
            .pieces
            .iter()
            .filter_map(|(at, p)| {
                let distance = eye.distance(eye.clamp(p.low, p.high));
                let step = step_for(distance);
                // Not back and forth on the line between two
                let settled = p
                    .step
                    .is_some_and(|s| s == step || step_for(distance * 0.93) == s || step_for(distance * 1.07) == s);
                let hidden = frustum.is_some_and(|f| !f.sees(p.low, p.high));
                (!settled).then_some((hidden, distance, *at, step))
            })
            .collect();
        wanted.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
        let mut left = wanted.len();
        for (_, _, at, step) in wanted {
            let mesh = terrain_chunk(terrain, at.0, at.1, step);
            let piece = self.pieces.get_mut(&at).unwrap();
            piece.step = Some(step);
            piece.mesh = (!mesh.is_empty()).then(|| {
                let vertices = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("ground piece"),
                    contents: bytemuck::cast_slice(&mesh.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                (vertices, mesh.quads() as u32 * 6)
            });
            left -= 1;
            if start.elapsed().as_secs_f32() > budget {
                break;
            }
        }
        left
    }

    /// Every piece in view: its corner, its vertices and how many indices.
    pub fn seen(&self, frustum: &Frustum) -> impl Iterator<Item = ([f32; 2], &wgpu::Buffer, u32)> {
        self.pieces
            .values()
            .filter(|p| frustum.sees(p.low, p.high))
            .filter_map(|p| p.mesh.as_ref().map(|(b, n)| ([p.low.x, p.low.y], b, *n)))
    }

    pub fn plants(&self, frustum: &Frustum, reach: f32, eye: Vec3) -> impl Iterator<Item = &(ModelId, Placed)> {
        // Trees lean out of the piece they stand in
        let around = Vec3::new(12.0, 12.0, 0.0);
        self.pieces
            .values()
            .filter(move |p| {
                eye.distance(eye.clamp(p.low, p.high)) < reach && frustum.sees(p.low - around, p.high + around)
            })
            .flat_map(|p| &p.plants)
    }
}

fn write(gpu: &Gpu, texture: &wgpu::Texture, level: usize, at: [u32; 2], size: [u32; 2], bytes: &[u8]) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level as u32,
            origin: wgpu::Origin3d { x: at[0], y: at[1], z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes.len() as u32 / size[1]),
            rows_per_image: None,
        },
        wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
    );
}
