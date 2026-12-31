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

//! K8a: the refcount-consistency checker (fsck) for the copy-on-write format.
//!
//! ## What crash recovery has to do here (and what it deliberately does not)
//!
//! Under CoW there is no torn-transaction concept to detect: every mutation
//! becomes visible in ONE atomic 512 B root-sector flip, so a power cut
//! yields the previous committed tree — whole, internally consistent, with
//! its own persisted refcount map. Blocks a crashed transaction wrote before
//! its flip are, by construction, blocks the committed refcount map calls
//! FREE, so they are reclaimed by the next allocation with no scavenging at
//! all. The pre-K8 dirty-journal/leak/query-orphan machinery is gone.
//!
//! What remains for fsck is INVARIANT CHECKING against media corruption or
//! implementation bugs: recompute the reachable-block set from the live root
//! (and, from K8b on, every retained root) and compare it with the persisted
//! refcount map. `repair == true` rewrites the map to the computed truth and
//! scrubs catalog entries that reference unallocated inode ids. Safe to run
//! on a clean volume: it finds nothing and (in repair mode) commits nothing
//! beyond a no-op root advance.
//!
//! ## Load-bearing invariant: liveness == name-reachability
//!
//! Repair's "never eat live data" guarantee rests on every live inode being
//! reachable through the name tree or a reserved system id (root, catalog,
//! snapshot index, reclaim queue) AND on every record being read whole; the catalog is a purely secondary index.
//! K8b's retained roots ADD roots to this walk — that arc must extend
//! [`UnaFS::fsck`]'s root set before it lands (standing STOP-class note).

use crate::fs::{FileSystemError, UnaFS};
use crate::inode::{ExtentList, FileKind, Inode};
use crate::root::ROOT_BLOCK;
use crate::storage::{BLOCK_SIZE, BlockDevice};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

/// What a consistency pass found (and, in repair mode, healed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FsckReport {
    /// Always `false` under CoW (kept for report-shape compatibility: there
    /// is no journal to be dirty).
    pub dirty_journal: bool,
    /// Blocks with refcount > 0 in the persisted/current map.
    pub blocks_in_use: u64,
    /// Distinct blocks reachable from the roots (system set + name tree).
    pub reachable_blocks: u64,
    /// Blocks counted in-use but reachable from no root (media corruption or
    /// an implementation bug — the CoW commit cannot produce these).
    pub leaked_blocks: Vec<u64>,
    /// Inode ids the catalog references whose inode-map slot is empty.
    pub orphan_inodes: Vec<u64>,
    /// Blocks returned to the free pool (repair mode only).
    pub reclaimed_blocks: u64,
    /// Catalog index entries scrubbed while healing orphans (repair only).
    pub scrubbed_catalog_entries: usize,
    /// Whether this pass was allowed to mutate the volume.
    pub repaired: bool,
    /// v6 (B302 M3): name-reachable inodes whose parent pointer / stored name
    /// disagrees with the directory entry that names them (repair restamps).
    pub bad_parent_links: Vec<u64>,
    /// NAMEINDEX (B432): on a READY name index, inodes whose `una:fsname` facts
    /// are missing / stale (repair reindexes). Empty when the index is unbuilt.
    pub name_index_missing: Vec<u64>,
    pub name_index_stale: Vec<u64>,
    /// FILEVERSIONS (B714): versions kept, counted off every file's ring (each holds one reference on
    /// every block it names — the walk counts them, so a kept version is never a leak).
    pub versions: u64,
    /// FILEVERSIONS (B714): the blocks those versions cost (the rings' `kept` summed).
    pub version_blocks: u64,
    /// FILEVERSIONS (B714): the volume's version ledger disagrees with the rings (an older build rewrote
    /// the reclaim-queue inode and dropped it); repair rewrites it from the rings.
    pub version_ledger_stale: bool,
    /// ROOTINCOMPAT (SR159): the finding `versions-flag-missing` — the volume holds versions but its root lacks
    /// the ROCOMPAT `versions` bit (one B714 wrote before SR154), so a reader that cannot see the rings is not
    /// told to stay read-only; repair sets the bit (SR154).
    pub versions_flag_missing: bool,
    /// FSCKFREE (SR10912): inodes whose record does not say for certain which blocks are theirs: it does not parse, it holds
    /// bytes nobody read, it names a block past the volume, one of another inode or one the map never gave out while others
    /// have no owner, or a hole of it is followed by blocks without an owner. While there is one, a repair writes NOTHING.
    pub damaged_inodes: Vec<u64>,
    /// FSCKFREE (SR10912): kept snapshots (by generation) that hold such an inode. The same rule.
    pub damaged_snapshots: Vec<u64>,
    /// FSCKFREE (SR10912): kept snapshots that hold an inode with stray bytes. Nothing is lost, and a snapshot is never written:
    /// the bytes go when it is dropped.
    pub stray_snapshots: Vec<u64>,
    /// FSCKFREE (SR10912): inodes whose block holds stray bytes after a record that is whole. Nothing is lost: a repair, or the
    /// next change of the inode, writes them over.
    pub stray_inodes: Vec<u64>,
    /// FSCKFREE (SR10912): inodes in whose block bytes that some build reads were changed, and no block can be missing for it
    /// ([`Inode::torn`]). A repair lays them down whole.
    pub torn_inodes: Vec<u64>,
    /// The same in kept snapshots, by generation: it goes when the snapshot is dropped.
    pub torn_snapshots: Vec<u64>,
    /// FSCKFREE (SR10912): with damage, the blocks in use that no readable record names. They can be the damaged file's, so
    /// they stay in use; `leaked_blocks` is empty then.
    pub held_blocks: Vec<u64>,
    /// FSCKFREE (SR10912): those of `damaged_inodes` that a person can accept as they read ([`Ways::accept`]): nothing in them
    /// is wrong in itself, but they have a hole or an end where the missing blocks can have been.
    pub gapped_inodes: Vec<u64>,
    /// FSCKFREE (SR10912): two inodes that name one block (block, inode, inode): one of the two points at the wrong place, and
    /// the map cannot say which. The first block of each pair.
    pub shared_blocks: Vec<(u64, u64, u64)>,
    /// FSCKFREE (SR10912): inodes that name a parent folder which does not name them, nor does any other. A repair gives them their
    /// name back. (Before volume version 6 an inode does not say whose child it is.)
    pub nameless_inodes: Vec<u64>,
    /// QUEUEWAITS (SR10912): references of deleted snapshots that the next mount gives back. No fault, and a repair leaves them.
    pub waiting_blocks: u64,
    /// ENTRYNUMBER (SR10912): entries (folder, name, number) whose number is not that of the file the name was given to: one of the volume's
    /// own, the folder's own, an inode that says another place and is named there, or any while another inode says this place. A repair
    /// takes the entry away and gives the right inode its name back. No verb acts through such an entry.
    pub wrong_names: Vec<(u64, alloc::string::String, u64)>,
    /// The same, where nothing says which is right: two names of one inode (before volume version 6; `--forget` one of them: only the name
    /// goes); and the later of two like names in one folder, which a repair renames.
    pub double_names: Vec<(u64, alloc::string::String, u64)>,
    /// FSCKFREE (SR10912): blocks that have an owner and are counted more often than they are named. No danger to a file: they are
    /// not given back when it goes. A repair puts them right.
    pub high_blocks: u64,
    /// ROWDOUBT (SR10913): attributes that cannot be read, by inode and key: stored apart and the value there does not decode, or an
    /// access row (`owner`, `grants:`) stored apart at all. A repair leaves them; setting or removing the row mends it.
    pub damaged_rows: Vec<(u64, alloc::string::String)>,
    /// FSCKFREE (SR10912): blocks named more often than the map counts them; a repair raises the count.
    pub short_blocks: Vec<u64>,
}

