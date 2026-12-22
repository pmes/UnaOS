// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THUMB-MKV-READ (LEDGER SR1644): a Matroska track's FIRST samples without the first Cluster's whole table. A film's
//! poster wants one picture; an indexed open answers a packet by loading the Cluster it is in, header by header, and the
//! next Cluster's first blocks for its last durations: 7.7 MB of a 32 MB film for one 0.4 MB picture. [`Demuxer::lead`]
//! reads Cluster headers from the front and stops at the block that makes the count.

use alloc::vec::Vec;

use crate::{Demuxer, Error, Sample, SpanReader, at, mkv};

impl Demuxer {
    /// The first `n` samples of the track at `track_index`, in the file's order, on an open by the index or the head of a
    /// Matroska: where they lie, their keyframe flag and presentation time as every other road gives them; a duration only
    /// where the file states one. Fewer when the track has fewer. The window and the cursor are untouched.
    /// [`Error::Unsupported`] on any other open: its table is in hand (`try_track_samples`).
    pub fn lead(&self, track_index: usize, n: usize) -> Result<Vec<Sample>, Error> {
        let lz = self.lazy.as_ref().ok_or(Error::Unsupported("the lead of an open that holds its table"))?;
        let (SpanReader::Mkv(sp), Some(&(first, _))) = (&lz.reader, lz.spans.first()) else {
            return Err(Error::Unsupported("the lead of an open that is not Matroska"));
        };
        let mut v = mkv::lead(&mut at::Fetch::source(self.store.src(), &self.opts, 0)?, sp, first as usize, track_index, n)?;
        self.finish_span(core::slice::from_mut(&mut v))?;
        Ok(v)
    }
}
