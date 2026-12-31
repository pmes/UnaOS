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

//! CHARTER: Kernel — fs-core
//!
//! FILEVERSIONS (rmbp-ledger B714; BP-bar-14, research B §6: an overwrite is never the only copy) — the
//! file system keeps the previous contents of a file when a write replaces them. Local, no cloud, no app
//! support: the version is the OLD EXTENT LIST, kept instead of reclaimed.
//!
//! * **The record** (`una:versions`, unafs-records.md §R17): a hand-packed trailer, LAST in the inode
//!   block (after the meta trailer and any spill trailer), magic `UNAFSVR1`, inline or extent-backed. Its
//!   payload is a RING on a file inode and the volume's LEDGER on the reclaim-queue inode (id 4). The
//!   §R6 record and the superblock stamp do not change: a reader built before this module stops before
//!   the trailer and mounts, reads and writes the volume as it always did.
//! * **The ring**: at most [`RING_MAX`] entries `{seq, mtime, size, kept, extents}`, oldest first. A
//!   version holds ONE reference on every block its extent list covers (taken before the write releases
//!   the live file's references), so a block shared by the live file and N versions counts N + 1 — the
//!   refcount map, fsck's walk and a snapshot's pin all agree. `kept` is what the version COSTS: the
//!   blocks the overwrite released from the live file (the blocks it alone kept alive when captured).
//! * **The bound**: the ledger rows `{inode, oldest_seq, count, kept}` sum every ring's `kept`; past
//!   [`BOUND_PCT`] % of the volume's blocks the volume REPORTS it ([`UnaFS::version_bound_blocks`]) and
//!   removes nothing (UNAFSPERMIT SR10262, R141). A version goes to make room only by a person's
//!   [`RoomPermit`](crate::fs::RoomPermit), which names it by inode and `seq` (a volume-monotone counter the ledger carries).
//! * **What makes one**: `write_data` over bytes below the old size, and `truncate_data` shrinking — on a
//!   `File` inode, while [`UnaFS::set_versioning`] is on. Appends make none. `restore_version` makes one
//!   of the current contents (its references MOVE to the version; the live file takes new references on
//!   the restored blocks — no data is copied). `unlink` releases every version with the inode; a
//!   Trash move is a rename, so the versions travel with the file.
//! * **The flag** (VERSIONSCOMPAT SR154, §R12): the first version kept sets the root record's ROCOMPAT bit
//!   `versions` ([`crate::root::ROOT_FLAG_VERSIONS`]); a reader that does not know a ROCOMPAT bit mounts
//!   read-only and refuses `fsck --repair` — the repair that would free every block only a ring names.

use super::*;
use crate::inode::EXTENT_ENC_LEN;

/// Versions one file keeps (the oldest is dropped past it).
pub const RING_MAX: usize = 8;
/// UNAFSPERMIT (SR10262, review): the captures one commit is allowed for in [`UnaFS::seq_floor`] (a commit rewrites one
/// inode per capture; a million in one transaction is far past what any transaction holds).
const SEQ_PER_COMMIT: u64 = 1 << 20;
/// The volume bound: versions together keep at most this percentage of the volume's blocks.
pub const BOUND_PCT: u64 = 10;
/// The ring payload's tag (a file inode's trailer).
const RING_TAG: [u8; 4] = *b"RING";
/// The ledger payload's tag (the reclaim-queue inode's trailer).
const LEDGER_TAG: [u8; 4] = *b"LDGR";

/// One kept version of a file, as stored in its ring.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionEntry {
    /// Volume-monotone capture number (a permit lists versions by it; the oldest listed go first).
    pub seq: u64,
    /// The contents' modification time (unix seconds) when they were replaced.
    pub mtime: u64,
    /// The contents' byte size.
    pub size: u64,
    /// Blocks this version cost when captured (released from the live file).
    pub kept: u64,
    /// The contents' extents (one reference held on every block they cover).
    pub extents: ExtentList,
}

