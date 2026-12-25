//! Models made in code, until there is a tool to draw them with.

use content::{MaterialId, Materials};
use glam::Vec3;
use sim::{PlantSpecies, Rng};

use crate::VoxelModel;

/// One model of something made of several, and the point of it that is placed.
#[derive(Clone, Debug)]
pub struct Part {
    pub model: VoxelModel,
    pub pivot: Vec3,
}

impl Part {
    /// Stands on the ground, over the middle of its box.
    fn standing(model: VoxelModel) -> Part {
        let [x, y, _] = model.size();
        Part { model, pivot: Vec3::new((x / 2) as f32, (y / 2) as f32, 0.0) }
    }
}

/// A blob of leaves, ragged at the edge.
fn blob(m: &mut VoxelModel, rng: &mut Rng, centre: [i32; 3], radius: [i32; 3], leaves: MaterialId) {
    for z in -radius[2]..=radius[2] {
        for y in -radius[1]..=radius[1] {
            for x in -radius[0]..=radius[0] {
                let part = |v: i32, r: i32| (v * v * 100) / (r * r).max(1);
                let far = part(x, radius[0]) + part(y, radius[1]) + part(z, radius[2]);
                let p = [centre[0] + x, centre[1] + y, centre[2] + z];
                if far + (rng.below(44) as i32) < 112 && m.get(p).is_air() {
                    m.set(p, leaves);
                }
            }
        }
    }
}

/// Every species has a few of these, picked by `variant`.
pub fn plant(species: PlantSpecies, variant: u32, materials: &Materials) -> Part {
    let mut rng = Rng::new(variant as u64, species as u64 + 1);
    let rng = &mut rng;
    let id = |name| materials.need(name);
    Part::standing(match species {
        PlantSpecies::Oak | PlantSpecies::Birch => {
            let birch = species == PlantSpecies::Birch;
            let (bark, leaves) =
                if birch { (id("birch bark"), id("birch leaves")) } else { (id("bark"), id("oak leaves")) };
            let trunk = if birch { rng.range(9, 13) } else { rng.range(6, 9) };
            let wide = if birch { 3 } else { rng.range(4, 5) };
            let mut m = VoxelModel::new(17, 17, trunk + 13);
            m.fill([8, 8, 0], if birch { [8, 8, trunk + 3] } else { [9, 9, trunk + 2] }, bark);
            blob(&mut m, rng, [8, 8, trunk + 3], [wide, wide, if birch { 6 } else { 4 }], leaves);
            for _ in 0..if birch { 1 } else { 3 } {
                let (x, y, z) = (rng.range(-3, 3), rng.range(-3, 3), rng.range(1, 5));
                blob(&mut m, rng, [8 + x, 8 + y, trunk + z], [3, 3, 3], leaves);
            }
            m
        }
        PlantSpecies::Pine | PlantSpecies::SnowyPine => {
            let snowy = species == PlantSpecies::SnowyPine;
            let tall = rng.range(17, 25);
            let mut m = VoxelModel::new(13, 13, tall + 1);
            m.fill([6, 6, 0], [6, 6, tall - 3], id("bark"));
            // Skirts of branches, each narrower than the one below
            for z in 3..=tall {
                let up = z - 3;
                let widest = (tall - z) * 6 / (tall - 3).max(1);
                let r = (widest - up % 3).max((z < tall) as i32);
                for y in -r..=r {
                    for x in -r..=r {
                        if x * x + y * y <= r * r + rng.below(3) as i32 && m.get([6 + x, 6 + y, z]).is_air() {
                            let edge = x * x + y * y >= (r - 1) * (r - 1);
                            let white = snowy && up % 3 == 0 && (edge || z > tall - 4) && rng.below(4) > 0;
                            m.set([6 + x, 6 + y, z], if white { id("Snow") } else { id("pine needles") });
                        }
                    }
                }
            }
            m
        }
        PlantSpecies::Palm => {
            let tall = rng.range(11, 16);
            let mut m = VoxelModel::new(19, 19, tall + 5);
            let (lean_x, lean_y) = (rng.range(-3, 3), rng.range(-3, 3));
            let at = |z: i32| [9 + lean_x * z * z / (tall * tall), 9 + lean_y * z * z / (tall * tall)];
            for z in 0..=tall {
                m.set([at(z)[0], at(z)[1], z], id("bark"));
            }
            let top = at(tall);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let long = if dx * dy == 0 { 6 } else { 4 };
                for i in 0..=long {
                    let z = tall + 2 - (i - 2) * (i - 2) / 5;
                    let p = [top[0] + dx * i, top[1] + dy * i, z];
                    m.set(p, id("palm leaves"));
                    if dx * dy == 0 && (1..long).contains(&i) {
                        m.set([p[0] + dy, p[1] + dx, z], id("palm leaves"));
                    }
                }
            }
            m
        }
        PlantSpecies::Cactus => {
            let tall = rng.range(6, 11);
            let mut m = VoxelModel::new(9, 9, tall + 1);
            let green = id("cactus");
            m.fill([4, 4, 0], [5, 5, tall], green);
            for (side, way) in [(2, -1), (7, 1)] {
                if rng.below(4) > 0 {
                    let z = rng.range(2, tall - 3);
                    m.fill([side.min(side - way), 4, z], [side.max(side - way), 4, z], green);
                    m.fill([side, 4, z], [side, 4, z + rng.range(2, 3)], green);
                }
            }
            if rng.below(3) == 0 {
                m.set([4, 5, tall], id("flower"));
            }
            m
        }
        PlantSpecies::Shrub | PlantSpecies::DryShrub => {
            let dry = species == PlantSpecies::DryShrub;
            let mut m = VoxelModel::new(9, 9, 5);
            let r = rng.range(2, 3);
            blob(&mut m, rng, [4, 4, 1], [r, r, 2], id(if dry { "dry shrub" } else { "shrub" }));
            if !dry && variant.is_multiple_of(2) {
                for _ in 0..5 {
                    let p = [rng.range(2, 6), rng.range(2, 6), rng.range(1, 3)];
                    if !m.get(p).is_air() {
                        m.set(p, id("flower"));
                    }
                }
            }
            m
        }
        PlantSpecies::Boulder => {
            let mut m = VoxelModel::new(11, 11, 6);
            let r = [rng.range(2, 4), rng.range(2, 4), rng.range(2, 4)];
            blob(&mut m, rng, [5, 5, 0], r, id("Rock"));
            m
        }
    })
}

