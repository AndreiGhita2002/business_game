//! What a run starts from and who plays in it, from a file, and what is
//! measured along the way.

use serde::Deserialize;
use session::{Script, Session, Settler, Traffic};
use sim::*;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scenario {
    pub cells: (i32, i32),
    pub water_level: u16,
    /// Start from open sea rather than with an island
    pub ocean: bool,
    /// Sent on these ticks, in the simulation's own form
    pub commands: Vec<(u64, Command)>,
    pub scripts: Vec<ScriptSpec>,
    /// Of game time
    pub seconds: u64,
    /// Seconds of game time between two samples
    pub sample_every: u64,
    /// Ends the run early, once a metric gets this high
    pub until: Option<(String, f64)>,
}

#[derive(Clone, Debug, Deserialize)]
pub enum ScriptSpec {
    Traffic { cars: u32 },
    Settler { every: u64, most: u32 },
}

impl Default for Scenario {
    fn default() -> Scenario {
        Scenario {
            cells: (DEFAULT_WORLD_CELLS, DEFAULT_WORLD_CELLS),
            water_level: DEFAULT_WATER_LEVEL,
            ocean: false,
            commands: vec![],
            scripts: vec![],
            seconds: 60,
            sample_every: 10,
            until: None,
        }
    }
}

impl Scenario {
    pub fn read(path: &std::path::Path) -> Result<Scenario, String> {
        let text = String::from_utf8(crate::read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        let s: Scenario = ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some((name, _)) = &s.until
            && !METRICS.contains(&name.as_str())
        {
            return Err(format!("{}: there is no metric {name}, only {METRICS:?}", path.display()));
        }
        Ok(s)
    }

    pub fn start(&self, seed: u64) -> Simulation {
        let base = if self.ocean { WorldSettings::ocean(seed) } else { WorldSettings::new(seed) };
        Simulation::new(&WorldSettings { cells: self.cells, water_level: self.water_level, ..base })
    }

    pub fn players(&self, seed: u64) -> Vec<Box<dyn Script>> {
        let middle = (self.cells.0 * CELL_SIZE / 2, self.cells.1 * CELL_SIZE / 2);
        self.scripts
            .iter()
            .map(|s| -> Box<dyn Script> {
                match s {
                    ScriptSpec::Traffic { cars } => Box::new(Traffic::new(*cars, middle)),
                    ScriptSpec::Settler { every, most } => Box::new(Settler::new(seed, *every, *most)),
                }
            })
            .collect()
    }
}

pub const METRICS: [&str; 12] = [
    "second",
    "land_cells",
    "dry_land",
    "beach",
    "highest",
    "mean_height",
    "plants",
    "vehicles",
    "distance",
    "wind",
    "accepted",
    "refused",
];

/// What happened that the state alone does not tell.
#[derive(Default)]
pub struct Tally {
    accepted: u64,
    refused: u64,
    /// Voxels driven by all vehicles together
    distance: f64,
    /// The land counted, and how many cells there were: it takes a while and
    /// seldom changes
    land: Option<(usize, u16, Land)>,
}

#[derive(Clone, Copy, Default)]
struct Land {
    dry: u64,
    beach: u64,
    highest: u16,
    sum: u64,
    plants: u64,
}

impl Tally {
    pub fn after(&mut self, sim: &Simulation) {
        for e in sim.events() {
            match e {
                Event::Accepted { .. } => self.accepted += 1,
                Event::Rejected { .. } => self.refused += 1,
                _ => {}
            }
        }
        let all: i64 = sim.vehicles().iter().map(|(_, v)| v.speed.abs().0).sum();
        self.distance += all as f64 / Fixed::ONE.0 as f64;
    }

