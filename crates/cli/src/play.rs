//! `bg run`, `bg sweep` and `bg replay`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use sim::{Simulation, StampedCommand, TICKS_PER_SECOND};

use crate::scenario::{METRICS, Scenario, play};
use crate::{read, write};

#[derive(clap::Args)]
pub struct RunArgs {
    scenario: PathBuf,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Of game time, instead of what the scenario says
    #[arg(long)]
    seconds: Option<u64>,
    /// Where the samples go: .csv or .json. To the terminal if left out.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Keep every command, for bg replay
    #[arg(long)]
    log: Option<PathBuf>,
    /// Save the game as it ends, to open in the game or with bg screenshot
    #[arg(long)]
    save: Option<PathBuf>,
}

#[derive(clap::Args)]
pub struct SweepArgs {
    scenario: PathBuf,
    /// Like 1..500, both ends included, or 3,7,12
    #[arg(long, default_value = "1..100")]
    seeds: String,
    #[arg(long)]
    seconds: Option<u64>,
    /// .csv or .json. To the terminal if left out.
    #[arg(long)]
    out: Option<PathBuf>,
    /// A line for every sample, not only the last of each seed
    #[arg(long)]
    all: bool,
    /// How many to run at a time. One a core if left out.
    #[arg(long)]
    jobs: Option<usize>,
}

/// A recorded game: how it began, all that was done, and what it came to.
#[derive(Serialize, Deserialize)]
struct Log {
    rules: u32,
    start: Vec<u8>,
    commands: Vec<StampedCommand>,
    checks: Vec<(u64, u64)>,
}

fn seeds(text: &str) -> Result<Vec<u64>, String> {
    let number = |t: &str| t.trim().parse::<u64>().map_err(|_| format!("{t} is not a seed"));
    match text.split_once("..") {
        Some((a, b)) => {
            let (a, b) = (number(a)?, number(b.trim_start_matches('='))?);
            if a > b || b - a >= 1_000_000 {
                return Err("seeds go from low to high, at most a million".into());
            }
            Ok((a..=b).collect())
        }
        None => text.split(',').map(number).collect(),
    }
}

/// The samples as text, each with the seed it came from.
fn table(rows: &[(u64, Vec<f64>)], json: bool) -> String {
    let value = |v: f64| if v.fract() == 0.0 { format!("{v}") } else { format!("{v:.3}") };
    if json {
        let row = |(seed, r): &(u64, Vec<f64>)| {
            let fields: Vec<_> = METRICS.iter().zip(r).map(|(n, v)| format!("\"{n}\": {}", value(*v))).collect();
            format!("  {{\"seed\": {seed}, {}}}", fields.join(", "))
        };
        return format!("[\n{}\n]\n", rows.iter().map(row).collect::<Vec<_>>().join(",\n"));
    }
    let mut out = format!("seed,{}\n", METRICS.join(","));
    for (seed, r) in rows {
        out += &format!("{seed},{}\n", r.iter().map(|v| value(*v)).collect::<Vec<_>>().join(","));
    }
    out
}

fn put(rows: &[(u64, Vec<f64>)], out: &Option<PathBuf>) -> Result<(), String> {
    let json = out.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e == "json"));
    let text = table(rows, json);
    match out {
        Some(path) => write(path, text.as_bytes()),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}

pub fn run(args: &RunArgs) -> Result<(), String> {
    let scenario = Scenario::read(&args.scenario)?;
    let seconds = args.seconds.unwrap_or(scenario.seconds);
    let start = Instant::now();
    let played = play(&scenario, args.seed, seconds, args.log.is_some());
    let took = start.elapsed().as_secs_f64();
    let sim = played.session.sim();
    eprintln!("{} ticks in {took:.2} s, checksum {:016x}", sim.tick(), sim.checksum());
    if let Some(path) = &args.log {
        let log = Log {
            rules: sim::SAVE_VERSION,
            start: sim::save(&scenario.start(args.seed), &[]),
            commands: played.session.log().to_vec(),
            checks: played.checks,
        };
        write(path, &postcard::to_allocvec(&log).map_err(|e| e.to_string())?)?;
    }
    if let Some(path) = &args.save {
        write(path, &played.session.save())?;
    }
    put(&played.samples.into_iter().map(|s| (args.seed, s)).collect::<Vec<_>>(), &args.out)
}

