// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! # fatswap_core — replace a FAT file by CHAIN SWAP (FATCHAINSWAP, LEDGER SR1300)
//!
//! CHARTER: Matrix (a save never leaves half a file) — seam `shared-core`.
//!
//! A whole-file replace on FAT with no format change, no reserved names and no sibling files. The
//! new contents go to a freshly claimed cluster chain that no directory entry names; they are read
//! back; a barrier makes them durable; then the file's ONE directory entry is rewritten to name the
//! new chain — that single sector write is the commit — only if it still names the old chain; a
//! second barrier makes the commit durable; then the old chain is freed.
//!
//! The core owns the ORDER and the ANSWER. Every device operation is a [`ChainVolume`] call: the
//! core holds no allocator, parses no boot sector and walks no directory. The kernel's FAT backend
//! implements the trait (owed: the bench's step); the host tests implement it over a RAM FAT32 image
//! that is cut after every sector write and at every landing of an unflushed write cache.
//!
//! ## The answer
//!
//! [`replace`] returns an [`Answer`]: one of three [`Outcome`]s, and the [`BarrierKind`] the device
//! reported. With [`BarrierKind::Durable`] the outcomes hold across a power cut:
//!
//! * [`Outcome::Replaced`] — the entry names the new chain on the medium.
//! * [`Outcome::Kept`] — the core never wrote the entry; the old file is untouched; trying again is safe.
//! * [`Outcome::Unsure`] — the entry names the old chain or the new one, and each is complete.
//!
//! With [`BarrierKind::IssueOrderOnly`] they say only that the device answered in that order: a
//! device with a volatile write cache and no barrier can lose any unflushed write, so a cut can
//! leave neither file complete. The caller sees `order` and must not claim more than it says.
//!
//! ## Not covered
//!
//! * A torn 512-byte sector at the publish: the sector IS the commit, as for every FAT create or
//!   rename (SAFE-SAVE-PLAN finding 8).
//! * A second writer of the same file through another handle: the implementation holds the file's
//!   write exclusion across the swap (an unconditional size publish racing the swap would re-name
//!   the freed old chain).

#![no_std]
#![forbid(unsafe_code)]

/// The sector size every span offset in this crate is counted in.
pub const SECTOR: usize = 512;

/// Why a device call did not do what it was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault<E> {
    /// The device was held elsewhere and the call refused to wait. THE CALL MUTATED NOTHING. Never an
    /// I/O error and never "absent" (the kernel's `FatError::Busy`).
    Busy,
    /// No room: a claim found fewer free clusters than it was asked for.
    NoSpace,
    /// Any other failure, in the implementation's own words.
    Device(E),
}

/// What a directory entry says, read by [`ChainVolume::read_entry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryFacts {
    /// The first cluster of the chain the entry names (0 for an empty file).
    pub first: u32,
    /// The file size in bytes.
    pub size: u32,
    /// The slot holds a live regular file (not deleted, not a directory, not a volume label).
    pub is_file: bool,
}

/// What [`ChainVolume::publish_if`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publish {
    /// The entry named the old chain and size, and its sector was written to name the new ones.
    Done,
    /// The entry no longer named the old chain or size (here is what it said); NOTHING was written.
    Changed(EntryFacts),
}

/// What the device can promise about [`ChainVolume::barrier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarrierKind {
    /// After an Ok barrier every write issued before it is on the medium.
    Durable,
    /// The device cannot make writes durable at a point: the barrier is a no-op Ok and only the
    /// order of issue is known.
    IssueOrderOnly,
}

/// The device operations the swap needs, implemented by the platform's FAT backend.
///
/// Every method may answer [`Fault::Busy`], and a Busy call MUTATED NOTHING.
pub trait ChainVolume {
    /// Where a directory entry lives (for the kernel: the 8.3 slot's sector LBA and byte offset).
    type Entry: Copy;
    /// The implementation's own failure word.
    type Error;