    /// In the order of [`METRICS`].
    pub fn sample(&mut self, sim: &Simulation) -> Vec<f64> {
        let (cells, water) = (sim.terrain().land().count(), sim.water_level());
        if self.land.is_none_or(|l| (l.0, l.1) != (cells, water)) {
            let mut land = Land::default();
            for (_, cell) in sim.terrain().land() {
                land.plants += cell.plants().len() as u64;
                for (h, m) in cell.heights().iter().zip(cell.materials()).filter(|(h, _)| **h >= water) {
                    land.dry += 1;
                    land.beach += (*m == Material::Sand && *h < water + 6) as u64;
                    land.highest = land.highest.max(h - water);
                    land.sum += (h - water) as u64;
                }
            }
            self.land = Some((cells, water, land));
        }
        let land = self.land.unwrap().2;
        let (w, h) = sim.terrain().size();
        let wind = sim.wind(Fixed::int(w as i64 / 2), Fixed::int(h as i64 / 2)).strength();
        vec![
            sim.tick() as f64 / TICKS_PER_SECOND as f64,
            cells as f64,
            land.dry as f64,
            land.beach as f64,
            land.highest as f64,
            land.sum as f64 / land.dry.max(1) as f64,
            land.plants as f64,
            sim.vehicles().len() as f64,
            self.distance.round(),
            wind.0 as f64 / Fixed::ONE.0 as f64,
            self.accepted as f64,
            self.refused as f64,
        ]
    }
}

pub struct Played {
    pub session: Session,
    pub samples: Vec<Vec<f64>>,
    /// The checksum at every sample
    pub checks: Vec<(u64, u64)>,
}

/// Plays a scenario from beginning to end through a session, as a person would.
pub fn play(scenario: &Scenario, seed: u64, seconds: u64, keep_log: bool) -> Played {
    let mut session = Session::single_player(scenario.start(seed));
    if keep_log {
        session.keep_log();
    }
    let mut players = scenario.players(seed);
    let mut tally = Tally::default();
    let (mut samples, mut checks) = (vec![], vec![]);
    let every = (scenario.sample_every * TICKS_PER_SECOND as u64).max(1);
    let ticks = seconds * TICKS_PER_SECOND as u64;
    let until = scenario.until.as_ref().map(|(m, v)| (METRICS.iter().position(|n| n == m).unwrap(), *v));
    for tick in 0..=ticks {
        if tick.is_multiple_of(every) || tick == ticks {
            let sample = tally.sample(session.sim());
            let enough = until.is_some_and(|(i, v)| sample[i] >= v);
            samples.push(sample);
            if keep_log {
                checks.push((tick, session.sim().checksum()));
            }
            if enough || tick == ticks {
                break;
            }
        }
        for (_, c) in scenario.commands.iter().filter(|(t, _)| *t == tick) {
            session.send(c.clone());
        }
        let me = session.player();
        let wanted: Vec<Command> = players.iter_mut().flat_map(|p| p.act(session.sim(), me)).collect();
        wanted.into_iter().for_each(|c| {
            session.send(c);
        });
        session.step();
        tally.after(session.sim());
    }
    Played { session, samples, checks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scenarios_that_come_with_the_game_can_be_read() {
        for file in std::fs::read_dir("../../scenarios").unwrap() {
            Scenario::read(&file.unwrap().path()).unwrap();
        }
    }

    #[test]
    fn a_run_is_the_same_every_time_and_stops_when_told() {
        let s: Scenario =
            ron::from_str("(scripts: [Traffic(cars: 5)], sample_every: 1, until: Some((\"vehicles\", 5.0)))").unwrap();
        let (a, b) = (play(&s, 4, 30, true), play(&s, 4, 30, true));
        assert_eq!((&a.samples, &a.checks), (&b.samples, &b.checks));
        assert_eq!(a.samples.last().unwrap()[7], 5.0);
        assert!(a.samples.len() < 5);
        assert_eq!(a.samples[0].len(), METRICS.len());
        assert_ne!(a.checks, play(&s, 5, 30, true).checks);
    }
}
