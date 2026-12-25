//! `bg screenshot`: the world as the game draws it, without a window.

use std::path::PathBuf;
use std::time::Instant;

use content::Materials;
use glam::{Quat, Vec2, Vec3};
use render::{
    CAPTURE, Camera, Frame, Gpu, Look, ModelStore, Placed, Renderer, Standing, buildings, capture, number, vehicles,
};
use sim::*;

#[derive(clap::Args)]
pub struct Args {
    /// A saved game to draw, instead of a new world
    #[arg(long)]
    save: Option<PathBuf>,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    #[arg(long)]
    biome: Option<String>,
    #[arg(long)]
    elevation: Option<String>,
    /// x1, x2 or x3
    #[arg(long)]
    size: Option<String>,
    /// Where the camera is, from the middle of the first island: x,y,z
    #[arg(long, value_parser = triple, default_value = "-420,-420,330", allow_hyphen_values = true)]
    from: Vec3,
    /// What it looks at, from there too
    #[arg(long, value_parser = triple, default_value = "0,0,40", allow_hyphen_values = true)]
    at: Vec3,
    /// Take the heights in --from and --at as above the ground there
    #[arg(long)]
    above_ground: bool,
    #[arg(long, default_value_t = 1600)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    /// Degrees over the horizon
    #[arg(long, default_value_t = 38.0, allow_hyphen_values = true)]
    sun: f32,
    /// Degrees round from east
    #[arg(long, default_value_t = 215.0, allow_hyphen_values = true)]
    sun_from: f32,
    #[arg(long, default_value_t = 0.45)]
    clouds: f32,
    /// Strength of the wind, in voxels a second. The game's own if left out.
    #[arg(long)]
    wind: Option<f32>,
    /// Seconds into the animation
    #[arg(long, default_value_t = 10.0)]
    time: f32,
    /// Draw this many pictures one after another, numbered, with the wind
    /// changing as it does in the game. For looking at how things move
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    frames: u32,
    /// Seconds from each of those to the next
    #[arg(long, default_value_t = 1.0 / 60.0)]
    step: f32,
    /// How the camera travels meanwhile, in voxels a second: x,y,z
    #[arg(long, value_parser = triple, default_value = "0,0,0", allow_hyphen_values = true)]
    travel: Vec3,
    /// Put some houses and cars in the middle
    #[arg(long)]
    props: bool,
    /// Put a city in the middle: village, town or city
    #[arg(long)]
    city: Option<String>,
    /// Draw this many frames first, and say how long they took
    #[arg(long, default_value_t = 0)]
    bench: u32,
    out: PathBuf,
}

fn triple(text: &str) -> Result<Vec3, String> {
    let n: Vec<f32> =
        text.split(',').map(|v| v.trim().parse().map_err(|_| format!("{v} is no number"))).collect::<Result<_, _>>()?;
    <[f32; 3]>::try_from(n).map(Vec3::from).map_err(|_| "three numbers, like 10,-20,30".into())
}

/// Finds a variant by its name in the code, whatever the case.
pub fn named<T: Copy + std::fmt::Debug>(all: &[T], name: &str) -> Result<T, String> {
    all.iter()
        .find(|v| format!("{v:?}").eq_ignore_ascii_case(name))
        .copied()
        .ok_or_else(|| format!("there is no {name}, only {all:?}"))
}

