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
//! snapshot index, reclaim queue); the catalog is a purely secondary index.
//! K8b's retained roots ADD roots to this walk — that arc must extend
//! [`UnaFS::fsck`]'s root set before it lands (standing STOP-class note).

use crate::fs::{FileSystemError, UnaFS};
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
        let reach = self.reachability_walk()?;
        let catalog_ids = self.catalog_inode_ids()?;

        let orphan_inodes: Vec<u64> = catalog_ids
            .iter()
            .copied()
            .filter(|&id| self.imap_ref().get(id as usize).copied().unwrap_or(0) == 0)
            .collect();

        // UNAFSMAP: walk the map LEAF by leaf (a leaf with no in-use entry —
        // every hole — is skipped without a read; pages go through the
        // bounded cache).
        let mut leaked_blocks = Vec::new();
        let mut blocks_in_use = 0u64;
        {
            let (rm, dev) = self.refmap_and_device();
            for leaf in 0..rm.leaf_count() {
                if rm.leaf_used(leaf) == 0 {
                    continue;
                }
                let base = leaf * crate::refmap::REFS_PER_LEAF;
                for (i, c) in rm.leaf_counts(dev, leaf)?.into_iter().enumerate() {
                    let block = base + i as u64;
                    if c != 0 && block < block_count {
                        blocks_in_use += 1;
                        if !reach.contains(&block) {
                            leaked_blocks.push(block);
                        }
                    }
                }
            }
        }

        let link_faults = self.parent_link_faults()?;
        let names = self.name_index_check()?;
        let census = self.version_census()?; // FILEVERSIONS (B714)
        let ledger_stale = self.version_ledger().map(|l| l.rows != census.rows).unwrap_or(true);

        let mut report = FsckReport {
            dirty_journal: false,
            blocks_in_use,
            reachable_blocks: reach.len() as u64,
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
            let count_map = self.reachability_counts()?;
            // UNAFSMAP: leaf by leaf, touching (and pinning) only the leaves whose
            // counts differ from the truth — no 4 B/block vector.
            let reclaimed = {
                let (rm, dev) = self.refmap_and_device();
                rm.rebuild_from(dev, &count_map)?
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

    /// The set of every block reachable from ANY of the volume's roots (the
    /// live root and every retained snapshot). Used for leak detection: a
    /// block counted in-use but in no root's reach is a leak. Derived from
    /// [`reachability_counts`] (a block is reachable iff its count > 0).
    fn reachability_walk(&mut self) -> Result<BTreeSet<u64>, FileSystemError> {
        Ok(self.reachability_counts()?.into_keys().collect())
    }

    /// The TRUE refcount of every reachable block: how many roots reach it.
    /// The live tree contributes the static system blocks (superblock + root
    /// area), the committed inode-map and refcount-map blocks, and the trees
    /// hanging from the reserved inodes and the name tree; each retained
    /// snapshot (K8b) contributes the blocks its own root reaches through its
    /// inode map. A block shared by N roots is counted N times — this is the
    /// ground truth the persisted refcount map must match, and what repair
    /// rebuilds. Read-only; any parse failure aborts with `Err` so repair
    /// never acts on a partial walk.
    fn reachability_counts(&mut self) -> Result<BTreeMap<u64, u32>, FileSystemError> {
        let block_count = self.superblock.block_count;
        let mut counts: BTreeMap<u64, u32> = BTreeMap::new();

        // --- The live root ---
        Self::bump_block(0, block_count, &mut counts);
        Self::bump_block(ROOT_BLOCK, block_count, &mut counts);
        for b in self.map_blocks().collect::<Vec<_>>() {
            Self::bump_block(b, block_count, &mut counts);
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
            let inode = self.read_inode(id)?;
            Self::bump_block(pb, block_count, &mut counts);
            // `read_inode` reconstructs a spilled inode, so `chunks` already
            // covers its overflow DATA blocks. The INDIRECT index blocks that
            // hold the overflow extent list are inode metadata outside `chunks`
            // — bump them too, or fsck would call them leaked and repair free
            // live extent-list storage.
            for e in &inode.chunks {
                Self::bump_extent(e, block_count, &mut counts);
            }
            for e in &self.inode_index_extents_at(pb)? {
                Self::bump_extent(e, block_count, &mut counts);
            }
            for extents in inode.large_attributes.values() {
                for e in extents {
                    Self::bump_extent(e, block_count, &mut counts);
                }
            }
            // FILEVERSIONS (B714): every kept version holds one reference on each block it names (the
            // ring's own storage is in the index above).
            for e in &crate::fs::versions::ring_extents(&inode.versions)? {
                Self::bump_extent(e, block_count, &mut counts);
            }
        }
        // v6: the catalog's two index trees are owned by the catalog inode.
        for b in self.catalog_tree_blocks()? {
            Self::bump_block(b, block_count, &mut counts);
        }

        // --- Every retained snapshot root (K8b) ---
        // A snapshot holds one reference to each block its inode-map tree
        // reaches; `snapshot_blocks` enumerates exactly that set (the same set
        // `snapshot_create` increfed and `snapshot_drop` decrefs), so bumping
        // once per listed block reproduces the runtime refcounts precisely.
        for snap in self.snapshot_index()? {
            for b in self.snapshot_blocks(snap.imap_block, snap.imap_leaves)? {
                Self::bump_block(b, block_count, &mut counts);
            }
        }

        Ok(counts)
    }

    /// Bump one block's reachable-root count, bounded to the volume span.
    fn bump_block(block: u64, block_count: u64, counts: &mut BTreeMap<u64, u32>) {
        if block < block_count {
            *counts.entry(block).or_insert(0) += 1;
        }
    }

    /// Bump the count of every block a single extent covers (bounded to the
    /// volume span; a hostile extent marks nothing real).
    fn bump_extent(
        extent: &crate::inode::Extent,
        block_count: u64,
        counts: &mut BTreeMap<u64, u32>,
    ) {
        let n = extent.length.div_ceil(BLOCK_SIZE);
        for i in 0..n {
            match extent.physical_block.checked_add(i) {
                Some(block) if block < block_count => {
                    *counts.entry(block).or_insert(0) += 1;
                }
                _ => break,
            }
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
