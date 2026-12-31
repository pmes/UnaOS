// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! COPYWATCH: a mounted volume copied whole while the system goes on saving to it (the install's copy of the system volume).
//! The volume's device says what it writes, before the write is sent and again when it is over; the copy takes those stretches
//! again until none is left. What it then has is the volume at one instant, at worst with a write under way: what a lost power
//! supply leaves, which UnaFS mounts as the old tree or the new one.
use crate::drivers::masklock::MaskedMutex;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::{Acquire, Release}};

/// Sectors a mark stands for.
pub const STRETCH: u64 = 128;
/// Rounds after which the volume is written faster than it is copied.
pub const ROUNDS: usize = 100;

struct Marks {
    first: u64,
    sectors: u64,
    bits: Vec<u64>,
}

static ON: AtomicBool = AtomicBool::new(false);
static MARKS: MaskedMutex<Marks> = MaskedMutex::new(Marks { first: 0, sectors: 0, bits: Vec::new() });

fn mark(lba: u64, n: u64) {
    if ON.load(Acquire) && n != 0 {
        mark_locked(lba, n);
    }
}

/// The watch may have ended since [`mark`] saw it on: asked again under the lock, where it ends.
fn mark_locked(lba: u64, n: u64) {
    let mut m = MARKS.lock();
    if !ON.load(Acquire) {
        return;
    }
    let (from, to) = (lba.max(m.first), lba.saturating_add(n).min(m.first + m.sectors));
    if from < to {
        for s in (from - m.first) / STRETCH..=(to - 1 - m.first) / STRETCH {
            if let Some(w) = m.bits.get_mut((s / 64) as usize) {
                *w |= 1 << (s % 64);
            }
        }
    }
}

/// `n` sectors at `lba` are about to be written, and have been when this is dropped. Which disk is not asked: a stretch too many
/// is copied once more and no harm.
#[must_use = "the end of the write is marked when this is dropped"]
pub struct Writing(u64, u64);

pub fn writing(lba: u64, bytes: usize) -> Writing {
    let n = (bytes as u64).div_ceil(512);
    mark(lba, n);
    Writing(lba, n)
}

impl Drop for Writing {
    fn drop(&mut self) {
        mark(self.0, self.1);
    }
}

/// One copy's watch over the volume it reads.
pub struct Watch(());

impl Watch {
    /// `None`: another copy is under way, or there is no memory.
    pub fn over(first: u64, sectors: u64) -> Option<Watch> {
        let words = usize::try_from(sectors.div_ceil(STRETCH * 64)).ok()?;
        let mut bits = Vec::new();
        bits.try_reserve_exact(words).ok()?;
        bits.resize(words, 0);
        let mut m = MARKS.lock();
        if ON.load(Acquire) {
            return None;
        }
        *m = Marks { first, sectors, bits };
        ON.store(true, Release);
        Some(Watch(()))
    }

    /// The stretches written since the last call, as offsets from the first sector with their lengths; they are forgotten.
    pub(crate) fn take(&self) -> Option<Vec<(u64, u64)>> {
        let mut clean = Vec::new();
        clean.try_reserve_exact(MARKS.lock().bits.len()).ok()?;
        clean.resize(clean.capacity(), 0u64);
        let (sectors, bits) = {
            let mut m = MARKS.lock();
            clean.truncate(m.bits.len());
            (m.sectors, core::mem::replace(&mut m.bits, clean))
        };
        let mut v = Vec::new();
        for (w, word) in bits.iter().enumerate().filter(|(_, w)| **w != 0) {
            for b in (0..64).filter(|b| word & (1 << b) != 0) {
                let at = (w as u64 * 64 + b) * STRETCH;
                v.try_reserve(1).ok()?;
                v.push((at, STRETCH.min(sectors - at)));
            }
        }
        Some(v)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let old = {
            let mut m = MARKS.lock();
            ON.store(false, Release);
            core::mem::replace(&mut *m, Marks { first: 0, sectors: 0, bits: Vec::new() })
        };
        drop(old); // its memory is given back outside the lock
    }
}