pub fn sweep(args: &SweepArgs) -> Result<(), String> {
    let scenario = Scenario::read(&args.scenario)?;
    let seeds = seeds(&args.seeds)?;
    let seconds = args.seconds.unwrap_or(scenario.seconds);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let jobs = args.jobs.unwrap_or(cores).clamp(1, seeds.len().max(1));
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|threads| {
        for _ in 0..jobs {
            threads.spawn(|| {
                while let Some(seed) = seeds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut samples = play(&scenario, *seed, seconds, false).samples;
                    if !args.all {
                        samples.drain(..samples.len() - 1);
                    }
                    done.lock().unwrap().extend(samples.into_iter().map(|s| (*seed, s)));
                }
            });
        }
    });
    let mut rows = done.into_inner().unwrap();
    // Threads finish in any order, and the file should not depend on it. The
    // sort is stable, so each seed's samples stay as they were.
    rows.sort_by_key(|r| r.0);
    let took = start.elapsed().as_secs_f64();
    let ticks = seeds.len() as u64 * seconds * TICKS_PER_SECOND as u64;
    eprintln!("{} games in {took:.1} s on {jobs} threads, {:.0} ticks a second", seeds.len(), ticks as f64 / took);
    eprintln!("{:<12} {:>12} {:>12} {:>12}", "at the end", "lowest", "mean", "highest");
    let last: Vec<&Vec<f64>> = rows
        .iter()
        .enumerate()
        .filter(|(i, r)| rows.get(i + 1).is_none_or(|n| n.0 != r.0))
        .map(|(_, r)| &r.1)
        .collect();
    for (i, name) in METRICS.iter().enumerate().skip(1) {
        let of = || last.iter().map(|r| r[i]);
        let mean = of().sum::<f64>() / last.len().max(1) as f64;
        let (low, high) = (of().fold(f64::MAX, f64::min), of().fold(f64::MIN, f64::max));
        eprintln!("{name:<12} {low:>12.1} {mean:>12.1} {high:>12.1}");
    }
    put(&rows, &args.out)
}

pub fn replay(path: &Path) -> Result<(), String> {
    let log: Log = postcard::from_bytes(&read(path)?).map_err(|_| format!("{}: not a log", path.display()))?;
    if log.rules != sim::SAVE_VERSION {
        return Err("this log was made by another version of the simulation".into());
    }
    let (mut sim, _) = sim::load(&log.start).map_err(|e| e.to_string())?;
    let checked = follow(&mut sim, &log.commands, &log.checks)?;
    println!("the same at all {checked} checks, up to tick {}", sim.tick());
    Ok(())
}

fn follow(sim: &mut Simulation, commands: &[StampedCommand], checks: &[(u64, u64)]) -> Result<usize, String> {
    let mut left = commands.iter().peekable();
    let mut good = None;
    for (tick, sum) in checks {
        while sim.tick() < *tick {
            let mut now = Vec::new();
            while let Some(c) = left.next_if(|c| c.tick <= sim.tick()) {
                now.push(c.clone());
            }
            sim.step(&now);
        }
        if sim.checksum() != *sum {
            let since = good.map_or("the very start".to_string(), |t| format!("tick {t}"));
            return Err(format!("different at tick {tick}, and last the same at {since}"));
        }
        good = Some(*tick);
    }
    Ok(checks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_of_seeds() {
        assert_eq!(seeds("3..5"), Ok(vec![3, 4, 5]));
        assert_eq!(seeds("7, 2"), Ok(vec![7, 2]));
        assert!(seeds("5..3").is_err() && seeds("x").is_err() && seeds("0..99999999999").is_err());
    }

    #[test]
    fn a_log_replays_and_a_changed_one_is_caught() {
        let s: Scenario =
            ron::from_str("(scripts: [Traffic(cars: 5), Settler(every: 30, most: 1)], sample_every: 1)").unwrap();
        let p = play(&s, 4, 5, true);
        let mut commands = p.session.log().to_vec();
        assert_eq!(follow(&mut s.start(4), &commands, &p.checks), Ok(6));
        commands.remove(3);
        let why = follow(&mut s.start(4), &commands, &p.checks).unwrap_err();
        assert!(why.contains("last the same at tick 0"), "{why}");
    }
}
