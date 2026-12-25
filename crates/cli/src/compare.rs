//! `bg diff` and `bg bench`.

use std::path::Path;
use std::time::Instant;

use sim::*;

use crate::read;

pub fn diff(a: &Path, b: &Path) -> Result<(), String> {
    let open = |p: &Path| load(&read(p)?).map(|l| l.0).map_err(|e| format!("{}: {e}", p.display()));
    let lines = differences(&open(a)?, &open(b)?);
    if lines.is_empty() {
        println!("the same");
        return Ok(());
    }
    lines.iter().for_each(|l| println!("{l}"));
    Err("they differ".into())
}

/// How many lines at most for each kind of thing
const MOST: usize = 12;

fn differences(a: &Simulation, b: &Simulation) -> Vec<String> {
    let parts = a.checksums().differences(&b.checksums());
    if parts.is_empty() {
        return vec![];
    }
    let mut out = vec![format!("different parts: {}", parts.join(", "))];
    let mut note = |what: &str, a: String, b: String| {
        if a != b {
            out.push(format!("{what}: {a} and {b}"));
        }
    };
    note("tick", a.tick().to_string(), b.tick().to_string());
    note("seed", a.seed().to_string(), b.seed().to_string());
    note("water level", a.water_level().to_string(), b.water_level().to_string());
    note("cells", format!("{:?}", a.terrain().cells()), format!("{:?}", b.terrain().cells()));
    note("players", format!("{:?}", a.players()), format!("{:?}", b.players()));

    let (w, h) = a.terrain().cells();
    let cells = (0..h).flat_map(|y| (0..w).map(move |x| CellPos { x, y }));
    let hash = |s: &Simulation, c| s.terrain().cell(c).map(Cell::hash);
    let changed =
        cells.filter(|c| hash(a, *c) != hash(b, *c)).map(|c| match (a.terrain().cell(c), b.terrain().cell(c)) {
            (Some(p), Some(q)) => {
                let columns = p.heights().iter().zip(q.heights()).filter(|(x, y)| x != y).count();
                format!("cell {}, {}: {columns} heights differ", c.x, c.y)
            }
            (Some(_), None) => format!("cell {}, {}: only land in the first", c.x, c.y),
            _ => format!("cell {}, {}: only land in the second", c.x, c.y),
        });
    out.extend(changed.take(MOST));

    fn pool<T: PartialEq + std::fmt::Debug>(name: &str, a: &Pool<T>, b: &Pool<T>, out: &mut Vec<String>) {
        if a.len() != b.len() {
            out.push(format!("{name}: {} and {}", a.len(), b.len()));
        }
        let differ = a.iter().filter_map(|(id, v)| match b.get(id) {
            Some(o) if o == v => None,
            Some(o) => Some(format!("{name} {id:?}: {v:?} and {o:?}")),
            None => Some(format!("{name} {id:?}: only in the first")),
        });
        out.extend(differ.take(MOST));
    }
    pool("vehicles", a.vehicles(), b.vehicles(), &mut out);
    pool("cities", a.cities(), b.cities(), &mut out);
    pool("companies", a.companies(), b.companies(), &mut out);
    if a.routes().len() != b.routes().len() {
        out.push(format!("routes: {} and {}", a.routes().len(), b.routes().len()));
    }
    out
}

fn time(name: &str, times: u32, mut f: impl FnMut()) {
    let start = Instant::now();
    (0..times).for_each(|_| f());
    let each = start.elapsed().as_secs_f64() * 1000.0 / times as f64;
    println!("{name:<34} {each:>10.4} ms");
}

pub fn bench() -> Result<(), String> {
    let mut seed = 0;
    for elevation in Elevation::ALL {
        time(&format!("grow an island, {}", elevation.name()), 10, || {
            seed += 1;
            let spec = IslandSpec { elevation, ..IslandSpec::random(seed) };
            let mut terrain = Terrain::ocean(4, 4);
            place_island(&mut terrain, CellPos { x: 0, y: 0 }, &spec, DEFAULT_WATER_LEVEL);
        });
    }
    let mut sim = Simulation::new(&WorldSettings::new(1));
    let points = [(0, 0), (900, 0), (900, 700), (0, 700)].map(|(x, y)| Point::int(x, y, 40)).to_vec();
    let mut sequence = 0;
    let mut send = |sim: &mut Simulation, commands: Vec<Command>| {
        let stamped = commands.into_iter().map(|command| {
            sequence += 1;
            StampedCommand { tick: sim.tick(), player: 0, sequence, command }
        });
        let stamped: Vec<_> = stamped.collect();
        sim.step(&stamped);
    };
    send(&mut sim, vec![Command::AddRoute { points }]);
    let route = sim.routes().iter().next().ok_or("no route")?.0;
    for cars in [1_000, 10_000] {
        let more = (sim.vehicles().len() as i64..cars).map(|i| Command::SpawnVehicle {
            route,
            distance: Fixed::ratio(i, 4),
            speed: Fixed::ONE,
            model: "car.blue".into(),
        });
        let more = more.collect();
        send(&mut sim, more);
        time(&format!("a tick with {cars} vehicles"), 200, || sim.step(&[]));
    }
    time("a checksum of all that", 50, || {
        std::hint::black_box(sim.checksum());
    });
    let mut bytes = vec![];
    time("save it", 10, || bytes = save(&sim, &[]));
    time("load it", 10, || {
        std::hint::black_box(load(&bytes).is_ok());
    });
    println!("{:<34} {:>10.2} MB", "size of the save", bytes.len() as f64 / 1e6);
    let field = WindField::new(1);
    time("the wind in 1000 places", 50, || {
        (0..1000).for_each(|i| {
            std::hint::black_box(field.at(i, Fixed::int(i as i64 * 7), Fixed::int(i as i64)));
        })
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_differs() {
        let a = Simulation::new(&WorldSettings::new(1));
        assert!(differences(&a, &a.clone()).is_empty());
        let mut b = a.clone();
        let commands = [
            Command::SetWaterLevel { level: 30 },
            Command::PlaceIsland { cell: CellPos { x: 0, y: 0 }, spec: IslandSpec::random(1) },
        ];
        for (sequence, command) in commands.into_iter().enumerate() {
            let sequence = sequence as u32;
            b.step(&[StampedCommand { tick: b.tick(), player: 0, sequence, command }]);
        }
        (0..sim::IslandSize::X1.ticks_to_grow()).for_each(|_| b.step(&[]));
        let text = differences(&a, &b).join("\n");
        assert!(text.contains("tick: 0 and 22") && text.contains("water level: 24 and 30"), "{text}");
        assert!(text.contains("only land in the second"), "{text}");
    }
}
