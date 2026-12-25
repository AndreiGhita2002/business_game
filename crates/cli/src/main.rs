//! `bg`: runs the game without a window.

mod compare;
mod map;
mod play;
mod scenario;
mod screenshot;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "bg", about = "Runs Business Game without a window")]
struct Args {
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Draws a new world's land from above
    Map {
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// One island of every elevation and biome instead, into a folder
        #[arg(long)]
        sampler: bool,
        /// Draw every nth voxel
        #[arg(long, default_value_t = 1)]
        step: i32,
        out: PathBuf,
    },
    /// Plays a scenario as fast as it goes, and writes down what happened
    Run(play::RunArgs),
    /// Plays a scenario with many seeds at once, a line for each
    Sweep(play::SweepArgs),
    /// Plays a recorded game again and checks that it comes out the same
    Replay { log: PathBuf },
    /// Says which parts of two saved games differ, and how
    Diff { a: PathBuf, b: PathBuf },
    /// How long the simulation takes over things
    Bench,
    /// Draws the world as the game does
    Screenshot(screenshot::Args),
}

fn main() {
    if let Err(e) = run(Args::parse().what) {
        eprintln!("bg: {e}");
        std::process::exit(1);
    }
}

/// Reads a whole file, with its name in the error.
fn read(path: &std::path::Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(what: What) -> Result<(), String> {
    match what {
        What::Screenshot(args) => screenshot::run(&args),
        What::Run(args) => play::run(&args),
        What::Sweep(args) => play::sweep(&args),
        What::Replay { log } => play::replay(&log),
        What::Diff { a, b } => compare::diff(&a, &b),
        What::Bench => compare::bench(),
        What::Map { seed, sampler: false, step, out } => {
            let (w, h, rgb) = map::draw(&sim::Simulation::new(&sim::WorldSettings::new(seed)), step.max(1));
            map::write_png(&out, w, h, &rgb)
        }
        What::Map { seed, sampler: true, step, out } => {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            for (i, sim) in map::sampler(seed as u32).iter().enumerate() {
                let (w, h, rgb) = map::draw(sim, step.max(1));
                map::write_png(&out.join(format!("{i}.png")), w, h, &rgb)?;
            }
            Ok(())
        }
    }
}
