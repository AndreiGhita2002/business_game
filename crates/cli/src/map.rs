//! `bg map`: the land from above, as a shaded picture. Needs no GPU.

use std::path::Path;

use sim::{Biome, CellPos, Elevation, IslandShape, IslandSize, IslandSpec, Material, Simulation, WorldSettings};

fn colour(m: Material) -> [i32; 3] {
    match m {
        Material::Rock => [128, 124, 120],
        Material::Dirt => [134, 104, 72],
        Material::Grass => [104, 152, 66],
        Material::DryGrass => [168, 164, 88],
        Material::Moss => [70, 124, 62],
        Material::Sand => [226, 206, 152],
        Material::RedSand => [204, 146, 92],
        Material::Sandstone => [188, 142, 96],
        Material::Gravel => [150, 146, 140],
        Material::Snow => [240, 245, 250],
        Material::Ice => [176, 214, 232],
        Material::SeaBed => [92, 110, 110],
        Material::Road => [109, 110, 114],
    }
}

pub fn write_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgb).map_err(|e| e.to_string())
}

/// The land of `sim` with a little sea round it, every `step`th column.
pub fn draw(sim: &Simulation, step: i32) -> (u32, u32, Vec<u8>) {
    let terrain = sim.terrain();
    let size = sim::CELL_SIZE;
    let cells: Vec<CellPos> = terrain.land().map(|(c, _)| c).collect();
    let low = |f: fn(&CellPos) -> i32| cells.iter().map(f).min().unwrap_or(0) * size;
    let high = |f: fn(&CellPos) -> i32| (cells.iter().map(f).max().unwrap_or(0) + 1) * size;
    let (x0, y0, x1, y1) = (low(|c| c.x), low(|c| c.y), high(|c| c.x), high(|c| c.y));
    let (w, h) = ((x1 - x0) / step, (y1 - y0) / step);
    let water = sim.water_level() as i32;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let (x, y) = (x0 + x * step, y0 + y * step);
            let at = |x, y| terrain.height(x, y) as i32;
            let shade = ((at(x + 2, y + 2) - at(x - 2, y - 2)) * 9).clamp(-90, 70);
            let mut c = colour(terrain.material(x, y)).map(|v| v * (150 + shade) / 150);
            let deep = water - at(x, y);
            if deep > 0 {
                let t = (deep * 14).min(200);
                let sea = [36, 98, 134];
                c = std::array::from_fn(|i| (c[i] * (255 - t) + sea[i] * t) / 255);
            }
            rgb.extend(c.map(|v| v.clamp(0, 255) as u8));
        }
    }
    for (cell, land) in terrain.land() {
        for p in land.plants() {
            let (x, y) = ((cell.x * size + p.x as i32 - x0) / step, (cell.y * size + p.y as i32 - y0) / step);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1)] {
                let (x, y) = (x + dx, y + dy);
                if (0..w).contains(&x) && (0..h).contains(&y) {
                    let i = ((y * w + x) * 3) as usize;
                    rgb[i..i + 3].copy_from_slice(&[34, 72, 36]);
                }
            }
        }
    }
    (w as u32, h as u32, rgb)
}

/// One island of every elevation and biome, for looking at the generator.
pub fn sampler(seed: u32) -> Vec<Simulation> {
    let mut all = Vec::new();
    for (e, elevation) in Elevation::ALL.into_iter().enumerate() {
        for (b, biome) in Biome::ALL.into_iter().enumerate() {
            let shape = IslandShape::ALL[(e * 3 + b) % 5];
            let spec = IslandSpec {
                shape,
                rotation: 0,
                elevation,
                biome,
                seed: seed + (e * 3 + b) as u32,
                size: IslandSize::X1,
            };
            all.push(Simulation::new(&WorldSettings { first_island: Some(spec), ..WorldSettings::ocean(1) }));
        }
    }
    all
}
