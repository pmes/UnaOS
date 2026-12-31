// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Amber Bytes — shared-core
//!
//! READBACK (SR11116): what an install wrote to the system partition is read back from the disk and compared.
//!
//! `fsck` reads the volume's structures and never what is in the files, so it passes a copy with a wrong block inside a file. Here
//! every write is noted by a digest of the bytes as they were sent, the latest write of a place in the place of the one before; the
//! source is not read again, it changes meanwhile. The caller has the disk save what it holds first (its flush); a disk may still
//! answer a read from its own memory, and nothing here can tell.

use super::{InstallError, InstallTarget, SECTOR};
use alloc::collections::BTreeMap;
use alloc::string::String;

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
    /// `unit` divides [`RUN`].
    pub fn new(first: u64, unit: u64) -> Self {
        Sent { first, unit, pieces: BTreeMap::new() }
    }

    /// The piece a write begins with; `None`: it does not begin with one, and could not be noted.
    fn piece(&self, lba: u64) -> Option<u64> {
        let off = lba.checked_sub(self.first)?;
        (off % self.unit == 0).then_some(off / self.unit)
    }

    /// Every noted piece, read from `t` and compared. `said` is told the sectors read so far, between two commands.
    pub fn check<T: InstallTarget>(&self, t: &T, said: &mut dyn FnMut(u64)) -> Result<u64, Wrong> {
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
            let read = (0..5).any(|i| {
                if i > 0 {
                    crate::arch::sched::sleep_ms(20 * i);
                }
                t.read_sectors(lba, b).is_ok()
            });
            if !read {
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

/// A target whose writes are noted.
pub struct Noting<'a, T>(pub &'a mut T, pub &'a mut Sent);

impl<T: InstallTarget> InstallTarget for Noting<'_, T> {
    fn capacity_sectors(&self) -> u64 {
        self.0.capacity_sectors()
    }
    fn id(&self) -> String {
        self.0.id()
    }
    fn read_sectors(&self, lba: u64, buf: &mut [u8]) -> Result<(), InstallError> {
        self.0.read_sectors(lba, buf)
    }
    fn write_sectors(&mut self, lba: u64, buf: &[u8]) -> Result<(), InstallError> {
        let p = self.1.piece(lba).ok_or(InstallError::BadArg)?;
        let n = (buf.len() / SECTOR) as u64;
        // A part of a piece that was noted whole would leave the rest of it unread.
        if self.1.pieces.get(&(p + n / self.1.unit)).is_some_and(|old| n % self.1.unit != 0 && old.0 > n % self.1.unit) {
            return Err(InstallError::BadArg);
        }
        self.0.write_sectors(lba, buf)?;
        for (i, c) in buf.chunks(self.1.unit as usize * SECTOR).enumerate() {
            self.1.pieces.insert(p + i as u64, ((c.len() / SECTOR) as u64, digest(c)));
        }
        Ok(())
    }
}
