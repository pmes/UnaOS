// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READBACK (SR11116): what was written to a volume is read back from its disk and compared. An install asks it of the system copy.
//!
//! `fsck` reads the volume's structures and never what is in the files, so it passes a copy with a wrong block inside a file. Here
//! every write is noted by a digest of the bytes as they were sent, the latest write of a place in the place of the one before; the
//! source is not read again, it changes meanwhile. The caller has the disk save what it holds first (its flush); a disk may still
//! answer a read from its own memory, and nothing here can tell.
//!
//! The limit: it compares the disk with what was read from the source, once. A source that gives wrong bytes and calls them good is
//! not seen inside a file. The source read a second time, or sums of the files kept in its volume, would show it; neither is built.

use alloc::collections::BTreeMap;

const SECTOR: usize = 512;

/// Sectors read back by one command.
const RUN: u64 = 64;

/// Two contents that differ in one 8-byte word never have the same digest: each step can be undone. Against a disk's faults, not
/// against a person.
fn digest(b: &[u8]) -> u64 {
    b.chunks_exact(8).fold(0x9E37_79B9_7F4A_7C15, |h, w| {
        (h ^ u64::from_le_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]])).wrapping_mul(0xD6E8_FEB8_6659_FD93).rotate_left(29)
    })
}

/// What was sent, in pieces of `unit` sectors counted from `first`.
pub struct Sent {
    first: u64,
    unit: u64,
    /// Piece -> (its sectors, their digest). Only the last piece of a volume is shorter.
    pieces: BTreeMap<u64, (u64, u64)>,
}

/// Where the disk does not hold what it was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wrong {
    pub first: u64,
    pub last: u64,
    /// `differs` or `unreadable`.
    pub how: &'static str,
}

impl Sent {
    /// `unit` divides [`RUN`]. A volume writes single sectors too (its roots): its own writes are noted by one.
    pub fn new(first: u64, unit: u64) -> Self {
        Sent { first, unit, pieces: BTreeMap::new() }
    }

    pub fn first(&self) -> u64 {
        self.first
    }

    /// Can a write of `buf` at `lba` be noted? It begins with a piece, and leaves no rest of one that was noted whole.
    pub fn takes(&self, lba: u64, buf: &[u8]) -> bool {
        let Some(off) = lba.checked_sub(self.first) else { return false };
        let n = (buf.len() / SECTOR) as u64;
        let rest = n % self.unit;
        off % self.unit == 0 && (rest == 0 || self.pieces.get(&((off + n) / self.unit)).is_none_or(|old| old.0 <= rest))
    }

    /// `buf` was written at `lba`; [`Sent::takes`] said it can be noted.
    pub fn note(&mut self, lba: u64, buf: &[u8]) {
        let p = (lba - self.first) / self.unit;
        for (i, c) in buf.chunks(self.unit as usize * SECTOR).enumerate() {
            self.pieces.insert(p + i as u64, ((c.len() / SECTOR) as u64, digest(c)));
        }
    }

    /// Every noted piece, read by `read` (lba, into; `true`: done) and compared. `said` is told the sectors read so far, between two commands.
    pub fn check(&self, read: &mut dyn FnMut(u64, &mut [u8]) -> bool, said: &mut dyn FnMut(u64)) -> Result<u64, Wrong> {
        let mut buf = alloc::vec![0u8; RUN as usize * SECTOR];
        let mut done = 0;
        let mut it = self.pieces.iter().peekable();
        while let Some(&(&p, &(n, _))) = it.peek() {
            // The pieces that follow each other, as many as one command reads.
            let (mut end, mut run) = (p, 0);
            let mut sums = [(0u64, 0u64); RUN as usize];
            let mut k = 0;
            while let Some((_, &(n, sum))) = it.next_if(|x| *x.0 == end && run + x.1.0 <= RUN) {
                (sums[k], k, end, run) = ((n, sum), k + 1, end + 1, run + n);
                if n < self.unit {
                    break;
                }
            }
            debug_assert!(run >= n);
            let lba = self.first + p * self.unit;
            let b = &mut buf[..run as usize * SECTOR];
            // The system uses the disks meanwhile: one refusal is not the end of the install.
            let was_read = (0..5).any(|i| {
                if i > 0 {
                    crate::arch::sched::sleep_ms(20 * i);
                }
                read(lba, b)
            });
            if !was_read {
                return Err(Wrong { first: lba, last: lba + run - 1, how: "unreadable" });
            }
            let mut at = 0;
            for &(n, sum) in &sums[..k] {
                if digest(&b[at as usize * SECTOR..][..n as usize * SECTOR]) != sum {
                    return Err(Wrong { first: lba + at, last: lba + at + n - 1, how: "differs" });
                }
                at += n;
            }
            done += run;
            said(done);
        }
        Ok(done)
    }
}
