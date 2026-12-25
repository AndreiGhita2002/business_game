use sim::{Command, PlayerId, StampedCommand};

/// Everything that runs on one tick, the same on every machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub commands: Vec<StampedCommand>,
}

/// How commands get to everyone and come back as turns.
pub trait Link {
    fn send(&mut self, now: u64, player: PlayerId, sequence: u32, command: Command);

    /// What runs on `tick`, or `None` while that is not settled yet.
    fn turn(&mut self, tick: u64) -> Option<Turn>;

    /// Commands that have a tick and have not run.
    fn waiting(&self) -> Vec<StampedCommand>;

    fn set_delay(&mut self, _ticks: u32) {}
}

/// Nobody else to agree with: a command runs on the very next tick, or some
/// ticks later when a network is being imitated.
#[derive(Default)]
pub struct Local {
    waiting: Vec<StampedCommand>,
    delay: u32,
}

impl Link for Local {
    fn send(&mut self, now: u64, player: PlayerId, sequence: u32, command: Command) {
        self.waiting.push(StampedCommand { tick: now + self.delay as u64, player, sequence, command });
    }

    fn turn(&mut self, tick: u64) -> Option<Turn> {
        let (due, later) = std::mem::take(&mut self.waiting).into_iter().partition(|c| c.tick <= tick);
        self.waiting = later;
        Some(Turn { commands: due })
    }

    fn waiting(&self) -> Vec<StampedCommand> {
        self.waiting.clone()
    }

    fn set_delay(&mut self, ticks: u32) {
        self.delay = ticks;
    }
}
