// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, "CAD viewing, editing, and CAM/Slicing"), seam shared-core — a part cut from more than one side (MAKE-SIDES,
//! LEDGER SR1964): what the sides before one have left it to start from.
//!
//! Every side has a frame of its own, the machine's as the part stands on it. [`Carry`] takes a point of one side into another's. The metal
//! a later side starts from is the first side's stock less every sweep of every move made since, each worked out at the node itself,
//! carried back into the side the move was made in ([`crate::sim`]). Nothing is read off an earlier lattice, so nothing is blurred by the
//! turn: the distances are as exact as the first side's own.

use alloc::string::String;

use crate::geom::Vec3;
use crate::machine::Machine;
use crate::program::Program;
use crate::verify::Setup;

/// A point of one side as another side has it: a turn and a shift. `x`, `y` and `z` are where the axes go, `o` where 0 goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry {
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Carry {
    pub fn there(&self, p: Vec3) -> Vec3 {
        self.o + self.x * p.x + self.y * p.y + self.z * p.z
    }
    pub fn back(&self, p: Vec3) -> Vec3 {
        let q = p - self.o;
        Vec3::new(q.dot(self.x), q.dot(self.y), q.dot(self.z))
    }
    /// Whether it turns and shifts and does nothing else.
    pub(crate) fn rigid(&self) -> bool {
        let one = |v: f64, w: f64| libm::fabs(v - w) < 1e-9;
        one(self.x.dot(self.x), 1.0) && one(self.y.dot(self.y), 1.0) && one(self.x.dot(self.y), 0.0) && (self.x.cross(self.y) - self.z).dot(self.x.cross(self.y) - self.z) < 1e-18
    }
}

/// A side that was run before the one at hand: its program on its machine as it stood there, and `to`, this side's points as that one had
/// them. The first one's machine has the stock.
#[derive(Clone, Copy, Debug)]
pub struct Before<'a> {
    pub program: &'a Program,
    pub machine: &'a Machine,
    pub setup: &'a Setup,
    pub to: Carry,
}

/// What a later side stands on: the sides before it, in order, and what is taken for granted of them and of the turning over, a sentence
/// each. A check of a later side without a sentence is refused: it would pass for a first side's.
#[derive(Clone, Copy, Debug, Default)]
pub struct After<'a> {
    pub before: &'a [Before<'a>],
    pub said: &'a [String],
}
