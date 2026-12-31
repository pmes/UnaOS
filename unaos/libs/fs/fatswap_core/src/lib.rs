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
//! ## First save
//!
//! [`create`] (FATCREATE, LEDGER SR1307) is the rule for an ABSENT name, over a second trait,
//! [`EntryVolume`]: claim, write, read back, barrier 1, link a grown directory cluster, stage a long
//! name's out-of-sector slots, barrier S, publish the short entry's sector only if the name is still
//! absent (the commit), barrier 2. Its [`CreateOutcome`]s: `Created` (the name names exactly the new
//! bytes), `Kept` (the name is absent, or [`CreateKept::Present`]: someone else's file, untouched),
//! `Unsure` (absent, or present with exactly the new bytes). A name is never present with size 0 or a
//! short chain, and never present under its 8.3 alias alone.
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

/// What became of the time [`touch`] was asked to give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touched<E> {
    /// The slot holds the new time.
    Given,
    /// There is no clock; nothing was read or written.
    NoClock,
    /// The slot is another file's by now; nothing was written.
    Moved,
    /// The sector could not be read or written.
    Missed(E),
}

/// Give the directory entry at `off` of a sector the last-write `stamp` (time, date) and change nothing else: what a truncate
/// to the size the file has comes to (LEDGER SR10908). The answer is a note and not an error (SR10914): the caller's truncate
/// has succeeded before this is asked. Run it under the directory's lock.
pub fn touch<E>(
    off: usize,
    stamp: (u16, u16),
    read: impl FnOnce(&mut [u8; SECTOR]) -> Result<(), E>,
    is_it: impl FnOnce(&[u8]) -> bool,
    write: impl FnOnce(&[u8; SECTOR]) -> Result<(), E>,
) -> Touched<E> {
    if stamp == (0, 0) {
        return Touched::NoClock;
    }
    if off.checked_add(32).is_none_or(|end| end > SECTOR) {
        return Touched::Moved;
    }
    let mut b = [0u8; SECTOR];
    if let Err(e) = read(&mut b) {
        return Touched::Missed(e);
    }
    if !is_it(&b) {
        return Touched::Moved;
    }
    b[off + 22..off + 24].copy_from_slice(&stamp.0.to_le_bytes());
    b[off + 24..off + 26].copy_from_slice(&stamp.1.to_le_bytes());
    match write(&b) {
        Ok(()) => Touched::Given,
        Err(e) => Touched::Missed(e),
    }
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

    // 3-4. Write the new chain and read it back (`write_back`). Steps 3-5 write only clusters no
    //      entry names; a failed or different read-back is Kept: the entry was never touched.
    if new != 0 {
        match write_back(vol, new, data, total) {
            Ok(()) => {}
            Err(WriteBack::Write(f)) => return kept(KeptWhy::Write(f), abandon(vol, new)),
            Err(WriteBack::ReadBack(f)) => return kept(KeptWhy::ReadBack(f), abandon(vol, new)),
            Err(WriteBack::Mismatch(offset)) => return kept(KeptWhy::Mismatch { offset }, abandon(vol, new)),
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

/// Why [`write_back`] stopped.
enum WriteBack<E> {
    Write(Fault<E>),
    ReadBack(Fault<E>),
    Mismatch(u32),
}

/// Steps 3-4 of both orders: write `data` to the chain at `first` in whole sectors, each once (the
/// full data sectors, the tail sector with zeros after the tail bytes, then zero sectors to `total`,
/// the end of the last cluster, so no stale bytes of a freed file sit past EOF); then read `data`
/// back in sector chunks and compare.
fn write_back<V: ChainVolume>(vol: &mut V, first: u32, data: &[u8], total: u64) -> Result<(), WriteBack<V::Error>> {
    let full = data.len() - data.len() % SECTOR;
    if full > 0 {
        vol.write_span(first, 0, &data[..full]).map_err(WriteBack::Write)?;
    }
    let mut off = full as u64;
    if full < data.len() {
        let mut tail = [0u8; SECTOR];
        tail[..data.len() - full].copy_from_slice(&data[full..]);
        vol.write_span(first, off as u32, &tail).map_err(WriteBack::Write)?;
        off += SECTOR as u64;
    }
    while off < total {
        vol.write_span(first, off as u32, &ZEROS).map_err(WriteBack::Write)?;
        off += SECTOR as u64;
    }
    let mut buf = [0u8; SECTOR];
    let mut at_byte = 0usize;
    while at_byte < data.len() {
        let n = core::cmp::min(SECTOR, data.len() - at_byte);
        vol.read_span(first, at_byte as u32, &mut buf[..n]).map_err(WriteBack::ReadBack)?;
        if let Some(i) = (0..n).find(|&i| buf[i] != data[at_byte + i]) {
            return Err(WriteBack::Mismatch((at_byte + i) as u32));
        }
        at_byte += n;
    }
    Ok(())
}

// =================================================================================================
// FIRST SAVE — `create` (FATCREATE, LEDGER SR1307)
//
// The name is not in the directory, so there is no entry to swap. The same discipline as `replace`:
// claim a chain, write it, read it back, BARRIER 1; then publish a NEW directory entry naming the
// complete chain with its final size, only if the name is still absent; BARRIER 2. The entry's first
// write already carries the final first cluster and size: there is never a 0-length entry to grow.
//
// A long (VFAT) name is several 32-byte slots that may span sectors and clusters. Its component
// slots outside the short entry's sector are STAGED first and made durable by BARRIER S; only then is
// the short entry's sector written, once: that write is the commit. Barriers per shape: an 8.3 name,
// or a run wholly inside the short entry's sector, takes 2 (1 and 2); a run crossing a sector or
// cluster boundary takes 3 (1, S, 2). With `BarrierKind::IssueOrderOnly` all three are no-op Oks and
// the answer claims issue order only.
//
// A directory with no room grows inside this order: the new cluster(s) are claimed and zeroed before
// BARRIER 1 and linked after it, before the stage. A directory that cannot grow (a FAT12/16 fixed
// root, the 65 536-entry cap) is refused before any claim (`CreateKept::DirFull`).
// =================================================================================================

/// What [`EntryVolume::lookup_name`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup<En> {
    /// No live entry answers to the name. `grow` = how many clusters, appended to the directory,
    /// give it a run of free slots for the name under the placement rule (0 = room now).
    Absent { grow: u32 },
    /// An entry answers to the name: where it is and what it says.
    Present { at: En, facts: EntryFacts },
    /// The directory cannot hold the name and cannot grow (a FAT12/16 fixed root, the FAT spec's
    /// 65 536-entry cap).
    Full,
}

/// What [`EntryVolume::stage_name`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage<En, St> {
    /// The run is chosen; `separate` = at least one sector OTHER than the short entry's was written.
    Staged { staged: St, separate: bool },
    /// The name is present now; NOTHING was written.
    Present { at: En, facts: EntryFacts },
    /// No run of free slots for the name; NOTHING was written.
    NoRoom,
}

/// What [`EntryVolume::publish_staged`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishNew<En> {
    /// The short entry's sector was written once; here is the short entry's location.
    Done(En),
    /// The name is present now; NOTHING was written.
    Present { at: En, facts: EntryFacts },
    /// The short slot (or a slot that shares its sector) is no longer free; NOTHING was written.
    NoRoom,
    /// A staged slot no longer holds what the stage wrote; NOTHING was written.
    Disturbed,
}