pub fn run(args: &Args) -> Result<(), String> {
    let mut sim = match &args.save {
        Some(path) => sim::load(&crate::read(path)?).map_err(|e| format!("{}: {e}", path.display()))?.0,
        None => {
            let mut spec = IslandSpec::random(args.seed);
            if let Some(b) = &args.biome {
                spec.biome = named(&Biome::ALL, b)?;
            }
            if let Some(e) = &args.elevation {
                spec.elevation = named(&Elevation::ALL, e)?;
            }
            if let Some(s) = &args.size {
                spec.size = named(&IslandSize::ALL, s)?;
            }
            Simulation::new(&WorldSettings { first_island: Some(spec), ..WorldSettings::ocean(args.seed) })
        }
    };
    if let Some(size) = &args.city {
        let spec = CitySpec { size: named(&CitySize::ALL, size)?, seed: args.seed as u32 };
        let (w, h) = sim.terrain().size();
        let command = Command::PlaceCity { at: TilePos::of(w / 2, h / 2), spec };
        sim.step(&[StampedCommand { tick: sim.tick(), player: 0, sequence: u32::MAX, command }]);
        if sim.cities().is_empty() {
            return Err(Reject::InvalidCity.message().into());
        }
    }
    let sim = sim;
    let terrain = sim.terrain();
    let cells: Vec<CellPos> =
        terrain.land().map(|(c, _)| c).take(if args.save.is_some() { 4 } else { usize::MAX }).collect();
    let middle = cells.iter().map(|c| Vec2::new(c.x as f32 + 0.5, c.y as f32 + 0.5)).sum::<Vec2>()
        / cells.len().max(1) as f32
        * CELL_SIZE as f32;
    let ground = |p: Vec2| terrain.height(p.x as i32, p.y as i32).max(sim.water_level()) as f32;
    let place = |v: Vec3| {
        let p = middle + v.truncate();
        p.extend(v.z + if args.above_ground { ground(p) } else { 0.0 })
    };
    let camera = Camera::looking_at(place(args.from), place(args.at));

    let instance = Gpu::instance();
    let (_, gpu) = pollster::block_on(Gpu::request(&instance, None))?;
    let start = Instant::now();
    let mut renderer = Renderer::new(&gpu, CAPTURE, &Materials::built_in(), terrain);
    let setup = start.elapsed();
    let mut models = vehicles(&sim, &renderer.models, 0.0);
    let built = sim.cities().iter().flat_map(|(_, c)| &c.buildings);
    let built: Vec<_> = built.map(|b| Standing::new(terrain, b)).collect();
    models.extend(buildings(&built, &renderer.models));
    if args.props {
        models.extend(props(&renderer.models, middle, ground));
    }
    // Seconds since the first picture. A tick lasts 50 ms
    let wind_after = |seconds: f32| {
        let tick = sim.tick() + (seconds * TICKS_PER_SECOND as f32) as u64;
        let wind = sim::wind_at(sim.seed(), tick, Fixed::int(middle.x as i64), Fixed::int(middle.y as i64));
        let wind = Vec2::new(number(wind.x), number(wind.y));
        args.wind.map_or(wind, |strength| wind.normalize_or(Vec2::X) * strength)
    };
    let wind = wind_after(0.0);
    let mut frame = Frame {
        camera,
        look: Look { sun_elevation: args.sun, sun_azimuth: args.sun_from, cloud_cover: args.clouds, ..Look::default() },
        time: args.time,
        wind,
        drift: wind * args.time,
        water_level: sim.water_level(),
        models: &models,
        highlight: None,
        grid: false,
        mesh_budget: f32::INFINITY,
        studio: None,
    };
    let size = [args.width, args.height];
    let start = Instant::now();
    let rgb = capture(&gpu, size, |view| renderer.draw(&gpu, terrain, view, size, &frame));
    eprintln!("set up in {setup:.0?}, first frame in {:.0?}", start.elapsed());
    if args.bench > 0 {
        // One picture taken, so that all of them have to be finished
        let start = Instant::now();
        capture(&gpu, size, |view| (0..args.bench).for_each(|_| renderer.draw(&gpu, terrain, view, size, &frame)));
        eprintln!("{:.2} ms a frame", start.elapsed().as_secs_f64() * 1000.0 / args.bench as f64);
        for (pass, ms) in renderer.pass_times() {
            eprintln!("  {pass:<10} {ms:.2} ms");
        }
    }
    eprintln!("{:?}", renderer.stats);
    if args.frames == 1 {
        return crate::map::write_png(&args.out, size[0], size[1], &rgb);
    }
    let name = args.out.file_stem().unwrap_or_default().to_string_lossy();
    let numbered = |i: u32| args.out.with_file_name(format!("{name}-{i:03}.png"));
    crate::map::write_png(&numbered(0), size[0], size[1], &rgb)?;
    for i in 1..args.frames {
        let seconds = i as f32 * args.step;
        frame.time = args.time + seconds;
        frame.camera.position = camera.position + args.travel * seconds;
        // Follows the wind the way the game does
        frame.wind = frame.wind.lerp(wind_after(seconds), 1.0 - (-args.step * 2.0).exp());
        frame.drift += frame.wind * args.step;
        let rgb = capture(&gpu, size, |view| renderer.draw(&gpu, terrain, view, size, &frame));
        crate::map::write_png(&numbered(i), size[0], size[1], &rgb)?;
    }
    Ok(())
}

fn props(models: &ModelStore, middle: Vec2, ground: impl Fn(Vec2) -> f32) -> Vec<(render::ModelId, Placed)> {
    let mut out = Vec::new();
    let at = |x: f32, y: f32| {
        let p = middle + Vec2::new(x, y);
        p.extend(ground(p))
    };
    for (i, name) in ["car.blue", "car.red", "car.yellow"].iter().enumerate() {
        let turn = Quat::from_rotation_z(0.5 * i as f32);
        out.extend(models.place_figure(name, at(-24.0 + 14.0 * i as f32, -16.0), turn, 0.0));
    }
    for i in 0..6 {
        let place = at(-30.0 + 30.0 * (i % 3) as f32, 6.0 + 34.0 * (i / 3) as f32);
        out.extend(models.place_structure("house", i as u64, place, Quat::IDENTITY));
    }
    out
}
