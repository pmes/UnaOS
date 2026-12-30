// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D), seam shared-core — what a file may ask of its reader (LEDGER SR2082).
//!
//! A 3MF names one mesh from many places, and a place may be made of places: 381 bytes say ten to the eleventh parts. Three limits
//! the caller states, asked before each part is made. TO BE SWAPPED for the house meter (the bench's, one crate) once its sha is
//! given: the limits, the one running count of a document and the kinds of refusal are its own.

/// What one document may use. There is no default: who opens it states its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// The parts it is read into.
    pub max_parts: u64,
    /// The bytes of their meshes, held at once.
    pub max_bytes: u64,
    /// The steps: a vertex or a triangle copied is one, an object visited [`VISIT`].
    pub max_work: u64,
}

impl Budget {
    /// A desktop's room. The largest a person opens is an assembly of some 10,000 parts, or a print plate of a hundred copies of a
    /// model of 100,000 triangles (240 MB of meshes, 15 million steps): four times each, at least.
    pub const fn for_host() -> Budget {
        Budget { max_parts: 1 << 16, max_bytes: 1 << 30, max_work: 1 << 26 }
    }
}

/// An object visited, in steps: it is looked up by its number and its place is multiplied out. The host's work is a million of them.
pub(crate) const VISIT: u64 = 64;

/// The limit a document went over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Parts,
    Bytes,
    Work,
}

/// The budget and the one count of a document against it.
pub(crate) struct Meter {
    budget: Budget,
    parts: u64,
    bytes: u64,
    work: u64,
}

impl Meter {
    pub fn new(budget: Budget) -> Meter {
        Meter { budget, parts: 0, bytes: 0, work: 0 }
    }
    /// `n` steps are about to be taken.
    pub fn work(&mut self, n: u64) -> Result<(), Over> {
        self.work = self.work.saturating_add(n);
        if self.work > self.budget.max_work { Err(Over::Work) } else { Ok(()) }
    }
    /// A part of `vertices` and `triangles` is about to be made.
    pub fn part(&mut self, vertices: usize, triangles: usize) -> Result<(), Over> {
        self.parts += 1;
        self.bytes = self.bytes.saturating_add((size_of::<crate::threemf::Part>() + vertices * 24 + triangles * 12) as u64);
        if self.parts > self.budget.max_parts {
            return Err(Over::Parts);
        }
        if self.bytes > self.budget.max_bytes {
            return Err(Over::Bytes);
        }
        self.work(vertices as u64 + triangles as u64)
    }
}
