// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: what a STEP file may ask of its reader (LEDGER SR2083).
//!
//! An instance is a few bytes to name and may be named from any number of places: a shell, a face and a loop that each say one
//! thing two thousand times are 66 KB and 8,000 million edges. Three limits the caller states, and one running count of a document.
//! TO BE SWAPPED for the house meter (the bench's, one crate) once its sha is given.

use crate::Refusal;
use core::cell::Cell;

/// What one document may use. There is no default: who opens it states its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The faces it is read into.
    pub max_faces: u64,
    /// The bytes held at once of what is read (the text and its table are the caller's and linear in it).
    pub max_bytes: u64,
    /// The steps: a control point or a knot gone over is one, an instance visited [`VISIT`]. Each byte of the text allows
    /// [`WORK_A_BYTE`] more, so a file of any size is read and a small one ends.
    pub max_work: u64,
}

impl Budget {
    /// A desktop's room. The largest a person opens is a car's or a plant's half a gigabyte: a million faces, some ten million visits,
    /// 0.7 GB: four times that. The work is a million visits, or a spline of 12,000 control points followed along its length three times,
    /// beyond what the bytes allow.
    pub const fn for_host() -> Budget {
        Budget { max_faces: 1 << 22, max_bytes: 4 << 30, max_work: 1 << 32 }
    }
}

/// The limit a document went over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Faces,
    Bytes,
    Work,
}

/// An instance visited, in steps. With [`WORK_A_BYTE`] a file may be visited once for every four of its bytes; one that names each
/// thing where it is used is visited once for every fifty.
pub(crate) const VISIT: u64 = 4096;
/// The steps a byte of the text allows.
pub(crate) const WORK_A_BYTE: u64 = 1024;
/// What a visit leaves behind at most, over a face's or an edge's visits: its record here and its part of the Brep.
const KEPT: u64 = 64;

/// The one count of a document. (Shared by the reader's `&self` methods, hence the cells.)
pub(crate) struct Meter {
    budget: Budget,
    faces: Cell<u64>,
    bytes: Cell<u64>,
    left: Cell<u64>,
}

impl Meter {
    pub fn new(budget: Budget, text: usize) -> Meter {
        let left = budget.max_work.saturating_add((text as u64).saturating_mul(WORK_A_BYTE));
        Meter { budget, faces: Cell::new(0), bytes: Cell::new(0), left: Cell::new(left) }
    }
    pub fn work(&self, n: u64) -> Result<(), Refusal> {
        self.left.set(self.left.get().checked_sub(n).ok_or(Refusal::Over(Over::Work))?);
        Ok(())
    }
    pub fn hold(&self, n: u64) -> Result<(), Refusal> {
        self.bytes.set(self.bytes.get().saturating_add(n));
        if self.bytes.get() > self.budget.max_bytes { Err(Refusal::Over(Over::Bytes)) } else { Ok(()) }
    }
    /// Whether `n` bytes that are held for a moment, and let go before the next such, are there beside what is kept (LEDGER SR2112).
    pub fn fits(&self, n: u64) -> Result<(), Refusal> {
        if self.bytes.get().saturating_add(n) > self.budget.max_bytes { Err(Refusal::Over(Over::Bytes)) } else { Ok(()) }
    }
    /// An instance of `records` partial records is about to be read.
    pub fn visit(&self, records: usize) -> Result<(), Refusal> {
        self.hold(KEPT)?;
        self.work(VISIT + 32 * records as u64)
    }
    pub fn face(&self) -> Result<(), Refusal> {
        self.faces.set(self.faces.get() + 1);
        if self.faces.get() > self.budget.max_faces { Err(Refusal::Over(Over::Faces)) } else { Ok(()) }
    }
}