    /// Bytes per cluster (> 0).
    fn cluster_bytes(&self) -> u32;

    /// What the device promises about [`ChainVolume::barrier`].
    ///
    /// A BARRIER THAT CANNOT FLUSH THE DEVICE THE VOLUME IS ON REPORTS `IssueOrderOnly`; A NO-OP Ok
    /// UNDER `Durable` IS A LIE THE CORE CANNOT DETECT. Examples of a real flush in the kernel at the
    /// cut: `drivers/block.rs` `flush_ahci_port` (ATA FLUSH CACHE EXT) and `flush_nvme` (NVM Flush);
    /// they are examples, not the list. A write-through device whose Ok write is already on the
    /// medium is `Durable` with an immediate Ok.
    fn barrier_kind(&self) -> BarrierKind;

    /// Read the entry at `at`.
    fn read_entry(&mut self, at: Self::Entry) -> Result<EntryFacts, Fault<Self::Error>>;

    /// Claim `clusters` (>= 1) free clusters as ONE chain, linked in order and terminated with EOC
    /// in EVERY FAT copy, named by no directory entry; returns its first cluster. On Err, any
    /// cluster it marked is named by no entry (lost at worst). A claimed cluster is never re-taken
    /// by an allocator (its FAT entry is no longer 0).
    fn claim_chain(&mut self, clusters: u32) -> Result<u32, Fault<Self::Error>>;

    /// Write `data` at byte `offset` of the chain starting at `first`. `offset` and `data.len()` are
    /// multiples of [`SECTOR`]. Ok = every byte was issued to the device.
    fn write_span(&mut self, first: u32, offset: u32, data: &[u8]) -> Result<(), Fault<Self::Error>>;

    /// Read `out.len()` bytes at byte `offset` of the chain starting at `first`.
    fn read_span(&mut self, first: u32, offset: u32, out: &mut [u8]) -> Result<(), Fault<Self::Error>>;

    /// Ok = every write issued so far is on the medium (see [`ChainVolume::barrier_kind`]). Err =
    /// not known; Busy = not done.
    fn barrier(&mut self) -> Result<(), Fault<Self::Error>>;

    /// The commit. Under the platform's directory lock, read the entry's sector; if the entry is a
    /// live file naming `old.first` AND `old.size`, write that sector ONCE with `first` and `size`
    /// in place (the rest of the slot kept) and answer [`Publish::Done`]; otherwise write NOTHING and
    /// answer [`Publish::Changed`] with what it saw. Busy = nothing written. Any other Err = it is
    /// not known whether the sector was written.
    ///
    /// THE PUBLISH IS THE IMMEDIATE ONE-SECTOR WRITE, NEVER THE DEFERRED SD `PEND` PATH
    /// (`fs/fat.rs` `publish_dirent`): A DEFERRED COMMIT IS NOT A COMMIT.
    fn publish_if(
        &mut self,
        at: Self::Entry,
        old: EntryFacts,
        first: u32,
        size: u32,
    ) -> Result<Publish, Fault<Self::Error>>;

    /// Free every cluster of the chain starting at `first` in every FAT copy, collecting the chain
    /// before freeing any of it. The core calls it only on a chain no durable entry names. A kernel
    /// implementation DEFERS the free while an open handle still reads the chain (the
    /// unlink-defers-free rule), so a reader never walks onto re-allocated clusters.
    fn free_chain(&mut self, first: u32) -> Result<(), Fault<Self::Error>>;
}

/// What became of a chain the core meant to free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freed<E> {
    /// Freed (or there was nothing to free).
    Yes,
    /// Left allocated and named by no entry: lost clusters, for a checker to reclaim.
    Leaked(Fault<E>),
}

