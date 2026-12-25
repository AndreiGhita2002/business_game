//! Several machines playing one game in one process, passing nothing between
//! them but bytes, late and out of order. This is the server's whole logic; a
//! real one adds sockets.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use sim::{Checksums, Command, PlayerId, Simulation, StampedCommand};

use crate::{Link, Message, Session, Turn, read_message, write_message};

/// Decides what runs on which tick, and runs the game itself so that it can
/// send it to whoever joins.
pub struct Server {
    sim: Simulation,
    due: Vec<StampedCommand>,
    /// The next number expected of each player. Replayed and invented numbers
    /// are dropped here, so they can never take someone's place in the order.
    expected: BTreeMap<PlayerId, u32>,
    /// The host's own numbers, for the commands the server itself sends
    own_sequence: u32,
}

/// The server speaks as player 0 with numbers from here on, clear of anything
/// that player sends.
const SERVER_SEQUENCE: u32 = 1 << 31;

impl Server {
    pub fn new(sim: Simulation) -> Server {
        Server { sim, due: vec![], expected: BTreeMap::new(), own_sequence: SERVER_SEQUENCE }
    }

    /// Takes a message from the connection that belongs to `player`.
    pub fn receive(&mut self, player: PlayerId, bytes: &[u8]) {
        let Ok(Message::Do { sequence, command }) = read_message(bytes, true) else { return };
        let expected = self.expected.entry(player).or_default();
        if sequence < *expected || sequence >= SERVER_SEQUENCE {
            return;
        }
        *expected = sequence + 1;
        self.due.push(StampedCommand { tick: self.sim.tick(), player, sequence, command });
    }

    /// Lets someone in: they are added on the next tick, and get the game as
    /// it stands now.
    pub fn welcome(&mut self, player: PlayerId, name: &str) -> Vec<u8> {
        let command = Command::AddPlayer { player, name: name.into(), company: None };
        self.due.push(StampedCommand { tick: self.sim.tick(), player: 0, sequence: self.own_sequence, command });
        self.own_sequence += 1;
        write_message(&Message::Welcome { player, game: sim::save(&self.sim, &[]) })
    }

    /// Settles and runs one tick. The bytes go to every client.
    pub fn tick(&mut self) -> Vec<Vec<u8>> {
        let commands = std::mem::take(&mut self.due);
        let tick = self.sim.tick();
        self.sim.step(&commands);
        let mut out = vec![write_message(&Message::Turn { tick, commands })];
        if self.sim.tick().is_multiple_of(20) {
            out.push(write_message(&Message::Check { tick: self.sim.tick(), sums: self.sim.checksums() }));
        }
        out
    }

    pub fn sim(&self) -> &Simulation {
        &self.sim
    }
}

#[derive(Default)]
struct Wire {
    to_server: VecDeque<Vec<u8>>,
    turns: BTreeMap<u64, Turn>,
    checks: VecDeque<(u64, Checksums)>,
}

/// A client's end of a connection.
struct Remote(Rc<RefCell<Wire>>);

impl Link for Remote {
    fn send(&mut self, _: u64, _: PlayerId, sequence: u32, command: Command) {
        self.0.borrow_mut().to_server.push_back(write_message(&Message::Do { sequence, command }));
    }

    fn turn(&mut self, tick: u64) -> Option<Turn> {
        self.0.borrow_mut().turns.remove(&tick)
    }

    fn waiting(&self) -> Vec<StampedCommand> {
        self.0.borrow().turns.values().flat_map(|t| t.commands.clone()).collect()
    }
}

struct Client {
    session: Session,
    wire: Rc<RefCell<Wire>>,
}

/// A server and its clients, with a network in between that is as bad as the
/// `lag` says: every message takes its own time to arrive.
pub struct Lockstep {
    pub server: Server,
    clients: Vec<Client>,
    /// When it arrives, which client it is from or to, and what it says
    up: Vec<(u64, usize, Vec<u8>)>,
    down: Vec<(u64, usize, Vec<u8>)>,
    now: u64,
    lag: u32,
    rng: sim::Rng,
    pub compared: u32,
}

impl Lockstep {
    pub fn new(sim: Simulation, lag: u32) -> Lockstep {
        Lockstep {
            server: Server::new(sim),
            clients: vec![],
            up: vec![],
            down: vec![],
            now: 0,
            lag,
            rng: sim::Rng::new(1, 2),
            compared: 0,
        }
    }

    /// Someone joins, at any point in the game. The first is the host.
    pub fn join(&mut self, name: &str) -> usize {
        let player = self.clients.len() as PlayerId;
        let bytes = if player == 0 {
            write_message(&Message::Welcome { player, game: sim::save(self.server.sim(), &[]) })
        } else {
            self.server.welcome(player, name)
        };
        let Ok(Message::Welcome { player, game }) = read_message(&bytes, false) else { unreachable!() };
        let (sim, _) = sim::load(&game).expect("the server's own save");
        let wire = Rc::<RefCell<Wire>>::default();
        let session = Session::new(sim, player, Box::new(Remote(wire.clone())));
        self.clients.push(Client { session, wire });
        self.clients.len() - 1
    }

    pub fn client(&mut self, i: usize) -> &mut Session {
        &mut self.clients[i].session
    }

    /// One tick's worth of time passes for everyone. An error says who drifted
    /// apart from the server, when, and in what.
    pub fn pass(&mut self) -> Result<(), String> {
        self.now += 1;
        let mut arrival = |now: u64| now + self.rng.below(self.lag + 1) as u64;
        for (i, c) in self.clients.iter().enumerate() {
            // One connection keeps its messages in order, so a later one never
            // arrives before an earlier one
            let mut last = self.up.iter().filter(|m| m.1 == i).map(|m| m.0).max().unwrap_or(0);
            for bytes in c.wire.borrow_mut().to_server.drain(..) {
                last = last.max(arrival(self.now));
                self.up.push((last, i, bytes));
            }
        }
        let now = self.now;
        for (_, from, bytes) in self.up.extract_if(.., |m| m.0 <= now) {
            self.server.receive(self.clients[from].session.player(), &bytes);
        }
        for bytes in self.server.tick() {
            for i in 0..self.clients.len() {
                self.down.push((arrival(now), i, bytes.clone()));
            }
        }
        // Turns are told apart by their tick, so these may well overtake
        for (_, to, bytes) in self.down.extract_if(.., |m| m.0 <= now) {
            let mut wire = self.clients[to].wire.borrow_mut();
            match read_message(&bytes, false).map_err(|e| format!("{e:?}"))? {
                Message::Turn { tick, commands } => drop(wire.turns.insert(tick, Turn { commands })),
                Message::Check { tick, sums } => wire.checks.push_back((tick, sums)),
                other => return Err(format!("nobody should send {other:?} now")),
            }
        }
        for (i, c) in self.clients.iter_mut().enumerate() {
            while c.session.step() {
                if c.session.sim().tick().is_multiple_of(20) {
                    c.session.remember_checksums();
                }
            }
            let mut wire = c.wire.borrow_mut();
            for (tick, sums) in std::mem::take(&mut wire.checks) {
                match c.session.compare(tick, &sums) {
                    Some(parts) if !parts.is_empty() => {
                        return Err(format!("client {i} drifted from the server at tick {tick} in {parts:?}"));
                    }
                    Some(_) => self.compared += 1,
                    // Not there yet
                    None if c.session.sim().tick() < tick => wire.checks.push_back((tick, sums)),
                    None => {}
                }
            }
        }
        Ok(())
    }
}