impl FsckReport {
    /// True when the scan found nothing inconsistent.
    pub fn is_clean(&self) -> bool {
        self.leaked_blocks.is_empty()
            && self.orphan_inodes.is_empty()
            && self.bad_parent_links.is_empty()
            && self.name_index_missing.is_empty()
            && self.name_index_stale.is_empty()
            && !self.version_ledger_stale
            && !self.versions_flag_missing
            && !self.dirty_journal
            && self.short_blocks.is_empty()
            && self.damaged_rows.is_empty()
            && self.nameless_inodes.is_empty()
            && self.wrong_names.is_empty()
            && self.double_names.is_empty()
            && self.torn_inodes.is_empty()
            && self.torn_snapshots.is_empty()
            && !self.in_doubt() // stray bytes are named, and no fault of the volume: no reader uses them, nothing of it is missing
    }

    /// FSCKFREE (SR10912): the first thing that keeps the volume from being clean, in words; `None` = it is clean.
    pub fn why(&self) -> Option<alloc::string::String> {
        if self.is_clean() {
            return None;
        }
        let found = [
            ("damaged inodes", self.damaged_inodes.len(), self.damaged_inodes.first()),
            ("damaged snapshots", self.damaged_snapshots.len(), self.damaged_snapshots.first()),
            ("damaged rows, inode", self.damaged_rows.len(), self.damaged_rows.first().map(|r| &r.0)),
            ("blocks without an owner", self.leaked_blocks.len(), self.leaked_blocks.first()),
            ("blocks counted too low", self.short_blocks.len(), self.short_blocks.first()),
            ("names that lead to another inode, folder", self.wrong_names.len(), self.wrong_names.first().map(|n| &n.0)),
            ("two names alike or of one inode, folder", self.double_names.len(), self.double_names.first().map(|n| &n.0)),
            ("inodes with a damaged trailer", self.torn_inodes.len(), self.torn_inodes.first()),
            ("snapshots with a damaged trailer", self.torn_snapshots.len(), self.torn_snapshots.first()),
            ("inodes that their folder does not name", self.nameless_inodes.len(), self.nameless_inodes.first()),
            ("inodes with a wrong name or parent", self.bad_parent_links.len(), self.bad_parent_links.first()),
            ("index entries of no inode", self.orphan_inodes.len(), self.orphan_inodes.first()),
            ("inodes missing in the name index", self.name_index_missing.len(), self.name_index_missing.first()),
            ("inodes stale in the name index", self.name_index_stale.len(), self.name_index_stale.first()),
        ];
        if let Some((what, n, first)) = found.iter().find(|f| f.1 != 0) {
            return Some(alloc::format!("{what}: {n}, first {}", first.copied().unwrap_or(0)));
        }
        Some("the version ledger or the versions flag is stale".into())
    }

    /// FSCKFREE (SR10912): some record could not be read whole, so nothing here proves that a block is nobody's. A repair
    /// that answers this has written nothing (`repaired` is false).
    pub fn in_doubt(&self) -> bool {
        !self.damaged_inodes.is_empty() || !self.damaged_snapshots.is_empty()
    }
}

/// FSCKFREE (SR10912): what a person has decided, for [`UnaFS::repair_with`]. Nothing here releases a block on the word of a
/// damaged record; what then has no owner is given back by the repair, once no other record is in doubt.
#[derive(Debug, Clone, Default)]
pub struct Ways {
    /// Inodes whose record, as it reads now, is all there is of them: their holes are holes, and what they lost is given up. A
    /// record that was not read whole is laid down fresh without the pieces no writer makes; if its rows can have been among
    /// what was lost and no `owner` is left, the owner is the kernel until someone sets it. A folder, or one of the volume's own
    /// four, that does not read whole is made anew.
    pub accept: Vec<u64>,
    /// Names (folder, name) to take away with their inode, whether it can be read or not. Not a folder's.
    pub forget: Vec<(u64, alloc::string::String)>,
    /// Inodes to take away by number, with every name they have: for one that has none.
    pub forget_inodes: Vec<u64>,
    /// Snapshots (generation) to take off the list.
    pub forget_snapshots: Vec<u64>,
}

