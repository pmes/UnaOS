//! SOME LOADS STAND WHILE THE OTHERS SWING (LEDGER SR1761): the second solve of a study with `cycle=`, its swinging loads alone, and
//! what fea_core's `beside` reads of the two.

use super::*;
use fea_core::{Beside, Cycle, Settled};

/// One body's answer: read both ways of swinging at once, for changing `cycle=` runs nothing again.
#[derive(Clone, Debug, PartialEq)]
pub struct SwingAnswer {
    /// Swinging both ways, and on and off; None within: no place is left to read.
    read: [Result<Option<Beside>, FeaError>; 2],
    /// The places the swing's own stress does not settle.
    pub settled: Option<Settled>,
    /// The swing's own highest stress is no reliable number.
    pub singular: bool,
    /// The factor on the coarser mesh, when one was checked.
    coarse: [Option<f64>; 2],
    /// FEA-BOLT (SR1842): the one way of swinging it was solved for; None: read both ways.
    pub only: Option<Cycle>,
}

fn way(c: Cycle) -> usize {
    match c {
        Cycle::Reversed => 0,
        Cycle::ZeroToMax => 1,
    }
}

impl SwingAnswer {
    pub fn read(&self, c: Cycle) -> &Result<Option<Beside>, FeaError> {
        &self.read[way(c)]
    }
    pub fn coarse(&self, c: Cycle) -> Option<f64> {
        self.coarse[way(c)]
    }
    pub(super) fn factors(&self) -> [Option<f64>; 2] {
        [0, 1].map(|k| self.read[k].as_ref().ok()?.as_ref()?.fatigue.factor)
    }
    pub fn checked(&mut self, coarse: [Option<f64>; 2]) {
        self.coarse = coarse;
    }

    /// `all` and `swing` one body's two answers on its mesh, each with its places.
    pub(super) fn new(m: &material_core::Material, st: &Study, all: (&StudyResult, Option<&Settled>), swing: (&StudyResult, Option<&Settled>)) -> SwingAnswer {
        let read = [Cycle::Reversed, Cycle::ZeroToMax].map(|c| fea_core::beside(m, c, &st.mesh.nodes, all, swing));
        let own = swing.1.map(|x| x.result(swing.0));
        let singular = fea_core::singular_static(st, own.as_ref().unwrap_or(swing.0)).is_some();
        SwingAnswer { read, settled: swing.1.cloned(), singular, coarse: [None; 2], only: None }
    }
}

impl StudyOut {
    /// The study swings and some of what warms or loads it stands.
    pub fn some_stand(&self) -> bool {
        self.cycle.is_some() && !self.stepped() && (self.stands.contains(&true) || self.support_stands.contains(&true) || !self.heats.is_empty())
    }
}