/// A version as the API reports it — `n` is its index for [`UnaFS::read_version`] and
/// [`UnaFS::restore_version`] (0 = the newest).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionInfo {
    pub n: usize,
    pub seq: u64,
    pub mtime: u64,
    pub size: u64,
    pub kept_blocks: u64,
}

/// One ledger row: a file's ring summarised for the volume bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerRow {
    pub inode: u64,
    pub oldest_seq: u64,
    pub count: u64,
    pub kept: u64,
}

/// The volume's version ledger (the reclaim-queue inode's trailer payload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ledger {
    /// The next capture's `seq`.
    pub next_seq: u64,
    /// One row per file with versions, ascending by inode.
    pub rows: Vec<LedgerRow>,
}

impl Default for Ledger {
    fn default() -> Self {
        Ledger { next_seq: 1, rows: Vec::new() }
    }
}

impl Ledger {
    /// The blocks every ring together keeps.
    pub fn kept(&self) -> u64 {
        self.rows.iter().fold(0u64, |a, r| a.saturating_add(r.kept))
    }

    /// Re-summarise `inode`'s row from its ring (removed when the ring is empty).
    fn set_row(&mut self, inode: u64, ring: &[VersionEntry]) {
        let at = self.rows.binary_search_by_key(&inode, |r| r.inode);
        match (ring.first(), at) {
            (None, Ok(i)) => {
                self.rows.remove(i);
            }
            (None, Err(_)) => {}
            (Some(first), at) => {
                let row = LedgerRow { inode, oldest_seq: first.seq, count: ring.len() as u64, kept: ring_kept(ring) };
                match at {
                    Ok(i) => self.rows[i] = row,
                    Err(i) => self.rows.insert(i, row),
                }
            }
        }
    }
}

/// The census fsck takes off the inodes themselves (the ledger is checked against it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionCensus {
    /// Versions kept, every file together.
    pub versions: u64,
    /// Blocks they cost (the rings' `kept` summed).
    pub kept: u64,
    /// The ledger rows the rings imply.
    pub rows: Vec<LedgerRow>,
    /// The highest capture number any ring holds.
    pub newest_seq: u64,
}

/// The pre-write contents a capture holds (references already taken).
pub(crate) struct Held {
    chunks: ExtentList,
    size: u64,
    mtime: u64,
}

fn ring_kept(ring: &[VersionEntry]) -> u64 {
    ring.iter().fold(0u64, |a, e| a.saturating_add(e.kept))
}

fn rd_u64(b: &[u8], at: &mut usize) -> Result<u64, FileSystemError> {
    let end = at.checked_add(8).ok_or(FileSystemError::CorruptVolume("versions payload"))?;
    let s = b.get(*at..end).ok_or(FileSystemError::CorruptVolume("versions payload truncated"))?;
    *at = end;
    Ok(u64::from_le_bytes(s.try_into().unwrap()))
}

