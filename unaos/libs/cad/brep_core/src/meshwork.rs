//! CHARTER: Vug (CODEX §2, 3D) — shared-core: what meshing a body costs, counted as it goes, forecast before it, and the stop a caller asks for (BREP-MESH-STOP, LEDGER
//! SR1991).
//!
//! THE UNIT is one look: a point tried against a triangle while an ear is cut. What else takes time is counted in the same unit, by what it took beside one on the
//! machine it was measured on: a triangle gone over in a round of flips [`FLIP`], a triangle gone over in a round of halving [`HALVE`], a triangle made
//! and held to its surface [`MADE`]. A count is the same on every machine; how long a look takes is the caller's to say.
//!
//! THE STOP. The counter asks its watch at every face, and whenever [`QUIET`] looks have gone by since it last asked, inside a face too: one ring face a wheel's
//! spokes have cut is nearly all of that wheel's meshing. A watch that answers no ends the meshing with nothing handed out.

/// A triangle in a round of flips; in a round of halving; made and held to its surface: each in looks.
pub(crate) const FLIP: u64 = 10;
pub(crate) const HALVE: u64 = 20;
pub(crate) const MADE: u64 = 10;
/// The most looks between two questions, but for what one triangle takes.
pub const QUIET: u64 = 1_500_000;

/// What one meshing took, in looks: all of it, and the longest stretch between two questions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshWork {
    pub looks: u64,
    pub quiet: u64,
}

/// The watch said no.
pub(crate) struct Stopped;

pub(crate) struct Tally<'w> {
    pub(crate) done: MeshWork,
    since: u64,
    /// What it is all forecast to take.
    all: f64,
    watch: Option<&'w mut dyn FnMut(f64) -> bool>,
}

impl<'w> Tally<'w> {
    pub(crate) fn new(all: u64, watch: Option<&'w mut dyn FnMut(f64) -> bool>) -> Self {
        Tally { done: MeshWork::default(), since: 0, all: all.max(1) as f64, watch }
    }

    /// So many looks taken; the watch asked where it is time.
    #[inline]
    pub(crate) fn did(&mut self, looks: u64) -> Result<(), Stopped> {
        self.done.looks += looks;
        self.since += looks;
        if self.since >= QUIET { self.ask() } else { Ok(()) }
    }

    /// The watch asked, told the share done: under one until all is.
    pub(crate) fn ask(&mut self) -> Result<(), Stopped> {
        self.done.quiet = self.done.quiet.max(self.since);
        self.since = 0;
        let share = (self.done.looks as f64 / self.all).min(0.99);
        if self.watch.as_mut().is_none_or(|w| w(share)) { Ok(()) } else { Err(Stopped) }
    }
}

/// A flat face of n points in so many loops, cut into ears, in looks: half of n x n where the ears come off one after another, and each inner loop's bridge.
pub(crate) fn flat(n: f64, loops: f64) -> f64 {
    n * n * 0.5 + n * (loops - 1.0)
}

/// A round face of n points laid out flat. A wall or a cone, held short one way: its flips. A ring or a ball, held short both ways: fewer flips of the first
/// triangles, and by its area, in steps both ways, all that halving makes. Fitted to the faces of the kept parts, each within a factor of about two and a half.
pub(crate) fn cut(n: f64, loops: f64, area: f64, ball: bool) -> f64 {
    flat(n, loops) + if area > 0.0 { n * n + area * if ball { 1_700.0 } else { 4_000.0 } } else { n * n * 5.0 }
}