pub enum Failed<E> {
    Copy(E),
    /// Written faster than copied, for [`ROUNDS`] rounds.
    Restless,
    NoMemory,
}

/// After the whole volume was copied once under `watch`: `copy` (offset, sectors) again what was written meanwhile, until nothing
/// was. The rounds and the sectors that took.
pub fn settle<E>(watch: &Watch, mut copy: impl FnMut(&[(u64, u64)]) -> Result<(), E>) -> Result<(usize, u64), Failed<E>> {
    let mut again = 0;
    for round in 0..ROUNDS {
        let v = watch.take().ok_or(Failed::NoMemory)?;
        if v.is_empty() {
            return Ok((round, again));
        }
        copy(&v).map_err(Failed::Copy)?;
        again += v.iter().map(|x| x.1).sum::<u64>();
    }
    Err(Failed::Restless)
}

/// A volume in memory, saved to while it is copied: behind the copy, ahead of it, across two stretches, and during the rounds.
/// `:: COPYWATCH: saves=5 same=1 rounds=3 unwatched_same=0 restless=1 second_watch=refused late_write=ok -> PASS ::`
#[cfg(feature = "witness")]
pub fn leg() {
    use core::cell::RefCell;
    const N: u64 = 20 * STRETCH + 7;
    const FIRST: u64 = 1 << 52; // no disk has it: the system's own saves meanwhile mark nothing here
    let run = |watched: bool, endless: bool| {
        let src = RefCell::new(alloc::vec![0u8; N as usize]);
        let mut dst = alloc::vec![0u8; N as usize];
        let saves = RefCell::new(0u8);
        let save = |at: u64, n: u64| {
            let _w = watched.then(|| writing(FIRST + at, n as usize * 512));
            *saves.borrow_mut() += 1;
            src.borrow_mut()[at as usize..(at + n) as usize].fill(*saves.borrow());
        };
        let watch = Watch::over(FIRST, N)?;
        let second = Watch::over(FIRST, N).is_none();
        for s in 0..=20 {
            let (a, b) = ((s * STRETCH) as usize, ((s + 1) * STRETCH).min(N) as usize);
            dst[a..b].copy_from_slice(&src.borrow()[a..b]);
            match s {
                5 => save(10, 1),                 // behind
                9 => save(15 * STRETCH, 4),       // ahead
                20 => save(8 * STRETCH - 1, 2),   // across two
                _ => {}
            }
        }
        let mut round = 0;
        let r = settle(&watch, |v| {
            for &(at, n) in v {
                let (a, b) = (at as usize, (at + n) as usize);
                dst[a..b].copy_from_slice(&src.borrow()[a..b]);
            }
            round += 1;
            if round < 3 || endless {
                save(N - 1, 1); // a save after the round read it
            }
            Ok::<(), ()>(())
        });
        let same = dst == *src.borrow();
        let n = *saves.borrow();
        Some((same, r.ok().map(|x| x.0), n, second))
    };
    let (good, blind, restless) = (run(true, false), run(false, false), run(true, true));
    // A writer that saw the watch on, and got the lock when it was over: it marks nothing, and it is no panic.
    let late = Watch::over(FIRST, N).map(drop).is_some() && {
        mark_locked(FIRST, 1);
        MARKS.lock().bits.is_empty()
    };
    let ok = late && good == Some((true, Some(3), 5, true)) && blind.is_some_and(|b| !b.0) && restless.is_some_and(|r| r.1.is_none());
    let g = good.unwrap_or((false, None, 0, false));
    serial_println!(
        ":: COPYWATCH: saves={} same={} rounds={} unwatched_same={} restless={} second_watch={} late_write={} -> {} ::",
        g.2, g.0 as u8, g.1.unwrap_or(0), blind.is_none_or(|b| b.0) as u8, restless.is_some_and(|r| r.1.is_none()) as u8,
        if g.3 { "refused" } else { "given" }, if late { "ok" } else { "FAIL" }, if ok { "PASS" } else { "FAIL" }
    );
}