/// Encode a ring (oldest first). An empty ring encodes to nothing (no trailer).
pub fn encode_ring(ring: &[VersionEntry]) -> Vec<u8> {
    if ring.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend_from_slice(&RING_TAG);
    out.extend_from_slice(&(ring.len() as u32).to_le_bytes());
    for e in ring {
        for v in [e.seq, e.mtime, e.size, e.kept, e.extents.len() as u64] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for x in &e.extents {
            for v in [x.logical_offset, x.physical_block, x.length] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    out
}

/// Decode a file's ring. Empty bytes = no versions; a LEDGER payload is not a ring (empty). Bounded: the
/// count against [`RING_MAX`], every extent count against the bytes left.
pub fn decode_ring(b: &[u8]) -> Result<Vec<VersionEntry>, FileSystemError> {
    if b.is_empty() || b.get(..4) == Some(&LEDGER_TAG[..]) {
        return Ok(Vec::new());
    }
    if b.len() < 8 || b[..4] != RING_TAG {
        return Err(FileSystemError::CorruptVolume("versions ring tag"));
    }
    let count = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    if count > RING_MAX {
        return Err(FileSystemError::CorruptVolume("versions ring count"));
    }
    let mut at = 8usize;
    let mut ring = Vec::with_capacity(count);
    for _ in 0..count {
        let (seq, mtime, size, kept, n) =
            (rd_u64(b, &mut at)?, rd_u64(b, &mut at)?, rd_u64(b, &mut at)?, rd_u64(b, &mut at)?, rd_u64(b, &mut at)?);
        if n > ((b.len() - at) / EXTENT_ENC_LEN) as u64 {
            return Err(FileSystemError::CorruptVolume("versions extent count"));
        }
        let mut extents = Vec::with_capacity(n as usize);
        for _ in 0..n {
            extents.push(Extent {
                logical_offset: rd_u64(b, &mut at)?,
                physical_block: rd_u64(b, &mut at)?,
                length: rd_u64(b, &mut at)?,
            });
        }
        ring.push(VersionEntry { seq, mtime, size, kept, extents });
    }
    Ok(ring)
}

/// Encode the ledger.
pub fn encode_ledger(l: &Ledger) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + l.rows.len() * 32);
    out.extend_from_slice(&LEDGER_TAG);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&l.next_seq.to_le_bytes());
    out.extend_from_slice(&(l.rows.len() as u64).to_le_bytes());
    for r in &l.rows {
        for v in [r.inode, r.oldest_seq, r.count, r.kept] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

/// Decode the ledger (empty bytes = a volume that never kept a version).
pub fn decode_ledger(b: &[u8]) -> Result<Ledger, FileSystemError> {
    if b.is_empty() {
        return Ok(Ledger::default());
    }
    if b.len() < 8 || b[..4] != LEDGER_TAG {
        return Err(FileSystemError::CorruptVolume("versions ledger tag"));
    }
    let mut at = 8usize;
    let next_seq = rd_u64(b, &mut at)?;
    let n = rd_u64(b, &mut at)?;
    if n > ((b.len() - at) / 32) as u64 {
        return Err(FileSystemError::CorruptVolume("versions ledger count"));
    }
    let mut rows = Vec::with_capacity(n as usize);
    for _ in 0..n {
        rows.push(LedgerRow {
            inode: rd_u64(b, &mut at)?,
            oldest_seq: rd_u64(b, &mut at)?,
            count: rd_u64(b, &mut at)?,
            kept: rd_u64(b, &mut at)?,
        });
    }
    rows.sort_by_key(|r| r.inode);
    Ok(Ledger { next_seq: next_seq.max(1), rows })
}

/// Every extent a ring's versions reference (one entry per version: a block two versions share is listed
/// twice — it carries two references). Empty for a ledger payload or none.
pub fn ring_extents(payload: &[u8]) -> Result<Vec<Extent>, FileSystemError> {
    Ok(decode_ring(payload)?.into_iter().flat_map(|e| e.extents).collect())
}

/// The distinct blocks an extent list covers, bounded to the volume.
fn block_set(extents: &ExtentList, block_count: u64) -> BTreeSet<u64> {
    let mut out = BTreeSet::new();
    for e in extents {
        for i in 0..e.length.div_ceil(BLOCK_SIZE) {
            match e.physical_block.checked_add(i) {
                Some(b) if b < block_count => {
                    out.insert(b);
                }
                _ => break,
            }
        }
    }
    out
}

impl<D: BlockDevice> UnaFS<D> {
    /// FILEVERSIONS (B714): keep a version when a write replaces a file's data (on), or reclaim the old
    /// extents at once as before (off — the default of a fresh mount). Existing versions are kept,
    /// listed, restored and released with their file either way.
    pub fn set_versioning(&mut self, on: bool) {
        self.versioning = on;
    }

    /// FILEVERSIONS (B714): whether writes keep versions.
    pub fn versioning(&self) -> bool {
        self.versioning
    }

    /// FILEVERSIONS (B714): the volume bound in blocks ([`BOUND_PCT`] % of the volume). UNAFSPERMIT (SR10262, R2-5): a
    /// REPORTED figure (compare `version_census()?.kept`); nothing is removed for it.
    pub fn version_bound_blocks(&self) -> u64 {
        self.superblock.block_count.saturating_mul(BOUND_PCT) / 100
    }

    /// FILEVERSIONS (B714): the volume's version ledger.
    pub fn version_ledger(&mut self) -> Result<Ledger, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(RECLAIM_INODE_ID)?;
        decode_ledger(&inode.versions)
    }

    fn put_ledger(&mut self, l: &Ledger) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(RECLAIM_INODE_ID)?;
        let bytes = encode_ledger(l);
        if inode.versions == bytes {
            return Ok(());
        }
        inode.versions = bytes;
        self.write_inode(&inode)
    }

    /// FILEVERSIONS (B714): a file's versions, NEWEST first (`n` = 0 is the contents the last replacing
    /// write overwrote).
    pub fn versions(&mut self, inode_id: u64) -> Result<Vec<VersionInfo>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(inode_id)?;
        let ring = decode_ring(&inode.versions)?;
        Ok(ring
            .iter()
            .rev()
            .enumerate()
            .map(|(n, e)| VersionInfo { n, seq: e.seq, mtime: e.mtime, size: e.size, kept_blocks: e.kept })
            .collect())
    }

    /// FILEVERSIONS (B714): read `length` bytes at `offset` of version `n` (0 = newest) — the same bounded
    /// extent reader a live read uses. `NotFound` past the ring.
    pub fn read_version(&mut self, inode_id: u64, n: usize, offset: u64, length: u64) -> Result<Vec<u8>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(inode_id)?;
        let ring = decode_ring(&inode.versions)?;
        let i = ring.len().checked_sub(1).and_then(|l| l.checked_sub(n)).ok_or(FileSystemError::NotFound)?; // n = usize::MAX is NotFound, never an overflow
        let e = &ring[i];
        self.read_from_extents(&e.extents, offset, length, e.size)
    }

    /// FILEVERSIONS (B714): make version `n` (0 = newest) the file's contents again. Restoring is itself a
    /// write that keeps a version: the current contents' references MOVE to a new newest version, and the
    /// live file takes a fresh reference on every block of the restored one — no data block is copied or
    /// written; the inode is rewritten (mtime = now). The restored version stays in the ring. One
    /// transaction. `NotFound` past the ring or on a non-file.
    pub fn restore_version(&mut self, inode_id: u64, n: usize) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        let mut inode = self.read_inode(inode_id)?;
        if inode.kind != FileKind::File {
            return Err(FileSystemError::NotFound);
        }
        let ring = decode_ring(&inode.versions)?;
        let i = ring.len().checked_sub(1).and_then(|l| l.checked_sub(n)).ok_or(FileSystemError::NotFound)?; // n = usize::MAX is NotFound, never an overflow
        let chosen = ring[i].clone();
        let bc = self.superblock.block_count;
        self.version_refs_intact(&ring, &inode.chunks, &chosen.extents)?;
        self.incref_extents(&chosen.extents);
        let released = block_set(&inode.chunks, bc).difference(&block_set(&chosen.extents, bc)).count() as u64;
        let held = Held { chunks: core::mem::take(&mut inode.chunks), size: inode.size, mtime: inode.mtime };
        if held.size > 0 || !held.chunks.is_empty() {
            self.version_keep(&mut inode, held, released)?;
        }
        inode.chunks = chosen.extents;
        inode.size = chosen.size;
        self.stamp_data(&mut inode);
        self.write_inode(&inode)?;
        self.maybe_commit()
    }

    /// The restore's guard (the stopgap for a volume a pre-B714 `fsck --repair` touched: that build counts no
    /// ring reference, so it frees blocks only a version still names, and a later restore would point the
    /// live file at blocks the allocator may have handed out again). Every block the restored version names
    /// must still carry at least the references this inode's ring and live extents hold on it; one that
    /// carries fewer refuses the restore (`CorruptVolume`) and nothing changes. A freed block that was
    /// ALREADY reallocated carries the new owner's reference and can pass — only a record an older repair
    /// refuses to rewrite (a ROCOMPAT bit, or a stamp) closes that; see the FILEVERSIONS ledger row.
    fn version_refs_intact(&mut self, ring: &[VersionEntry], live: &ExtentList, chosen: &ExtentList) -> Result<(), FileSystemError> {
        let bc = self.superblock.block_count;
        let mut need: alloc::collections::BTreeMap<u64, u32> = alloc::collections::BTreeMap::new();
        for list in ring.iter().map(|e| &e.extents).chain(core::iter::once(live)) {
            for extent in list {
                for i in 0..extent.length.div_ceil(BLOCK_SIZE) {
                    match extent.physical_block.checked_add(i) {
                        Some(b) if b < bc => *need.entry(b).or_insert(0) += 1,
                        _ => break,
                    }
                }
            }
        }
        for b in block_set(chosen, bc) {
            let want = need.get(&b).copied().unwrap_or(1);
            if self.refmap.refcount(&mut self.device, b) < want {
                return Err(FileSystemError::CorruptVolume("a version's block lost its references (an older fsck repair?): restore refused"));
            }
        }
        Ok(())
    }

    /// Take one reference on every block an extent list covers (bounded like [`decref_extents`]).
    pub(crate) fn incref_extents(&mut self, extents: &ExtentList) {
        for extent in extents {
            for i in 0..extent.length.div_ceil(BLOCK_SIZE) {
                let block = match extent.physical_block.checked_add(i) {
                    Some(b) if b < self.superblock.block_count => b,
                    _ => break,
                };
                self.refmap.incref(&mut self.device, block);
            }
        }
    }

    /// Before a replacing write releases anything: the version's references on the current contents.
    pub(crate) fn version_hold(&mut self, inode: &Inode) -> Held {
        self.incref_extents(&inode.chunks);
        Held { chunks: inode.chunks.clone(), size: inode.size, mtime: inode.mtime }
    }

    /// Push `held` as `inode`'s newest version (it cost `released` blocks), drop the ring's oldest past
    /// [`RING_MAX`] (the file's own, counted in `versions_dropped`), and re-summarise the inode's ledger row. The caller
    /// writes `inode`. UNAFSPERMIT (SR10262, R2-5): no volume bound runs after it — the 10 % figure is reported
    /// ([`version_bound_blocks`](Self::version_bound_blocks)), never a reason to remove.
    pub(crate) fn version_keep(&mut self, inode: &mut Inode, held: Held, released: u64) -> Result<(), FileSystemError> {
        let mut ledger = self.version_ledger()?;
        let mut ring = decode_ring(&inode.versions)?;
        // A ledger still at its first number on a volume that has kept versions is a LOST one (the first keep moves it).
        if ledger.next_seq == 1 && (self.rocompat & crate::root::ROOT_FLAG_VERSIONS != 0 || !ring.is_empty()) {
            ledger.next_seq = self.seq_floor();
        }
        // UNAFSPERMIT (SR10262, R2-12): never a seq this ring already holds (a ledger rebuilt or put back behind a ring
        // would hand one out again, and an (inode, seq) pair would name two versions).
        let seq = ring.iter().map(|e| e.seq.saturating_add(1)).fold(ledger.next_seq, u64::max);
        ledger.next_seq = seq.saturating_add(1);
        ring.push(VersionEntry { seq, mtime: held.mtime, size: held.size, kept: released, extents: held.chunks });
        while ring.len() > RING_MAX {
            let gone = ring.remove(0);
            self.txn_versions_dropped += 1; // UNAFSCONTRACT5 (SR10261): counted where the transaction lands
            self.decref_extents(&gone.extents);
        }
        inode.versions = encode_ring(&ring);
        ledger.set_row(inode.id, &ring);
        // VERSIONSCOMPAT (SR154): the volume now holds references only a ring names — the root says so
        // (ROCOMPAT `versions`), so a reader that cannot see rings mounts it read-only and never repairs it.
        self.mark_rocompat(crate::root::ROOT_FLAG_VERSIONS);
        self.put_ledger(&ledger)
    }

    /// UNAFSPERMIT (SR10262, R2-1/R2-4): remove exactly the listed (inode, seq) versions that still exist, in the open
    /// transaction (the caller commits): their references released, each ring and ledger row rewritten once, every
    /// removal counted in the transaction's `versions_permitted` and named for [`last_permitted`](Self::last_permitted).
    /// The ONLY removal of a kept version by a permit; no path removes an unlisted one.
    pub(crate) fn versions_remove_listed(&mut self, pairs: &[(u64, u64)]) -> Result<u64, FileSystemError> {
        let mut ids: Vec<u64> = pairs.iter().map(|&(id, _)| id).collect();
        ids.sort_unstable();
        ids.dedup();
        let mut ledger = self.version_ledger()?;
        let mut removed = 0u64;
        for id in ids {
            let mut inode = match self.read_inode(id) {
                Ok(i) => i,
                Err(FileSystemError::NotFound) => continue,
                Err(e) => return Err(e),
            };
            let ring = decode_ring(&inode.versions)?;
            let (gone, keep): (Vec<VersionEntry>, Vec<VersionEntry>) =
                ring.into_iter().partition(|e| pairs.iter().any(|&(i, s)| i == id && s == e.seq));
            if gone.is_empty() {
                continue;
            }
            for e in &gone {
                self.decref_extents(&e.extents);
                self.txn_permitted.push((id, e.seq));
            }
            removed += gone.len() as u64;
            inode.versions = encode_ring(&keep);
            self.write_inode(&inode)?;
            ledger.set_row(id, &keep);
        }
        if removed > 0 {
            self.put_ledger(&ledger)?;
            self.txn_versions_permitted += removed;
        }
        Ok(removed)
    }

    /// UNAFSPERMIT (SR10262, R3-C-1, condition 10): the carry of `replace_fresh` and `rename_over` — `old`'s ring moves to
    /// the inode `new_id` (entries keep their seq; the ledger row moves to the new id), and with `keep` `old`'s contents
    /// become the newest kept version there (references MOVE: `old.chunks` is emptied, so releasing `old` frees neither).
    /// Versions `new_id` already has (`rename_over` only) are merged in, oldest seq first; an `old` entry whose seq is taken
    /// there gets a new number, so an (inode, seq) pair names one version. Past the ring cap that file's own oldest versions
    /// go, counted in `versions_dropped`, never `versions_permitted`. `old.versions` is emptied too.
    pub(crate) fn versions_carry(&mut self, old: &mut Inode, new_id: u64, keep: bool) -> Result<(), FileSystemError> {
        let theirs = decode_ring(&old.versions)?;
        let keep = keep && old.kind == FileKind::File && (old.size > 0 || !old.chunks.is_empty());
        if theirs.is_empty() && !keep {
            return Ok(());
        }
        let mut new = self.read_inode(new_id)?;
        let mut ring = decode_ring(&new.versions)?;
        let mut ledger = self.version_ledger()?;
        let taken: Vec<u64> = ring.iter().map(|e| e.seq).collect();
        for mut e in theirs {
            if taken.contains(&e.seq) {
                if ledger.next_seq == 1 {
                    ledger.next_seq = self.seq_floor(); // a lost ledger, as in `version_keep`
                }
                e.seq = ring.iter().map(|x| x.seq.saturating_add(1)).fold(ledger.next_seq, u64::max);
                ledger.next_seq = e.seq.saturating_add(1);
            }
            ring.push(e);
        }
        ring.sort_by_key(|e| e.seq);
        while ring.len() > RING_MAX {
            let gone = ring.remove(0);
            self.txn_versions_dropped += 1;
            self.decref_extents(&gone.extents);
        }
        old.versions = Vec::new();
        new.versions = encode_ring(&ring);
        ledger.set_row(old.id, &[]);
        ledger.set_row(new_id, &ring);
        self.put_ledger(&ledger)?;
        if keep {
            let bc = self.superblock.block_count;
            let released = block_set(&old.chunks, bc).len() as u64;
            let held = Held { chunks: core::mem::take(&mut old.chunks), size: old.size, mtime: old.mtime };
            old.size = 0;
            self.version_keep(&mut new, held, released)?;
        }
        self.write_inode(&new)
    }

    /// SR10927: `old_id` loses its name to `new_id` and lives on without one, because a program has it open. Its ring moves to `new_id` as in
    /// [`rename_over`](Self::rename_over) and its contents as they are now become the newest version there, held by references of their own:
    /// the open file keeps its blocks, and a write to it goes to new ones. Part of the caller's transaction (autocommit off, both renames
    /// staged before it); with autocommit on it commits by itself. Both must be files.
    pub fn versions_hand_over(&mut self, old_id: u64, new_id: u64) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| {
            let mut old = fs.read_inode(old_id)?;
            if old_id == new_id || old.kind != FileKind::File || fs.read_inode(new_id)?.kind != FileKind::File {
                return Err(FileSystemError::NotFound);
            }
            fs.versions_carry(&mut old, new_id, false)?;
            fs.write_inode(&old)?;
            if old.size > 0 || !old.chunks.is_empty() {
                let mut new = fs.read_inode(new_id)?;
                let cost = block_set(&old.chunks, fs.superblock.block_count).len() as u64;
                let held = fs.version_hold(&old);
                fs.version_keep(&mut new, held, cost)?;
                fs.write_inode(&new)?;
            }
            fs.maybe_commit()
        })
    }

    /// `unlink`: release every version of `inode` (their references) and its ledger row. The ring's own
    /// storage goes with the inode block.
    pub(crate) fn versions_release(&mut self, inode: &Inode) -> Result<(), FileSystemError> {
        let ring = decode_ring(&inode.versions)?;
        if ring.is_empty() {
            return Ok(());
        }
        for e in &ring {
            self.decref_extents(&e.extents);
        }
        let mut ledger = self.version_ledger()?;
        ledger.set_row(inode.id, &[]);
        self.put_ledger(&ledger)
    }

    /// FILEVERSIONS (B714): count the versions off the inodes themselves (fsck) — every allocated inode's
    /// ring, and the ledger rows those rings imply.
    pub fn version_census(&mut self) -> Result<VersionCensus, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let mut c = VersionCensus::default();
        let ids: Vec<u64> = (1..self.imap.len() as u64).filter(|&id| self.imap[id as usize] != 0).collect();
        for id in ids {
            if id == RECLAIM_INODE_ID {
                continue;
            }
            let inode = self.read_inode(id)?;
            let ring = decode_ring(&inode.versions)?;
            if let Some(first) = ring.first() {
                c.versions += ring.len() as u64;
                c.kept = c.kept.saturating_add(ring_kept(&ring));
                c.rows.push(LedgerRow { inode: id, oldest_seq: first.seq, count: ring.len() as u64, kept: ring_kept(&ring) });
                c.newest_seq = c.newest_seq.max(ring.iter().map(|e| e.seq).max().unwrap_or(0));
            }
        }
        Ok(c)
    }

    /// UNAFSPERMIT (SR10262, review): a capture number above every one this volume ever issued, for a ledger that was lost
    /// or rebuilt. The rings alone cannot say it: a version removed before the loss is in no ring, and its number issued
    /// again to the same inode would let an old [`RoomPermit`](crate::fs::RoomPermit) free the NEW version. The root's
    /// generation is the high-water mark that survives: it is in the root record, never goes back, and moves once per
    /// commit, so with at most [`SEQ_PER_COMMIT`] captures in a commit every number issued up to generation g is below
    /// (g + 1) x that, after a rebuild too. One hole left: a volume whose versions were kept only by a build older than
    /// the ROCOMPAT `versions` bit (SR154), whose ledger is lost, on an inode with an empty ring.
    fn seq_floor(&self) -> u64 {
        self.root_generation().saturating_add(1).saturating_mul(SEQ_PER_COMMIT)
    }

    /// fsck repair: rewrite the ledger's rows to what the rings say (an older build that rewrote the
    /// reclaim-queue inode dropped the trailer). The capture counter only moves forward, past every number ever issued
    /// ([`seq_floor`](Self::seq_floor)), not only past the ones a ring still holds.
    pub(crate) fn version_ledger_rebuild(&mut self, census: &VersionCensus) -> Result<(), FileSystemError> {
        let mut l = self.version_ledger().unwrap_or_default();
        l.next_seq = l.next_seq.max(census.newest_seq.saturating_add(1)).max(self.seq_floor());
        l.rows = census.rows.clone();
        self.put_ledger(&l)
    }
}

