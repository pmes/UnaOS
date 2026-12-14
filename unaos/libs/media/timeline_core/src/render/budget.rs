// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIARENDER: the caller's memory budget. The renderer asks it before it holds a picture, a working raster or a reverse
//! cache; a face's window minus its image and its decoders' own reference frames is what it passes.

/// Bytes the renderer may hold at once (`None`: no bound, the host's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget(Option<usize>);

impl Budget {
    /// No bound: nothing is ever refused (the host face).
    pub const UNBOUNDED: Budget = Budget(None);

    /// At most `n` bytes held at once.
    pub fn bytes(n: usize) -> Budget {
        Budget(Some(n))
    }

    /// `need` more bytes beside `held`: `Err((need, free))` when they do not fit.
    pub(crate) fn fits(&self, held: usize, need: usize) -> Result<(), (usize, usize)> {
        match self.0 {
            None => Ok(()),
            Some(limit) if held.saturating_add(need) <= limit => Ok(()),
            Some(limit) => Err((need, limit.saturating_sub(held))),
        }
    }

    /// The bytes left beside `held` (`usize::MAX` unbounded).
    pub(crate) fn free(&self, held: usize) -> usize {
        self.0.map_or(usize::MAX, |l| l.saturating_sub(held))
    }
}