/// The directory operations a first save needs, beside [`ChainVolume`]'s. A second trait, so a
/// `ChainVolume` implementor that does not create is unchanged.
///
/// THE IMPLEMENTOR'S CONTRACT (each clause names the test that goes red when the host test
/// implementation breaks it, `tests/create.rs` and the mutation logs of LEDGER SR1307):
///
/// * NAME RULE: "absent" in [`lookup_name`](EntryVolume::lookup_name),
///   [`stage_name`](EntryVolume::stage_name) and [`publish_staged`](EntryVolume::publish_staged) is
///   ONE predicate, the platform's lookup (the kernel: `locate_in_dir` / `DirEntry::eq_name`, ASCII
///   case-insensitive against the long name and the 8.3 name). Held by `meddle_*` (mutation C3:
///   without the re-check the checker finds a duplicate name).
/// * PLACEMENT RULE: a run's first slot (a component, or the lone short entry of an 8.3 name) is
///   never the slot directly after a long-name component slot (attribute 0x0F, live): when the free
///   slot after such a slot is the only place, the run claims one more slot in front and writes it
///   as a deleted slot (0xE5), so no stale component run can attach to the new short entry on a
///   checksum collision and no 0x00 terminator is left in front of the entry. Held by
///   `orphan_step_over` (mutation C8) and the checker control `stale_run_attaches`.
/// * STAGE WRITES NOTHING UNLESS the name is absent and a run exists; then it writes exactly the
///   run's slots (the spacer and the components) that lie in sectors OTHER than the short entry's,
///   one write per sector in directory order, and never the short entry. Held by C4 (the short
///   entry written before its components: the checker reds the alias) and C7.
/// * PUBLISH WRITES NOTHING UNLESS the name is absent, every staged slot still holds what the stage
///   wrote, the short slot and the run's slots in its sector are free, and no live entry carries the
///   same 11-byte short field; then it writes the short entry's sector ONCE (those in-sector slots and
///   the short entry naming `first` and `size`). Held by `tamper` (Disturbed) and `steal` (NoRoom).
/// * PUBLISH USES THE STAGE'S CHOICE: the short entry goes in the slot the `Staged` token records. An
///   implementation never re-runs its slot choice at the publish: the stage's own writes (its spacer,
///   its components) changed the directory the choice was made on, so a second choice can differ or
///   find no room and answer a false `NoRoom` for a name that has its run. "Free" in the clause above
///   means the recorded slots, read back. Found by the bench's kernel implementation, where a spacer
///   in another sector made the re-run answer dir-full on a first save.
/// * NEVER the deferred SD `PEND` path (`fs/fat.rs` `publish_dirent`): a deferred commit is not a
///   commit.
/// * Every method may answer [`Fault::Busy`], and a Busy call MUTATED NOTHING. Any other Err from
///   `stage_name` may have written some of the run's out-of-sector slots (orphans, never a short
///   entry); from `publish_staged` it is not known whether the short entry's sector was written;
///   from `link_dir` it is not known whether the link was written.
/// * The re-checks and the writes of `stage_name` and `publish_staged` run under the platform's
///   namespace exclusion, so no other create can slip between a check and its write.
pub trait EntryVolume: ChainVolume {
    /// A directory (the kernel: the parent's first cluster, 0 = the volume root).
    type Dir: Copy;
    /// What the stage chose and wrote: the run's position and the short field its components carry.
    type Staged: Copy;

