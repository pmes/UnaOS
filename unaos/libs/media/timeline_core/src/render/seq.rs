// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIARENDER: the image-sequence road, moved from Stria's render (`seq_frame_hold`, `seq_frame`, `seq_file`,
//! `Seq::present`, `hold_step`, `upfail`, `seq_hold_more`). The pick (tick -> file at the reel's rate, the canvas of an
//! animated file, the hold walk over usable files, its bound) is timeline_core's `seq` rules; the face reads, decodes,
//! stamps, keeps and records skipped files ([`Source::seq_read`] and its neighbours) and words a missing or bad file.

use super::video::Shot;
use super::{Error, SeqFacts, Source};
use crate::{seq, SourceId, Timeline};

/// The file source tick `src_t` names before any hole policy (`None` before the reel or past its last file).
fn own_file(q: &SeqFacts, src_t: i64) -> Option<u64> {
    u64::try_from(src_t).ok().and_then(|k| seq::file_at(q.first, k, q.rate)).filter(|&n| n <= q.last)
}

/// The file the pick shows for source tick `src_t`: its own file, under hold the nearest usable one (down, then up).
fn file<S: Source>(src: &S, id: SourceId, q: &SeqFacts, src_t: i64) -> Result<u64, Error> {
    let n = own_file(q, src_t).ok_or(Error::Short(id))?;
    Ok(if q.hold { seq::hold_pick(n, q.first, q.last, true, |m| src.seq_usable(id, m)) } else { n })
}

/// One pick: the kept canvas of an unchanged file, else the file read.
fn one<S: Source, P>(src: &mut S, id: SourceId, q: &SeqFacts, src_t: i64) -> Result<Shot<P>, Error> {
    let n = file(src, id, q, src_t)?;
    let i = seq::frame_in(q.first, src_t, n, q.rate);
    let (w, h, px) = match src.seq_kept(id, n, i) {
        Some(k) => k,
        None => src.seq_read(id, n, i)?,
    };
    // RENDERGUARD (SR1400): a file is a source picture: its size under MAX_SOURCE_SIDE, its bytes exactly `w * h * 4`
    Shot::rgba_of(id, "sequence file", super::guard::Dims::source(Some(id), w, h), px)
}

/// A read or decode refusal gains the reel's range under hold.
fn upfail(q: &SeqFacts, e: Error) -> Error {
    let tail = alloc::format!("; hold: no usable file in {}..={}", q.first, q.last);
    match e {
        Error::Demux(s) => Error::Demux(s + &tail),
        Error::Decode(s) => Error::Decode(s + &tail),
        e => e,
    }
}

/// Sequence `id`'s picture at source tick `src_t`: under refuse one pick; under hold a failed pick is recorded skipped
/// and picked again while `seq::hold_next` names a next file (bound `seq::HOLD_TRIES`), then refused by name.
pub(crate) fn frame<S: Source, P>(_tl: &Timeline, src: &mut S, id: SourceId, q: SeqFacts, src_t: i64) -> Result<Shot<P>, Error> {
    if !q.hold {
        return one(src, id, &q, src_t);
    }
    let mut tries = 0;
    loop {
        match one(src, id, &q, src_t) {
            Err(e @ (Error::Decode(_) | Error::Demux(_))) if more(src, id, &q, src_t, tries) => {
                let n = file(src, id, &q, src_t)?;
                if !src.seq_exists(id, n) || !src.seq_skip(id, n, &e) {
                    return Err(upfail(&q, e));
                }
                tries += 1;
            }
            r => return r.map_err(|e| if tries < seq::HOLD_TRIES { upfail(&q, e) } else { e }),
        }
    }
}

/// `seq::hold_next` names a next file after `tries` recorded failures.
fn more<S: Source>(src: &S, id: SourceId, q: &SeqFacts, src_t: i64, tries: usize) -> bool {
    let Some(own) = own_file(q, src_t) else { return false };
    seq::hold_next(own, q.first, q.last, true, tries + 1, |m| src.seq_usable(id, m), |m| src.seq_skipped(id, m)).is_some()
}