/// Why the old file was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptWhy<E> {
    /// The new contents do not fit a FAT size field. Nothing was issued.
    TooLarge,
    /// The entry is not a live regular file. Nothing was written.
    NotAFile,
    /// Reading the entry failed. Nothing was written.
    ReadEntry(Fault<E>),
    /// The claim failed (no room is `Claim(NoSpace)`, with no write).
    Claim(Fault<E>),
    /// Writing the new chain failed.
    Write(Fault<E>),
    /// Reading the new chain back failed.
    ReadBack(Fault<E>),
    /// The new chain read back different at this byte offset.
    Mismatch { offset: u32 },
    /// The barrier before the publish failed or was busy.
    Barrier(Fault<E>),
    /// The entry no longer named the old chain at the publish; it said this.
    Changed(EntryFacts),
    /// The publish answered Busy: nothing was written.
    Publish(Fault<E>),
}

/// Why the answer is Unsure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsureWhy<E> {
    /// The publish failed in a way that does not say whether its sector was written.
    Publish(Fault<E>),
    /// The publish answered Done but the barrier after it failed or was busy.
    Barrier(Fault<E>),
}

/// The three answers a caller can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome<E> {
    /// The entry names the new chain (`first`, `size`); `old` says whether the old chain was freed.
    Replaced { first: u32, size: u32, old: Freed<E> },
    /// The old file is untouched; `new` says whether the chain the core claimed was freed.
    Kept { why: KeptWhy<E>, new: Freed<E> },
    /// One of the two, each complete. Nothing was freed.
    Unsure { why: UnsureWhy<E> },
}

/// [`replace`]'s answer: the outcome and what the device promised about barriers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer<E> {
    pub outcome: Outcome<E>,
    pub order: BarrierKind,
}

static ZEROS: [u8; SECTOR] = [0u8; SECTOR];

/// Replace the file whose entry is at `at` with `data`, by chain swap. See the crate doc for the
/// three answers; every exit below says why its answer cannot be false.
pub fn replace<V: ChainVolume>(vol: &mut V, at: V::Entry, data: &[u8]) -> Answer<V::Error> {
    let order = vol.barrier_kind();
    Answer { outcome: swap(vol, at, data), order }
}

fn kept<E>(why: KeptWhy<E>, new: Freed<E>) -> Outcome<E> {
    Outcome::Kept { why, new }
}

/// Free a chain the core claimed and nothing names (no entry write has been issued for it).
fn abandon<V: ChainVolume>(vol: &mut V, first: u32) -> Freed<V::Error> {
    if first == 0 {
        return Freed::Yes;
    }
    match vol.free_chain(first) {
        Ok(()) => Freed::Yes,
        Err(f) => Freed::Leaked(f),
    }
}