    /// Read-only. See [`Lookup`].
    fn lookup_name(&mut self, dir: Self::Dir, name: &str) -> Result<Lookup<Self::Entry>, Fault<Self::Error>>;

    /// Append the chain at `first` (claimed by `claim_chain`, zeroed, durable) to the END of `dir`'s
    /// chain (the cluster whose FAT entry is EOC), in every FAT copy, COPY 0 FIRST (the copy the
    /// kernel reads, `fs/fat.rs` `fat_entry_copy(tail, 0)`). Busy = nothing written. Any other Err =
    /// not known whether linked.
    ///
    /// A FAT LIMIT, like the torn sector: with two FAT copies the link is two sector writes, and no
    /// barrier makes them one. A cut between them leaves the old tail's entry naming the new cluster
    /// in copy 0 and EOC in copy 1 (or, under a write cache, the reverse): a copy-0 reader sees the
    /// directory with the zeroed extension, a copy-1 reader without it; no file is lost or
    /// cross-linked. The core answers Created only after the barrier that follows the link, so a
    /// mismatch can only remain under a Kept issued after the link, an Unsure, or a cut.
    fn link_dir(&mut self, dir: Self::Dir, first: u32) -> Result<(), Fault<Self::Error>>;

    /// Choose the run for `name` and write its out-of-sector slots (see the contract above).
    fn stage_name(&mut self, dir: Self::Dir, name: &str) -> Result<Stage<Self::Entry, Self::Staged>, Fault<Self::Error>>;

    /// THE COMMIT: write the short entry's sector once, naming `first` and `size` (see the contract).
    fn publish_staged(
        &mut self,
        dir: Self::Dir,
        name: &str,
        staged: Self::Staged,
        first: u32,
        size: u32,
    ) -> Result<PublishNew<Self::Entry>, Fault<Self::Error>>;
}

