//! Islands on their way, and long work done a little at a time.
//!
//! Growing a large island takes far longer than there is between two pictures.
//! So one that is placed appears a fixed number of ticks later, the same on
//! every machine, and each machine does the work whenever it has time until
//! then. An `async fn` is a function that can be stopped halfway, which is all
//! it is used for: there are no threads here, and nothing is waited for.

use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use serde::{Deserialize, Serialize};

use crate::{Cell, CellPos, IslandSpec, island_footprint};

/// How much is done between two stops, in columns gone over once. About a
/// millisecond natively and a few in the browser.
const SLICE: i32 = 1 << 16;

/// Counts work, and stops when there has been enough of it.
#[derive(Default)]
pub(crate) struct Pace(i32);

struct Stop(bool);

impl Future for Stop {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _: &mut Context) -> Poll<()> {
        if std::mem::replace(&mut self.0, true) { Poll::Ready(()) } else { Poll::Pending }
    }
}

impl Pace {
    pub(crate) async fn spend(&mut self, work: i32) {
        self.0 += work;
        if self.0 >= SLICE {
            self.0 = 0;
            Stop(false).await;
        }
    }
}

/// An island being grown, in the order of its footprint's cells.
pub(crate) enum Grower {
    Busy(Pin<Box<dyn Future<Output = Vec<Cell>> + Send>>),
    Done(Vec<Cell>),
}

impl Grower {
    pub(crate) fn new(spec: IslandSpec, water: u16) -> Grower {
        Grower::Busy(Box::pin(crate::island::grow(spec, water)))
    }

    /// Does one slice, and says whether that was the last.
    pub(crate) fn work(&mut self) -> bool {
        if let Grower::Busy(job) = self
            && let Poll::Ready(cells) = job.as_mut().poll(&mut Context::from_waker(Waker::noop()))
        {
            *self = Grower::Done(cells);
        }
        matches!(self, Grower::Done(_))
    }

    pub(crate) fn finish(mut self) -> Vec<Cell> {
        while !self.work() {}
        let Grower::Done(cells) = self else { unreachable!() };
        cells
    }
}

/// An island that was placed and is not there yet. Its cells are taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrowingIsland {
    pub cell: CellPos,
    pub spec: IslandSpec,
    /// How high the water was when it was placed
    pub(crate) water: u16,
    /// The tick that puts it in the world
    pub ready: u64,
}

impl GrowingIsland {
    pub fn cells(&self) -> impl Iterator<Item = CellPos> {
        let at = self.cell;
        island_footprint(&self.spec).cells.into_iter().map(move |c| CellPos { x: at.x + c.x, y: at.y + c.y })
    }
}

/// The work done so far on the islands on their way. Not part of the world, as
/// how far it has come differs between machines. A copy starts over.
#[derive(Default)]
pub(crate) struct Nursery(Vec<(GrowingIsland, Grower)>);

impl Clone for Nursery {
    fn clone(&self) -> Nursery {
        Nursery::default()
    }
}

impl Nursery {
    fn grower(&mut self, island: &GrowingIsland) -> usize {
        self.0.iter().position(|(i, _)| i == island).unwrap_or_else(|| {
            self.0.push((island.clone(), Grower::new(island.spec, island.water)));
            self.0.len() - 1
        })
    }

    /// Does a slice of `island`, and says whether it is finished.
    pub(crate) fn work(&mut self, island: &GrowingIsland) -> bool {
        let i = self.grower(island);
        self.0[i].1.work()
    }

    pub(crate) fn is_done(&self, island: &GrowingIsland) -> bool {
        self.0.iter().any(|(i, g)| i == island && matches!(g, Grower::Done(_)))
    }

    /// The whole of `island`, however much is left to do.
    pub(crate) fn finish(&mut self, island: &GrowingIsland) -> Vec<Cell> {
        let i = self.grower(island);
        self.0.swap_remove(i).1.finish()
    }
}