#[cfg(test)]
mod stale_seq {
    use super::*;
    use crate::storage::MemDevice;

    /// UNAFSPERMIT (SR10262, review): a list made before the ledger was lost never names a version kept after it. The
    /// newest version (the highest number) is removed, the ledger lost, then new versions are kept: with `repair` through
    /// `fsck`, without it by the next save alone. The old pair must stay stale. `empty` = the ring was emptied too, so no
    /// ring remembers any number.
    #[test]
    fn an_old_pair_never_names_a_new_version() {
        for repair in [false, true] {
            for empty in [false, true] {
                let w = alloc::format!("repair={repair} empty={empty}");
                let mut fs = UnaFS::format(MemDevice::with_blocks(1024), 0).unwrap();
                fs.set_versioning(true);
                let root = fs.superblock().root_inode;
                let doc = fs.create_file(root, "doc".into()).unwrap();
                for i in 0..4u8 {
                    fs.write_data(doc, 0, &[i; 5000]).unwrap();
                }
                let all: Vec<(u64, u64)> = fs.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect();
                assert_eq!(all.len(), 3);
                let old = RoomPermit::versions(if empty { all.clone() } else { all[..1].to_vec() });
                assert_eq!(fs.drop_versions(old.clone()).unwrap().removed.len(), old.listed().len());
                // The ledger's trailer gone, as damage or an older build's rewrite leaves it.
                let mut q = fs.read_inode(RECLAIM_INODE_ID).unwrap();
                q.versions = Vec::new();
                fs.write_inode(&q).unwrap();
                fs.commit().unwrap();
                if repair {
                    fs.fsck(true).unwrap();
                }
                for i in 10..14u8 {
                    fs.write_data(doc, 0, &[i; 5000]).unwrap();
                }
                let before = fs.versions(doc).unwrap();
                assert!(before.iter().all(|v| !old.listed().contains(&(doc, v.seq))), "{w}: a number came back: {before:?}");
                assert!(fs.drop_versions(old).unwrap().removed.is_empty(), "{w}: the old list freed a new version");
                assert_eq!(fs.versions(doc).unwrap(), before, "{w}");
                assert!(fs.fsck(false).unwrap().is_clean(), "{w}");
            }
        }
    }
}
