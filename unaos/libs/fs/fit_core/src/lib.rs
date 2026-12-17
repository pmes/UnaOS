// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FIT CHECK'S RULE (R141: a big job checks before it starts). CHARTER: Amber Bytes — shared-core.
//!
//! STRIAEXPORT-FIT (LEDGER SR1459): the O(1) part of usage_core's fit check, a leaf with no dependencies: what a job
//! needs in blocks with the file system's own charges ([`Costs`], [`need_blocks`]), the answer against the free
//! blocks ([`verdict`]), and the plain words a person reads for it ([`verdict_words`], [`size`], [`blocks`]). The
//! options a person has (the Trash, kept versions, old items) need the usage model and stay in usage_core, which
//! re-exports everything here and calls this rule: there is ONE rule.
//!
//! Conservative, never optimistic: a need rounds UP to whole blocks and adds the file system's own margins; an
//! unknown size is `Unknown`, never "fits".

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::format;
use alloc::string::String;

/// What the file system charges, in its own unit (R4: the adapter's facts, never this crate's constants).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Costs {
    /// Bytes per block.
    pub unit: u64,
    /// Blocks one more file costs beyond its contents (UnaFS: its inode block).
    pub per_file_blocks: u64,
    /// The margin the file system's own room check adds to a write (UnaFS `write_data`: `need = blocks + 1`).
    pub write_margin: u64,
}

/// What a job needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// `bytes` of contents in `files` new files.
    Bytes { bytes: u64, files: u64 },
    /// The job cannot estimate its size.
    Unknown,
}

/// The verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fits { need: u64, free: u64, free_after: u64 },
    Short { need: u64, free: u64, short_by: u64 },
    /// The job's size is not known.
    Unknown { free: u64 },
    /// The volume's free space was not read (a host folder: S2).
    FreeNotRead,
}

/// What `need` needs in blocks, with the file system's charges and `margin_blocks` the caller adds.
pub fn need_blocks(costs: Costs, need: Need, margin_blocks: u64) -> Option<u64> {
    match need {
        Need::Bytes { bytes, files } => Some(
            bytes
                .div_ceil(costs.unit.max(1))
                .saturating_add(files.saturating_mul(costs.per_file_blocks))
                .saturating_add(costs.write_margin)
                .saturating_add(margin_blocks),
        ),
        Need::Unknown => None,
    }
}

/// The answer for `need` against `free` blocks (`None` = not read).
pub fn verdict(free: Option<u64>, costs: Costs, need: Need, margin_blocks: u64) -> Verdict {
    let Some(free) = free else { return Verdict::FreeNotRead };
    let Some(need) = need_blocks(costs, need, margin_blocks) else { return Verdict::Unknown { free } };
    if need <= free { Verdict::Fits { need, free, free_after: free - need } } else { Verdict::Short { need, free, short_by: need - free } }
}

/// The sentence when the free space was not read.
pub const FREE_NOT_READ: &str = "This computer's free space was not read.";

/// A byte count as a person reads it: "512 bytes", "12 KB", "4.5 MB", "700 MB", "1 GB", "2.1 GB" (one decimal
/// under ten, none when it is 0). Sizes are decimal (1 KB = 1000 bytes), as a file list shows them.
pub fn size(bytes: u64) -> String {
    const K: u64 = 1000;
    if bytes < K {
        return if bytes == 1 { String::from("1 byte") } else { format!("{bytes} bytes") };
    }
    let units = [("KB", K), ("MB", K * K), ("GB", K * K * K), ("TB", K * K * K * K)];
    let mut pick = units[0];
    for u in units {
        if bytes >= u.1 {
            pick = u;
        }
    }
    let (name, div) = pick;
    // tenths, rounded half up
    let tenths = (bytes as u128 * 10 + div as u128 / 2) / div as u128;
    if name == "KB" || tenths >= 100 || tenths % 10 == 0 {
        let whole = (tenths + 5) / 10;
        format!("{whole} {name}")
    } else {
        format!("{}.{} {name}", tenths / 10, tenths % 10)
    }
}

/// `blocks` of `unit` bytes, as a size.
pub fn blocks(n: u64, unit: u64) -> String {
    size(n.saturating_mul(unit))
}

/// The title and the body a person reads for `v` (`unit`: bytes per block).
pub fn verdict_words(v: Verdict, unit: u64) -> (String, String) {
    let sz = |n: u64| blocks(n, unit);
    match v {
        Verdict::Fits { need, free, free_after } => (
            String::from("There is room for this."),
            format!("This needs {}. {} is free; {} will be left.", sz(need), sz(free), sz(free_after)),
        ),
        Verdict::Short { need, free, short_by } => (
            String::from("There is not enough room for this."),
            format!("This needs {}. {} is free: {} more is needed.", sz(need), sz(free), sz(short_by)),
        ),
        Verdict::Unknown { free } => (
            String::from("The size of this is not known in advance."),
            format!("{} is free. If it runs out, the job stops and says how far it got.", sz(free)),
        ),
        Verdict::FreeNotRead => (String::from("Free space unknown."), String::from(FREE_NOT_READ)),
    }
}
