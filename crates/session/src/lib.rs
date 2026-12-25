//! Between the simulation and whoever is playing: when ticks run, and which
//! commands run on them.
//!
//! Everything that plays goes through a [`Session`], single player included.
//! Nothing that uses one can tell how the ticks were agreed on, which is what
//! lets a game over a network be another kind of [`Link`] and nothing else.

mod known;
mod link;
mod lockstep;
mod protocol;
mod scripts;

pub use known::{known_game, known_game_total};
pub use link::{Link, Local, Turn};
pub use lockstep::{Lockstep, Server};
pub use protocol::{Message, ProtocolError, RULES_HASH_INPUT, read_message, write_message};
pub use scripts::{Script, Settler, Traffic, loop_over_land};

use std::collections::VecDeque;

use sim::{Checksums, Command, Event, PlayerId, Simulation, StampedCommand};

/// How many past ticks' checksums are kept, to compare with the server's.
const REMEMBERED: usize = 256;
/// The most ticks run in one frame. Past that, time is dropped instead of
/// falling further behind with every frame.
const MOST_AT_ONCE: u32 = 8;

/// A game being played.
pub struct Session {
    sim: Simulation,
    link: Box<dyn Link>,
    player: PlayerId,
    next_sequence: u32,
    /// Sent by this player and not answered yet, oldest first
    pending: VecDeque<(u32, Command)>,
    /// Seconds of game time not yet run
    owed: f64,
    speed: f64,
    history: VecDeque<(u64, Checksums)>,
    /// Every command that has run, when someone wants the game replayed
    log: Option<Vec<StampedCommand>>,
}

impl Session {
    /// A game on this machine alone.
    pub fn single_player(sim: Simulation) -> Session {
        Session::new(sim, 0, Box::new(Local::default()))
    }

    pub fn new(sim: Simulation, player: PlayerId, link: Box<dyn Link>) -> Session {
        Session {
            sim,
            link,
            player,
            next_sequence: 0,
            pending: VecDeque::new(),
            owed: 0.0,
            speed: 1.0,
            history: VecDeque::new(),
            log: None,
        }
    }

    pub fn sim(&self) -> &Simulation {
        &self.sim
    }

    pub fn player(&self) -> PlayerId {
        self.player
    }

    /// Asks for something. The number names it in the [`Event`] that answers.
    pub fn send(&mut self, command: Command) -> u32 {
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.pending.push_back((sequence, command.clone()));
        self.link.send(self.sim.tick(), self.player, sequence, command);
        sequence
    }

    /// What this player has asked for and not been answered on.
    pub fn pending(&self) -> impl Iterator<Item = &Command> {
        self.pending.iter().map(|(_, c)| c)
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// 0 pauses. How fast time passes is not the simulation's business, so
    /// this is no command.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.0, 16.0);
    }

    /// How far time is into the next tick, from 0 to 1, for drawing between
    /// two of them.
    pub fn fraction(&self) -> f32 {
        (self.owed * sim::TICKS_PER_SECOND as f64).clamp(0.0, 1.0) as f32
    }

    /// Runs whatever ticks `seconds` of real time are worth, calling `ran`
    /// after each.
    pub fn advance(&mut self, seconds: f64, mut ran: impl FnMut(&Simulation)) {
        let tick = 1.0 / sim::TICKS_PER_SECOND as f64;
        self.owed += seconds.max(0.0) * self.speed;
        for _ in 0..MOST_AT_ONCE {
            // Rather a game that stands still for a moment than a picture that
            // does, when an island takes longer than it is given
            if self.owed >= tick && self.sim.must_wait() {
                self.sim.tend();
                break;
            }
            if self.owed < tick || !self.step() {
                break;
            }
            self.owed -= tick;
            ran(&self.sim);
        }
        self.owed = self.owed.min(tick);
    }

    /// Gets on with the islands on their way for as long as there is `time`,
    /// which is asked every few milliseconds.
    pub fn tend(&mut self, mut time: impl FnMut() -> bool) {
        while time() && self.sim.tend() {}
    }

    /// Runs the next tick if everyone agrees by now what is in it.
    pub fn step(&mut self) -> bool {
        let Some(turn) = self.link.turn(self.sim.tick()) else { return false };
        self.sim.step(&turn.commands);
        if let Some(log) = &mut self.log {
            log.extend(turn.commands);
        }
        let mine = self.player;
        let answered: Vec<u32> = self
            .sim
            .events()
            .iter()
            .filter_map(|e| match e {
                Event::Accepted { player, sequence } | Event::Rejected { player, sequence, .. } if *player == mine => {
                    Some(*sequence)
                }
                _ => None,
            })
            .collect();
        self.pending.retain(|(s, _)| !answered.contains(s));
        true
    }

    /// Takes note of what the world comes to now, to answer [`Self::compare`].
    pub fn remember_checksums(&mut self) -> Checksums {
        let sums = self.sim.checksums();
        self.history.push_back((self.sim.tick(), sums));
        if self.history.len() > REMEMBERED {
            self.history.pop_front();
        }
        sums
    }

    /// The parts of the world that differ from what another machine had at
    /// `tick`. `None` when that tick was not remembered here.
    pub fn compare(&self, tick: u64, theirs: &Checksums) -> Option<Vec<&'static str>> {
        self.history.iter().find(|(t, _)| *t == tick).map(|(_, ours)| ours.differences(theirs))
    }

    pub fn keep_log(&mut self) {
        self.log.get_or_insert_default();
    }

    pub fn log(&self) -> &[StampedCommand] {
        self.log.as_deref().unwrap_or_default()
    }

    /// The game as bytes, with the commands that have not run yet.
    pub fn save(&self) -> Vec<u8> {
        sim::save(&self.sim, &self.link.waiting())
    }

    /// A single player game from [`Self::save`]'s bytes.
    pub fn load(bytes: &[u8]) -> Result<Session, sim::SaveError> {
        let (sim, waiting) = sim::load(bytes)?;
        let mut session = Session::single_player(sim);
        // Sent again as this player's own, which restamps them
        for c in waiting.into_iter().filter(|c| c.player == 0) {
            session.send(c.command);
        }
        Ok(session)
    }

    /// Holds every command back by this many ticks, to see what the game feels
    /// like over a slow network. Only means something in single player.
    pub fn set_delay(&mut self, ticks: u32) {
        self.link.set_delay(ticks);
    }
}