/// Why [`create`] left the name as it found it. `Present` is the one cause under which the name is
/// on the medium (someone else's file, untouched); under EVERY other cause the name is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateKept<En, E> {
    /// The name is present (found at the lookup, the stage or the publish) and is not ours: its file
    /// is untouched.
    Present { at: En, facts: EntryFacts },
    /// The contents do not fit a FAT size field. Nothing issued.
    TooLarge,
    /// Reading the directory failed. Nothing written.
    Lookup(Fault<E>),
    /// The directory cannot hold the name and cannot grow. Nothing written.
    DirFull,
    /// A claim (the data chain or the directory extension) failed; no room is `Claim(NoSpace)`.
    Claim(Fault<E>),
    /// Writing the data or zeroing the extension failed.
    Write(Fault<E>),
    /// Reading the data or the extension back failed.
    ReadBack(Fault<E>),
    /// The data read back different at this byte offset.
    Mismatch { offset: u32 },
    /// The directory extension read back non-zero at this byte offset.
    ZeroMismatch { offset: u32 },
    /// Barrier 1 failed or was busy.
    Barrier(Fault<E>),
    /// The extension link failed. Busy: not linked, and the extension was freed. Any other fault: it
    /// may be linked (a zeroed, durable cluster in a directory is legal), so it is NOT freed.
    Link(Fault<E>),
    /// The stage failed. Busy: nothing written. Any other fault: some staged slots may have landed
    /// (orphans: readers discard them), never a short entry.
    Stage(Fault<E>),
    /// The run was taken between the lookup and the stage, or before the publish. Nothing written by
    /// that call.
    NoRoom,
    /// Barrier S failed or was busy (staged slots may be orphans).
    StageBarrier(Fault<E>),
    /// A staged slot was changed before the publish. Nothing written by the publish.
    Disturbed,
    /// The publish answered Busy: nothing written.
    Publish(Fault<E>),
}

/// The three answers to a first save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateOutcome<En, E> {
    /// The name is on the medium, naming `first` (0 for empty data) and `size`: exactly the new bytes.
    Created { at: En, first: u32, size: u32 },
    /// The name is as it was (see [`CreateKept`]); `new` says whether the data chain, and a claimed
    /// extension that was never linked, were freed. A linked extension stays (it is the directory's).
    Kept { why: CreateKept<En, E>, new: Freed<E> },
    /// The name is absent, or present naming exactly the new bytes. Nothing was freed.
    Unsure { why: UnsureWhy<E> },
}

fn ck<En, E>(why: CreateKept<En, E>, new: Freed<E>) -> CreateOutcome<En, E> {
    CreateOutcome::Kept { why, new }
}

/// Free both chains the core claimed (either may be 0); the first fault is reported.
fn abandon2<V: ChainVolume>(vol: &mut V, data: u32, ext: u32) -> Freed<V::Error> {
    let a = abandon(vol, data);
    let b = abandon(vol, ext);
    match a {
        Freed::Yes => b,
        leaked => leaked,
    }
}

/// [`create`]'s answer: [`Answer`]'s shape for a first save — the outcome and what the device
/// promised about barriers (with `IssueOrderOnly` the outcome claims issue order only, for every
/// barrier of the order, barrier S included).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreateAnswer<En, E> {
    pub outcome: CreateOutcome<En, E>,
    pub order: BarrierKind,
}

/// Create `name` in `dir` holding `data`: a first save, refused when the name exists. See the
/// section comment above; every exit below says why its answer cannot be false.
pub fn create<V: EntryVolume>(
    vol: &mut V,
    dir: V::Dir,
    name: &str,
    data: &[u8],
) -> CreateAnswer<V::Entry, V::Error> {
    let order = vol.barrier_kind();
    CreateAnswer { outcome: make(vol, dir, name, data), order }
}