/// Eight voxels long, pointing along +x. The body, then a wheel, and where the
/// four wheels' hubs go in the body.
pub fn car(paint: &str, materials: &Materials) -> (Part, Part, [Vec3; 4]) {
    let id = |name| materials.need(name);
    let (paint, tyre) = (id(paint), id("tyre"));
    let mut body = VoxelModel::new(8, 4, 4);
    body.fill([0, 0, 0], [7, 3, 1], paint);
    body.fill([2, 0, 2], [5, 3, 2], id("glass"));
    body.fill([2, 0, 3], [5, 3, 3], paint);
    for y in [0, 3] {
        body.set([7, y, 1], id("headlight"));
        body.set([0, y, 1], id("red paint"));
    }
    body.fill([7, 0, 0], [7, 3, 0], id("chrome"));
    let mut wheel = VoxelModel::new(2, 1, 2);
    wheel.fill([0, 0, 0], [1, 0, 1], tyre);
    // The body rides one voxel off the ground
    let body = Part { model: body, pivot: Vec3::new(4.0, 2.0, -1.0) };
    let wheel = Part { model: wheel, pivot: Vec3::new(1.0, 0.5, 1.0) };
    let hubs = [(-2.5, -2.3), (2.5, -2.3), (-2.5, 2.3), (2.5, 2.3)].map(|(x, y)| Vec3::new(x, y, 1.0));
    (body, wheel, hubs)
}

pub fn house(materials: &Materials) -> Part {
    let id = |name| materials.need(name);
    let mut m = VoxelModel::new(20, 16, 24);
    let (wall, beam, roof) = (id("plaster"), id("timber"), id("roof tiles"));
    m.fill([2, 2, 0], [17, 13, 1], id("stone blocks"));
    m.fill([2, 2, 2], [17, 13, 12], wall);
    for (x, y) in [(2, 2), (17, 2), (2, 13), (17, 13)] {
        m.fill([x, y, 2], [x, y, 12], beam);
    }
    m.fill([2, 2, 7], [17, 13, 7], beam);
    for side in [2, 13] {
        for x in [4, 13] {
            m.fill([x, side, 3], [x + 2, side, 5], id("glass"));
            m.fill([x, side, 9], [x + 2, side, 11], id(if x == 4 { "lit window" } else { "glass" }));
        }
    }
    m.fill([8, 2, 1], [11, 2, 6], beam);
    // The roof runs along x, over the walls on every side
    for i in 0..=8 {
        m.fill([1, i, 13 + i.min(7)], [18, i, 13 + i.min(7)], roof);
        m.fill([1, 15 - i, 13 + i.min(7)], [18, 15 - i, 13 + i.min(7)], roof);
        if i > 2 {
            for x in [2, 17] {
                m.fill([x, i, 13], [x, 15 - i, 12 + i.min(7)], wall);
            }
        }
    }
    m.fill([13, 9, 13], [15, 11, 22], id("stone blocks"));
    Part::standing(m)
}