/// FSCKFREE (SR10912): what the walk of one root saw: the live one, or a snapshot's.
#[derive(Default)]
struct Walk {
    /// Block → (how many records name it, the inode that named it first; 0 = the volume's own maps). The id's low 32 bits: the
    /// inode map cannot hold more.
    counts: BTreeMap<u64, (u32, u32)>,
    /// Inodes whose record is wrong whatever else is true.
    damaged: BTreeSet<u64>,
    /// Inodes that can have lost a piece or a part: a hole, an end before `size`, a row stored apart that does not decode, bytes
    /// not read, no meta trailer, fewer versions than the ledger says. All of it can be right; but while the map counts
    /// something that no record names, it can be theirs, and no count goes down.
    short: BTreeSet<u64>,
    /// Those of them that can have lost a kept version. Only a version, or a snapshot, names a block that has another owner too.
    versions: BTreeSet<u64>,
    /// Inodes with stray bytes.
    stray: BTreeSet<u64>,
    torn: BTreeSet<u64>,
    shared: Vec<(u64, u64, u64)>,
    rows: Vec<(u64, alloc::string::String)>,
    /// Versions by inode, as the rings have them and as the ledger says.
    rings: BTreeMap<u64, u64>,
    ledger: Vec<(u64, u64)>,
    /// Each inode's kind, the folder it says it is in (0 = says none) and its name there (as a sum); and each folder entry: folder, name,
    /// inode, kind.
    who: BTreeMap<u64, (FileKind, u64, Option<u64>)>,
    names: Vec<(u64, u64, u64, FileKind)>,
    /// Entries (folder, name, inode) that lead to another inode; the two of one inode; the later of two of one name.
    wrong: Vec<(u64, u64, u64)>,
    double: Vec<(u64, u64, u64)>,
    same: Vec<(u64, u64, u64)>,
    /// The parent each inode names; what a folder names; and, after [`settle`](Self::settle), who is named by none.
    parents: Vec<(u64, u64)>,
    named: BTreeSet<u64>,
    nameless: Vec<(u64, u64)>,
    /// Kept snapshots (generation) that hold an inode of the first three kinds.
    snapshots: BTreeSet<u64>,
    short_snapshots: BTreeSet<u64>,
    stray_snapshots: BTreeSet<u64>,
    torn_snapshots: BTreeSet<u64>,
    /// References that wait on the queue.
    waiting: u64,
}

/// Is this error about what the bytes say (and not about reading them, or about this machine)?
pub(crate) fn of_the_record(e: &FileSystemError) -> bool {
    use FileSystemError as E;
    matches!(e, E::Inode(_) | E::Serialization(_) | E::CorruptVolume(_) | E::InvalidAttributeData)
}

/// Do the pieces leave a hole, or end before `size`? Both are legal, and both are what a lost piece looks like.
fn gaps(pieces: &[crate::inode::Extent], size: u64) -> bool {
    let mut at = 0u64;
    pieces.iter().any(|e| {
        let gap = e.logical_offset > at;
        at = e.logical_offset.saturating_add(e.length);
        gap
    }) || at < size
}

impl Walk {
    /// The live inode `id` names `block`. False: past the volume, or named before by another inode, the maps or (unless
    /// `shared`) this one. No two live files share a block, so one of the two records is wrong.
    fn claim(&mut self, block: u64, block_count: u64, id: u64, shared: bool) -> bool {
        if block >= block_count {
            return false;
        }
        let first = !self.counts.contains_key(&block);
        let n = self.counts.entry(block).or_insert((0, id as u32));
        n.0 = n.0.saturating_add(1);
        let by = n.1;
        let sound = first || (shared && by == id as u32);
        if !sound && by != 0 {
            self.damaged.insert(by as u64);
            if by != id as u32 && !self.shared.iter().any(|s| (s.1, s.2) == (by as u64, id)) {
                self.shared.push((block, by as u64, id));
            }
        }
        sound
    }

    fn claim_all(&mut self, extents: &[crate::inode::Extent], block_count: u64, id: u64, shared: bool) -> bool {
        extents.iter().all(|e| {
            (0..e.length.div_ceil(BLOCK_SIZE)).all(|i| e.physical_block.checked_add(i).is_some_and(|b| self.claim(b, block_count, id, shared)))
        })
    }

    /// The records against the volume's own books: the folders and the version ledger.
    fn settle(&mut self, mapped: impl Fn(u64) -> bool) {
        // ENTRYNUMBER (SR10912): which entries lead to the inode the name was given to?
        let names = core::mem::take(&mut self.names);
        let who = &self.who;
        let says: BTreeMap<(u64, u64), u64> = who.iter().filter_map(|(id, w)| w.2.filter(|_| w.1 != 0).map(|n| ((w.1, n), *id))).collect();
        let here = |dir: u64, name: u64, id: u64| who.get(&id).is_some_and(|w| w.1 == dir && w.2.is_none_or(|n| n == name));
        let placed: BTreeSet<u64> = names.iter().filter(|e| here(e.0, e.1, e.2)).map(|e| e.2).collect();
        let (mut seen, mut by): (BTreeSet<(u64, u64)>, BTreeMap<u64, (u64, u64)>) = Default::default();
        for (dir, name, id, kind) in names {
            let own = id < crate::superblock::FIRST_USER_INODE_ID || id == dir;
            if own || (!here(dir, name, id) && (placed.contains(&id) || says.get(&(dir, name)).is_some_and(|x| *x != id))) {
                self.wrong.push((dir, name, id));
                continue;
            }
            self.named.insert(id);
            // A name whose inode is not in the map is damage, not absence: its file was there.
            if !mapped(id) || who.get(&id).is_some_and(|w| w.0 != kind) {
                self.damaged.insert(id);
            }
            if !seen.insert((dir, name)) {
                self.same.push((dir, name, id));
            }
            if let Some(first) = by.insert(id, (dir, name)) {
                self.double.extend([(first.0, first.1, id), (dir, name, id)]);
            }
        }
        // Whose folder is damaged is not named by it: that is one fault, not many.
        let (named, damaged) = (&self.named, &self.damaged);
        self.nameless = self.parents.iter().copied().filter(|(id, p)| !named.contains(id) && !damaged.contains(p)).collect();
        for (id, n) in core::mem::take(&mut self.ledger) {
            // The row of an inode that is no more says nothing: its blocks went with it, or have no owner and are seen so.
            if !self.who.contains_key(&id) && !self.damaged.contains(&id) {
                continue;
            }
            if self.rings.get(&id).copied().unwrap_or(0) < n {
                self.short.insert(id);
                self.versions.insert(id);
            }
        }
    }
}