fn make<V: EntryVolume>(vol: &mut V, dir: V::Dir, name: &str, data: &[u8]) -> CreateOutcome<V::Entry, V::Error> {
    use CreateKept as K;
    // 0. A FAT size is 32 bits. Nothing issued.
    let Ok(size) = u32::try_from(data.len()) else {
        return ck(K::TooLarge, Freed::Yes);
    };

    // 1. Is the name absent, and does the directory need to grow? Nothing written on any exit.
    let grow = match vol.lookup_name(dir, name) {
        Ok(Lookup::Absent { grow }) => grow,
        Ok(Lookup::Present { at, facts }) => return ck(K::Present { at, facts }, Freed::Yes),
        Ok(Lookup::Full) => return ck(K::DirFull, Freed::Yes),
        Err(f) => return ck(K::Lookup(f), Freed::Yes),
    };

    // 2. Claim the data chain, then the directory extension. A partial claim is named by nothing.
    let cs = vol.cluster_bytes().max(1) as u64;
    let clusters = (size as u64).div_ceil(cs);
    let mut new = 0u32;
    if clusters > 0 {
        new = match vol.claim_chain(clusters as u32) {
            Ok(c) => c,
            Err(f) => return ck(K::Claim(f), Freed::Yes),
        };
    }
    let mut ext = 0u32;
    if grow > 0 {
        ext = match vol.claim_chain(grow) {
            Ok(c) => c,
            Err(f) => return ck(K::Claim(f), abandon(vol, new)),
        };
    }

    // 3. Write the data and read it back; zero the extension and read it back. Only clusters
    //    nothing names are written: the directory is exactly as it was.
    if new != 0 {
        match write_back(vol, new, data, clusters * cs) {
            Ok(()) => {}
            Err(WriteBack::Write(f)) => return ck(K::Write(f), abandon2(vol, new, ext)),
            Err(WriteBack::ReadBack(f)) => return ck(K::ReadBack(f), abandon2(vol, new, ext)),
            Err(WriteBack::Mismatch(offset)) => return ck(K::Mismatch { offset }, abandon2(vol, new, ext)),
        }
    }
    if ext != 0 {
        let total = grow as u64 * cs;
        let mut off = 0u64;
        while off < total {
            if let Err(f) = vol.write_span(ext, off as u32, &ZEROS) {
                return ck(K::Write(f), abandon2(vol, new, ext));
            }
            off += SECTOR as u64;
        }
        let mut buf = [0u8; SECTOR];
        off = 0;
        while off < total {
            if let Err(f) = vol.read_span(ext, off as u32, &mut buf) {
                return ck(K::ReadBack(f), abandon2(vol, new, ext));
            }
            if let Some(i) = buf.iter().position(|&b| b != 0) {
                return ck(K::ZeroMismatch { offset: (off as usize + i) as u32 }, abandon2(vol, new, ext));
            }
            off += SECTOR as u64;
        }
    }

    // 4. BARRIER 1: the claims, the data and the extension's zeroes on the medium before anything
    //    names them. No entry and no link has been issued, so every landing leaves those clusters
    //    free or lost and the directory as it was.
    if let Err(f) = vol.barrier() {
        return ck(K::Barrier(f), abandon2(vol, new, ext));
    }

    // 5. Link the extension (zeroed and durable). Busy wrote nothing. Any other fault: linked or not,
    //    the directory is legal; the extension is left, the data chain (named by nothing) freed.
    if ext != 0 {
        match vol.link_dir(dir, ext) {
            Ok(()) => {}
            Err(Fault::Busy) => return ck(K::Link(Fault::Busy), abandon2(vol, new, ext)),
            Err(f) => return ck(K::Link(f), abandon(vol, new)),
        }
    }

    // 6. Stage the run's out-of-sector slots. No short entry is ever issued here, so on every exit
    //    the name is absent; staged slots that landed are orphans, which readers discard. Nothing
    //    names the data chain, so its free needs no barrier. A linked extension stays.
    let (staged, separate) = match vol.stage_name(dir, name) {
        Ok(Stage::Staged { staged, separate }) => (staged, separate),
        Ok(Stage::Present { at, facts }) => return ck(K::Present { at, facts }, abandon(vol, new)),
        Ok(Stage::NoRoom) => return ck(K::NoRoom, abandon(vol, new)),
        Err(f) => return ck(K::Stage(f), abandon(vol, new)),
    };

    // 7. BARRIER S: the link and every staged slot on the medium before the short entry is issued,
    //    so no landing can show the short entry without its run (the file under its 8.3 alias).
    if separate {
        if let Err(f) = vol.barrier() {
            return ck(K::StageBarrier(f), abandon(vol, new));
        }
    }

    // 8. The commit: the short entry's sector, once, only if the name is still absent and the
    //    staged slots are undisturbed.
    let at = match vol.publish_staged(dir, name, staged, new, size) {
        Ok(PublishNew::Done(at)) => at,
        Ok(PublishNew::Present { at, facts }) => return ck(K::Present { at, facts }, abandon(vol, new)),
        Ok(PublishNew::NoRoom) => return ck(K::NoRoom, abandon(vol, new)),
        Ok(PublishNew::Disturbed) => return ck(K::Disturbed, abandon(vol, new)),
        Err(Fault::Busy) => return ck(K::Publish(Fault::Busy), abandon(vol, new)),
        // The sector may or may not have been written. The data chain is durable and read back
        // whole: written, the entry names it complete; not written, the name is absent. Nothing
        // is freed.
        Err(f) => return CreateOutcome::Unsure { why: UnsureWhy::Publish(f) },
    };

    // 9. BARRIER 2. On Err the only unflushed write since the last barrier is the short entry's
    //    sector (with a separate stage), or that one sector and the link (without one): landed, the
    //    name is present naming the complete durable chain (an entry in an unlinked extension is
    //    unreachable: absent); not landed, absent. "Created" is not established; "Unsure" is.
    if let Err(f) = vol.barrier() {
        return CreateOutcome::Unsure { why: UnsureWhy::Barrier(f) };
    }

    // 10. The entry names the data chain on the medium with its final size.
    CreateOutcome::Created { at, first: new, size }
}
