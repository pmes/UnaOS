// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1423): the test sources — a file behind the `ReadAt` contract that never offers its bytes
//! as one slice, counts every call and byte, caps each call (a short read), and fails once at a chosen call.

#![allow(dead_code)]

use std::sync::Arc;

use demux_core::Demuxer;

/// A counting source over bytes in hand: DEMUX-TEST-KIT (SR1488), the one kit.
pub use demux_core::testkit::Src;

/// The three opens, over bytes and over a source.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Open,
    Partial,
    Indexed,
}
pub const KINDS: [Kind; 3] = [Kind::Open, Kind::Partial, Kind::Indexed];

pub fn open_vec(k: Kind, b: Vec<u8>) -> Result<Demuxer, demux_core::Error> {
    match k {
        Kind::Open => Demuxer::open(b),
        Kind::Partial => Demuxer::open_partial(b),
        Kind::Indexed => Demuxer::open_indexed(b),
    }
}
pub fn open_src(k: Kind, s: Arc<Src>) -> Result<Demuxer, demux_core::Error> {
    // TABLE-DEFAULT (SR1509) opt-out: this oracle compares a source open's WHOLE table with the bytes open's, line for line
    // (a paged table answers EMPTY by contract); paged == whole is spans_table's
    // STRIATABLECAP (SR1580): the bytes open's table ceiling too, so a refusal reads alike
    let o = demux_core::OpenOptions { paged_table: false, table_max: u64::MAX, ..demux_core::OpenOptions::default() };
    match k {
        Kind::Open => Demuxer::open_at(s, o),
        Kind::Partial => Demuxer::open_partial_at(s, o),
        Kind::Indexed => Demuxer::open_indexed_at(s, o),
    }
}

/// Everything an open says, as text: format, tracks (codec, config, colour, edit, ...), the table, the declared
/// duration, the index, every edit list, the survey, and the editor's two reads at a few times on every track.
pub fn dump(d: &Demuxer) -> String {
    let n = d.tracks().len();
    let mut s = format!(
        "{:?}\n{:?}\n{:?}\n{:?}\n{:?}\nindexed={}\n",
        d.format(),
        d.tracks(),
        d.samples(),
        d.declared_duration_ns(),
        d.index(),
        d.indexed()
    );
    for ti in 0..n {
        s += &format!("edits {ti} {:?}\n", d.edit_list(ti));
        for t in [i64::MIN, 0, 40_000_000, 200_000_000, 1_000_000_000, i64::MAX] {
            let reads: Vec<_> = d.samples_from(ti, t).collect();
            s += &format!("key {ti} {t} {:?} {:?}\n", d.keyframe_before(ti, t), reads);
        }
    }
    s + &format!("{:?}", d.survey())
}

/// An open's answer as text: the dump, or the refusal's words.
pub fn answer(r: &Result<Demuxer, demux_core::Error>) -> String {
    match r {
        Ok(d) => dump(d),
        Err(e) => format!("ERR {e}"),
    }
}