impl<D: BlockDevice> UnaFS<D> {
    /// CoW volumes are never "dirty": a mount always lands on a committed
    /// tree. Kept for API compatibility with pre-K8 callers.
    pub fn is_dirty(&mut self) -> Result<bool, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        Ok(false)
    }

    /// Refcount-consistency check.
    ///
    /// Recomputes the reachable-block set (system blocks + the trees hanging
    /// from every reserved and name-reachable inode) and diffs it against the
    /// refcount map. With `repair == false` it only reports; with
    /// `repair == true` it scrubs catalog entries referencing dead inode ids,
    /// rewrites the refcount map to the computed truth, and commits.
    ///
    /// Caveat (ledgered NOTE): the read-only scan checks PRESENCE, not
    /// MAGNITUDE — a block in-use *and* reachable reports clean even if its
    /// stored count disagrees with the multi-root truth; only `repair == true`
    /// (which rebuilds true per-root counts) corrects magnitude drift.
    pub fn fsck(&mut self, repair: bool) -> Result<FsckReport, FileSystemError> {
        let report = self.fsck_with(repair, &[]).inspect_err(|e| crate::warnlog::warn(&alloc::format!("[UNAFS] :: fsck: could not finish: {e}")))?;
        if !repair && let Some(why) = report.why() {
            crate::warnlog::warn(&alloc::format!("[UNAFS] :: fsck: not clean: {why}")); // the installer goes by the verdict alone
        }
        if !repair && report.stray_inodes.len() + report.stray_snapshots.len() != 0 {
            crate::warnlog::warn(&alloc::format!("[UNAFS] :: fsck: bytes changed where nothing is stored, in inodes {:?} and snapshots {:?}: nothing is lost, the next change writes them over", report.stray_inodes, report.stray_snapshots));
        }
        Ok(report)
    }

    /// FSCKFREE (SR10912): a repair with what a person has decided about the records it cannot judge ([`Ways`]). The decisions land
    /// first, in a commit of their own that frees nothing; then the repair runs, and is held like any other if a doubt is left.
    pub fn repair_with(&mut self, ways: &Ways) -> Result<FsckReport, FileSystemError> {
        if !(ways.accept.is_empty() && ways.forget.is_empty() && ways.forget_inodes.is_empty() && ways.forget_snapshots.is_empty()) {
            // What is sound goes by the usual ways, which release what it had. A mistyped name costs nothing here.
            let seen = self.fsck_with(false, &[])?;
            let named = |id: &u64| seen.damaged_inodes.contains(id) || seen.shared_blocks.iter().any(|s| s.1 == *id || s.2 == *id);
            let mut ids = ways.forget_inodes.clone();
            for (dir, name) in &ways.forget {
                let id = self.ls(*dir)?.into_iter().find(|e| e.name == *name).ok_or(FileSystemError::NotFound)?.inode_id;
                if !seen.wrong_names.iter().chain(&seen.double_names).any(|n| (n.0, &n.1, n.2) == (*dir, name, id)) {
                    ids.push(id);
                }
            }
            let snap = |g: &u64| [&seen.damaged_snapshots, &seen.torn_snapshots, &seen.stray_snapshots].iter().any(|l| l.contains(g));
            if !ids.iter().all(named) || !ways.forget_snapshots.iter().all(snap) {
                return Err(FileSystemError::CorruptVolume("nothing is wrong with one of these: it is not forgotten, delete it"));
            }
            self.decide(ways)?;
        }
        self.fsck_with(true, &ways.accept)
    }

    /// ENTRYNUMBER (SR10912): the names behind the sums of [`Walk::names`].
    fn spell(&mut self, found: Vec<(u64, u64, u64)>) -> Result<Vec<(u64, alloc::string::String, u64)>, FileSystemError> {
        let mut out = Vec::new();
        for (dir, sum, id) in found {
            let e = self.ls(dir)?.into_iter().find(|e| e.inode_id == id && crate::hash::hash_bytes(e.name.as_bytes()) == sum);
            out.push((dir, e.ok_or(FileSystemError::NotFound)?.name, id));
        }
        Ok(out)
    }

    fn fsck_with(&mut self, repair: bool, accept: &[u64]) -> Result<FsckReport, FileSystemError> {
        self.fsck_pass(repair, accept, false)
    }

    /// `again`: the names were put right just now.
    fn fsck_pass(&mut self, repair: bool, accept: &[u64], again: bool) -> Result<FsckReport, FileSystemError> {
        // VERSIONSCOMPAT (SR154): a repair rebuilds every refcount from what THIS build can see; on a root
        // carrying a ROCOMPAT bit it does not know, blocks may be named by records it cannot read — refuse
        // before anything is walked or written (the dry run still reports).
        if repair {
            self.write_gate()?;
        } else {
            self.read_gate()?; // UNAFSCONTRACT2 (SR10246): a dry run reads the committed tree only
        }
        let block_count = self.superblock.block_count;

        // Phase 0: read-only reachability + orphan detection.
        let mut walk = self.reachability_counts()?;
        let reach = &walk.counts;

        // UNAFSMAP: walk the map LEAF by leaf (a leaf with no in-use entry —
        // every hole — is skipped without a read; pages go through the
        // bounded cache).
        let mut leaked_blocks = Vec::new();
        let mut blocks_in_use = 0u64;
        let (mut short_blocks, mut lowers, mut high_blocks) = (Vec::new(), false, 0u64);
        {
            let (rm, dev) = self.refmap_and_device();
            for leaf in 0..rm.leaf_count() {
                let base = leaf * crate::refmap::REFS_PER_LEAF;
                if rm.leaf_used(leaf) == 0 {
                    short_blocks.extend(reach.range(base..base + crate::refmap::REFS_PER_LEAF).map(|(b, _)| *b));
                    continue;
                }
                for (i, c) in rm.leaf_counts(dev, leaf)?.into_iter().enumerate() {
                    let block = base + i as u64;
                    if block >= block_count {
                        continue;
                    }
                    let named = reach.get(&block).map_or(0, |v| v.0);
                    if c != 0 {
                        blocks_in_use += 1;
                        if named == 0 {
                            leaked_blocks.push(block);
                        }
                    }
                    lowers |= c > named;
                    high_blocks += (named != 0 && c > named) as u64;
                    if named > c {
                        short_blocks.push(block);
                    }
                }
            }
        }

        // FSCKFREE (SR10912): a count goes down only when no record can have named what it counts. A record that names blocks
        // the map did not give it points at the wrong ones; one that can have lost a piece can be the owner that is missing.
        let mut gapped_inodes: Vec<u64> = Vec::new();
        for id in accept {
            walk.short.remove(id);
            walk.versions.remove(id);
        }
        if lowers {
            // Counted too low, and its owner taken as it reads by a person: the block is that owner's.
            let theirs = |b: &u64| walk.counts.get(b).is_some_and(|v| accept.contains(&(v.1 as u64)));
            let low: Vec<u64> = short_blocks.iter().copied().filter(|b| !theirs(b)).collect();
            for b in &low {
                if let Some((_, id)) = walk.counts.get(b)
                    && *id != 0
                {
                    walk.damaged.insert(*id as u64);
                }
            }
            if !low.is_empty() && !walk.damaged.contains(&crate::superblock::SNAP_INDEX_INODE_ID) {
                for snap in self.snapshot_index()? {
                    if let Ok(s) = self.snapshot_walk(&snap)
                        && low.iter().any(|b| s.counts.contains_key(b))
                    {
                        walk.snapshots.insert(snap.generation);
                    }
                }
            }
            // A block without any owner can be anyone's; one that has an owner and is counted once more, only a version's.
            let missing = if leaked_blocks.is_empty() { &mut walk.versions } else { &mut walk.short };
            gapped_inodes = missing.difference(&walk.damaged).copied().collect();
            walk.damaged.append(missing);
            walk.snapshots.append(&mut walk.short_snapshots);
        }
        let stray_inodes: Vec<u64> = walk.stray.iter().filter(|i| !walk.damaged.contains(i) && !walk.torn.contains(i)).copied().collect();
        let stray_snapshots: Vec<u64> = walk.stray_snapshots.iter().filter(|g| !walk.snapshots.contains(g) && !walk.torn_snapshots.contains(g)).copied().collect();
        let torn_inodes: Vec<u64> = walk.torn.difference(&walk.damaged).copied().collect();
        let torn_snapshots: Vec<u64> = walk.torn_snapshots.difference(&walk.snapshots).copied().collect();
        let damaged_rows = core::mem::take(&mut walk.rows);
        let nameless = core::mem::take(&mut walk.nameless);
        let waiting_blocks = walk.waiting;
        let nameless_inodes: Vec<u64> = nameless.iter().map(|n| n.0).collect();
        let (wrong, double, same) = (core::mem::take(&mut walk.wrong), core::mem::take(&mut walk.double), core::mem::take(&mut walk.same));
        let (wrong_names, same) = (self.spell(wrong)?, self.spell(same)?);
        let mut double_names = self.spell(double)?;
        double_names.extend(same.iter().cloned());
        if !walk.damaged.is_empty() || !walk.snapshots.is_empty() || (!repair && !wrong_names.is_empty()) {
            // The other checks read every record too, by the names; what they would say of this volume is no ground to write on it.
            return Ok(FsckReport {
                blocks_in_use,
                reachable_blocks: walk.counts.len() as u64,
                held_blocks: leaked_blocks,
                gapped_inodes,
                shared_blocks: walk.shared,
                short_blocks,
                damaged_inodes: walk.damaged.into_iter().collect(),
                damaged_snapshots: walk.snapshots.into_iter().collect(),
                damaged_rows,
                stray_inodes,
                stray_snapshots,
                torn_inodes,
                torn_snapshots,
                nameless_inodes,
                waiting_blocks,
                wrong_names,
                double_names,
                high_blocks,
                ..FsckReport::default()
            });
        }
        if repair && !(nameless.is_empty() && wrong_names.is_empty() && same.is_empty()) {
            // Phase 0 (SR10912): the names first, in a commit of their own; the checks below go by them.
            if again {
                return Err(FileSystemError::CorruptVolume("the names could not be put right"));
            }
            self.name_again(&wrong_names, &same, &nameless)?;
            let mut report = self.fsck_pass(true, accept, true)?;
            (report.nameless_inodes, report.wrong_names) = (nameless_inodes, wrong_names);
            return Ok(report);
        }
        let reachable_blocks = walk.counts.len() as u64;
        drop(walk);

        let catalog_ids = self.catalog_inode_ids()?;
        let orphan_inodes: Vec<u64> = catalog_ids
            .iter()
            .copied()
            .filter(|&id| self.imap_ref().get(id as usize).copied().unwrap_or(0) == 0)
            .collect();

        let link_faults = self.parent_link_faults()?;
        let names = self.name_index_check()?;
        let census = self.version_census()?; // FILEVERSIONS (B714)
        let ledger_stale = self.version_ledger().map(|l| l.rows != census.rows).unwrap_or(true);

        let mut report = FsckReport {
            dirty_journal: false,
            blocks_in_use,
            reachable_blocks,
            leaked_blocks,
            orphan_inodes: orphan_inodes.clone(),
            reclaimed_blocks: 0,
            scrubbed_catalog_entries: 0,
            repaired: repair,
            bad_parent_links: link_faults.iter().map(|f| f.0).collect(),
            name_index_missing: names.missing.clone(),
            name_index_stale: names.stale.clone(),
            versions: census.versions,
            version_blocks: census.kept,
            version_ledger_stale: ledger_stale,
            versions_flag_missing: census.versions > 0 && self.rocompat() & crate::root::ROOT_FLAG_VERSIONS == 0,
            short_blocks,
            damaged_rows,
            stray_inodes: stray_inodes.clone(),
            stray_snapshots,
            torn_inodes: torn_inodes.clone(),
            torn_snapshots,
            nameless_inodes,
            waiting_blocks,
            wrong_names,
            double_names,
            high_blocks,
            ..FsckReport::default()
        };

        if !repair {
            return Ok(report);
        }

        // UNAFSCONTRACT2 (SR10246): a repair is a multi-commit op (the name-index rebuild commits on its own, then the
        // refcount rebuild). Every error after its first change unwinds (no partial rebuild stays in RAM for a later
        // commit, and on a non-Settled instance the read view is dropped). `Err` with `commits` moved across the call = the
        // name-index rebuild landed; a new mount and `fsck(true)` finish the repair. UNAFSCONTRACT3 (SR10250): `Err` with
        // `commits` unmoved, standing Unknown and a cause that is not `MustRemount` = its first commit is in doubt; any
        // other `Err` = none landed (the rule on `CommitStats`).
        let repaired = (|| -> Result<(), FileSystemError> {
            // Phase 0 (FSCKFREE SR10912): stray bytes written over.
            for id in stray_inodes.into_iter().chain(torn_inodes) {
                self.rewrite_stray(id)?;
            }

            // Phase 1: scrub catalog entries pointing at dead inode ids (their
            // rewrite reshapes the catalog's blocks, hence the re-walk below).
            if !orphan_inodes.is_empty() {
                let orphan_set: BTreeSet<u64> = orphan_inodes.iter().copied().collect();
                report.scrubbed_catalog_entries = self.index_scrub_ids(&orphan_set)?;
            }

            // Phase 1b (v6): restamp parent pointers to what the name tree says.
            for (child, dir, name) in link_faults {
                self.relink_inode(child, dir, &name)?;
            }

            // Phase 1c (NAMEINDEX B432): a ready name index that disagrees with the
            // names is rebuilt (one commit of its own; the refcount rebuild below re-walks after it).
            if !names.missing.is_empty() || !names.stale.is_empty() {
                self.reindex_names()?; // its own commit: a consistent root either side
                if self.standing() != crate::fs::Standing::Settled {
                    // UNAFSCONTRACT2 (SR10246): that commit landed by read-back and the reload failed: nothing more on this RAM.
                    return Err(FileSystemError::MustRemount);
                }
            }

            // Phase 1d (FILEVERSIONS B714): the ledger rewritten from the rings (before the refcount rebuild,
            // which re-walks after it — the rewrite moves the reclaim inode's block).
            if ledger_stale {
                self.version_ledger_rebuild(&census)?;
            }
            // VERSIONSCOMPAT (SR154): a volume that holds versions carries the ROCOMPAT `versions` bit (one
            // written by B714 before the flag existed gets it here; the commit below persists it). Never cleared.
            if census.versions > 0 {
                self.mark_rocompat(crate::root::ROOT_FLAG_VERSIONS);
            }

            // Phase 2: re-walk and rebuild the refcount map to the computed
            // truth. K8b: a block's true refcount is the NUMBER of referencing
            // roots — the live tree plus every retained snapshot that reaches it —
            // so the rebuild counts multiplicities, not a flat 1 (a flat rebuild
            // would under-count shared blocks and a later snapshot drop could then
            // free a block another root still lives on).
            let walk = self.reachability_counts()?;
            if !walk.damaged.is_empty() || !walk.snapshots.is_empty() {
                return Err(FileSystemError::CorruptVolume("a record changed under the repair")); // FSCKFREE (SR10912)
            }
            // UNAFSMAP: leaf by leaf, touching (and pinning) only the leaves whose
            // counts differ from the truth — no 4 B/block vector.
            let reclaimed = {
                let (rm, dev) = self.refmap_and_device();
                rm.rebuild_from(dev, &walk.counts, |v| v.0)?
            };
            report.reclaimed_blocks = reclaimed;
            self.commit()?;
            Ok(())
        })();
        if let Err(e) = repaired {
            self.txn_unwind_pub();
            return Err(e);
        }
        Ok(report)
    }

    /// Consistency recovery entry point (host tools' `fsck --repair`). Under
    /// CoW there is no journal to replay or reset — this is `fsck(true)`.
    pub fn recover(&mut self) -> Result<FsckReport, FileSystemError> {
        self.fsck(true)
    }

    /// The TRUE refcount of every reachable block: how many roots reach it.
    /// The live tree contributes the static system blocks (superblock + root
    /// area), the committed inode-map and refcount-map blocks, and the trees
    /// hanging from the reserved inodes and the name tree; each retained
    /// snapshot (K8b) contributes the blocks its own root reaches through its
    /// inode map. A block shared by N roots is counted N times — this is the
    /// ground truth the persisted refcount map must match, and what repair
    /// rebuilds. Read-only. FSCKFREE (SR10912): a record that does not parse, or not to its end, is named in the answer and
    /// the walk goes on; the caller then frees nothing. An error of the device ends it.
    fn reachability_counts(&mut self) -> Result<Walk, FileSystemError> {
        let block_count = self.superblock.block_count;
        let mut walk = Walk::default();
        let counts = &mut walk.counts;

        // --- The live root ---
        Self::bump_block(0, block_count, counts);
        Self::bump_block(ROOT_BLOCK, block_count, counts);
        for b in self.map_blocks().collect::<Vec<_>>() {
            Self::bump_block(b, block_count, counts);
        }
        // Every ALLOCATED inode-map slot is a reference: under CoW the imap
        // is the pointer graph's spine (root → imap → inode → extents), so a
        // file with no directory name — the `create_inode` shape host
        // embedders use — is still live. (Directory entries and the catalog
        // both resolve THROUGH the imap, so walking the slots covers every
        // name- and query-reachable inode too.)
        let ids: Vec<u64> = (1..self.imap_ref().len() as u64)
            .filter(|&id| self.imap_ref().get(id as usize).copied().unwrap_or(0) != 0)
            .collect();
        for id in ids {
            let pb = self.imap_ref()[id as usize];
            let r = match self.read_inode_index(id) {
                Ok((inode, index)) => self.walk_record(&inode, &index, id, pb, None, &mut walk),
                Err(e) => Err(e),
            };
            if let Err(e) = r {
                if !of_the_record(&e) {
                    return Err(e);
                }
                walk.damaged.insert(id);
            }
        }
        walk.settle(|id| self.imap_ref().get(id as usize).is_some_and(|pb| *pb != 0));

        // --- Every retained snapshot root (K8b) ---
        // A snapshot holds one reference to each block its inode-map tree reaches: a walk of its own, by the same rules, and its
        // counts added to the live ones.
        if !walk.damaged.contains(&crate::superblock::SNAP_INDEX_INODE_ID) {
            for snap in self.snapshot_index()? {
                let s = match self.snapshot_walk(&snap) {
                    Ok(s) => s,
                    // Its own map cannot be read.
                    Err(e) if of_the_record(&e) => {
                        walk.snapshots.insert(snap.generation);
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                for (b, (n, _)) in s.counts {
                    let c = walk.counts.entry(b).or_insert((0, 0));
                    c.0 = c.0.saturating_add(n);
                }
                // A name in it that leads astray holds nothing, for no count hangs on a name. It goes with the snapshot.
                if !(s.wrong.is_empty() && s.double.is_empty() && s.same.is_empty()) {
                    walk.torn_snapshots.insert(snap.generation);
                }
                for (found, into) in [(s.damaged, &mut walk.snapshots), (s.short, &mut walk.short_snapshots), (s.stray, &mut walk.stray_snapshots), (s.torn, &mut walk.torn_snapshots)] {
                    if !found.is_empty() {
                        into.insert(snap.generation);
                    }
                }
            }
        }

        // --- The queue --- (QUEUEWAITS SR10912)
        // A deleted snapshot whose blocks wait to be given back (the power went in between) still holds one reference to each, until the
        // next mount or `reclaim_drain` gives them back. A repair that lowered them would leave the queue to lower them again.
        if !walk.damaged.contains(&crate::superblock::RECLAIM_INODE_ID) {
            for b in self.reclaim_queue()?.into_iter().flat_map(|e| e.blocks).filter(|b| *b > ROOT_BLOCK && *b < block_count) {
                let c = walk.counts.entry(b).or_insert((0, 0));
                c.0 = c.0.saturating_add(1);
                walk.waiting += 1;
            }
        }

        Ok(walk)
    }

    /// FSCKFREE (SR10912): what one kept snapshot names, by the rules of the live walk.
    fn snapshot_walk(&mut self, snap: &crate::fs::SnapshotEntry) -> Result<Walk, FileSystemError> {
        let block_count = self.superblock.block_count;
        let (imap, own) = self.snapshot_map(snap.imap_block, snap.imap_leaves)?;
        let mut walk = Walk::default();
        for b in own {
            Self::bump_block(b, block_count, &mut walk.counts);
        }
        for (id, &pb) in imap.iter().enumerate().filter(|s| *s.1 != 0) {
            let id = id as u64;
            if pb >= block_count {
                walk.damaged.insert(id);
                continue;
            }
            let r = match self.read_inode_index_in(&imap, id) {
                Ok((inode, index)) => self.walk_record(&inode, &index, id, pb, Some(&imap), &mut walk),
                Err(e) => Err(e),
            };
            if let Err(e) = r {
                if !of_the_record(&e) {
                    return Err(e);
                }
                walk.damaged.insert(id);
            }
        }
        walk.settle(|id| imap.get(id as usize).is_some_and(|pb| *pb != 0));
        Ok(walk)
    }

    /// One inode's claims. The INDIRECT index blocks that hold a spilled extent list, and an extent-backed ring's storage, are
    /// inode metadata outside `chunks`: named too, or a repair would free them. `imap` = the snapshot's, or the live one.
    fn walk_record(&mut self, inode: &Inode, index: &ExtentList, id: u64, pb: u64, imap: Option<&[u64]>, walk: &mut Walk) -> Result<(), FileSystemError> {
        let block_count = self.superblock.block_count;
        let mut sound = walk.claim(pb, block_count, id, false);
        let sum = |n: &alloc::string::String| crate::hash::hash_bytes(n.as_bytes());
        walk.who.insert(id, (inode.kind.clone(), if inode.unread { 0 } else { inode.parent }, inode.name.as_ref().map(sum)));
        sound &= match id {
            crate::superblock::ROOT_INODE_ID => inode.kind == FileKind::Directory,
            crate::superblock::CATALOG_INODE_ID..=crate::superblock::RECLAIM_INODE_ID => inode.kind == FileKind::System,
            _ => true,
        };
        if inode.stray {
            walk.stray.insert(id);
        }
        if inode.torn {
            walk.torn.insert(id);
        }
        if imap.is_none() && !inode.unread && inode.parent != 0 && id >= crate::superblock::FIRST_USER_INODE_ID {
            walk.parents.push((id, inode.parent));
        }
        let bare = self.superblock.indexed() && id >= crate::superblock::FIRST_USER_INODE_ID && (inode.parent, inode.ctime) == (0, 0);
        if inode.unread || bare || gaps(&inode.chunks, inode.size) {
            walk.short.insert(id);
        }
        if inode.unread || bare {
            walk.versions.insert(id);
        }
        sound &= !inode.unbroken() || inode.reach() == Some(inode.size);
        sound &= Inode::rising(&inode.chunks) && walk.claim_all(&inode.chunks, block_count, id, false);
        sound &= index.iter().all(|e| e.length != 0) && walk.claim_all(index, block_count, id, false);
        for (key, extents) in &inode.large_attributes {
            sound &= Inode::rising(extents) && walk.claim_all(extents, block_count, id, false);
            let len = extents.iter().fold(0u64, |n, e| n.saturating_add(e.length));
            Self::no_hole(extents, len)?;
            // ROWDOUBT (SR10913): does the value decode, and is it an access row, which is never stored apart?
            let lost = match self.bytes_of(extents, len).and_then(|b| Ok(crate::codec::deserialize::<crate::AttributeValue>(&b)?)) {
                Ok(_) => false,
                Err(e) if of_the_record(&e) => true,
                Err(e) => return Err(e),
            };
            if lost {
                walk.short.insert(id);
            }
            if imap.is_none() && (lost || crate::fs::is_access_row(key)) {
                walk.rows.push((id, key.clone()));
            }
        }
        // FILEVERSIONS (B714): every kept version holds one reference on each block it names, and shares blocks with the live
        // contents and with other versions of the same file.
        if id == crate::superblock::RECLAIM_INODE_ID {
            walk.ledger = crate::fs::versions::decode_ledger(&inode.versions).map(|l| l.rows.iter().map(|r| (r.inode, r.count)).collect()).unwrap_or_default();
        } else {
            let ring = crate::fs::versions::decode_ring(&inode.versions)?;
            walk.rings.insert(id, ring.len() as u64);
            for v in ring {
                sound &= Inode::rising(&v.extents) && walk.claim_all(&v.extents, block_count, id, true);
                if gaps(&v.extents, v.size) {
                    walk.short.insert(id);
                    walk.versions.insert(id);
                }
            }
        }
        // v6: the catalog's two index trees are owned by the catalog inode.
        if id == self.superblock.catalog_inode && self.superblock.indexed() {
            for b in self.catalog_blocks_of(inode)? {
                sound &= walk.claim(b, block_count, id, false);
            }
        }
        if inode.kind == FileKind::Directory && inode.size > 0 {
            // A list that ends before its contents do reads as fewer files, or as none (SR10912).
            let list = crate::codec::whole_list::<crate::fs::DirEntry>(&self.bytes_of(&inode.chunks, inode.size)?)?;
            for e in list.ok_or(FileSystemError::CorruptVolume("a folder's list ends before its contents do"))? {
                walk.names.push((id, sum(&e.name), e.inode_id, e.kind));
            }
        }
        if (crate::superblock::SNAP_INDEX_INODE_ID..=crate::superblock::RECLAIM_INODE_ID).contains(&id) {
            sound &= self.list_whole(inode)?;
        }
        if sound { Ok(()) } else { Err(FileSystemError::CorruptVolume("inode record")) }
    }

    /// Bump one block's reachable-root count, bounded to the volume span.
    fn bump_block(block: u64, block_count: u64, counts: &mut BTreeMap<u64, (u32, u32)>) {
        if block < block_count {
            let n = counts.entry(block).or_insert((0, 0));
            n.0 = n.0.saturating_add(1);
        }
    }

    /// v6: walk the name tree and list every `(child, dir, name)` whose child
    /// inode's parent pointer is not `dir`, or whose stored name (when
    /// stored) is not `name`. Empty on a pre-v6 volume (no pointers to check).
    fn parent_link_faults(&mut self) -> Result<Vec<(u64, u64, alloc::string::String)>, FileSystemError> {
        let mut faults = Vec::new();
        if !self.superblock.indexed() {
            return Ok(faults);
        }
        let root = self.superblock.root_inode;
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        seen.insert(root);
        let mut stack = alloc::vec![root];
        while let Some(dir) = stack.pop() {
            for e in self.ls(dir)? {
                if !seen.insert(e.inode_id) {
                    continue;
                }
                let child = self.read_inode(e.inode_id)?;
                let name_ok = match &child.name {
                    Some(n) => *n == e.name,
                    None => e.name.len() > crate::inode::INODE_META_NAME_MAX,
                };
                if child.parent != dir || !name_ok {
                    faults.push((e.inode_id, dir, e.name.clone()));
                }
                if e.kind == crate::inode::FileKind::Directory {
                    stack.push(e.inode_id);
                }
            }
        }
        Ok(faults)
    }

    /// The set of inode ids the attribute index references (deduplicated):
    /// both B+trees on v6, the flat list on v3–v5.
    fn catalog_inode_ids(&mut self) -> Result<BTreeSet<u64>, FileSystemError> {
        self.index_inode_ids()
    }
}