fn swap<V: ChainVolume>(vol: &mut V, at: V::Entry, data: &[u8]) -> Outcome<V::Error> {
    // 0. A FAT size is 32 bits. Nothing issued.
    let Ok(size) = u32::try_from(data.len()) else {
        return kept(KeptWhy::TooLarge, Freed::Yes);
    };

    // 1. What the entry names now. Nothing written on either exit.
    let old = match vol.read_entry(at) {
        Ok(f) => f,
        Err(f) => return kept(KeptWhy::ReadEntry(f), Freed::Yes),
    };
    if !old.is_file {
        return kept(KeptWhy::NotAFile, Freed::Yes);
    }

    // 2. Claim the new chain. On Err no entry was written and any partial claim is named by no
    //    entry (the trait's contract): the old file is untouched.
    let cs = vol.cluster_bytes() as u64;
    let clusters = (size as u64).div_ceil(cs.max(1));
    let total = clusters * cs;
    let mut new = 0u32;
    if clusters > 0 {
        let Ok(n) = u32::try_from(clusters) else {
            return kept(KeptWhy::TooLarge, Freed::Yes);
        };
        new = match vol.claim_chain(n) {
            Ok(c) => c,
            Err(f) => return kept(KeptWhy::Claim(f), Freed::Yes),
        };
    }

    // 3. Write the new chain in whole sectors, each once: the full data sectors, the tail sector
    //    (tail bytes + zeros), then zero sectors to the end of the last cluster, so no stale bytes
    //    of a freed file sit past EOF. Steps 3-5 write only clusters no entry names.
    if new != 0 {
        let full = data.len() - data.len() % SECTOR;
        let mut wrote = Ok(());
        if full > 0 {
            wrote = vol.write_span(new, 0, &data[..full]);
        }
        let mut off = full as u64;
        if wrote.is_ok() && full < data.len() {
            let mut tail = [0u8; SECTOR];
            tail[..data.len() - full].copy_from_slice(&data[full..]);
            wrote = vol.write_span(new, off as u32, &tail);
            off += SECTOR as u64;
        }
        while wrote.is_ok() && off < total {
            wrote = vol.write_span(new, off as u32, &ZEROS);
            off += SECTOR as u64;
        }
        if let Err(f) = wrote {
            return kept(KeptWhy::Write(f), abandon(vol, new));
        }

        // 4. Read it back. A failed or different read-back is Kept: the entry was never touched.
        let mut buf = [0u8; SECTOR];
        let mut at_byte = 0usize;
        while at_byte < data.len() {
            let n = core::cmp::min(SECTOR, data.len() - at_byte);
            if let Err(f) = vol.read_span(new, at_byte as u32, &mut buf[..n]) {
                return kept(KeptWhy::ReadBack(f), abandon(vol, new));
            }
            if let Some(i) = (0..n).find(|&i| buf[i] != data[at_byte + i]) {
                return kept(KeptWhy::Mismatch { offset: (at_byte + i) as u32 }, abandon(vol, new));
            }
            at_byte += n;
        }
    }

    // 5. BARRIER 1: the claim and the data on the medium before anything names them. On Err no
    //    entry write has been issued, so every landing of what was issued leaves the new chain's
    //    clusters free or lost and the old file untouched.
    if let Err(f) = vol.barrier() {
        return kept(KeptWhy::Barrier(f), abandon(vol, new));
    }

    // 6. The commit, conditional on the entry still naming the old chain and size.
    match vol.publish_if(at, old, new, size) {
        Ok(Publish::Done) => {}
        // Nothing was written, so no issued write names the new chain: its free needs no barrier,
        // any landing of the free leaves those clusters free or lost.
        Ok(Publish::Changed(seen)) => return kept(KeptWhy::Changed(seen), abandon(vol, new)),
        // Busy wrote nothing: the same.
        Err(Fault::Busy) => return kept(KeptWhy::Publish(Fault::Busy), abandon(vol, new)),
        // The sector may or may not have been written. Both chains stay allocated: the new one
        // durable and read back whole, the old one never written. Whichever the entry names is
        // complete. Nothing is freed.
        Err(f) => return Outcome::Unsure { why: UnsureWhy::Publish(f) },
    }

    // 7. BARRIER 2: the commit on the medium before the old chain is freed. On Err the only
    //    unflushed write is the entry sector: landed, the entry names the new chain (durable since
    //    barrier 1); not landed, it names the old one (never written, never freed). "Replaced" is
    //    not established; "Unsure, each complete" is. Freeing the old chain would break the second
    //    arm, so nothing is freed.
    if let Err(f) = vol.barrier() {
        return Outcome::Unsure { why: UnsureWhy::Barrier(f) };
    }

    // 8. The entry names the new chain on the medium; the old chain is named by no durable entry,
    //    so any landing of the free leaves lost clusters only. No third barrier is needed.
    let freed = if old.first == 0 {
        Freed::Yes
    } else {
        match vol.free_chain(old.first) {
            Ok(()) => Freed::Yes,
            Err(f) => Freed::Leaked(f),
        }
    };
    Outcome::Replaced { first: new, size, old: freed }
}
