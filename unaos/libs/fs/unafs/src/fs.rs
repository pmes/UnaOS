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

//! K8a: the COPY-ON-WRITE UnaFS core.
//!
//! Every mutation allocates fresh blocks — nothing reachable from the last
//! committed root is EVER overwritten in place. Each public mutating
//! operation is one transaction: CoW the affected data/metadata to fresh
//! blocks, then [`commit`](UnaFS::commit) — persist the inode map and the
//! refcount map (themselves CoW), barrier, and flip ONE 512 B root sector
//! (A/B generation-stamped slots, `root.rs`). A power cut at any point yields
//! the old tree or the new tree, never a hybrid; the WAL is gone — atomicity
//! is structural, not logged.
//!
//! UNAFSCONTRACT3 (SR10250): every crash-consistency sentence in this crate ("a power cut leaves the old tree or the
//! new", "crash-safe", "one atomic root", "both or neither") holds under the device contract (W, F, R) and the sector
//! assumption S stated on [`Doubt`]; every answer about the medium (`Landed`, `NotLanded`, a resolve) under W, F, R.
//! A failed root-slot write answers NotLanded (the old tree) or Unknown, never "the new one" by itself.
//!
//! * **Inode identity (Fork-1 verdict):** inode ids are STABLE LOGICAL
//!   numbers; the inode map (`imap`, a CoW'd on-disk object) carries
//!   id → current physical block. Directory entries, catalog entries, and
//!   the kernel's K6 ACL keys survive every mutation unchanged.
//! * **Allocation:** a refcount map ([`crate::refmap::RefMap`]) — free ⇔
//!   reachable from no retained root. Its two-view (`current`/`frozen`)
//!   allocate discipline is what enforces never-overwrite-in-place.
//! * **Future shape, day one:** the root reaches a SNAPSHOT INDEX and a
//!   persistent RECLAIM QUEUE, both ordinary UnaFS objects (`System` inodes
//!   at reserved logical ids). v1 policy: snapshot cap 16 ([`SNAPSHOT_CAP`]),
//!   reclaim drains eagerly (a non-empty queue found at mount is drained
//!   before the mount returns — a half-drained queue is crash-safe because
//!   the drain itself is one commit).

use crate::btree::{Btree, BtreeError, DeviceStore, HeldSet, LexCmp};
use crate::catalog::{CatalogEntry, deserialize_catalog, serialize_catalog};
use crate::index::{CatalogRecord, IndexFact, ReadStore};
use crate::inode::{AttributeValue, Extent, ExtentList, FileKind, Inode, InodeError};
use crate::maptree::{Shape, Tree, block_sum, is_paged_node};
use crate::refmap::RefMap;
use crate::clock::Stamp;
use crate::root::{ROOT_BLOCK, RootRecord, RootSlot};
use crate::storage::{BLOCK_SIZE, BlockDevice, Error as StorageError};
use crate::superblock::{
    CATALOG_INODE_ID, RECLAIM_INODE_ID, ROOT_INODE_ID, SNAP_INDEX_INODE_ID, Superblock,
    SuperblockError,
};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use thiserror::Error;

use crate::catalog::hash_value;

use crate::query::{Expr, Predicate, Query, QueryOp};

#[path = "nameindex.rs"]
pub mod nameindex; // NAMEINDEX (B432): the volume-wide name index — a child module, so it reaches the private core
#[path = "versions.rs"]
pub mod versions; // FILEVERSIONS (B714): an overwrite keeps the old extents as a version of the inode — a child module, so it reaches the private core
use alloc::collections::BTreeSet;
#[cfg(feature = "std")]
use bandy::{BandyMember, SMessage};

/// Inode-map entries (u64 physical-block pointers) per 4096 B leaf block.
pub const IMAP_ENTRIES_PER_LEAF: u64 = BLOCK_SIZE / 8;
/// Leaf pointers per index block — bounds a LEGACY (v3–v6) map at one
/// indirect level (262,144 inode ids).
pub const IMAP_MAX_LEAVES: u64 = BLOCK_SIZE / 8;
/// UNAFSMAP: the paged (v7) inode map's leaf cap — 2^22 leaves, 2^31 ids.
pub const IMAP_MAX_LEAVES_PAGED: u64 = 1 << 22;

/// v1 snapshot-retention POLICY cap (the structure is unbounded: the index is
/// an ordinary growable UnaFS object; lifting the cap is a constant change).
pub const SNAPSHOT_CAP: usize = 16;

#[derive(Error, Debug)]
pub enum FileSystemError {
    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("Superblock error: {0}")]
    Superblock(#[from] SuperblockError),
    #[error("Inode error: {0}")]
    Inode(#[from] InodeError),
    #[error("Serialization error: {0}")]
    Serialization(#[from] crate::codec::CodecError),
    #[error("No free space available")]
    NoSpace,
    #[error("Root inode missing")]
    RootMissing,
    #[error("Not a directory")]
    NotADirectory,
    #[error("File already exists")]
    FileExists,
    #[error("Attribute too large for inline storage")]
    AttributeTooLarge,
    /// MEMROOM (SBRKCEIL CONDITIONS-R3 1): a fallible reservation (`try_reserve`) for a result set was refused — the
    /// caller answers `-ENOMEM`, never an abort.
    #[error("Out of memory")]
    OutOfMemory,
    #[error("Invalid Attribute Data")]
    InvalidAttributeData,
    #[error("Query error: {0}")]
    Query(String),
    #[error("Entry not found")]
    NotFound,
    #[error("Is a directory")]
    IsADirectory,
    /// RMDIR (SO18): the directory named for removal still holds entries — the
    /// POSIX `ENOTEMPTY`. Deliberately a DISTINCT variant from
    /// [`IsADirectory`](Self::IsADirectory): `unlink` refuses a directory
    /// because of its KIND, `rmdir` refuses one because of its CONTENTS, and a
    /// caller that cannot tell those apart cannot render the two errors an
    /// operator has to act on differently (`-EISDIR` vs `-ENOTEMPTY`).
    #[error("Directory not empty")]
    DirectoryNotEmpty,
    #[error("Attribute not found")]
    AttributeNotFound,
    #[error("Cannot move a directory into itself or its descendants")]
    DirectoryLoop,
    #[error("Corrupt volume: {0}")]
    CorruptVolume(&'static str),
    #[error("Snapshot retention cap reached ({0} max)")]
    SnapshotCapReached(usize),
    #[error("Snapshot not found (generation {0})")]
    SnapshotNotFound(u64),
    /// VOLKEY (B684): the volume carries a key slot (unafs-records.md §R2a) and the mount was given no key —
    /// [`UnaFS::mount`] refuses every keyed volume; [`UnaFS::mount_with`] opens one.
    #[error("The volume is keyed: it opens only with its password or recovery key")]
    KeyRequired,
    /// VOLKEY (B684): the key slot refused (wrong key, unreadable slot, KDF memory).
    #[error("Key slot: {0}")]
    KeySlot(crate::keyslot::KeySlotError),
    /// VERSIONSCOMPAT (SR154): the root record carries ROCOMPAT bits this build does not know (the value: those
    /// bits, `flags & ROOT_ROCOMPAT_MASK & !ROOT_ROCOMPAT_KNOWN`) — the volume is mounted READ-ONLY and every
    /// mutation, commit and `fsck --repair` is refused before it reaches the root (unafs-records.md §R12, §R17).
    #[error("The volume is read-only here: it uses features this build does not know (rocompat {0:#x})")]
    ReadOnly(u64),
    /// ROOTINCOMPAT (SR159): the root record carries INCOMPAT bits this build does not know (the value: those
    /// bits, `flags & ROOT_INCOMPAT_MASK & !ROOT_INCOMPAT_KNOWN`) — the mount is REFUSED before the maps are
    /// read (not read-only: nothing of the volume is interpreted) (unafs-records.md §R12).
    #[error("The volume cannot be opened here: it uses features this build does not know (incompat {0:#x})")]
    Incompatible(u64),
    /// UNAFSCONTRACT (SR10245): this mount refuses every change until it is remounted — a failed transaction's unwind
    /// could not reload the committed root ([`Standing::Poisoned`]), or a root-slot write is in doubt and the root
    /// slots could not be read back ([`Standing::Unknown`]). [`UnaFS::standing`] says which.
    #[error("This mount refuses changes until it is remounted (its last failed commit could not be settled against the medium)")]
    MustRemount,
    /// UNAFSCONTRACT4 (SR10258): a write of block 0 or of the root block returned an error and the crate could not show
    /// afterwards that the block holds the old or the new bytes (it read back other bytes and putting the old bytes back
    /// failed, or the read-back itself failed): the volume MAY NOT MOUNT until it is repaired. Never paired with Landed;
    /// on [`Replaced::NotLanded`] it means "not saved, and the volume may need repair before it opens". The instance is
    /// [`Standing::Unknown`] and the doubt it holds answers [`Doubt::at_risk`] `true`. UNAFSCONTRACT5 (SR10261): only
    /// when the medium itself cannot be trusted — the crate looked after its put-back and the device answered no look
    /// (UNCHECKED: [`Doubt::damaged`] `false`, a resolve settles it once the device answers) or the look saw the block
    /// not whole (DAMAGED: [`Doubt::damaged`] `true`). A failed write whose look read the volume whole is not at risk.
    #[error("A write of the superblock or root block failed and could not be checked: the volume may not mount until it is repaired")]
    VolumeAtRisk,
    /// UNAFSCONTRACT5 (SR10261): this call's own change did NOT land (it issued no root-slot write of its own); a
    /// version-drop commit it issued to make room is in doubt, and that doubt is not [`Doubt::at_risk`]. The doubt is the
    /// DROP's, never the change's: its resolve answers Landed = the drop landed (every version it took off the permit's list is gone),
    /// NotLanded = it did not (all of them kept), Unknown = not yet.
    #[error("Not saved; the removal of the listed versions to free room is in doubt (resolve its doubt to learn whether they are gone)")]
    DropInDoubt(alloc::boxed::Box<Doubt>),
    /// UNAFSCONTRACT5 (SR10261): as [`DropInDoubt`](Self::DropInDoubt), and the drop's doubt IS [`Doubt::at_risk`]: the
    /// volume may not mount. [`Doubt::damaged`] says whether a resolve can still settle it (UNCHECKED) or not (DAMAGED).
    #[error("Not saved; a version drop made to free room failed its root write and could not be checked: the volume may not mount")]
    DropVolumeAtRisk(alloc::boxed::Box<Doubt>),
    /// UNAFSPERMIT (SR10262, R2-6): [`UnaFS::with_room_permit`] called inside another one's closure — refused, the
    /// closure not run (a permit belongs to exactly the one call it was given for).
    #[error("A room permit is already in force: a permit cannot be given inside another")]
    RoomPermitNested,
}

/// UNAFSPERMIT (SR10262; rulings R138, R141): a person's yes to removing exactly these kept versions to make room,
/// as (inode id, version `seq`) pairs. Built only by [`RoomPermit::versions`]; carried into ONE call by
/// [`UnaFS::with_room_permit`] or spent by [`UnaFS::drop_versions`]. No permit = no kept version is ever removed to
/// make room: an unattended writer or a system store stops with `NoSpace`.
///
/// A PERMIT HAS NO VOLUME IDENTITY (review A3). The pairs are small numbers that repeat from volume to volume: a list
/// built on one mount and spent on another removes whatever it happens to name there. Build and spend a permit on the
/// SAME mount, and throw away every open list at a remount and after an `fsck` repair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomPermit {
    versions: Vec<(u64, u64)>,
}

impl RoomPermit {
    /// The versions the person agreed to remove. Duplicates are dropped; the order is not significant (the crate takes
    /// them oldest `seq` first).
    pub fn versions(v: impl IntoIterator<Item = (u64, u64)>) -> RoomPermit {
        let mut versions: Vec<(u64, u64)> = v.into_iter().collect();
        versions.sort_unstable();
        versions.dedup();
        RoomPermit { versions }
    }

    /// The listed (inode id, seq) pairs, for the face to echo.
    pub fn listed(&self) -> &[(u64, u64)] {
        &self.versions
    }
}

/// UNAFSPERMIT (SR10262, condition 4): what [`UnaFS::drop_versions`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedVersions {
    /// The refcount map's own free count after the drop minus before, unsaturated: negative when the removed versions'
    /// blocks were shared (a snapshot, the live file) and the commit's metadata cost more than it freed.
    pub map_change: i64,
    /// The change in [`UnaFS::free_blocks`] (what a person can use), after minus before, 0 when it did not grow.
    pub data_free_change: u64,
    /// The (inode id, seq) pairs removed (listed pairs no longer kept are skipped).
    pub removed: Vec<(u64, u64)>,
}

/// UNAFSPERMIT (SR10262, the cloud seat's addition): what [`UnaFS::permit_frees`] answers — what removing a permit's
/// listed versions would free, computed by the same refcount arithmetic as the room pre-check, nothing removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermitFrees {
    /// The change [`UnaFS::free_blocks`] would show (blocks as a person can use them: the reserve taken off).
    pub data_free_change: u64,
    /// Listed pairs that are kept versions now.
    pub live: u64,
    /// Listed pairs skipped: the inode is gone, or its ring no longer holds that seq.
    pub stale: u64,
}

/// UNAFSPERMIT (SR10262, R2-6): holds a permit's scope; its `Drop` clears the permit, so neither a return nor a panic
/// caught around [`UnaFS::with_room_permit`] can leave one in force.
struct PermitGuard<'a, D: BlockDevice> {
    fs: &'a mut UnaFS<D>,
}

impl<D: BlockDevice> Drop for PermitGuard<'_, D> {
    fn drop(&mut self) {
        self.fs.permit = None;
        self.fs.permit_scope = false;
        self.fs.txn_depth = 0;
    }
}

/// A directory entry pointing to an inode (by stable LOGICAL id).
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct DirEntry {
    pub name: String,
    pub inode_id: u64,
    pub kind: FileKind,
}

/// A file staged for the bulk create+write path
/// ([`UnaFS::create_files_batch`]). Carries everything one `create_file` +
/// `write_data` + N × `set_attribute` would, so the batch can fold them into
/// ONE inode write per file and a single parent-directory + catalog rewrite for
/// the whole set.
pub struct BatchFile {
    /// The child name under the batch's parent directory.
    pub name: String,
    /// The file's initial contents (empty for a zero-length file).
    pub data: Vec<u8>,
    /// Typed attributes to attach, indexed in the catalog exactly as
    /// `set_attribute` would.
    pub attributes: BTreeMap<String, AttributeValue>,
}

/// One retained root in the snapshot index (K8b populates these; the on-disk
/// object exists — empty — from format time, so retention is a code change,
/// never a format migration).
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotEntry {
    /// The commit generation this snapshot retains.
    pub generation: u64,
    /// The retained root's inode-map index block + leaf count (everything a
    /// two-root diff walk needs).
    pub imap_block: u64,
    pub imap_leaves: u64,
    /// K6 typed attributes ride the entry: name, creator principal, timestamp.
    pub name: String,
    pub creator: String,
    pub timestamp: u64,
}

impl SnapshotEntry {
    /// Owner-or-kernel destructive authority (K8b §4, the BANDY
    /// owner-only-destructive ruling applied to snapshots): dropping a retained
    /// root is permitted iff the `invoker` principal is this snapshot's
    /// `creator` or the `kernel_principal`. The library records the creator and
    /// exposes this decision; the actual enforcement point is the ACL/verb
    /// layer (the kernel shell runs at kernel authority, so its drops always
    /// pass — the trivial `invoker == kernel_principal` case). Pure, so host
    /// twins can exercise owner/other/kernel without a mount.
    pub fn drop_permitted(&self, invoker: &str, kernel_principal: &str) -> bool {
        invoker == kernel_principal || invoker == self.creator
    }
}

/// One dropped root awaiting reclamation. Drop NEVER frees blocks directly —
/// it enqueues; the drain decrefs. v1 drains eagerly (to empty before the
/// dropping call returns / before a mount completes); background mode later
/// is the same queue drained by a worker. Crash-safe (under the device contract
/// and S, see [`Doubt`]): the whole drain is one commit, so a power cut mid-drain
/// resumes from the full queue on next mount.
#[derive(Debug, Clone, PartialEq)]
pub struct ReclaimEntry {
    /// The dropped root's generation (provenance).
    pub generation: u64,
    /// The blocks the dropped root held the last reference to.
    pub blocks: Vec<u64>,
}

// UNAFSCODEC (SR53): the spec §R encodings of the list records stored as
// object data (docs/dev/OS/09_FILESYSTEM/unafs-records.md §R9, §R11, §R12).

/// §R9 `DirEntry`: name string, `u64` logical inode id, [`FileKind`].
impl crate::codec::Encode for DirEntry {
    fn encode(&self, w: &mut crate::codec::Writer) {
        w.str(&self.name);
        w.u64(self.inode_id);
        crate::codec::Encode::encode(&self.kind, w);
    }
}

impl crate::codec::Decode for DirEntry {
    const NAME: &'static str = "DirEntry";
    const MIN_LEN: usize = 20;
    fn decode(r: &mut crate::codec::Reader<'_>) -> Result<Self, crate::codec::DecodeError> {
        Ok(DirEntry {
            name: r.string("DirEntry.name")?,
            inode_id: r.u64("DirEntry.inode_id")?,
            kind: FileKind::decode_field(r, "DirEntry.kind")?,
        })
    }
}

/// §R11 `SnapshotEntry`: three `u64`, two strings, one `u64`.
impl crate::codec::Encode for SnapshotEntry {
    fn encode(&self, w: &mut crate::codec::Writer) {
        w.u64(self.generation);
        w.u64(self.imap_block);
        w.u64(self.imap_leaves);
        w.str(&self.name);
        w.str(&self.creator);
        w.u64(self.timestamp);
    }
}

impl crate::codec::Decode for SnapshotEntry {
    const NAME: &'static str = "SnapshotEntry";
    const MIN_LEN: usize = 48;
    fn decode(r: &mut crate::codec::Reader<'_>) -> Result<Self, crate::codec::DecodeError> {
        Ok(SnapshotEntry {
            generation: r.u64("SnapshotEntry.generation")?,
            imap_block: r.u64("SnapshotEntry.imap_block")?,
            imap_leaves: r.u64("SnapshotEntry.imap_leaves")?,
            name: r.string("SnapshotEntry.name")?,
            creator: r.string("SnapshotEntry.creator")?,
            timestamp: r.u64("SnapshotEntry.timestamp")?,
        })
    }
}

/// §R12 `ReclaimEntry`: `u64` generation, then the block list.
impl crate::codec::Encode for ReclaimEntry {
    fn encode(&self, w: &mut crate::codec::Writer) {
        w.u64(self.generation);
        w.seq(&self.blocks);
    }
}

impl crate::codec::Decode for ReclaimEntry {
    const NAME: &'static str = "ReclaimEntry";
    const MIN_LEN: usize = 16;
    fn decode(r: &mut crate::codec::Reader<'_>) -> Result<Self, crate::codec::DecodeError> {
        Ok(ReclaimEntry {
            generation: r.u64("ReclaimEntry.generation")?,
            blocks: r.seq("ReclaimEntry.blocks")?,
        })
    }
}

crate::codec::list_name!(
    DirEntry => "DirEntry",
    SnapshotEntry => "SnapshotEntry",
    ReclaimEntry => "ReclaimEntry",
);

/// Commit-path benchmark counters (vaire ruling: the numbers must exist).
/// The kernel witness prints these next to a CNTPCT tick delta; the host
/// bench reads them directly.
///
/// UNAFSCONTRACT3 (SR10250) — reading a Result op (`Result<_, FileSystemError>`) with `commits` taken before the call:
/// * Single-commit ops (every Result op but the four below): `Ok` = the commit carrying the change landed. `Err` with
///   cause `MustRemount`, or with standing Settled or Poisoned = it did not land. `Err` with standing Unknown and a cause
///   that is not `MustRemount` = that commit is in doubt and no answer carries its doubt: the change may or may not be on
///   the medium (for a resolvable answer: [`UnaFS::commit_answer`]'s rustdoc). `commits` moved across an `Err` = only
///   version-drop commits landed (they change versions, never the op's file). On v6 the op's commit is the migration's
///   two, the first carrying everything.
/// * Multi-commit ops: [`UnaFS::snapshot_drop`] (its own rule), [`UnaFS::grow`], `fsck(true)` and `recover`: `Err` with
///   `commits` moved = a commit of theirs landed (a new mount and the op again finish it); `Err`, `commits` unmoved,
///   standing Unknown, cause not `MustRemount` = their first commit is in doubt; any other `Err` = none landed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommitStats {
    /// Root flips since mount/format.
    /// UNAFSCONTRACT2 (SR10246): EVERY landed commit, however it was settled — its slot write and the flush after it
    /// returned Ok, or the slot write (or that flush) answered an error and the unwind's read-back
    /// ([`Doubt::resolve`]) answered `Landed`.
    /// Moved across a window = something of this instance landed in it.
    pub commits: u64,
    /// Total blocks written through the CoW path (data + metadata + maps).
    pub blocks_written: u64,
    /// Blocks written by the most recent transaction (including its commit).
    pub last_commit_blocks: u64,
    /// Snapshots retained since mount/format (K8b: `snapshot_create` calls that
    /// committed a new retained root).
    pub snapshots_created: u64,
    /// Snapshots dropped since mount/format (K8b: `snapshot_drop` calls that
    /// enqueued + drained a retained root).
    pub snapshots_dropped: u64,
    /// UNAFSWRITE2 second half (rmbp-ledger B861): blocks written to the device while [`UnaFS::hold_fresh`] was on —
    /// [`hold_block`]'s spill past [`FRESH_HOLD_MAX`]. Unmoved across an op = it wrote nothing under the caller's lock.
    pub held_direct: u64,
    /// UNAFSCONTRACT2 (SR10246): root-slot writes ISSUED since mount/format — counted immediately BEFORE the write is
    /// called, whatever it then answers.
    /// Unmoved across a window on one instance (and no other writer) = no root slot was written in it, so the medium's
    /// active root did not change in it.
    /// Moved while [`commits`](Self::commits) did not = a slot write whose fate is NotLanded or Unknown: a restart there
    /// is not sound (the caller's own answer and [`UnaFS::standing`] say which).
    pub slot_writes_issued: u64,
    /// UNAFSCONTRACT5 (SR10261): kept versions removed by commits of this instance that LANDED, other than a person's
    /// permit. UNAFSPERMIT (SR10262): that is the ring cap's removal of a file's own oldest version when a ninth is kept
    /// (also inside a permit, also through `restore_version`); a room drop happens only under a permit and is counted in
    /// [`versions_permitted`](Self::versions_permitted); the volume bound removes nothing. Never versions released with
    /// an unlinked inode (`replace_fresh` now carries the ring to the new inode). Counted per transaction and added only
    /// where it lands (the slot write and the flush after it returned Ok, or the settle's read-back Landed). Read before
    /// and after a call: the difference is how many kept versions that call removed. A removal whose own commit is in
    /// doubt is not counted: its doubt rides in [`FileSystemError::DropInDoubt`] / [`FileSystemError::DropVolumeAtRisk`].
    /// REVIEW 6 K3: on a v6 volume the removal rides the migration's FIRST commit, lands, and IS counted, while the
    /// answer's `DropInDoubt(doubt)` / `DropVolumeAtRisk(doubt)` names the block-0 rewrite or the flag-clear commit after
    /// it: when the count moved, that doubt is the migration's, not the removal's.
    pub versions_dropped: u64,
    /// UNAFSPERMIT (SR10262, R2-10): kept versions removed by a person's permit ([`UnaFS::with_room_permit`]'s room
    /// drop, [`UnaFS::drop_versions`]) in commits of this instance that LANDED. Never mixed with
    /// [`versions_dropped`](Self::versions_dropped).
    pub versions_permitted: u64,
}

/// The committed in-RAM state [`UnaFS::load_committed`] reads off the device —
/// the root record and the maps it reaches. Shared by mount and the failed-
/// transaction unwind (which re-derives ground truth from the disk).
struct LoadedState {
    root: RootRecord,
    active_slot: RootSlot,
    imap: Vec<u64>,
    imap_tree: Tree,
    refmap: RefMap,
    /// A v6 volume: its maps migrate to the paged shape on the first commit.
    migrate: bool,
    /// The root is a GROW root whose superblock rewrite did not land.
    grow_lag: bool,
}

const SECOND: u64 = 1_000_000_000;
/// A clock someone set this far behind a volume takes the volume's times back with it (nanoseconds, as every bound here).
const A_DAY: u64 = 86_400 * SECOND;
/// The most seconds the volume's own round-ups may put its last time ahead ([`UnaFS::whole`]).
const LEAD_MOST: u8 = 2;

/// The next nanosecond.
fn after(t: Stamp) -> Stamp {
    if t.ns < 999_999_999 { Stamp { secs: t.secs, ns: t.ns + 1 } } else { Stamp { secs: t.secs.saturating_add(1), ns: 0 } }
}

/// The round-ups that may be in a mark read from the disk (SR10906): a round-up leaves a whole second and each change after it
/// adds one nanosecond, so a mark within a million of a whole second may hold all of them. Any other one is a clock's.
fn lead_of(last: Stamp) -> u8 {
    if last != Stamp::default() && last.ns < 1_000_000 { LEAD_MOST } else { 0 }
}

/// 2100-01-01 in unix seconds.
const YEAR_2100: u64 = 4_102_444_800;

/// The most folders [`UnaFS::no_room_under`] remembers one by one; past it the answer is yes for every folder.
const NO_ROOM_MOST: usize = 64;

/// The most changed inodes numbered one by one; past it the whole view gets a new number.
const CHANGES_MOST: usize = 16384;

/// A number no change of any mount has had since boot.
fn next_change() -> u64 {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

pub struct UnaFS<D: BlockDevice> {
    /// UNAFSCONTRACT3 (SR10250): crate-private — read through [`device`](Self::device) (`&`), taken by
    /// [`into_device`](Self::into_device); no shipped build has a mutable route to it (the crate's own tests use
    /// `test_device_mut` under the non-default `test-device` feature). A raw writer beneath the instance would break
    /// copy-on-write, on which every answer about the medium rests.
    pub(crate) device: D,
    /// UNAFSCONTRACT3 (SR10250): crate-private — read through [`superblock`](Self::superblock); a block-0 rewrite (grow, the
    /// migration, the key slot) persists it, so a public field was a route to write the medium.
    pub(crate) superblock: Superblock,
    /// The refcount allocator (current vs frozen views — `refmap.rs`).
    refmap: RefMap,
    /// Logical inode id → current physical block (0 = unallocated id).
    imap: Vec<u64>,
    /// The last COMMITTED root record and the slot holding it.
    root: RootRecord,
    active_slot: RootSlot,
    /// UNAFSMAP: the inode map's on-disk tree (pointers + dirty leaves); a
    /// commit rewrites only the dirty leaves and their paths.
    imap_tree: Tree,
    /// Commit automatically at the end of each public mutating op (default).
    /// The crash-simulation seam (`set_autocommit(false)`) leaves fresh
    /// blocks written but the root un-flipped — exactly a power cut before
    /// the atomic point.
    autocommit: bool,
    stats: CommitStats,
    /// Blocks written by the in-flight transaction.
    txn_blocks: u64,
    /// UNAFSCONTRACT5 (SR10261): versions removed by the in-flight transaction (added to `stats.versions_dropped` where
    /// it lands, taken and zeroed there; zeroed by every unwind).
    pub(crate) txn_versions_dropped: u64,
    /// UNAFSPERMIT (SR10262): versions a permit removed in the in-flight transaction, and their (inode, seq) pairs —
    /// added to `stats.versions_permitted` / `last_permitted` where it lands, zeroed by every unwind.
    pub(crate) txn_versions_permitted: u64,
    pub(crate) txn_permitted: Vec<(u64, u64)>,
    /// UNAFSPERMIT (SR10262): the pairs the last LANDED permitted commit removed.
    last_permitted: Vec<(u64, u64)>,
    /// UNAFSPERMIT (SR10262, R2-6): the permit in force (inside [`with_room_permit`](Self::with_room_permit) until the
    /// first top-level mutating call returns), whether a scope is open, and the transaction guard's nesting depth.
    permit: Option<RoomPermit>,
    permit_scope: bool,
    txn_depth: u32,
    /// UNAFSGROW: the flags word the NEXT commit writes into the root record
    /// ([`crate::root::ROOT_FLAG_GROW`] only while a grow is mid-flight).
    root_flags: u64,
    /// UNAFSMAP: a v6 volume's maps migrate to the paged v7 shape on the next
    /// commit (root flag MIGRATE, then block 0, then the flag clears).
    migrate_pending: bool,
    /// UNAFSMAP: the refcount map's leaf-page cache budget (bytes).
    map_budget: usize,
    /// VOLKEY (B684): the key slot read from block 0 sector 1 at mount (`None` = unkeyed). Every rewrite of
    /// block 0 (grow, migration) carries it, so neither can drop a volume's key.
    key_slot: Option<crate::keyslot::KeySlot>,
    /// FILEVERSIONS (B714): keep a VERSION of a file when a write replaces its data
    /// ([`set_versioning`](Self::set_versioning); off on a fresh mount — the kernel's bound mount and
    /// `tools/unafs` turn it on).
    versioning: bool,
    /// VERSIONSCOMPAT (SR154): the ROCOMPAT word (`crate::root::ROOT_ROCOMPAT_MASK` bits) every commit
    /// writes into the root record beside `root_flags` — read off the mounted root, OR-ed by the first
    /// version kept ([`ROOT_FLAG_VERSIONS`](crate::root::ROOT_FLAG_VERSIONS)), never cleared.
    rocompat: u64,
    /// UNAFSWRITE (B825): a [`stage`](Self::stage)d commit waits for its [`flip`](Self::flip); cleared by any
    /// landed commit and by [`txn_unwind`](Self::txn_unwind).
    in_flight: bool,
    /// UNAFSWRITE (B825): this mount's identity ([`NEXT_INSTANCE`]) — a staged commit flips only on the
    /// instance that staged it.
    instance: u64,
    /// UNWINDPOISON (SR10338): the committed entry of every inode the open transaction moved or cleared: what `imap` goes
    /// back to when the saved state cannot be read, so a closed volume never shows a save that did not land.
    imap_undo: BTreeMap<u64, u64>,
    /// UNWINDPOISON (SR10338): does a write on a closed mount ask the disk itself ([`set_auto_reopen`](Self::set_auto_reopen))?
    auto_reopen: bool,
    /// UNWINDPOISON (SR10338): reads of a closed mount come from RAM ([`set_saved_reads`](Self::set_saved_reads)).
    saved_reads: bool,
    /// UNWINDPOISON (SR10338): writes refused because the mount is closed.
    gate_hits: u64,
    /// UNWINDPOISON (SR10338): a root record was written and no flush has been answered since: the medium may still hold
    /// the tree before it, whose blocks this map already counts as free. Nothing is written over them until one is
    /// ([`settle_flush`](Self::settle_flush)). A fresh mount owes it too: it cannot know what the last one left in the cache.
    flush_owed: bool,
    /// The owed flush was asked for before a write and refused: no write goes on until it is answered.
    flush_held: bool,
    /// UNAFSWRITE (B825): failed-transaction reloads so far — a staged commit whose RAM was reloaded is lost.
    unwinds: u64,
    /// UNAFSWRITE2 (rmbp-ledger B844): [`hold_fresh`](Self::hold_fresh) is on — `write_fresh` keeps its blocks in RAM.
    fresh_hold: bool,
    /// KEPTPAGES (SR10795): inode id -> the number of its last change in this view ([`change_of`](Self::change_of)).
    changes: BTreeMap<u64, u64>,
    /// The number of the whole tree itself.
    tree_no: u64,
    /// The highest time given on this volume (SR10806), begun from the root's ([`RootRecord::last`]) and saved with each commit.
    last: Stamp,
    /// How many seconds of it are the volume's own round-ups ([`whole`](Self::whole)), not a clock's: 0 to [`LEAD_MOST`]. After
    /// a mount what the mark itself tells ([`lead_of`]).
    lead: u8,
    /// MARKFLOOR (SR10915): the volume had no last time at the mount and no clock was read since: what it shows is asked at each change.
    unmarked: bool,
    /// MARKBACK (SR10916): the last time as it was before it went back with the clock, until a commit makes that so.
    before: Option<Stamp>,
    /// The last time was asked for by the caller of the change that begins now (`set_stamps`): it is not one given up.
    last_in_use: bool,
    /// The last time whose going back was said.
    said_back: Stamp,
    /// The clock's last reading; (0, 0) = none yet.
    clock: Stamp,
    /// What this mount has said about its times: 1 = the clock is behind, 2 = files without room past the cap, 4 = a file without room, 8 = no clock is set.
    said: u8,
    /// The folders of the files that were written without room for exact times in this mount; 0 = any.
    no_room: BTreeSet<u64>,
    /// UNAFSWRITE2 (B844): the held blocks (block, bytes), newest copy per block. Every read of a write_fresh-class block
    /// looks here first ([`read_held`]); a commit writes them before its barrier, a [`stage`](Self::stage) copies them
    /// into its capture; cleared where a commit LANDS (`commit_flip`) and by `txn_unwind`.
    fresh_held: Vec<(u64, Vec<u8>)>,
    /// UNAFSWRITE2 second half (rmbp-ledger B861): how many of `fresh_held` are btree NODE blocks (the node store's
    /// [`node_store`](Self::node_store) pushes, less the held copies its releases dropped); cleared with `fresh_held`.
    fresh_nodes: u64,
    /// UNAFSWRITE3 (rmbp-ledger B872): the split op returned before it was done ([`take_again`](Self::take_again)).
    again: Option<OpAgain>,
    /// UNAFSWRITE3 (B872): the chunk cursor the driver handed back ([`resume_again`](Self::resume_again)); taken by the
    /// op's first `write_data`, so it never outlives the rerun it was handed to.
    chunk: Option<ChunkAt>,
    /// UNAFSCONTRACT (SR10245): what this instance knows of the medium; leaves `Settled` only by a failed unwind and never
    /// comes back on this instance ([`write_gate`](Self::write_gate) refuses every change meanwhile).
    standing: Standing,
    /// UNAFSCONTRACT (SR10245): the commit in doubt while `standing` is `Unknown`.
    doubt: Option<Doubt>,
    /// UNAFSCONTRACT (SR10245): armed by `commit_flip` just before its root-slot write (the old and the new root), cleared
    /// after its flush returned Ok; an error leaves it for `txn_unwind`, which settles it ([`Doubt::resolve`]).
    /// UNAFSCONTRACT4 (SR10258): plus whether the slot WRITE itself returned the error (not only its flush).
    armed: Option<Armed>,
    /// UNAFSCONTRACT4 (SR10258): block 0 as it is on the medium (read at mount, written at format, replaced by a block-0
    /// rewrite that ended with the new bytes) — the bytes a failed rewrite is put back to, and the volume binding of every
    /// [`Doubt`] (its SHA-256).
    b0: Vec<u8>,
    /// UNAFSCONTRACT4 (SR10258): the identity of the commit of THIS call that landed (moved aside by `commit_flip`, no
    /// copy); a later doubt of the same call carries it (R1: the v6 -> v7 migration's flag-clear commit). Cleared at the
    /// entry of every commit call.
    landed_written: Written,
    /// UNAFSCONTRACT2 (SR10246): a commit of the current `commit` / `stage` / `flip` call landed (its slot write and flush
    /// returned Ok, or the unwind's read-back answered Landed). Reset at the entry of those calls; never cleared within one
    /// (the v6 -> v7 migration's first commit carries everything staged; its second commit's failure cannot unland it).
    call_landed: bool,
    /// UNAFSCONTRACT2 (SR10246): commits settled Landed by the unwind's read-back (not by their own flush) — `grow`
    /// compares it across its GROW commit.
    readbacks: u64,
    /// UNAFSCONTRACT2 (SR10246): the IDENTITY of the open transaction — every block this instance wrote for it with the
    /// digest of its bytes ([`Written`]); a failed slot write's [`Doubt`] carries it.
    written: Written,
    /// UNAFSCONTRACT2 (SR10246): a non-Settled instance installed its READ VIEW (`read_gate`): its root and inode map
    /// were reloaded from the medium after a flush that answered Ok; reads answer from the committed tree.
    read_view: bool,
    /// VIEWSHUT (SR10479): opened by [`mount_view`](Self::mount_view): nothing makes this instance writable.
    view: bool,
}

/// UNAFSCONTRACT3 (SR10250): the digest of one written block — SHA-256 over the block number (u64, little-endian) and its
/// bytes (`crypto_core::sha2`, no_std, already linked by the kernel). RAM only: never written to the medium (no on-disk
/// meaning). It replaced SR10246's 64-bit multiply-xorshift, whose second preimage was one solve of the last word (the
/// third S2 review's x6): two different contents of a block now share a digest only through a SHA-256 collision.
/// Cost: 4104 bytes hashed per tree block a transaction writes.
pub(crate) fn block_digest(block: u64, bytes: &[u8]) -> [u8; 32] {
    let mut h = crypto_core::sha2::Sha256::new();
    h.update(&block.to_le_bytes());
    h.update(bytes);
    h.finalize()
}

/// UNAFSCONTRACT2 (SR10246): the open transaction's write record — `(block, digest)` for every tree block this instance
/// wrote for it, in write order (the LAST entry per block is the bytes on the medium). Block 0 (superblock, key slot)
/// and the root block are not tree blocks and are never recorded. `ok = false` once an entry could not be stored (a
/// refused allocation): the identity is then incomplete and a resolve can never answer `Landed` from it.
#[derive(Debug)]
pub(crate) struct Written {
    v: Vec<(u64, [u8; 32])>,
    ok: bool,
    /// UNAFSCONTRACT4 (SR10258): the test seam [`UnaFS::test_identity_cap`] — past this many entries a record is refused
    /// exactly as a refused allocation refuses it (`None` in every shipped build).
    cap: Option<usize>,
}

impl Written {
    fn new() -> Self {
        Self { v: Vec::new(), ok: true, cap: None }
    }

    fn with_cap(cap: Option<usize>) -> Self {
        Self { v: Vec::new(), ok: true, cap }
    }

    fn capped(&self) -> bool {
        self.cap.is_some_and(|c| self.v.len() >= c)
    }

    /// Record one written block.
    pub(crate) fn note(&mut self, block: u64, bytes: &[u8]) {
        if !self.ok {
            return;
        }
        if self.capped() || self.v.try_reserve(1).is_err() {
            self.ok = false;
            self.v = Vec::new();
            return;
        }
        self.v.push((block, block_digest(block, bytes)));
    }

    /// UNAFSCONTRACT3 (SR10250): record one written block whose digest was computed earlier from the same bytes
    /// ([`StagedCommit::write_staged`]).
    fn note_digest(&mut self, block: u64, digest: [u8; 32]) {
        if !self.ok {
            return;
        }
        if self.capped() || self.v.try_reserve(1).is_err() {
            self.ok = false;
            self.v = Vec::new();
            return;
        }
        self.v.push((block, digest));
    }

    fn clear(&mut self) {
        self.v.clear();
        self.ok = true;
    }

    /// The identity: the last digest per block, sorted by block; `None` when incomplete.
    fn ident(&self) -> Option<Vec<(u64, [u8; 32])>> {
        if !self.ok {
            return None;
        }
        let mut v = Vec::new();
        v.try_reserve_exact(self.v.len()).ok()?;
        v.extend(self.v.iter().rev().copied());
        v.sort_by_key(|e| e.0); // stable: within one block the latest write comes first
        v.dedup_by_key(|e| e.0);
        Some(v)
    }
}

/// UNAFSWRITE2 (rmbp-ledger B844): THE read of a write_fresh-class block (inode, extents, data) — the held copy
/// ([`UnaFS::hold_fresh`]) first, else the device. A snapshot read passes `&[]`.
pub(crate) fn read_held<D: BlockDevice>(device: &mut D, held: &[(u64, Vec<u8>)], b: u64, buf: &mut [u8]) -> Result<(), StorageError> {
    match held.iter().find(|(x, _)| *x == b) {
        Some((_, bytes)) => {
            let n = buf.len().min(bytes.len());
            buf[..n].copy_from_slice(&bytes[..n]);
            Ok(())
        }
        None => device.read_block(b, buf),
    }
}

/// UNAFSWRITE2 second half (rmbp-ledger B861): the most blocks [`hold_block`] keeps in RAM (2048 = 8 MiB). Past it a
/// block not already held goes to the device — unreferenced until the flip (K8a), exactly the unheld write — so a large
/// `write` never doubles into the heap (the stage copies the held set). Counted in [`CommitStats::held_direct`].
pub const FRESH_HOLD_MAX: usize = 2048;

/// UNAFSWRITE3 HELDCAP (rmbp-ledger B872): the most data blocks one staged commit of a chunked `write` carries (1024 =
/// 4 MiB) — half of [`FRESH_HOLD_MAX`], the other half headroom for the chunk's inode, extent, spill and node blocks, so a
/// chunk never spills.
pub const CHUNK_BLOCKS: u64 = FRESH_HOLD_MAX as u64 / 2;

/// UNAFSPERMIT (SR10262, R2-7): the room charge of each verb past its data blocks — ONE source of truth, read by the
/// verbs' room checks and exported for the cloud's fit (`usage_core`). `write_data`: the inode block.
pub const ROOM_MARGIN_WRITE_DATA: u64 = 1;
/// UNAFSPERMIT (SR10262): `truncate_data` growth: the inode block and the CoW'd tail block.
pub const ROOM_MARGIN_TRUNCATE: u64 = 2;
/// UNAFSPERMIT (SR10262): `replace_data`: the inode block and the version's ledger rewrite.
pub const ROOM_MARGIN_REPLACE_DATA: u64 = 2;
/// UNAFSPERMIT (SR10262): one term of `replace_fresh`'s charge: the new inode block, the old one's release and the
/// ledger. NOT the verb's charge, unlike the three constants above: the spilled attributes, the inode's own extent spill,
/// the carried ring's store and the directory's rewrite come on top. Size a list of versions for `replace_fresh` with
/// [`UnaFS::replace_fresh_room`], never with data + this.
pub const ROOM_MARGIN_REPLACE_FRESH: u64 = 3;

/// The blocks an extent list names, one per reference, bounded to the volume (an extent stops at its first block past it).
fn extent_blocks(extents: &ExtentList, bc: u64) -> impl Iterator<Item = u64> + '_ {
    extents
        .iter()
        .flat_map(move |e| (0..e.length.div_ceil(BLOCK_SIZE)).map_while(move |i| e.physical_block.checked_add(i).filter(|&b| b < bc)))
}

/// UNAFSPERMIT (SR10262, R3-B1(a)): whether an attribute spills to its own extents instead of riding inline in the
/// inode — the ONE test both [`create_file_with_attrs_inner`](UnaFS::create_file_with_attrs_inner) and the
/// `replace_fresh` room charge read, so the charge and the spill cannot disagree.
fn attr_spills(value: &AttributeValue) -> bool {
    match value {
        AttributeValue::Vector(v) => v.len() > 64, // > 256 bytes
        AttributeValue::Blob(b) => b.len() > 256,
        AttributeValue::String(s) => s.len() > 256,
        _ => false,
    }
}

/// UNAFSWRITE3 (B872): a chunked write's cursor — the write `(inode, offset, len)` and the bytes of it already landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChunkAt {
    inode: u64,
    offset: u64,
    len: u64,
    done: u64,
}

/// UNAFSWRITE3 (rmbp-ledger B872): a SPLIT op returned before it was done ([`UnaFS::take_again`]). Its driver lands
/// what is staged (stage, write, flip), hands this back ([`UnaFS::resume_again`]) and runs the op again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpAgain {
    /// DROPSPLIT: the op found the volume full and dropped the oldest version instead — the drop is what is staged,
    /// nothing of the op; the rerun spends the room once the drop's flip has landed it (K8a).
    /// UNAFSCONTRACT3 (SR10250): that flip's answer (doubt included) answers only for the drop. If it does not land, the
    /// op's own answer is NotLanded: with no chunk cursor (`chunk()` false: a write that is not chunked, a replace, or a
    /// drop before the first chunk landed) the op has not run and the file is untouched; after landed chunks (a chunked
    /// split `write_data`) the file holds its old contents plus the prefix those chunks landed.
    pub drop: bool,
    /// HELDCAP: the chunked write's cursor (`None` for a drop before any chunk landed).
    chunk: Option<ChunkAt>,
}

impl OpAgain {
    /// HELDCAP: the op landed one chunk of a large write and owes the rest.
    pub fn chunk(&self) -> bool {
        !self.drop && self.chunk.is_some()
    }
}

/// UNAFSWRITE2 (B861): what [`hold_block`] did with a block.
pub(crate) enum Held {
    /// A held copy of the block was replaced (newest copy per block).
    Replaced,
    /// The block joined the held set.
    New,
    /// The set was full ([`FRESH_HOLD_MAX`]): the block went to the device.
    Spilled,
}

/// UNAFSWRITE2 (B844; B861 extracted it from `write_fresh` so the btree node store shares it — ONE staging path): THE
/// write of a fresh (K8a-unreferenced) block while the hold is on — the newest copy per block kept in `held`, past
/// [`FRESH_HOLD_MAX`] a block not yet held written to `device`.
pub(crate) fn hold_block<D: BlockDevice>(device: &mut D, held: &mut Vec<(u64, Vec<u8>)>, written: &mut Written, block: u64, buf: &[u8]) -> Result<Held, StorageError> {
    let at = held.iter().position(|(b, _)| *b == block);
    if at.is_none() && held.len() >= FRESH_HOLD_MAX {
        device.write_block(block, buf)?;
        written.note(block, buf); // UNAFSCONTRACT2 (SR10246): a spill is a write of the transaction
        return Ok(Held::Spilled);
    }
    let mut copy = Vec::new();
    copy.try_reserve_exact(buf.len()).map_err(|_| StorageError::AllocRefused(buf.len() as u64))?;
    copy.extend_from_slice(buf);
    match at {
        Some(i) => {
            held[i].1 = copy;
            Ok(Held::Replaced)
        }
        None => {
            held.try_reserve(1).map_err(|_| StorageError::AllocRefused(buf.len() as u64))?;
            held.push((block, copy));
            Ok(Held::New)
        }
    }
}

/// UNAFSWRITE2 (B844; B861 extracted it from `free_block` so the btree node store shares it): `refmap.decref`, and a
/// block whose count reaches 0 loses its held copy — it may be re-allocated inside this transaction, and a stale held
/// copy must never land over it. `true` = a held copy was dropped.
pub(crate) fn release_held<D: BlockDevice>(device: &mut D, refmap: &mut RefMap, held: &mut Vec<(u64, Vec<u8>)>, b: u64) -> bool {
    refmap.decref(device, b);
    if held.is_empty() || refmap.refcount(device, b) != 0 {
        return false;
    }
    let n = held.len();
    held.retain(|(x, _)| *x != b);
    held.len() != n
}

/// UNAFSWRITE (B825): the next mount instance id (format and mount take one each).
static NEXT_INSTANCE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

fn next_instance() -> u64 {
    NEXT_INSTANCE.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
}

/// UNAFSWRITE (B825): a commit cut at its barrier — the bytes of every block steps 0-3 produced, and the root
/// record the flip will write. Made by [`UnaFS::stage`] under the caller's lock; written by
/// [`write_staged`](Self::write_staged) through ANY device on the same medium (no `&UnaFS`, so the caller may
/// release its lock); landed by [`UnaFS::flip`].
///
/// THE TWO-WRITER RULE: between `stage` and `flip` nothing else may write the volume — no other transaction,
/// commit or unwind on this instance, and no other mount. The staged blocks are free in the committed tree and
/// allocated only in this instance's RAM; a commit that ran meanwhile could rewrite them from newer RAM, and a
/// late `write_staged` would then put older bytes under a root that names them. `flip` detects every change
/// to RAM and refuses to write the root over it (`Restage`, `Lost`), but it cannot see a write that raced it on
/// the medium: excluding that is the caller's (the kernel's commit ticket).
pub struct StagedCommit {
    blocks: Vec<(u64, Vec<u8>)>,
    root: RootRecord,
    slot: RootSlot,
    base_gen: u64,
    epoch: u64,
    next_inode: u64,
    instance: u64,
    unwinds: u64,
    /// UNAFSWRITE2 (B844): how many of `blocks` are held blocks (the op's write_fresh blocks and, B861, its node blocks).
    fresh: usize,
    /// UNAFSWRITE2 second half (B861): how many of the `fresh` held blocks are btree node blocks.
    nodes: usize,
    /// UNAFSCONTRACT3 (SR10250): the identity digests of `blocks`, computed by [`write_staged`](Self::write_staged)
    /// (outside the caller's lock) from these same bytes after every block was written, filled at most once and only
    /// read by [`UnaFS::flip`]; empty when `write_staged` did not finish (the flip then digests `blocks` itself).
    digests: core::cell::OnceCell<Vec<[u8; 32]>>,
}

impl StagedCommit {
    /// Blocks staged (map leaves and index nodes, and the op's held write_fresh blocks).
    pub fn blocks(&self) -> usize {
        self.blocks.len()
    }

    /// UNAFSWRITE2 (B844): the op's own write_fresh blocks (inode, extents, data) among [`blocks`](Self::blocks).
    pub fn fresh_blocks(&self) -> usize {
        self.fresh - self.nodes
    }

    /// UNAFSWRITE2 second half (rmbp-ledger B861): the op's btree node blocks (catalog, name index, attribute index)
    /// among [`blocks`](Self::blocks) — held by the node store, written with the caller's lock released.
    pub fn node_blocks(&self) -> usize {
        self.nodes
    }

    /// Write every staged block to `device`, then flush — the commit's pre-flip barrier. `device` must address
    /// the same volume as the mount that staged (same partition offset; a ciphered volume's device must carry its
    /// cipher). The root sector is not touched: a cut anywhere in here leaves the committed tree whole, the
    /// written blocks free in it.
    ///
    /// UNAFSCONTRACT3 (SR10250): after the writes, the SHA-256 identity digest of every staged block is computed here
    /// (the caller's lock is released), so the flip's hold does not hash them.
    pub fn write_staged<B: BlockDevice>(&self, device: &mut B) -> Result<(), FileSystemError> {
        for (b, bytes) in &self.blocks {
            device.write_block(*b, bytes)?;
        }
        device.flush()?;
        if self.digests.get().is_none() {
            let mut d = Vec::new();
            if d.try_reserve_exact(self.blocks.len()).is_ok() {
                d.extend(self.blocks.iter().map(|(b, bytes)| block_digest(*b, bytes)));
                let _ = self.digests.set(d);
            }
        }
        Ok(())
    }
}

/// UNAFSWRITE (B825): what [`UnaFS::flip`] did with a staged commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlipOutcome {
    /// The root flipped to the staged tree — or a commit since already carried the staged changes.
    Landed,
    /// The RAM moved after the stage (a mutation, a grown inode map, a generation): nothing was written; the
    /// staged changes are still in RAM and a [`UnaFS::commit`] lands them with the rest.
    Restage,
    /// This mount is not the one that staged, or its RAM was reloaded since: the staged changes are gone.
    Lost,
}

/// THE DEVICE CONTRACT (UNAFSCONTRACT3, SR10250; it replaces SR10246's four clauses, whose E no answer needs). Every answer
/// this crate gives about the medium (`Landed`, `NotLanded`, a resolve, the read view) is true only for a [`BlockDevice`]
/// that keeps these three clauses; the crate cannot check them:
/// * W — a write that returned Ok is what later reads of that block return until it is written again; it is durable
///   (survives a power cut) only after a flush that returned Ok (F).
/// * F — `flush` returns Ok only when every write issued before it is settled on the medium: each write that returned Ok
///   is on the medium, and each write that returned an error is on the medium in some form (whole, torn, other bytes) or
///   will never reach it. After an Ok flush nothing issued before it changes the medium.
/// * R — a read returns the bytes on the medium, or the bytes of a write that returned Ok and is not yet flushed; an
///   error is an error, never other bytes.
///
/// Every answer that names the medium is decided after a flush that returned Ok, which is why nothing more is needed. A
/// write that errored after its bytes reached the medium (a read-back mismatch with the device still up) is inside this
/// contract: the resolve reads what is there.
///
/// UNAFSCONTRACT4 (SR10258): a write that returned an error may leave any bytes over what it covers; no answer assumes
/// otherwise. After a failed root-slot write or block-0 rewrite the crate reads the block back and, if it holds neither the
/// old nor the new bytes, puts the old bytes back; when it cannot show either, the answer carries
/// [`FileSystemError::VolumeAtRisk`] and the doubt is [`at_risk`](Doubt::at_risk).
///
/// Crash consistency (a remount after a POWER CUT finds the old tree or the new) rests on one more assumption, S: each
/// 512 B sector a device write covers lands whole (the old bytes or the new) or not at all. No call returns an error for a
/// cut, so this is not detected. The sites: the root block (one sector on a device with a true single-sector write; the
/// whole block, both slots, on a read-modify-write device) and block 0 (eight sectors; one copy, no backup).
///
/// UNAFSCONTRACT (SR10245) / UNAFSCONTRACT2 (SR10246): a commit whose root-slot write was issued and answered an error
/// (or whose flush after it did) — the root this instance had committed (`old`), the record the write carried (`new`),
/// and the commit's IDENTITY: every tree block this instance wrote for the transaction with the SHA-256 digest of its
/// bytes (`None` when that record could not be kept).
///
/// UNAFSCONTRACT3 (SR10250), whose doubt it is: a `Doubt` reaches a caller only inside the answer of the call that issued
/// the commit — [`Replaced::Unknown`] and [`CommitFate::Unknown`] (and [`Landing::Unknown`], the same doubt handed back by
/// its own resolve); the instance hands out no doubt of its own. The call's answer is final; resolve only a doubt that
/// the answer itself carried; [`UnaFS::standing`] decides only whether the instance may be used again. A split driver's
/// flip answers only for what its [`StagedCommit`] carried (after `RunAgain` / [`OpAgain::drop`], only a version drop).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    old: RootRecord,
    new: RootRecord,
    ident: Option<Vec<(u64, [u8; 32])>>,
    /// UNAFSCONTRACT4 (SR10258): block 0 as the instance knew it on the medium when the doubt was made, as a mount reads it
    /// ([`b0_view`]), and the view of the bytes a block-0 rewrite of the same call tried (block-0 doubts) — the binding.
    b0: [u8; 32],
    b0_alt: Option<[u8; 32]>,
    /// UNAFSCONTRACT4 (SR10258): the write of the block in doubt (root slot, block 0) itself returned an error.
    /// UNAFSCONTRACT5 (SR10261): ... AND no look since read that block whole (a classifying look clears it: WHOLE).
    write_failed: bool,
    /// UNAFSCONTRACT4 (SR10258): R1 — the identity of a commit of the SAME call that already landed and carried the
    /// call's change (the v6 -> v7 migration's MIGRATE commit). Its root IS this doubt's `old` (UNAFSCONTRACT5, SR10261:
    /// only the identity is kept, so no other root can be carried). A doubt that carries one never answers NotLanded.
    carried: Option<Option<Vec<(u64, [u8; 32])>>>,
    /// UNAFSCONTRACT4 (SR10258): why the last look at the medium could not settle it (`None`: not looked at yet).
    why: Option<Unsettled>,
}

/// UNAFSCONTRACT4 (SR10258): why a [`Doubt::resolve`] answered [`Landing::Unknown`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsettled {
    /// The flush before the read-back failed.
    Flush,
    /// Block 0 or the root block could not be read.
    Read,
    /// A block of the commit's identity could not be read.
    IdentityRead,
    /// Block 0 holds no superblock: the volume does not mount through this device until block 0 is repaired.
    Superblock,
    /// The root block holds no valid record: the volume does not mount through this device until it is repaired.
    NoRoot,
    /// The device does not hold this volume as the commit left it — another superblock in block 0, or the old root active
    /// while the commit's own blocks do not read back (the commit was not written to this device): cannot tell here.
    OtherVolume,
    /// The active record is older than the root before the commit (an older copy, or a rollback on this medium).
    Behind,
    /// The active record is neither root (a later commit landed), or the new root's identity does not read back.
    Neither,
    /// The commit's identity could not be kept (a refused allocation): no answer can be certain.
    NoIdentity,
}

impl Unsettled {
    /// The look could not show that block 0 holds this volume's superblock and the root block a valid old-or-new record.
    fn about_the_medium(self) -> bool {
        matches!(self, Unsettled::Flush | Unsettled::Read | Unsettled::Superblock | Unsettled::NoRoot | Unsettled::Behind)
    }

    /// UNAFSCONTRACT5 (SR10261): the look READ the block and saw it not whole (DAMAGED), as against `Flush` / `Read`, a
    /// look that could not be made (UNCHECKED).
    fn is_damage(self) -> bool {
        matches!(self, Unsettled::Superblock | Unsettled::NoRoot | Unsettled::Behind)
    }
}

/// UNAFSCONTRACT4 (SR10258): where [`UnaFS::rewrite_block0`] left block 0.
enum Block0 {
    /// The new bytes are on the medium.
    New,
    /// The write failed and the old bytes are on the medium (as found, or put back): the write's error.
    Old(FileSystemError),
    /// Neither could be shown: the SHA-256 of the bytes the write tried, and why (UNAFSCONTRACT5, SR10261: `Superblock`
    /// = the read-back after the put-back saw other bytes, DAMAGED; `Flush` / `Read` = it could not look, UNCHECKED).
    AtRisk([u8; 32], Unsettled),
}

/// UNAFSCONTRACT4 (SR10258): the armed root-slot write of `commit_flip`.
#[derive(Debug, Clone, Copy)]
struct Armed {
    old: RootRecord,
    new: RootRecord,
    write_failed: bool,
}

impl Doubt {
    /// The committed root before the commit in doubt.
    pub fn old(&self) -> RootRecord {
        self.old
    }

    /// The root record the commit in doubt wrote.
    pub fn new_root(&self) -> RootRecord {
        self.new
    }

    /// How many blocks the commit's identity holds (`None`: the identity is incomplete, and only `NotLanded` or `Unknown`
    /// can come out of a resolve).
    pub fn ident_blocks(&self) -> Option<usize> {
        self.ident.as_ref().map(|v| v.len())
    }

    /// UNAFSCONTRACT4 (SR10258): why the last look at the medium left this doubt unsettled (`None`: never looked at).
    pub fn why(&self) -> Option<Unsettled> {
        self.why
    }

    /// UNAFSCONTRACT4 (SR10258): `true` = the write of the block in doubt itself returned an error AND the last look could
    /// not show that block 0 holds this volume's superblock and the root block the old or the new root (or a later one):
    /// the volume may not mount. A person is told so ([`FileSystemError::VolumeAtRisk`]).
    /// UNAFSCONTRACT5 (SR10261): the three states of a failed write's doubt — WHOLE (`at_risk()` false: a look after an Ok
    /// flush read block 0 as this volume's and a valid root of generation >= `old`'s; the answer is still Unknown and
    /// a resolve settles it), UNCHECKED (`at_risk()` and not [`damaged`](Self::damaged): no look could be made — resolve
    /// again, it settles once the device answers, or finds the block damaged), DAMAGED (`damaged()`). On a doubt a
    /// resolve returned, both describe that look through that device only.
    pub fn at_risk(&self) -> bool {
        self.write_failed && self.why.is_some_and(Unsettled::about_the_medium)
    }

    /// UNAFSCONTRACT5 (SR10261): `true` = at risk AND the last look READ the block and saw it not whole (no superblock in
    /// block 0, no valid root record, or an older root active), after the crate's own put-back: no resolve can settle it
    /// (a resolve writes nothing); the volume needs repair before it mounts (or, `Behind`, it mounts an older tree).
    pub fn damaged(&self) -> bool {
        self.write_failed && self.why.is_some_and(Unsettled::is_damage)
    }

    /// UNAFSCONTRACT4 (SR10258): `true` = the call that carried this doubt had already landed its change in an earlier
    /// commit (R1); this doubt then answers only `Landed` or `Unknown`.
    pub fn carries_landed(&self) -> bool {
        self.carried.is_some()
    }

    fn unsettled(&self, why: Unsettled) -> Landing {
        let mut d = self.clone();
        d.why = Some(why);
        Landing::Unknown(d)
    }

    /// Settle the doubt through `device` (the volume's device: the same partition span, and on a ciphered volume the
    /// volume cipher — without it the root block reads as no valid record and the answer is `Unknown`). Writes nothing.
    /// UNAFSCONTRACT4 (SR10258) binds it to the medium the commit wrote:
    /// 1. `flush` — an error is `Unknown(Flush)` (a write-back cache may still hold the slot).
    /// 2. block 0 must be the block 0 the doubt recorded (SHA-256): no superblock there is `Unknown(Superblock)`, another
    ///    one `Unknown(OtherVolume)`; a read error `Unknown(Read)`.
    /// 3. `root::read_active` (the rule a mount uses) — a read error is `Unknown(Read)`, no valid slot `Unknown(NoRoot)`.
    /// 4. A doubt that carries a landed root (R1): that root active is `Landed` only when its commit's identity reads back,
    ///    else `Unknown`; such a doubt NEVER answers NotLanded.
    /// 5. The active record equal to `new` is [`Landing::Landed`] only when EVERY block of the identity reads back with its
    ///    SHA-256 digest; else `Unknown(Neither)` (`IdentityRead`, `NoIdentity`).
    /// 6. The active record equal to `old` is [`Landing::NotLanded`] only when every block of the identity reads back: the
    ///    commit's own blocks passed the barrier flush before its slot write, so on the medium the commit wrote they hold
    ///    its bytes, and on an older copy of the volume they do not; a mismatch is `Unknown(OtherVolume)`.
    /// 7. An active record older than `old` is `Unknown(Behind)`; any other `Unknown(Neither)`.
    ///
    /// Run early or late, under the device contract, with nothing writing the volume outside this crate's commits, on the
    /// medium the commit wrote, it answers `Unknown` or the truth. Residue: a copy that holds the commit's blocks
    /// byte-for-byte (taken after the barrier) cannot be told from that medium. Resolve only the doubt an answer carried.
    pub fn resolve<B: BlockDevice>(&self, device: &mut B) -> Landing {
        match self.look(device) {
            Ok(l) => l,
            Err(why) => self.unsettled(why),
        }
    }

    fn look<B: BlockDevice>(&self, device: &mut B) -> Result<Landing, Unsettled> {
        device.flush().map_err(|_| Unsettled::Flush)?;
        let mut b0 = alloc::vec![0u8; BLOCK_SIZE as usize];
        device.read_block(0, &mut b0).map_err(|_| Unsettled::Read)?;
        match b0_view(&b0) {
            None => return Err(Unsettled::Superblock),
            Some(v) if v != self.b0 && Some(v) != self.b0_alt => return Err(Unsettled::OtherVolume),
            Some(_) => {}
        }
        let active = match crate::root::read_active(device) {
            Err(_) => return Err(Unsettled::Read),
            Ok(None) => return Err(Unsettled::NoRoot),
            Ok(Some((rec, _))) => rec,
        };
        if active == self.new {
            return Self::ident_check(&self.ident, device).map(|()| Landing::Landed).map_err(|e| if e == Unsettled::OtherVolume { Unsettled::Neither } else { e });
        }
        if active == self.old {
            // R1: with a carried commit, `old` IS that landed commit's root: Landed by its identity, never NotLanded.
            return match &self.carried {
                Some(ident) => Self::ident_check(ident, device).map(|()| Landing::Landed).map_err(|e| if e == Unsettled::OtherVolume { Unsettled::Neither } else { e }),
                None => Self::ident_check(&self.ident, device).map(|()| Landing::NotLanded),
            };
        }
        Err(if active.generation < self.old.generation { Unsettled::Behind } else { Unsettled::Neither })
    }

    /// UNAFSCONTRACT5 (SR10261): a CLASSIFYING look (it never answers): `Ok` = after an Ok flush block 0 is this
    /// volume's (`b0` / `b0_alt`) and the root block holds a valid record of generation >= `old`'s (WHOLE); else why not.
    fn whole_look<B: BlockDevice>(&self, device: &mut B) -> Result<(), Unsettled> {
        device.flush().map_err(|_| Unsettled::Flush)?;
        let mut b0 = alloc::vec![0u8; BLOCK_SIZE as usize];
        device.read_block(0, &mut b0).map_err(|_| Unsettled::Read)?;
        match b0_view(&b0) {
            None => return Err(Unsettled::Superblock),
            Some(v) if v != self.b0 && Some(v) != self.b0_alt => return Err(Unsettled::OtherVolume),
            Some(_) => {}
        }
        match crate::root::read_active(device) {
            Err(_) => Err(Unsettled::Read),
            Ok(None) => Err(Unsettled::NoRoot),
            Ok(Some((rec, _))) if rec.generation < self.old.generation => Err(Unsettled::Behind),
            Ok(Some(_)) => Ok(()),
        }
    }

    /// Every identity block reads back with its digest: `Ok`; a mismatch `OtherVolume`; a read error `IdentityRead`; no
    /// identity `NoIdentity`.
    fn ident_check<B: BlockDevice>(ident: &Option<Vec<(u64, [u8; 32])>>, device: &mut B) -> Result<(), Unsettled> {
        let Some(ident) = ident else {
            return Err(Unsettled::NoIdentity);
        };
        let mut buf = alloc::vec![0u8; BLOCK_SIZE as usize];
        for &(b, h) in ident {
            device.read_block(b, &mut buf).map_err(|_| Unsettled::IdentityRead)?;
            if block_digest(b, &buf) != h {
                return Err(Unsettled::OtherVolume);
            }
        }
        Ok(())
    }
}

/// UNAFSCONTRACT4 (SR10258): block 0 AS A MOUNT READS IT — the superblock and the key slot parsed the way `mount_keyed`
/// parses them, rebuilt canonically, hashed (SHA-256). `None`: block 0 does not mount (no superblock, a refused slot, a
/// ciphered slot under the wrong stamp). Bytes a mount never reads (the rest of the block) do not count.
pub(crate) fn b0_view(bytes: &[u8]) -> Option<[u8; 32]> {
    if bytes.len() != BLOCK_SIZE as usize {
        return None;
    }
    let slot = crate::keyslot::KeySlot::parse(bytes).ok()?;
    let ciphered = slot.as_ref().is_some_and(|s| s.cipher == crate::keyslot::CIPHER_AES256_XTS);
    let mut b = bytes.to_vec();
    if ciphered {
        if stamp_of(&b) != crate::keyslot::VERSION_CIPHERED {
            return None;
        }
        set_stamp(&mut b, crate::superblock::VERSION_PAGED_MAPS);
    }
    let sb = Superblock::from_bytes(&b).ok()?;
    let sbb = sb.to_bytes().ok()?;
    let mut c = alloc::vec![0u8; BLOCK_SIZE as usize];
    c[..sbb.len()].copy_from_slice(&sbb);
    if let Some(s) = &slot {
        s.encode_into(&mut c);
        if ciphered {
            set_stamp(&mut c, crate::keyslot::VERSION_CIPHERED);
        }
    }
    Some(block_digest(0, &c))
}

/// UNAFSCONTRACT4 (SR10258): the binding digest of block 0 bytes — its mount view, or (a block that does not mount) the
/// raw SHA-256, which no mount view can equal.
fn b0_bind(bytes: &[u8]) -> [u8; 32] {
    b0_view(bytes).unwrap_or_else(|| {
        let mut h = block_digest(0, bytes);
        h[0] ^= 0xA5; // domain-separated from every view digest
        h
    })
}

/// UNAFSCONTRACT (SR10245): where a commit attempt left the medium — what [`Doubt::resolve`] answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landing {
    /// The commit's tree is the active tree on the medium, DURABLY: its root-slot write and a flush after it returned Ok,
    /// or a flush after the failed write returned Ok and the read-back holds exactly this commit's tree (the active
    /// record and every block of its identity). Under the device contract ([`Doubt`]).
    Landed,
    /// The commit's root is not on the medium: no root-slot write was issued, or after the failed one a flush returned Ok
    /// and the active record is the root before it. Under the device contract ([`Doubt`]).
    NotLanded,
    /// The root-slot write was issued and failed (or its flush did) and the medium could not be settled: the flush
    /// failed, the root block could not be read, the active record is neither root, or its identity does not read
    /// back. The medium may hold either tree; [`Doubt::resolve`] answers once it can.
    Unknown(Doubt),
}

/// UNAFSCONTRACT2 (SR10246): the fate carried by a [`CommitError`]. It answers for exactly what the call landed (a
/// split driver's flip after `RunAgain` / [`OpAgain::drop`]: only a version drop, never the op).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitFate {
    /// This call's commit did not land: it issued no root-slot write, or the read-back after a flush that returned Ok
    /// holds the root before it. The instance unwound its open transaction (check [`UnaFS::standing`]).
    NotLanded,
    /// This call's root-slot write is in doubt (the instance is now [`Standing::Unknown`]). The doubt is this call's own:
    /// resolve it, and only it, to settle this call's answer (UNAFSCONTRACT3, SR10250).
    Unknown(Doubt),
    /// The instance was not [`Standing::Settled`] when the call began: it wrote nothing. This says NOTHING about what was
    /// staged before: that belongs to the call that left the instance non-Settled (its own answer, and whether
    /// [`CommitStats::commits`] moved across it).
    Refused,
}

/// UNAFSCONTRACT2 (SR10246): a commit attempt that did not land — `Ok` from [`UnaFS::commit_answer`],
/// [`UnaFS::flip_answer`] and [`UnaFS::stage_answer`] (and so from `commit`, `flip`, `stage`) means Landed.
/// UNAFSCONTRACT3 (SR10250): the answer is final and its doubt is the only one to resolve for it; the instance's
/// standing afterwards decides only whether the instance may be used again.
#[derive(Debug)]
pub struct CommitError {
    pub cause: FileSystemError,
    pub fate: CommitFate,
}

/// UNAFSCONTRACT (SR10245): what this instance knows of the medium ([`UnaFS::standing`]).
/// UNAFSCONTRACT3 (SR10250): it decides only whether the instance may be used again (Settled: yes; Poisoned or Unknown:
/// discard it and mount again). It never says what a call did: a call's answer is final, whatever the standing after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The RAM is the committed root on the medium plus this instance's open transaction.
    Settled,
    /// A failed transaction's unwind could not reload the committed root. Every public change answers
    /// [`FileSystemError::MustRemount`] until a new mount; reads install the read view first (`read_gate`).
    Poisoned,
    /// A root-slot write of SOME commit of this instance is in doubt and could not be settled — a call's own commit, or
    /// one that was not any caller's answer (the v6 -> v7 migration's second commit, a version drop, `snapshot_drop`'s
    /// drain). Which one, and whether it carried a caller's change, is told only by the answer of the call that issued
    /// it. Every public change answers [`FileSystemError::MustRemount`] until a new mount; reads install the read view.
    Unknown,
}

/// UNAFSCONTRACT (SR10245): the answer of [`UnaFS::replace_data`] and [`UnaFS::replace_fresh`]. Not a `Result`: the
/// caller matches it, and a value is reachable only through `Landed` or `Staged`.
/// UNAFSCONTRACT2 (SR10246): every answer about the medium holds under the device contract stated on [`Doubt`]; the
/// only NotLanded cases are a replace whose commit issued no root-slot write (N1, no device clause needed for the root)
/// and a failed slot write followed by a flush that returned Ok and a read-back of the old root (N2, clause F).
/// UNAFSCONTRACT3 (SR10250): the answer is final. [`UnaFS::standing`] afterwards may be Poisoned or Unknown whatever the
/// answer (a reload that failed after a landing; the v6 -> v7 migration's second commit in doubt after `Landed`; a
/// version-drop commit in doubt before `NotLanded`): that decides only whether the instance may be used again. Resolve
/// only the doubt `Unknown` carries.
#[must_use = "a replace answers Landed, Staged, RunAgain, NotLanded or Unknown: each needs its own handling"]
#[derive(Debug)]
pub enum Replaced<T> {
    /// The new contents are the committed tree on the medium, durably (the verb ran its own commit: autocommit on; its
    /// slot write and a flush after it returned Ok, or the read-back after a flush that returned Ok holds exactly this
    /// commit's tree — [`Landing::Landed`]). Final, whatever the standing after it.
    Landed(T),
    /// The replace is in this instance's OPEN transaction and nothing of it is on the medium: autocommit was off, so the
    /// commit is the caller's (its own `commit`, or the split driver's `stage` / `write_staged` / `flip`). A failure of
    /// anything later in that transaction, before its commit lands, discards the replace with the rest.
    Staged(T),
    /// Split op only (hold on, autocommit off, nothing staged before): the volume was full and the OLDEST version on the
    /// volume was dropped instead — that drop is what is staged, nothing of the replace. Land the drop (stage, write,
    /// flip), [`resume_again`](UnaFS::resume_again) with [`take_again`](UnaFS::take_again)'s answer, and run the replace
    /// again. The drop's flip answers only for the drop: if it does not land (NotLanded, or Unknown with a doubt), the
    /// replace has not run — answer it NotLanded, the old file untouched.
    RunAgain,
    /// The replace is not on the medium: its commit issued no root-slot write (N1), or after a failed one a flush returned
    /// Ok and the root slots hold the root before it (N2). `unwound` = this instance's open transaction was discarded back to the committed
    /// root — EVERYTHING staged before the call (a caller's open transaction included) is gone; `false` = the call staged
    /// nothing and left what was staged before it. UNAFSPERMIT (SR10262): a version-drop commit runs only inside
    /// [`UnaFS::with_room_permit`] and removes only listed versions; one that landed before the failure stays landed (it
    /// changes versions, never the file): the file's contents are the old ones, and [`CommitStats::versions_permitted`]
    /// read before and after the call (and [`UnaFS::last_permitted`]) says how many and which.
    /// A version-drop commit in doubt: `cause` = [`FileSystemError::DropInDoubt`] (or, its doubt at risk,
    /// [`FileSystemError::DropVolumeAtRisk`]) carrying the DROP's doubt (resolve it to learn whether the oldest kept
    /// version is gone); it is never this replace's own doubt and changes nothing about "not saved". UNAFSCONTRACT4
    /// (SR10258): `cause` = [`FileSystemError::VolumeAtRisk`] = not saved, AND a write of block 0 left it unshown (the
    /// v6 migration of a drop commit).
    NotLanded { cause: FileSystemError, unwound: bool },
    /// The replace's root-slot write was issued and failed (or its flush did) and the medium could not be settled: it holds
    /// the old tree or the new one. The instance answers [`FileSystemError::MustRemount`] to every change;
    /// [`Doubt::resolve`] of THIS doubt settles the replace when the medium allows (under the device contract it answers
    /// `Unknown` or the truth; a false `Landed` would need a SHA-256 collision). UNAFSCONTRACT4 (SR10258): `cause` =
    /// [`FileSystemError::VolumeAtRisk`] (and [`Doubt::at_risk`]) = the volume may not mount; UNAFSCONTRACT5 (SR10261):
    /// [`Doubt::damaged`] says whether it needs repair (DAMAGED) or a resolve can still settle it (UNCHECKED).
    Unknown { cause: FileSystemError, doubt: Doubt },
}

impl<T> Replaced<T> {
    /// The same answer with its value mapped.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Replaced<U> {
        match self {
            Replaced::Landed(v) => Replaced::Landed(f(v)),
            Replaced::Staged(v) => Replaced::Staged(f(v)),
            Replaced::RunAgain => Replaced::RunAgain,
            Replaced::NotLanded { cause, unwound } => Replaced::NotLanded { cause, unwound },
            Replaced::Unknown { cause, doubt } => Replaced::Unknown { cause, doubt },
        }
    }
}

/// UNAFSCONTRACT (SR10245): what a replace's op closure records for [`UnaFS::replace_txn`] — the value once the replace
/// body returned, and the fate of its OWN commit (`None`: autocommit off, the commit is the caller's).
struct Own<T> {
    made: Option<T>,
    commit: Option<Landing>,
}

impl<D: BlockDevice> UnaFS<D> {
    // =====================================================================
    // Lifecycle
    // =====================================================================

    /// Format the device with a new (K8, version 5) UnaFS filesystem. Version 4+
    /// is spill-capable: a file whose extent list overflows its inode block
    /// spills to indirect blocks (see [`crate::inode::IndirectTrailer`]).
    /// Version 5 admits volumes past 2 GiB (up to
    /// [`crate::superblock::MAX_BLOCK_COUNT`] blocks = 1 TiB) via a second
    /// refcount-map index level; a volume of ≤ 2 GiB stays single-level and
    /// byte-identical to v4 apart from the version stamp.
    pub fn format(device: D, size_mb: u64) -> Result<Self, FileSystemError> {
        Self::format_with_version(device, size_mb, crate::superblock::VERSION)
    }

    /// Format with an EXPLICIT on-disk version in
    /// `MIN_SUPPORTED_VERSION..=VERSION` — the compatibility seam: a v5 image
    /// (flat catalog, no inode meta trailers) for a pre-v6 reader, and the
    /// genuine old-format fixtures the migration and compatibility tests run
    /// against. Everything the chosen version does not declare is simply not
    /// written (no trees, no trailers, no spill on v3).
    pub fn format_with_version(
        mut device: D,
        size_mb: u64,
        version: u32,
    ) -> Result<Self, FileSystemError> {
        if !(crate::superblock::MIN_SUPPORTED_VERSION..=crate::superblock::VERSION).contains(&version) {
            return Err(SuperblockError::InvalidVersion(version).into());
        }
        let blocks_from_size = (size_mb * 1024 * 1024) / BLOCK_SIZE;
        let mut block_count = device.block_count();
        if block_count == 0 {
            block_count = blocks_from_size;
        }

        let mut superblock = Superblock::new(block_count);
        superblock.version = version;
        superblock.validate()?;

        // Static identity: block 0, written once.
        let sb_bytes = superblock.to_bytes()?;
        let mut sb_block = alloc::vec![0u8; BLOCK_SIZE as usize];
        sb_block[..sb_bytes.len()].copy_from_slice(&sb_bytes);
        device.write_block(0, &sb_block)?;

        // Zero the root area so neither slot parses as valid until the format
        // commit writes generation 1.
        let zero = alloc::vec![0u8; BLOCK_SIZE as usize];
        device.write_block(ROOT_BLOCK, &zero)?;

        let shape = if version >= crate::superblock::VERSION_PAGED_MAPS {
            Shape::Paged
        } else {
            Shape::Legacy
        };
        let mut refmap = RefMap::try_new(block_count, shape)?;
        // Pin the static blocks: superblock + root area.
        refmap.incref(&mut device, 0);
        refmap.incref(&mut device, ROOT_BLOCK);
        refmap.take_fault()?;
        let mut imap_tree = Tree::empty(shape, 1)?;
        imap_tree.dirty.insert(0);

        let mut fs = Self {
            device,
            superblock,
            refmap,
            imap: alloc::vec![0u64; 1], // id 0 reserved/invalid
            changes: BTreeMap::new(),
            tree_no: next_change(),
            last: Stamp::default(),
            lead: 0,
            unmarked: true,
            before: None,
            last_in_use: false,
            said_back: Stamp::default(),
            clock: Stamp::default(),
            said: 0,
            no_room: BTreeSet::new(),
            root: RootRecord {
                generation: 0,
                imap_block: 0,
                imap_leaves: 0,
                next_inode: 1,
                refmap_block: 0,
                refmap_leaves: 0,
                free_blocks: 0,
                flags: 0,
                last: Stamp::default(),
            },
            // Dummy: the format commit writes `other()` == slot A.
            active_slot: RootSlot::B,
            imap_tree,
            autocommit: true,
            stats: CommitStats::default(),
            txn_blocks: 0,
            txn_versions_dropped: 0,
            txn_versions_permitted: 0,
            txn_permitted: Vec::new(),
            last_permitted: Vec::new(),
            permit: None,
            permit_scope: false,
            txn_depth: 0,
            root_flags: 0,
            migrate_pending: false,
            map_budget: crate::refmap::DEFAULT_CACHE_BYTES,
            key_slot: None,
            versioning: false,
            rocompat: 0,
            in_flight: false,
            instance: next_instance(),
            unwinds: 0,
            fresh_hold: false,
            fresh_held: Vec::new(),
            fresh_nodes: 0,
            again: None,
            imap_undo: BTreeMap::new(),
            auto_reopen: false,
            saved_reads: false,
            gate_hits: 0,
            flush_owed: true,
            flush_held: false,
            chunk: None,
            standing: Standing::Settled, // UNAFSCONTRACT (SR10245)
            doubt: None,
            armed: None,
            call_landed: false, // UNAFSCONTRACT2 (SR10246): no standalone fate; nothing attempted yet
            readbacks: 0,
            written: Written::new(),
            read_view: false,
            view: false,
            b0: sb_block, // UNAFSCONTRACT4 (SR10258): the bytes just written
            landed_written: Written::new(),
        };

        // The reserved system objects, in id order (1..=4).
        let root_id = fs.create_inode_inner(FileKind::Directory, BTreeMap::new(), 0, None)?;
        debug_assert_eq!(root_id, ROOT_INODE_ID);
        let catalog_id = fs.create_inode_inner(FileKind::System, BTreeMap::new(), 0, None)?;
        debug_assert_eq!(catalog_id, CATALOG_INODE_ID);
        if fs.superblock.indexed() {
            // v6: the catalog is two EMPTY B+trees named by the catalog record.
            let (eq_root, ord_root, written) = {
                let mut store = fs.node_store(); // UNAFSWRITE2 (B861)
                let eq = Btree::create(&mut store, LexCmp)?;
                let ord = Btree::create(&mut store, LexCmp)?;
                (eq.root(), ord.root(), store.written)
            };
            fs.count_index_writes(written);
            let rec = CatalogRecord { eq_root, ord_root, entries: 0 };
            fs.rewrite_data_inner(catalog_id, &rec.to_bytes())?;
            fs.name_index_mark_inner()?; // NAMEINDEX (B432): an empty volume's name index is complete
        }
        let snap_id = fs.create_inode_inner(FileKind::System, BTreeMap::new(), 0, None)?;
        debug_assert_eq!(snap_id, SNAP_INDEX_INODE_ID);
        let empty_snaps: Vec<SnapshotEntry> = Vec::new();
        let bytes = crate::codec::serialize(&empty_snaps)?;
        fs.rewrite_data_inner(snap_id, &bytes)?;
        let reclaim_id = fs.create_inode_inner(FileKind::System, BTreeMap::new(), 0, None)?;
        debug_assert_eq!(reclaim_id, RECLAIM_INODE_ID);
        let empty_queue: Vec<ReclaimEntry> = Vec::new();
        let bytes = crate::codec::serialize(&empty_queue)?;
        fs.rewrite_data_inner(reclaim_id, &bytes)?;

        // Generation 1: the format commit.
        fs.commit()?;
        Ok(fs)
    }

    /// Mount an existing UnaFS (K8) filesystem: read the static superblock,
    /// pick the newer valid root slot, load the inode map and refcount map
    /// the root points at, and drain any pending reclaim-queue entries.
    ///
    /// VOLKEY (B684): a KEYED volume (a key slot in block 0 sector 1, §R2a) is refused here with
    /// [`FileSystemError::KeyRequired`] before anything past block 0 is read — it opens only through
    /// [`mount_with`](Self::mount_with). An unkeyed volume mounts exactly as before.
    ///
    /// UNAFSCONTRACT3 (SR10250): the drain is a commit. A mount that answers `Err` may have landed it (the queue
    /// emptied); a mount that answers `Ok` may hand back a Poisoned instance (the drain landed by read-back and the reload
    /// failed): read [`standing`](Self::standing) after every mount and use only a Settled instance.
    pub fn mount(device: D) -> Result<Self, FileSystemError> {
        Self::mount_keyed(device, None, None)
    }

    /// KEYBOOT (B688): mount a keyed volume with its already-unwrapped data key — the kernel's pre-boot unlock
    /// (one Argon2id: `KeySlot::unwrap`, then this) and its rebind of the same root. A [`VolumeKey`](crate::keyslot::VolumeKey)
    /// is minted only by `KeySlot::unwrap`/`seal`; the caller passes the key of THIS volume's slot (M1's blocks are
    /// plaintext, so the key is not consulted further; M2's cipher reads with it). An unkeyed volume mounts as
    /// [`mount`](Self::mount) does.
    pub fn mount_with_key(device: D, key: &crate::keyslot::VolumeKey) -> Result<Self, FileSystemError> {
        Self::mount_keyed(device, None, Some(key))
    }

    /// VOLKEY (B684): mount with the volume's key — its password (Argon2id at the slot's recorded costs) or
    /// its 24 recovery words. A keyed volume opens only when the key unwraps the slot's data key (the
    /// AEAD tag decides; a wrong key reads [`KeySlotError::KeyRefused`](crate::keyslot::KeySlotError)); the
    /// unwrapped key is dropped (wiped) at once. An unkeyed volume mounts as [`mount`](Self::mount) does and
    /// the key is not consulted.
    ///
    /// XTS (B689): a `cipher = 1` slot (§R2b) — its superblock stamped [`VERSION_CIPHERED`](crate::keyslot::VERSION_CIPHERED)
    /// — expands the key into a [`VolumeCipher`](crate::storage::VolumeCipher) that the DEVICE carries from
    /// then on (decrypt on read, encrypt on write), installed before anything past block 0 is read; a device
    /// that cannot carry it refuses ([`StorageError::NoCipher`]).
    pub fn mount_with(device: D, unlock: &crate::keyslot::Unlock<'_>) -> Result<Self, FileSystemError> {
        Self::mount_keyed(device, Some(unlock), None)
    }

    /// Block 0: the superblock, the key slot, and whether the volume is ciphered. Block 0 is plaintext on every volume,
    /// cipher installed or not. Shared by the mount and [`reload`](Self::reload); not inlined, so its frame is gone
    /// before the maps are read.
    #[inline(never)]
    fn read_block0(device: &mut D) -> Result<(Superblock, Option<crate::keyslot::KeySlot>, bool, Vec<u8>), FileSystemError> {
        let mut sb_block = alloc::vec![0u8; BLOCK_SIZE as usize];
        device.read_block(0, &mut sb_block)?;
        let b0_raw = sb_block.clone(); // UNAFSCONTRACT4 (SR10258)
        // XTS (B689): a ciphered slot sits under a v8 stamp and the layout beneath is v7's; any other pairing
        // (a v8 stamp without the slot, a ciphered slot under 3..=7) is refused, never read.
        let key_slot = crate::keyslot::KeySlot::parse(&sb_block).map_err(FileSystemError::KeySlot)?;
        let ciphered = key_slot.as_ref().is_some_and(|s| s.cipher == crate::keyslot::CIPHER_AES256_XTS);
        if ciphered {
            if stamp_of(&sb_block) != crate::keyslot::VERSION_CIPHERED {
                return Err(FileSystemError::CorruptVolume("a ciphered key slot under a superblock not stamped v8"));
            }
            set_stamp(&mut sb_block, crate::superblock::VERSION_PAGED_MAPS);
        }
        Ok((Superblock::from_bytes(&sb_block)?, key_slot, ciphered, b0_raw))
    }

    fn mount_keyed(device: D, unlock: Option<&crate::keyslot::Unlock<'_>>, key: Option<&crate::keyslot::VolumeKey>) -> Result<Self, FileSystemError> {
        let mut fs = Self::open_committed(device, unlock, key)?;

        // Persistent reclaim queue: v1 drains eagerly on mount (crash-safe —
        // the drain is one commit; a power cut mid-drain resumes here).
        // VERSIONSCOMPAT (SR154): a root with ROCOMPAT bits this build does not know mounts READ-ONLY —
        // nothing is drained (the drain is a commit); the queue waits for a reader that knows them.
        if fs.standing_gate().is_ok() {
            match fs.reclaim_drain_looked(true) {
                // FSCKFREE (SR10912): what is queued stays in use, and the volume opens, or nothing could mend it.
                Err(e) if crate::fsck::of_the_record(&e) => crate::warnlog::warn(&format!("[UNAFS] :: the reclaim queue waits: {e}; `unafs fsck` says what to do")),
                r => r?,
            }
            if fs.read_inode(ROOT_INODE_ID).is_ok_and(|i| i.unread) {
                crate::warnlog::warn("[UNAFS] :: the record of the top folder is damaged: nothing can be made, renamed or deleted directly in it, and what has no owner of its own is the system's only; all else goes on. `unafs fsck` says what to do");
            }
        }

        Ok(fs)
    }

    /// ROVIEW (SR10472): a mount that writes nothing, ever, for a volume somebody else owns (another disk's accounts). A
    /// reclaim queue a power cut left is read around: its blocks stay counted as used, and the tree is whole without the
    /// drain. The instance is never Settled, so every change answers `MustRemount`; its read view is the committed root just
    /// loaded. A keyed volume is refused, as by [`mount`](Self::mount). It stays a view for its life (VIEWSHUT, SR10479):
    /// [`reload`](Self::reload) and [`reopen_writes`](Self::reopen_writes) answer `MustRemount`, and
    /// [`set_auto_reopen`](Self::set_auto_reopen), which has no answer to give, does nothing.
    pub fn mount_view(device: D) -> Result<Self, FileSystemError> {
        let mut fs = Self::open_committed(device, None, None)?;
        fs.standing = Standing::Poisoned;
        fs.read_view = true;
        fs.view = true;
        fs.refmap.poison(); // as in `read_gate`: nothing is allocated from it
        Ok(fs)
    }

    /// The mount without the drain: reads only.
    fn open_committed(mut device: D, unlock: Option<&crate::keyslot::Unlock<'_>>, key: Option<&crate::keyslot::VolumeKey>) -> Result<Self, FileSystemError> {
        let (superblock, key_slot, ciphered, b0_raw) = Self::read_block0(&mut device)?;
        if let (Some(slot), None) = (&key_slot, key) {
            let Some(u) = unlock else {
                return Err(FileSystemError::KeyRequired);
            };
            let key = slot.unwrap(u).map_err(FileSystemError::KeySlot)?;
            if ciphered {
                device.set_cipher(Some(crate::storage::VolumeCipher::new(&key)?))?;
            }
            drop(key);
        }
        // KEYBOOT x XTS (the fold): the pre-unwrapped key of a ciphered volume installs the cipher the same way.
        if let (Some(_), Some(k)) = (&key_slot, key) {
            if ciphered {
                device.set_cipher(Some(crate::storage::VolumeCipher::new(k)?))?;
            }
        }

        let loaded = Self::load_committed(&mut device, &superblock)?;

        Ok(Self {
            device,
            superblock,
            refmap: loaded.refmap,
            imap: loaded.imap,
            changes: BTreeMap::new(),
            tree_no: next_change(),
            last: loaded.root.last,
            lead: lead_of(loaded.root.last),
            unmarked: loaded.root.last == Stamp::default(),
            before: None,
            last_in_use: false,
            said_back: Stamp::default(),
            clock: Stamp::default(),
            said: 0,
            no_room: BTreeSet::new(),
            root: loaded.root,
            active_slot: loaded.active_slot,
            imap_tree: loaded.imap_tree,
            autocommit: true,
            stats: CommitStats::default(),
            txn_blocks: 0,
            txn_versions_dropped: 0,
            txn_versions_permitted: 0,
            txn_permitted: Vec::new(),
            last_permitted: Vec::new(),
            permit: None,
            permit_scope: false,
            txn_depth: 0,
            // A GROW root whose superblock did not land stays a GROW root
            // until a grow re-run finishes it (its map is sized for the new end).
            root_flags: if loaded.grow_lag { crate::root::ROOT_FLAG_GROW } else { 0 },
            migrate_pending: loaded.migrate,
            map_budget: crate::refmap::DEFAULT_CACHE_BYTES,
            key_slot,
            versioning: false,
            rocompat: loaded.root.rocompat(),
            in_flight: false,
            instance: next_instance(),
            unwinds: 0,
            fresh_hold: false,
            fresh_held: Vec::new(),
            fresh_nodes: 0,
            again: None,
            imap_undo: BTreeMap::new(),
            auto_reopen: false,
            saved_reads: false,
            gate_hits: 0,
            flush_owed: true,
            flush_held: false,
            chunk: None,
            standing: Standing::Settled, // UNAFSCONTRACT (SR10245)
            doubt: None,
            armed: None,
            call_landed: false, // UNAFSCONTRACT2 (SR10246): no standalone fate; nothing attempted yet
            readbacks: 0,
            written: Written::new(),
            read_view: false,
            view: false,
            b0: b0_raw, // UNAFSCONTRACT4 (SR10258): block 0 as read, before the v8 stamp is rewritten in RAM
            landed_written: Written::new(),
        })
    }

    /// Load the COMMITTED in-RAM state (root record + inode map + refcount
    /// map) from the device — the shared body of [`mount`](Self::mount) and
    /// [`txn_unwind`](Self::txn_unwind). Reads only; validates everything the
    /// way mount always has (the volume is untrusted input).
    fn load_committed(
        device: &mut D,
        superblock: &Superblock,
    ) -> Result<LoadedState, FileSystemError> {
        let block_count = superblock.block_count;

        let (root, active_slot) = crate::root::read_active(device)?
            .ok_or(FileSystemError::CorruptVolume("no valid root record"))?;
        // ROOTINCOMPAT (SR159): an INCOMPAT bit this build does not know means the maps and records below may
        // not mean what this build would read — refuse before anything else of the root is interpreted.
        match root.incompat_unknown() {
            0 => {}
            unknown => return Err(FileSystemError::Incompatible(unknown)),
        }

        // UNAFSMAP: the maps' shape. v7 is paged; a v6 volume whose root
        // carries MIGRATE is paged too (the migration's superblock rewrite did
        // not land yet); everything older is the legacy raw-pointer shape.
        let migrating = root.flags & crate::root::ROOT_FLAG_MIGRATE != 0
            && superblock.version == crate::superblock::VERSION_INDEXED;
        let shape = if superblock.version >= crate::superblock::VERSION_PAGED_MAPS || migrating {
            Shape::Paged
        } else {
            Shape::Legacy
        };

        // ---- Inode map (bounded: the volume is untrusted input) ----
        let imap_cap = match shape {
            Shape::Legacy => IMAP_MAX_LEAVES,
            Shape::Paged => IMAP_MAX_LEAVES_PAGED,
        };
        if root.imap_leaves == 0 || root.imap_leaves > imap_cap {
            return Err(FileSystemError::CorruptVolume(
                "imap leaf count out of range",
            ));
        }
        if root.next_inode == 0 || root.next_inode > root.imap_leaves * IMAP_ENTRIES_PER_LEAF {
            return Err(FileSystemError::CorruptVolume("next inode out of range"));
        }
        if shape == Shape::Paged
            && root.imap_leaves != root.next_inode.div_ceil(IMAP_ENTRIES_PER_LEAF).max(1)
        {
            return Err(FileSystemError::CorruptVolume("imap leaf count inconsistent with next inode"));
        }
        let (imap, imap_tree) = Self::load_imap_via(
            device,
            block_count,
            root.imap_block,
            root.imap_leaves,
            Some(root.next_inode),
            Some(shape),
        )?;

        // ---- Refcount map ----
        // The leaf count is a pure function of the geometry.
        let expected_leaves = block_count.div_ceil(crate::refmap::REFS_PER_LEAF);
        // UNAFSGROW: a root written by a grow whose superblock rewrite did not
        // land carries a map sized for the larger volume; it is read at block
        // 0's size (every pointer is still bounded by the old `block_count`,
        // and every count past it is 0).
        let grow_lag = root.flags & crate::root::ROOT_FLAG_GROW != 0
            && root.refmap_leaves > expected_leaves
            && (superblock.version >= crate::superblock::VERSION_REFMAP_TREE
                || root.refmap_leaves <= BLOCK_SIZE / 8);
        if root.refmap_leaves != expected_leaves && !grow_lag {
            return Err(FileSystemError::CorruptVolume(
                "refmap size inconsistent with block count",
            ));
        }
        if root.refmap_block == 0 || root.refmap_block >= block_count {
            return Err(FileSystemError::CorruptVolume("refmap index out of bounds"));
        }
        let leaf_cap = match shape {
            Shape::Legacy => (BLOCK_SIZE / 8) * (BLOCK_SIZE / 8),
            Shape::Paged => crate::superblock::MAX_BLOCK_COUNT_PAGED.div_ceil(crate::refmap::REFS_PER_LEAF),
        };
        if root.refmap_leaves > leaf_cap {
            return Err(FileSystemError::CorruptVolume(
                "refmap leaf count too large",
            ));
        }
        let tree = Tree::load(
            device,
            shape,
            root.refmap_block,
            root.refmap_leaves,
            block_count,
            crate::refmap::REFS_PER_LEAF,
        )?;
        let refmap = RefMap::load(device, tree, block_count)?;

        Ok(LoadedState {
            root,
            active_slot,
            imap,
            imap_tree,
            refmap,
            migrate: superblock.version == crate::superblock::VERSION_INDEXED,
            grow_lag,
        })
    }

    /// The inode map's leaf cap for this volume's map shape.
    fn imap_max_leaves(&self) -> u64 {
        match self.imap_tree.shape {
            Shape::Legacy => IMAP_MAX_LEAVES,
            Shape::Paged => IMAP_MAX_LEAVES_PAGED,
        }
    }

    /// Load an inode map — its entries (indexed by logical id) and its tree —
    /// from its top node. Shared by the mount (`next_inode` bounds the entry
    /// vector, `shape` is the volume's) and the retained-root walks (`None`:
    /// every leaf's entries, and the shape SNIFFED off the top node, since a
    /// snapshot taken before a v6 → v7 migration keeps its legacy map).
    /// Untrusted input: every pointer and entry is bounded by the volume, a
    /// paged leaf's checksum and count are verified.
    fn load_imap_via(
        device: &mut D,
        block_count: u64,
        top: u64,
        leaves: u64,
        next_inode: Option<u64>,
        shape: Option<Shape>,
    ) -> Result<(Vec<u64>, Tree), FileSystemError> {
        if top == 0 || top >= block_count {
            return Err(FileSystemError::CorruptVolume("imap index out of bounds"));
        }
        let mut leaf = alloc::vec![0u8; BLOCK_SIZE as usize];
        let shape = match shape {
            Some(s) => s,
            None => {
                device.read_block(top, &mut leaf)?;
                if is_paged_node(&leaf) { Shape::Paged } else { Shape::Legacy }
            }
        };
        let cap = match shape {
            Shape::Legacy => IMAP_MAX_LEAVES,
            Shape::Paged => IMAP_MAX_LEAVES_PAGED,
        };
        if leaves == 0 || leaves > cap {
            return Err(FileSystemError::CorruptVolume("imap leaf count out of range"));
        }
        let n_entries = next_inode.unwrap_or(leaves * IMAP_ENTRIES_PER_LEAF);
        let want = usize::try_from(n_entries).map_err(|_| StorageError::AllocRefused(n_entries))?;
        let mut imap: Vec<u64> = Vec::new();
        imap.try_reserve_exact(want)
            .map_err(|_| StorageError::AllocRefused(n_entries))?;
        let mut tree = Tree::load(device, shape, top, leaves, block_count, IMAP_ENTRIES_PER_LEAF)?;
        for l in 0..leaves {
            let p = tree.leaves[l as usize];
            if p.block == 0 {
                // A paged hole: an all-zero leaf.
                for _ in 0..IMAP_ENTRIES_PER_LEAF {
                    if imap.len() < want {
                        imap.push(0);
                    }
                }
                continue;
            }
            device.read_block(p.block, &mut leaf)?;
            if shape == Shape::Paged && block_sum(&leaf) != p.sum {
                return Err(FileSystemError::CorruptVolume("imap leaf checksum mismatch"));
            }
            let mut used = 0u32;
            for e in 0..IMAP_ENTRIES_PER_LEAF as usize {
                let entry = u64::from_le_bytes(leaf[e * 8..e * 8 + 8].try_into().unwrap());
                if entry >= block_count {
                    return Err(FileSystemError::CorruptVolume("imap entry out of bounds"));
                }
                if entry != 0 {
                    used += 1;
                }
                if imap.len() < want {
                    imap.push(entry);
                }
            }
            match shape {
                Shape::Paged => {
                    if used != p.used {
                        return Err(FileSystemError::CorruptVolume("imap leaf count mismatch"));
                    }
                }
                Shape::Legacy => {
                    tree.leaves[l as usize].used = used;
                    tree.leaves[l as usize].sum = block_sum(&leaf);
                }
            }
        }
        Ok((imap, tree))
    }

    // =====================================================================
    // Transaction core
    // =====================================================================

    /// Toggle per-op auto-commit. `false` is the crash-simulation seam:
    /// mutations write fresh blocks but the root never flips, so dropping
    /// the instance models a power cut mid-commit (the next mount sees the
    /// old tree, whole and valid).
    pub fn set_autocommit(&mut self, on: bool) {
        self.autocommit = on;
    }

    /// The last committed root generation.
    pub fn root_generation(&self) -> u64 {
        self.root.generation
    }

    /// VERSIONSCOMPAT (SR154): the ROCOMPAT word the next commit writes (the mounted root's, plus
    /// [`ROOT_FLAG_VERSIONS`](crate::root::ROOT_FLAG_VERSIONS) once a version is kept).
    pub fn rocompat(&self) -> u64 {
        self.rocompat
    }

    /// VERSIONSCOMPAT (SR154): the volume's root carries ROCOMPAT bits this build does not know — it is
    /// mounted read-only: reads work, every write, commit and repair answers `ReadOnly`.
    pub fn read_only(&self) -> bool {
        self.rocompat & !crate::root::ROOT_ROCOMPAT_KNOWN != 0
    }

    /// VERSIONSCOMPAT (SR154): the ONE write check — `ReadOnly(<the unknown bits>)` on a read-only mount.
    /// UNAFSCONTRACT (SR10245): and `MustRemount` on an instance that is not [`Standing::Settled`] — checked first, so a
    /// Poisoned or Unknown instance never issues another root-slot write (every caller of `commit_flip` is behind it).
    ///
    /// UNWINDPOISON (SR10338): the gate of every public change, before its first I/O: a refusal of a closed mount is counted, a
    /// mount whose owner asked for it ([`set_auto_reopen`](Self::set_auto_reopen)) asks the disk again, and the flush the last
    /// root record owes is settled before anything is written over the tree before it.
    pub(crate) fn write_gate(&mut self) -> Result<(), FileSystemError> {
        if self.auto_reopen && self.txn_depth == 0 {
            self.reopen_writes()?;
        }
        if self.writes_closed() {
            self.gate_hits += 1;
        }
        self.standing_gate()?;
        // MARKBACK (SR10916): the last time went back for a change that never came to be.
        if self.txn_depth == 0
            && self.before.is_some()
            && !self.has_staged()
            && let Some(b) = self.before.take()
            && b > self.last
        {
            (self.last, self.lead) = (b, lead_of(b));
        }
        self.drop_unlanded();
        self.settle_flush()
    }

    /// [`write_gate`](Self::write_gate) without I/O: may this instance write a root slot?
    fn standing_gate(&self) -> Result<(), FileSystemError> {
        if self.standing != Standing::Settled {
            return Err(FileSystemError::MustRemount);
        }
        match self.rocompat & !crate::root::ROOT_ROCOMPAT_KNOWN {
            0 => Ok(()),
            unknown => Err(FileSystemError::ReadOnly(unknown)),
        }
    }

    /// UNAFSCONTRACT (SR10245): what this instance knows of the medium. `Settled` = changes allowed. `Poisoned` (an unwind
    /// could not reload the committed root) and `Unknown` (a root-slot write in doubt that could not be settled) answer
    /// [`FileSystemError::MustRemount`] to every public change until a NEW mount; nothing on this instance moves it back.
    /// UNAFSCONTRACT2 (SR10246): on a non-Settled instance every public fallible read first installs the READ VIEW
    /// (`read_gate`: a flush that answers Ok, then the committed root reloaded from the medium), or answers
    /// `MustRemount` when it cannot — never bytes of a tree that did not land.
    /// UNAFSCONTRACT3 (SR10250): it decides only whether this instance may be used again; it never says what a call did
    /// (the call's own answer is final). SR10245's `doubt()` and `resolve()` are removed: the instance's pending doubt
    /// could belong to a commit that was not the caller's (the v6 -> v7 migration's second commit, a version drop,
    /// `snapshot_drop`'s drain), and a caller resolving it could report another commit's fate as its save's.
    pub fn standing(&self) -> Standing {
        self.standing
    }

    /// UNAFSCONTRACT3 (SR10250): the superblock this instance mounted (or a grow / the migration rewrote). Read-only: a
    /// block-0 rewrite persists it, so no public route changes it.
    pub fn superblock(&self) -> &Superblock {
        &self.superblock
    }

    /// UNAFSCONTRACT3 (SR10250): the device, shared. Every [`BlockDevice`] write takes `&mut`, so nothing writes the
    /// medium through this (a device with interior mutability is its own business).
    pub fn device(&self) -> &D {
        &self.device
    }

    /// UNAFSCONTRACT3 (SR10250): end the instance and take its device (a default device is left behind for the
    /// instance's `Drop`, whose flush then touches nothing). Kernel fixtures take a RAM image this way.
    pub fn into_device(mut self) -> D
    where
        D: Default,
    {
        let _ = self.device.flush();
        core::mem::take(&mut self.device)
    }

    /// UNAFSCONTRACT3 (SR10250): read block `block` straight from the device, past this instance's held blocks (on a
    /// ciphered volume the device decrypts it: the bytes are plaintext). On a non-Settled instance the read view is
    /// installed first (`read_gate`: a flush that answered Ok) or the call answers `MustRemount`. Writes nothing. For
    /// fixtures that look at raw blocks (the kernel's K8b snapshot check).
    pub fn read_block_raw(&mut self, block: u64, buf: &mut [u8]) -> Result<(), FileSystemError> {
        self.read_gate()?;
        self.device.read_block(block, buf)?;
        Ok(())
    }

    /// UNAFSCONTRACT3 (SR10250): resolve `doubt` — a doubt an ANSWER carried ([`Replaced::Unknown`],
    /// [`CommitFate::Unknown`]) — through this instance's device, which carries the partition span and, on a ciphered
    /// volume, the cipher ([`Doubt::resolve`]: a flush, then reads; nothing written). On any standing. The instance hands
    /// out no doubt of its own: what this settles is the commit of the answer that carried `doubt`, and nothing else.
    pub fn resolve_doubt(&mut self, doubt: &Doubt) -> Landing {
        doubt.resolve(&mut self.device)
    }

    /// UNAFSCONTRACT3 (SR10250): the device, mutable, with no gate — compiled only under the non-default `test-device`
    /// feature, which only this crate's own tests enable (fault injection on any standing). No shipped build has it.
    #[cfg(feature = "test-device")]
    pub fn test_device_mut(&mut self) -> &mut D {
        &mut self.device
    }

    /// UNAFSCONTRACT4 (SR10258): the identity seam — past `cap` entries the transaction's identity record is refused as a
    /// refused allocation refuses it (the identity is then incomplete). Compiled only under the non-default `test-device`
    /// feature (the M11 survivor's test); no shipped build has it.
    #[cfg(feature = "test-device")]
    pub fn test_identity_cap(&mut self, cap: Option<usize>) {
        self.written.cap = cap;
    }

    /// UNAFSCONTRACT2 (SR10246): THE read check. Settled, or a read view already installed: go on. Otherwise install the
    /// read view: `flush` (an error answers `MustRemount`), then `load_committed` (an error answers `MustRemount`), and
    /// the loaded root, slot, inode map and map tree become what reads see; the loaded refcount map is poisoned again
    /// (nothing allocatable) and the held set is dropped. `standing` does not change: every change is still refused.
    /// Why it cannot lie: after a flush that answered Ok the medium's active root is the committed state whatever a
    /// doubt's fate (device contract, [`Doubt`]), and nothing writes the volume afterwards.
    /// INVARIANT: once installed the view changes only by a fresh install — any `txn_unwind` on a non-Settled instance
    /// drops it, and every public change is refused at entry. Caveat: a device that breaks clause F (the SD paths until
    /// SAFE-SAVE-PLAN S3) can land a slot write after the view's flush; the view is then stale until a remount.
    pub(crate) fn read_gate(&mut self) -> Result<(), FileSystemError> {
        if self.standing == Standing::Settled || self.read_view {
            return Ok(());
        }
        self.device.flush().map_err(|_| FileSystemError::MustRemount)?;
        let loaded = Self::load_committed(&mut self.device, &self.superblock).map_err(|_| FileSystemError::MustRemount)?;
        self.take_last(loaded.root.last);
        self.root = loaded.root;
        self.active_slot = loaded.active_slot;
        self.imap = loaded.imap;
        self.new_view();
        self.imap_undo.clear();
        self.imap_tree = loaded.imap_tree;
        self.refmap = loaded.refmap;
        self.refmap.set_budget(self.map_budget);
        self.refmap.poison();
        self.migrate_pending = loaded.migrate;
        if loaded.grow_lag {
            self.root_flags |= crate::root::ROOT_FLAG_GROW;
        }
        self.rocompat = self.root.rocompat();
        self.fresh_held.clear();
        self.fresh_nodes = 0;
        self.in_flight = false;
        self.read_view = true;
        Ok(())
    }

    /// VERSIONSCOMPAT (SR154): set a ROCOMPAT bit this build knows (persisted by the next commit).
    pub(crate) fn mark_rocompat(&mut self, bit: u64) {
        self.rocompat |= bit & crate::root::ROOT_ROCOMPAT_KNOWN;
    }

    /// Free blocks in the current (in-flight) view that a DATA write may use:
    /// the refcount map's free count less the metadata reserve
    /// (DISKRESERVE SR152) — the number a user is shown. The root record keeps
    /// the map's own count (§R12).
    pub fn free_blocks(&self) -> u64 {
        self.refmap.free_blocks().saturating_sub(self.reserve_blocks())
    }

    /// DISKRESERVE (SR152): the metadata reserve of this volume, in blocks
    /// (`refmap::reserve_for` of the committed size).
    pub fn reserve_blocks(&self) -> u64 {
        crate::refmap::reserve_for(self.superblock.block_count)
    }

    /// DISKRESERVE (SR152): which refusal the last `FileSystemError::NoSpace`
    /// was — `Reserve` (a data write at the reserve; deletes still work) or
    /// `Full`. Kept across the failed operation's unwind.
    pub fn no_space_kind(&self) -> Option<crate::refmap::NoSpaceKind> {
        self.refmap.no_space_kind()
    }

    /// Commit-path benchmark counters.
    pub fn commit_stats(&self) -> CommitStats {
        self.stats
    }

    /// Blocks (index + leaves) holding the last committed inode map and
    /// refcount map — part of the fsck walk's system set.
    pub(crate) fn map_blocks(&self) -> impl Iterator<Item = u64> + '_ {
        self.imap_tree.blocks().chain(self.refmap.tree().blocks())
    }

    /// The refcount map and the device together (fsck walks leaves).
    pub(crate) fn refmap_and_device(&mut self) -> (&mut RefMap, &mut D) {
        (&mut self.refmap, &mut self.device)
    }

    /// UNAFSMAP: the refcount map's cache counters.
    pub fn map_stats(&self) -> crate::refmap::MapStats {
        self.refmap.stats()
    }

    /// UNAFSMAP: set the refcount map's leaf-page cache budget (bytes; at
    /// least 16 pages). Kept across a failed-transaction reload.
    pub fn set_map_cache_budget(&mut self, bytes: usize) {
        self.map_budget = bytes;
        self.refmap.set_budget(bytes);
    }

    /// UNAFSMAP: the on-disk shape the maps commit in.
    pub fn map_shape(&self) -> Shape {
        self.refmap.shape()
    }

    /// UNAFSMAP: blocks the persisted maps own (inode map + refcount map).
    pub fn map_block_total(&self) -> u64 {
        self.imap_tree.block_total() + self.refmap.tree().block_total()
    }

    /// KEPTPAGES (SR10795): the number of the last change to inode `id`, and whether an open transaction holds changes (of
    /// this file or another) that have not landed. Every change of a file (create, write, truncate, stamp, attribute, rename, delete), by whatever writer, is a
    /// change of its inode-map entry, and [`imap_touch`](Self::imap_touch) numbers it there. A number is never given twice in
    /// a boot, over all mounts: whoever keeps bytes of the file under a number read in the same hold, with `false` beside it,
    /// has the bytes the file has for as long as the answer is that number.
    pub fn change_of(&self, id: u64) -> (u64, bool) {
        (self.changes.get(&id).copied().unwrap_or(self.tree_no), self.has_staged())
    }

    /// The number this instance's whole tree was taken under: another number, and nothing kept of any file or name stands.
    pub fn view_number(&self) -> u64 {
        self.tree_no
    }

    /// The inode map was replaced whole.
    fn new_view(&mut self) {
        self.changes.clear();
        self.tree_no = next_change();
    }

    /// The mark of a tree loaded again. A higher one stands again: if the volume went back with the clock in a change that was
    /// given up, it did not go back (MARKBACK, SR10916). The clock is asked anew at the next change.
    fn take_last(&mut self, last: Stamp) {
        self.before = None;
        if last > self.last {
            (self.last, self.lead) = (last, lead_of(last));
        }
    }

    /// The highest time this volume has given; (0, 0) = none.
    pub fn last_stamp(&self) -> Stamp {
        self.last
    }

    /// The time of a change made now (SR10806). On one volume every time given is later than all given before it, whatever the
    /// file and across restarts, so what was written after is seen to be newer:
    ///
    /// * the clock is past the last time given: the clock's;
    /// * it is not: one nanosecond after the last;
    /// * a clock that someone set lies a day or more behind: the volume's times were wrong, not late. The clock's, and the volume's
    ///   last time goes back with it, which is said. Less than a day, or a clock nobody set, and the times go on from the last
    ///   one, said once a mount: an edit is never missed for it, but a file brought in with its own date can be.
    /// * no clock is set, or it could not be read this moment: one nanosecond after the last; on a volume that has none, the day this
    ///   system was made ([`crate::clock::set_floor`]). Never 0.
    /// * a clock without nanoseconds: its seconds as they are, in no order.
    pub fn stamp(&mut self) -> Stamp {
        self.drop_unlanded();
        let now = crate::clock::read();
        self.look_first(now, None);
        self.stamp_at(now)
    }

    /// [`stamp`](Self::stamp) for a change of the file `id` that the caller writes itself ([`set_stamps`](Self::set_stamps)):
    /// never below what the file and its folder show, on a volume without a last time and with no clock to ask either (SR10915).
    pub fn stamp_of(&mut self, id: u64) -> Result<Stamp, FileSystemError> {
        let inode = self.read_inode(id)?;
        Ok(self.stamp_after(&inode))
    }

    /// MARKFLOOR (SR10915): no reading, and no last time from the disk: the times go on from the highest that the file, its folder
    /// and the root folder show, when that is past the system's day. A time of 2100 or later is taken for damage. Asked is `ctime`, which
    /// every change sets and no program gives: `mtime` can be a program's (`touch -d`), and that is not the volume's.
    fn look_first(&mut self, now: crate::clock::Now, inode: Option<&Inode>) {
        if !self.unmarked || !now.fine || now.is_reading() {
            return;
        }
        let of = |i: &Inode| {
            Some(Stamp { secs: i.ctime, ns: i.ctime_ns }).filter(|t| t.secs < YEAR_2100).unwrap_or_default()
        };
        let mut shown = inode.map(of).unwrap_or_default();
        for id in [inode.map_or(0, |i| i.parent), ROOT_INODE_ID] {
            if id != 0 && let Ok(i) = self.read_inode(id) {
                shown = shown.max(of(&i));
            }
        }
        if shown > self.last && shown >= crate::clock::floor() {
            self.last = shown;
        }
    }

    /// SR10916, forward: a last time that no commit holds and that lies a day or more past the clock is of a change given up while
    /// the clock was wrong. It goes with that change. A smaller step stays: a program can have read that time.
    fn drop_unlanded(&mut self) {
        if self.last_in_use || self.last <= self.root.last || self.txn_depth != 0 || self.has_staged() {
            return;
        }
        let now = crate::clock::read();
        if now.fine && now.is_reading() && self.last.since(now.at) >= A_DAY + self.lead as u64 * SECOND {
            crate::warnlog::warn("[UNAFS] :: a change made while the clock was far ahead was given up: the times go on from the last saved one");
            (self.last, self.lead) = (self.root.last, lead_of(self.root.last));
        }
    }

    fn stamp_at(&mut self, now: crate::clock::Now) -> Stamp {
        if !now.fine {
            return now.at;
        }
        if !now.is_reading() {
            // FINETIMES2 (SR10905): no clock is set, or its lock was held. The order is kept all the same.
            if !now.sure && self.said & 8 == 0 {
                self.said |= 8;
                crate::warnlog::warn("[UNAFS] :: no clock is set: file times of this volume go on from its last one, and their dates are too early");
            }
            self.last = if self.last == Stamp::default() { crate::clock::floor() } else { after(self.last) };
            return self.last;
        }
        self.clock = now.at;
        self.unmarked = false;
        if now.at > self.last {
            self.lead = 0;
            self.last = now.at;
        } else {
            let behind = self.last.since(now.at);
            let own = self.lead as u64 * SECOND; // not the clock's doing
            if behind >= 2 * SECOND + own && self.said & 1 == 0 {
                self.said |= 1;
                crate::warnlog::warn(&format!("[UNAFS] :: the clock is {} s behind the last file time of this volume; a file brought in with its own date may look older than what was built from it, and a build may miss it", behind / SECOND));
            }
            if now.sure && behind >= A_DAY + own {
                if self.said_back != self.last {
                    self.said_back = self.last;
                    crate::warnlog::warn("[UNAFS] :: file times of this volume go back with the clock: files changed from now on look older than those before it");
                }
                self.before = self.before.max(Some(self.last));
                self.lead = 0;
                self.last = now.at;
            } else {
                self.last = after(self.last);
            }
        }
        self.last
    }

    /// [`stamp`](Self::stamp) for a change of `inode`. A volume last written by an older build has no last time: there the file's own
    /// stands for it, if the clock is less than 2 s behind that.
    fn stamp_after(&mut self, inode: &Inode) -> Stamp {
        let now = crate::clock::read();
        if now.fine && self.last == Stamp::default() {
            let own = Stamp { secs: inode.ctime, ns: inode.ctime_ns }; // not mtime: see `look_first`
            if own.since(now.at) < 2 * SECOND {
                self.last = own;
            }
        }
        self.look_first(now, Some(inode));
        self.stamp_at(now)
    }

    /// The whole second that stands for `t` in an inode without room for nanoseconds: the next one, and no later time given on the
    /// volume is below it. Never past the clock's second and [`LEAD_MOST`] more, or, when the clock is far behind, never more than
    /// that many round-ups in all, so that such files cannot run away from the clock, over mounts neither (SR10906);
    /// then `t`'s own second, which may be equal to or below earlier times, and is said.
    fn whole(&mut self, t: Stamp) -> u64 {
        let next = t.secs.saturating_add(1);
        if t.ns == 0 || t > self.last {
            return t.secs;
        }
        if next > self.last.secs {
            if self.lead >= LEAD_MOST && next > self.clock.secs.saturating_add(LEAD_MOST as u64) {
                if self.said & 2 == 0 {
                    self.said |= 2;
                    crate::warnlog::warn("[UNAFS] :: files without room for exact times are changing faster than one a second: a build here may miss an edit");
                }
                return t.secs;
            }
            self.lead = (self.lead + 1).min(LEAD_MOST);
            self.last = Stamp { secs: next, ns: 0 };
        }
        next
    }

    /// `inode` is written without room for exact times: remembered by its folder, and the first of a mount said by name.
    fn note_no_room(&mut self, inode: &Inode) {
        let full = self.no_room.len() >= NO_ROOM_MOST && !self.no_room.contains(&inode.parent);
        self.no_room.insert(if full { 0 } else { inode.parent });
        if self.said & 4 == 0 {
            self.said |= 4;
            crate::warnlog::warn(&format!("[UNAFS] :: {} (inode {}) has no room for exact times: its attributes fill its record. A build that reads or makes it may miss an edit, or compile again with nothing changed", inode.name.as_deref().unwrap_or("a file"), inode.id));
        }
    }

    /// Was a file anywhere below the folder `dir` written without room for exact times in this mount? A build there can miss an edit.
    /// Infallible: a file whose way up cannot be read (`MustRemount`, a failed device) counts as not below `dir`.
    pub fn no_room_under(&mut self, dir: u64) -> bool {
        let at: Vec<u64> = self.no_room.iter().copied().collect();
        at.into_iter().any(|mut id| {
            for _ in 0..64 {
                if id == dir || id == 0 {
                    break;
                }
                id = self.read_inode(id).map_or(0, |i| if i.parent == id { 0 } else { i.parent });
            }
            id == dir
        }) || self.no_room.contains(&0)
    }

    /// Stamp every time (creation).
    fn stamp_all(&mut self, inode: &mut Inode) {
        self.stamp_data(inode);
    }

    /// Stamp a data change (POSIX: a data write changes mtime AND ctime).
    fn stamp_data(&mut self, inode: &mut Inode) {
        let t = self.stamp_after(inode);
        (inode.ctime, inode.mtime, inode.atime) = (t.secs, t.secs, t.secs);
        (inode.ctime_ns, inode.mtime_ns, inode.atime_ns) = (t.ns, t.ns, t.ns);
    }

    /// Stamp a metadata-only change (attributes, rename).
    fn stamp_meta(&mut self, inode: &mut Inode) {
        let t = self.stamp_after(inode);
        (inode.ctime, inode.ctime_ns) = (t.secs, t.ns);
    }

    /// Mark the inode-map leaf holding `id` dirty, and number the change.
    fn imap_touch(&mut self, id: u64) {
        if self.changes.len() >= CHANGES_MOST {
            self.new_view();
        }
        self.changes.insert(id, next_change());
        self.imap_tree.dirty.insert(id / IMAP_ENTRIES_PER_LEAF);
    }

    pub(crate) fn imap_ref(&self) -> &[u64] {
        &self.imap
    }

    pub(crate) fn imap_clear(&mut self, id: u64) {
        if let Some(e) = self.imap.get_mut(id as usize) {
            self.imap_undo.entry(id).or_insert(*e);
            *e = 0;
            self.imap_touch(id);
        }
    }

    fn maybe_commit(&mut self) -> Result<(), FileSystemError> {
        if self.autocommit {
            self.commit()?;
        }
        Ok(())
    }

    /// COMMIT: persist the inode map and refcount map (CoW, like everything
    /// else: only their DIRTY leaves and the index paths above them go to
    /// fresh blocks), barrier, then flip ONE 512 B root sector — the
    /// transaction's single point of change (whole or not under S, [`Doubt`]). On a v6 volume the first commit
    /// also migrates both maps to the paged v7 shape (UNAFSMAP).
    ///
    /// UNAFSCONTRACT2 (SR10246): `Ok` = Landed ([`Landing::Landed`]: the slot write and the flush after it returned Ok, or
    /// the unwind's read-back settled it Landed — the instance then reloaded that root, or is Poisoned). `Err` = not
    /// landed or in doubt: [`commit_answer`](Self::commit_answer) says which, and carries the doubt to resolve.
    pub fn commit(&mut self) -> Result<(), FileSystemError> {
        self.commit_answer().map_err(|e| e.cause)
    }

    /// UNAFSCONTRACT2 (SR10246): [`commit`](Self::commit) with its fate carried in the answer — the only place a commit's
    /// fate is given (there is no standalone fate query). `Ok` = Landed. `Err(CommitError { fate })`: `NotLanded` (no slot
    /// write issued, or the read-back after a flush that returned Ok holds the old root), `Unknown(doubt)` (this call's
    /// slot write is in doubt; the instance is Unknown), `Refused` (the instance was not Settled when the call began; it
    /// wrote nothing and says nothing about what was staged before).
    ///
    /// UNAFSCONTRACT3 (SR10250): the answer is final and its doubt is this call's own (on v6 the migration's first commit
    /// carries everything staged; once it landed the call answers Ok whatever the second does). It answers for exactly
    /// what was staged: a caller that wants a Result op's answer with a resolvable doubt runs the op with autocommit off,
    /// the hold off and nothing staged before, then this — valid for the ops whose one commit is deferred to the caller
    /// (create_inode, write_data, truncate_data, mkdir, create_file, create_files_batch, set_attribute, unlink, rmdir,
    /// rename, remove_attribute, set_times, restore_version, name_index_build_step, name_index_mark, name_index_drop,
    /// reclaim_enqueue), NOT for the ops that commit themselves whatever autocommit says (snapshot_create,
    /// snapshot_drop_enqueue, snapshot_drop, reclaim_drain, sync_metadata, reindex_names, fsck(true), recover, grow, and
    /// the doc(hidden) grow_interrupted_before_superblock and migrate_interrupted_before_superblock).
    pub fn commit_answer(&mut self) -> Result<(), CommitError> {
        if self.standing != Standing::Settled {
            self.gate_hits += 1;
            return Err(CommitError { cause: FileSystemError::MustRemount, fate: CommitFate::Refused });
        }
        self.call_landed = false;
        self.landed_written.clear(); // UNAFSCONTRACT4 (SR10258): R1 is per call
        // VERSIONSCOMPAT (SR154): a read-only mount never flips the root; what was staged is discarded.
        let r = match self.standing_gate() {
            Err(e) => {
                self.txn_unwind();
                Err(e)
            }
            Ok(()) if !self.migrate_pending => self.commit_inner(),
            Ok(()) => {
                self.migrate_pending = false;
                let r = self.migrate_maps();
                if r.is_err() {
                    self.root_flags &= !crate::root::ROOT_FLAG_MIGRATE;
                    self.txn_unwind();
                }
                r
            }
        };
        self.answer(r)
    }

    /// UNAFSCONTRACT2 (SR10246): a commit call's `Result` as its answer — Landed if any commit of the call landed
    /// (`call_landed`, monotone within the call); else the doubt it left (the instance was Settled at entry, so a doubt
    /// now is this call's), else NotLanded.
    /// UNAFSCONTRACT4 (SR10258): a doubt that is [`at_risk`](Doubt::at_risk) wins over `call_landed` — Landed is never
    /// given while the instance knows the medium may not mount; the cause is then [`FileSystemError::VolumeAtRisk`].
    fn answer<T>(&mut self, r: Result<T, FileSystemError>) -> Result<T, CommitError>
    where
        T: Default,
    {
        match r {
            Ok(v) => Ok(v),
            Err(cause) => match (&self.standing, &self.doubt) {
                (Standing::Unknown, Some(d)) if d.at_risk() => {
                    Err(CommitError { cause: FileSystemError::VolumeAtRisk, fate: CommitFate::Unknown(d.clone()) })
                }
                _ if self.call_landed => Ok(T::default()),
                (Standing::Unknown, Some(d)) => Err(CommitError { cause, fate: CommitFate::Unknown(d.clone()) }),
                _ => Err(CommitError { cause, fate: CommitFate::NotLanded }),
            },
        }
    }

    /// UNAFSMAP: the v6 → v7 migration, resumable like a grow: (1) re-shape
    /// both maps as paged (every leaf block is kept — a legacy leaf IS a paged
    /// leaf — only the index nodes are new) and commit with root flag MIGRATE;
    /// (2) rewrite block 0 as v7; (3) commit with the flag clear. A cut after
    /// (1) mounts the v6 superblock over a MIGRATE root as paged and finishes
    /// on the next commit; after (2) the volume is v7.
    /// UNAFSCONTRACT4 (SR10258): step (2) goes through [`rewrite_block0`](Self::rewrite_block0): a failed write is read
    /// back and put back to the v6 bytes (the migration then stops there, as a cut after (1) does); only when the crate
    /// cannot show block 0 holds the v6 or the v7 superblock is the call answered [`FileSystemError::VolumeAtRisk`].
    fn migrate_maps(&mut self) -> Result<(), FileSystemError> {
        let before = self.root;
        if self.refmap.shape() == Shape::Legacy {
            self.refmap.convert_to_paged(&mut self.device)?;
            for b in self.imap_tree.convert_to_paged()? {
                self.free_block(b);
            }
            self.refmap.take_fault()?;
        }
        self.root_flags |= crate::root::ROOT_FLAG_MIGRATE;
        self.commit_inner()?;
        // UNAFSCONTRACT2 (SR10246): the first commit landed (carrying everything staged). A read-back settlement reloaded
        // the MIGRATE root (`migrate_pending == loaded.migrate` after every reload): this call goes on and finishes the
        // migration. A Poisoned instance writes nothing more (the next mount finishes it: a MIGRATE root under the v6
        // superblock).
        self.write_gate()?;
        let mut sb = self.superblock.clone();
        sb.version = crate::superblock::VERSION_PAGED_MAPS;
        let bytes = self.block0(&sb)?;
        let b0_was = b0_bind(&self.b0);
        match self.rewrite_block0(bytes) {
            Block0::New => {}
            Block0::Old(e) => return Err(e),
            Block0::AtRisk(alt, why) => {
                // The first commit landed and carried the call's change; block 0 may not hold a superblock. The doubt binds
                // to that commit (its root and identity) and to either block 0. UNAFSCONTRACT5 (SR10261): `why` says
                // DAMAGED (`Superblock`) or UNCHECKED (`Flush` / `Read`).
                let d = Doubt {
                    old: before,
                    new: self.root,
                    ident: self.landed_written.ident(),
                    b0: b0_was,
                    b0_alt: Some(alt),
                    write_failed: true,
                    carried: None,
                    why: Some(why),
                };
                self.hold_at_risk(d);
                return Err(FileSystemError::VolumeAtRisk);
            }
        }
        self.superblock = sb;
        self.root_flags &= !crate::root::ROOT_FLAG_MIGRATE;
        self.commit_inner()?;
        self.migrate_pending = false; // UNAFSCONTRACT2 (SR10246): finished — a v7 superblock, a paged root, no flag
        Ok(())
    }

    /// UNAFSCONTRACT4 (SR10258): THE rewrite of block 0 (the migration, grow, and the key slots — the superblock is
    /// otherwise written once). Write `new`, flush: `New`. On an error (rule R0): flush, read block 0 back — the new bytes
    /// `New`, the old bytes ([`b0`](Self::b0), as read) `Old`; anything else (other bytes, an unreadable block): put the old
    /// bytes back once (write, flush, read back) — then `Old` (or `New`), else `AtRisk` (with the SHA-256 of `new`). `self.b0`
    /// follows the medium (`New` installs `new`).
    fn rewrite_block0(&mut self, new: Vec<u8>) -> Block0 {
        let first = self.device.write_block(0, &new).and_then(|_| self.device.flush());
        let Err(e) = first else {
            self.b0 = new;
            return Block0::New;
        };
        let (dn, dold) = (b0_bind(&new), b0_bind(&self.b0));
        match self.block0_now() {
            Ok(d) if d == dn => {
                self.b0 = new;
                return Block0::New;
            }
            Ok(d) if d == dold => return Block0::Old(e.into()),
            _ => {}
        }
        // UNAFSCONTRACT5 (SR10261): put the old bytes back and look again whatever the put-back answered (an erred
        // put-back may have landed; under F a look after an Ok flush is final).
        let old = self.b0.clone();
        let _ = self.device.write_block(0, &old).and_then(|_| self.device.flush());
        let why = match self.block0_now() {
            Ok(d) if d == dold => return Block0::Old(e.into()),
            Ok(d) if d == dn => {
                self.b0 = new;
                return Block0::New;
            }
            Ok(_) => Unsettled::Superblock,
            Err(w) => w,
        };
        crate::warnlog::warn("[UNAFS] :: block 0 rewrite failed and could not be put back — the volume may not mount");
        Block0::AtRisk(dn, why)
    }

    /// UNAFSCONTRACT4 (SR10258): flush, read block 0, its binding digest ([`b0_bind`]). UNAFSCONTRACT5 (SR10261): up to
    /// three looks while one fails at its flush or read (under F a later look is final); the last failure's kind.
    fn block0_now(&mut self) -> Result<[u8; 32], Unsettled> {
        let mut why = Unsettled::Flush;
        for _ in 0..3 {
            if self.device.flush().is_err() {
                why = Unsettled::Flush;
                continue;
            }
            let mut buf = alloc::vec![0u8; BLOCK_SIZE as usize];
            if self.device.read_block(0, &mut buf).is_err() {
                why = Unsettled::Read;
                continue;
            }
            return Ok(b0_bind(&buf));
        }
        Err(why)
    }

    /// UNAFSCONTRACT4 (SR10258): the medium may not mount (R0): keep `d`, refuse every change until a new mount.
    fn hold_at_risk(&mut self, d: Doubt) {
        self.standing = Standing::Unknown;
        self.doubt = Some(d);
        self.refmap.poison();
        self.view_saved(false);
    }

    /// UNAFSCONTRACT4 (SR10258): a block-0 rewrite that is not a commit (grow, the key slots) left the medium at risk: the
    /// doubt binds to the committed root with no identity, so it never answers Landed or NotLanded.
    fn block0_at_risk(&mut self, alt: [u8; 32], was: [u8; 32], why: Unsettled) {
        let d = Doubt {
            old: self.root,
            new: self.root,
            ident: None,
            b0: was,
            b0_alt: Some(alt),
            write_failed: true,
            carried: None,
            why: Some(why),
        };
        self.hold_at_risk(d);
    }

    /// VOLKEY (B684): block 0 as it must be on disk — the superblock in sector 0 and, on a keyed volume, the
    /// key slot in sector 1 (§R2a). The ONE builder every block-0 rewrite uses, so a grow or a migration
    /// keeps the slot.
    fn block0(&self, sb: &Superblock) -> Result<Vec<u8>, FileSystemError> {
        let sb_bytes = sb.to_bytes()?;
        let mut sb_block = alloc::vec![0u8; BLOCK_SIZE as usize];
        sb_block[..sb_bytes.len()].copy_from_slice(&sb_bytes);
        if let Some(slot) = &self.key_slot {
            slot.encode_into(&mut sb_block);
            // XTS (B689): a ciphered volume's superblock carries the v8 stamp on the disk on every rewrite.
            if slot.cipher == crate::keyslot::CIPHER_AES256_XTS {
                set_stamp(&mut sb_block, crate::keyslot::VERSION_CIPHERED);
            }
        }
        Ok(sb_block)
    }

    /// VOLKEY (B684): the volume's key slot, `None` when unkeyed.
    pub fn key_slot(&self) -> Option<&crate::keyslot::KeySlot> {
        self.key_slot.as_ref()
    }

    /// VOLKEY (B684): KEY an unkeyed volume — write `slot` (made by
    /// [`KeySlot::seal`](crate::keyslot::KeySlot::seal)) into block 0 sector 1 and flush. Sector 0 (the
    /// superblock) is rewritten byte-identical, so under S ([`Doubt`]: each sector lands whole or not) a torn write cannot
    /// change it; a cut before the write lands leaves the volume unkeyed. Not a commit: `Err` = block 0 may hold the old
    /// or the new slot (UNAFSCONTRACT3, SR10250). From the next mount on, [`mount`](Self::mount) refuses the volume and
    /// [`mount_with`](Self::mount_with) opens it. A keyed volume is refused (`AlreadyKeyed`): changing the
    /// password re-wraps the slot, a separate operation.
    ///
    /// XTS (B689): a `cipher = 1` slot is refused here (`Unsupported`) — this volume's blocks are plaintext and
    /// keying writes block 0 only; a ciphered volume is made by [`encipher`].
    pub fn set_key_slot(&mut self, slot: crate::keyslot::KeySlot) -> Result<(), FileSystemError> {
        self.write_gate()?; // VERSIONSCOMPAT (SR154); a closed volume takes no key change either (SR10338)
        if self.key_slot.is_some() {
            return Err(FileSystemError::KeySlot(crate::keyslot::KeySlotError::AlreadyKeyed));
        }
        if slot.cipher != crate::keyslot::CIPHER_NONE {
            return Err(FileSystemError::KeySlot(crate::keyslot::KeySlotError::Unsupported));
        }
        let sb = self.superblock.clone();
        self.key_slot = Some(slot);
        let wrote = self.block0(&sb).map(|b| self.rewrite_block0_op(b));
        let wrote = wrote.and_then(|r| r);
        if wrote.is_err() {
            self.key_slot = None;
        }
        wrote
    }

    /// KEYBOOT (B688): REPLACE a keyed volume's slot (a password change: [`KeySlot::rewrap_password`](crate::keyslot::KeySlot::rewrap_password))
    /// — [`set_key_slot`](Self::set_key_slot) without the `AlreadyKeyed` refusal: block 0 rewritten with sector 0
    /// byte-identical, then flushed; a failed write leaves the previous slot in RAM (under S, [`Doubt`], the disk holds the
    /// old or the new slot). Not a commit (UNAFSCONTRACT3, SR10250).
    pub fn replace_key_slot(&mut self, slot: crate::keyslot::KeySlot) -> Result<(), FileSystemError> {
        self.write_gate()?; // VERSIONSCOMPAT (SR154); a closed volume takes no key change either (SR10338)
        let sb = self.superblock.clone();
        let prev = self.key_slot.replace(slot);
        let wrote = self.block0(&sb).map(|b| self.rewrite_block0_op(b));
        let wrote = wrote.and_then(|r| r);
        if wrote.is_err() {
            self.key_slot = prev;
        }
        wrote
    }

    /// UNAFSCONTRACT4 (SR10258): a block-0 rewrite that is not a commit (the key slots, grow) as a `Result`: `New` = Ok,
    /// `Old(e)` = `Err(e)` (block 0 holds the old bytes), `AtRisk` = `Err(VolumeAtRisk)` with the instance Unknown.
    fn rewrite_block0_op(&mut self, new: Vec<u8>) -> Result<(), FileSystemError> {
        let was = b0_bind(&self.b0);
        match self.rewrite_block0(new) {
            Block0::New => Ok(()),
            Block0::Old(e) => Err(e),
            Block0::AtRisk(alt, why) => {
                self.block0_at_risk(alt, was, why);
                Err(FileSystemError::VolumeAtRisk)
            }
        }
    }

    /// One commit; a failure re-derives RAM from the committed disk state
    /// (the root never flipped), so a half-relocated map never leaks into
    /// the next attempt.
    ///
    /// UNAFSCONTRACT2 (SR10246): `Ok` also when the slot write (or its flush) answered an error and the unwind's
    /// read-back settled the commit Landed — the fate is the answer.
    fn commit_inner(&mut self) -> Result<(), FileSystemError> {
        let r = self.commit_body();
        if r.is_err() && self.txn_unwind() {
            return Ok(());
        }
        r
    }

    /// UNAFSWRITE (B825): the commit is three phases — [`commit_stage`](Self::commit_stage) (steps 0-3),
    /// the pre-flip barrier, [`commit_flip`](Self::commit_flip) (steps 5-6). Here they run back to back
    /// with every block written straight to the device: the I/O order of the one-piece commit.
    fn commit_body(&mut self) -> Result<(), FileSystemError> {
        let (new_root, slot) = self.commit_stage(None)?;

        // 4. Barrier: every fresh block must be on the medium before the
        //    root flip makes them reachable.
        //
        //    LOAD-BEARING CONTRACT (lens B, 2026-07-16; UNAFSCONTRACT3, SR10250): this flush is clause F of the device
        //    contract ([`Doubt`]): Ok only when every earlier write is settled on the medium. The kernel's SD, card and
        //    USB paths answer it with a no-op Ok and rely on every write being synchronous to the medium; FOR-S3's
        //    device table names where that does not hold today (CMD24 timeouts, the Orin's missing CMD13, USB's
        //    missing SYNCHRONIZE CACHE). A device that breaks F breaks commit ordering (fresh blocks before the flip).
        self.device.flush()?;

        self.commit_flip(new_root, slot)
    }

    /// Steps 0-3 of a commit: relocate both maps' dirty nodes to fresh blocks and serialize them. With
    /// `capture == None` each block goes to the device; with `Some(v)` its bytes are pushed onto `v` instead
    /// (UNAFSWRITE: [`stage`](Self::stage)) — the device is not written. Every block either way was allocated
    /// in the refcount map's current view and is free in the committed (frozen) one: unreachable until the
    /// flip. Returns the root record the flip writes and the slot it goes to.
    fn commit_stage(
        &mut self,
        mut capture: Option<&mut Vec<(u64, Vec<u8>)>>,
    ) -> Result<(RootRecord, RootSlot), FileSystemError> {
        // 0. A leaf the transaction could not read means the in-RAM counts
        //    are incomplete: refuse before writing anything.
        self.refmap.take_fault()?;
        self.settle_flush()?; // UNWINDPOISON (SR10338): the old tree's blocks are not reused before

        // 0b. UNAFSWRITE2 (B844): the op's held write_fresh blocks join the commit — written now (a whole commit,
        //     before its barrier) or copied into the capture (a stage). Kept until the commit LANDS, so a stage whose
        //     write phase failed, or a Restage, re-writes them through the whole commit.
        for (b, bytes) in &self.fresh_held {
            match capture.as_deref_mut() {
                None => {
                    self.device.write_block(*b, bytes)?;
                    self.written.note(*b, bytes); // UNAFSCONTRACT2 (SR10246)
                }
                Some(v) => {
                    let mut copy = Vec::new();
                    copy.try_reserve_exact(bytes.len())
                        .and_then(|_| v.try_reserve(1))
                        .map_err(|_| StorageError::AllocRefused(bytes.len() as u64))?;
                    copy.extend_from_slice(bytes);
                    v.push((*b, copy));
                }
            }
        }

        // 1. Inode map: size it, then relocate its dirty leaves (and the index
        //    paths above them) to fresh blocks, releasing the old ones. Its
        //    allocations dirty refmap leaves, so it goes first.
        let next_inode = self.imap.len() as u64;
        let imap_leaves = next_inode.div_ceil(IMAP_ENTRIES_PER_LEAF).max(1);
        if imap_leaves > self.imap_max_leaves() {
            return Err(FileSystemError::NoSpace);
        }
        let old_leaves = self.imap_tree.leaf_count();
        if imap_leaves > old_leaves {
            self.imap_tree.resize(imap_leaves)?;
            for l in old_leaves..imap_leaves {
                self.imap_tree.dirty.insert(l);
            }
        }
        let dirty: Vec<u64> = self.imap_tree.dirty.iter().copied().collect();
        for l in dirty {
            if l >= imap_leaves {
                continue;
            }
            let lo = (l * IMAP_ENTRIES_PER_LEAF) as usize;
            let hi = core::cmp::min(self.imap.len(), lo + IMAP_ENTRIES_PER_LEAF as usize);
            let used = self.imap[lo.min(hi)..hi].iter().filter(|&&e| e != 0).count() as u32;
            self.imap_tree.leaves[l as usize].used = used;
        }
        for (level, idx) in self.imap_tree.pending() {
            let nb = if self.imap_tree.wants_block(level, idx) {
                self.alloc_block()?
            } else {
                0
            };
            let old = self.imap_tree.relocate(level, idx, nb);
            if old != 0 {
                self.free_block(old);
            }
        }

        // 2. Refcount map: relocate its own dirty leaves and paths until the
        //    allocations that does stop dirtying unmoved leaves. After this,
        //    nothing allocates: the counts are final.
        self.refmap.relocate_own(&mut self.device)?;

        // 3. Serialize: inode-map leaves, its index nodes, then the refcount
        //    map's leaves and nodes (order among fresh blocks is immaterial —
        //    none is reachable until the flip).
        {
            let device = &mut self.device;
            let txn_blocks = &mut self.txn_blocks;
            let stats = &mut self.stats;
            let written = &mut self.written;
            let mut write = |b: u64, buf: &[u8]| -> Result<(), FileSystemError> {
                match capture.as_deref_mut() {
                    None => {
                        device.write_block(b, buf)?;
                        written.note(b, buf); // UNAFSCONTRACT2 (SR10246)
                    }
                    Some(v) => {
                        let mut bytes = Vec::new();
                        bytes
                            .try_reserve_exact(buf.len())
                            .and_then(|_| v.try_reserve(1))
                            .map_err(|_| StorageError::AllocRefused(buf.len() as u64))?;
                        bytes.extend_from_slice(buf);
                        v.push((b, bytes));
                    }
                }
                *txn_blocks += 1;
                stats.blocks_written += 1;
                Ok(())
            };
            let mut leaf = alloc::vec![0u8; BLOCK_SIZE as usize];
            for (l, b) in self.imap_tree.moved_leaves() {
                leaf.fill(0);
                let base = (l * IMAP_ENTRIES_PER_LEAF) as usize;
                for e in 0..IMAP_ENTRIES_PER_LEAF as usize {
                    if let Some(&entry) = self.imap.get(base + e) {
                        leaf[e * 8..e * 8 + 8].copy_from_slice(&entry.to_le_bytes());
                    }
                }
                write(b, &leaf)?;
                self.imap_tree.set_leaf_sum(l, block_sum(&leaf));
            }
            self.imap_tree.write_upper(&mut write)?;
            self.refmap.write_own(&mut write)?;
        }

        let free_blocks = self.refmap.free_blocks();

        let new_root = RootRecord {
            generation: self.root.generation + 1,
            imap_block: self.imap_tree.top(),
            imap_leaves,
            next_inode,
            refmap_block: self.refmap.top(),
            refmap_leaves: self.refmap.leaf_count(),
            free_blocks,
            flags: (self.root_flags & !crate::root::ROOT_ROCOMPAT_MASK) | self.rocompat,
            last: self.last,
        };
        Ok((new_root, self.active_slot.other()))
    }

    /// Steps 5-6 of a commit, after the barrier: the flip and the bookkeeping that makes the new tree the
    /// committed one. Clears a staged commit's in-flight mark (UNAFSWRITE): whatever was staged has landed.
    fn commit_flip(&mut self, new_root: RootRecord, slot: RootSlot) -> Result<(), FileSystemError> {
        // UNAFSCONTRACT (SR10245): from here the medium may hold either root — armed until the flush returns Ok; an error
        // leaves it armed for `txn_unwind` (every error path out of here reaches it), which settles it.
        self.armed = Some(Armed { old: self.root, new: new_root, write_failed: false });
        // UNAFSCONTRACT2 (SR10246): counted BEFORE the write is called, whatever it answers.
        self.stats.slot_writes_issued += 1;
        self.flush_owed = true; // UNWINDPOISON (SR10338): from here, also when the write fails: the disk may have taken it
        // 5. The atomic point: ONE 512 B write to the INACTIVE slot.
        if let Err(e) = crate::root::write_slot(&mut self.device, slot, &new_root) {
            // UNAFSCONTRACT4 (SR10258): the write itself failed — on a read-modify-write device it may have left other
            // bytes over BOTH slots; the settle reads the block back and puts the old record back (R0).
            if let Some(a) = self.armed.as_mut() {
                a.write_failed = true;
            }
            return Err(e.into());
        }
        // Same contract as the pre-flip barrier above (clause F). UNAFSCONTRACT2 (SR10246): a slot write whose flush
        // failed is never Landed here. UNWINDPOISON (SR10338): a device that can be busy waits here within its own bound.
        self.device.flush_landed()?;
        self.flush_owed = false;
        self.armed = None;
        self.call_landed = true;
        // UNAFSCONTRACT2 (SR10246): the transaction is on the medium. UNAFSCONTRACT4 (SR10258): its identity moves aside for
        // the rest of the call (R1: a later doubt of the same call carries it).
        let cap = self.written.cap;
        self.landed_written = core::mem::replace(&mut self.written, Written::with_cap(cap));

        // 6. The new tree is the committed tree.
        self.fresh_held.clear(); // UNAFSWRITE2 (B844): the held blocks are on the medium and now reachable
        self.fresh_nodes = 0; // UNAFSWRITE2 (B861)
        self.imap_undo.clear();
        self.root = new_root;
        self.before = None;
        self.active_slot = slot;
        self.imap_tree.finish_commit();
        self.refmap.freeze();

        self.stats.commits += 1;
        self.stats.last_commit_blocks = self.txn_blocks;
        self.txn_blocks = 0;
        self.stats.versions_dropped += core::mem::take(&mut self.txn_versions_dropped); // UNAFSCONTRACT5 (SR10261)
        self.permit_landed(); // UNAFSPERMIT (SR10262)
        self.in_flight = false;
        Ok(())
    }

    /// UNAFSWRITE (B825): STAGE a commit — steps 0-3 run in RAM exactly as [`commit`](Self::commit) runs them,
    /// but the blocks are captured, not written. The caller writes them ([`StagedCommit::write_staged`]) and then
    /// [`flip`](Self::flip)s. A pending v6 -> v7 migration commits whole here (`None`: nothing to write or flip).
    /// A failure unwinds to the committed root, as a failed commit does.
    pub fn stage(&mut self) -> Result<Option<StagedCommit>, FileSystemError> {
        self.stage_answer().map_err(|e| e.cause)
    }

    /// UNAFSCONTRACT2 (SR10246): [`stage`](Self::stage) with the fate of the one commit it can run (a pending v6 -> v7
    /// migration commits whole: `Ok(None)` = it landed) carried in the answer, as [`commit_answer`](Self::commit_answer).
    /// A stage itself writes no root slot: its other failures are `NotLanded`.
    pub fn stage_answer(&mut self) -> Result<Option<StagedCommit>, CommitError> {
        if self.standing != Standing::Settled {
            self.gate_hits += 1;
            return Err(CommitError { cause: FileSystemError::MustRemount, fate: CommitFate::Refused });
        }
        self.call_landed = false;
        self.landed_written.clear(); // UNAFSCONTRACT4 (SR10258): R1 is per call
        let r = self.stage_inner();
        match r {
            Ok(s) => Ok(s),
            Err(e) => match self.answer::<()>(Err(e)) {
                Ok(()) => Ok(None), // the migration's commit landed
                Err(ce) => Err(ce),
            },
        }
    }

    fn stage_inner(&mut self) -> Result<Option<StagedCommit>, FileSystemError> {
        if let Err(e) = self.standing_gate() {
            self.txn_unwind();
            return Err(e);
        }
        if self.migrate_pending {
            self.commit_answer().map_err(|e| e.cause)?;
            return Ok(None);
        }
        let mut blocks = Vec::new();
        let fresh = self.fresh_held.len();
        let nodes = (self.fresh_nodes as usize).min(fresh); // UNAFSWRITE2 (B861)
        let (root, slot) = match self.commit_stage(Some(&mut blocks)) {
            Ok(r) => r,
            Err(e) => {
                self.txn_unwind();
                return Err(e);
            }
        };
        self.in_flight = true;
        Ok(Some(StagedCommit {
            blocks,
            root,
            slot,
            base_gen: self.root.generation,
            epoch: self.refmap.epoch(),
            next_inode: self.imap.len() as u64,
            instance: self.instance,
            unwinds: self.unwinds,
            fresh,
            nodes,
            digests: core::cell::OnceCell::new(),
        }))
    }

    /// UNAFSWRITE (B825): FLIP a staged commit whose blocks are on the medium. `Lost` when another instance or a
    /// reload holds the RAM; `Landed` without a write when a commit since carried it; `Restage` (nothing written)
    /// when the RAM moved after the stage; else ONE root-sector write and the bookkeeping of a landed commit.
    /// A failed flip unwinds to the committed root.
    pub fn flip(&mut self, s: &StagedCommit) -> Result<FlipOutcome, FileSystemError> {
        self.flip_answer(s).map_err(|e| e.cause)
    }

    /// UNAFSCONTRACT2 (SR10246): [`flip`](Self::flip) with its fate carried in the answer, as
    /// [`commit_answer`](Self::commit_answer): `Ok(Landed)` = its root (or a commit's since) is on the medium;
    /// `Ok(Restage)` / `Ok(Lost)` wrote nothing; `Err` NotLanded / Unknown / Refused.
    /// UNAFSCONTRACT3 (SR10250): it answers only for what `s` carried — after `RunAgain` or [`OpAgain::drop`], only a
    /// version drop (the op has not run, or for a chunked `write_data` only its earlier chunks landed: [`OpAgain`]); after
    /// a HELDCAP chunk, that chunk (a prefix of the write).
    pub fn flip_answer(&mut self, s: &StagedCommit) -> Result<FlipOutcome, CommitError> {
        if self.standing != Standing::Settled {
            self.gate_hits += 1;
            return Err(CommitError { cause: FileSystemError::MustRemount, fate: CommitFate::Refused });
        }
        self.call_landed = false;
        self.landed_written.clear(); // UNAFSCONTRACT4 (SR10258): R1 is per call
        let r = self.flip_inner(s);
        match r {
            Ok(o) => Ok(o),
            Err(e) => match self.answer::<()>(Err(e)) {
                Ok(()) => Ok(FlipOutcome::Landed),
                Err(ce) => Err(ce),
            },
        }
    }

    fn flip_inner(&mut self, s: &StagedCommit) -> Result<FlipOutcome, FileSystemError> {
        self.standing_gate()?; // UNAFSCONTRACT (SR10245): a read-only instance writes no root slot
        if s.instance != self.instance || s.unwinds != self.unwinds {
            return Ok(FlipOutcome::Lost);
        }
        if !self.in_flight {
            return Ok(if self.root.generation > s.base_gen { FlipOutcome::Landed } else { FlipOutcome::Lost });
        }
        if self.refmap.epoch() != s.epoch
            || self.imap.len() as u64 != s.next_inode
            || self.root.generation != s.base_gen
            || self.active_slot.other() != s.slot
        {
            return Ok(FlipOutcome::Restage);
        }
        // UNAFSCONTRACT2 (SR10246): the staged blocks were written through another device — their digests join the
        // transaction's identity, AFTER every earlier record (the last entry per block is what is on the medium).
        // UNAFSCONTRACT3 (SR10250): the digests `write_staged` computed from the same bytes, else computed here.
        match s.digests.get().filter(|d| d.len() == s.blocks.len()) {
            Some(d) => {
                for ((b, _), h) in s.blocks.iter().zip(d) {
                    self.written.note_digest(*b, *h);
                }
            }
            None => {
                for (b, bytes) in &s.blocks {
                    self.written.note(*b, bytes);
                }
            }
        }
        match self.commit_flip(s.root, s.slot) {
            Ok(()) => Ok(FlipOutcome::Landed),
            Err(e) => {
                if self.txn_unwind() {
                    return Ok(FlipOutcome::Landed); // settled Landed by the read-back
                }
                Err(e)
            }
        }
    }

    /// UNAFSWRITE (B825): changes are staged in RAM that no commit has landed yet.
    /// UNAFSCONTRACT2 (SR10246): on a non-Settled instance after its read view is installed: `false` (nothing staged can
    /// land: every change is refused).
    pub fn has_staged(&self) -> bool {
        if self.standing != Standing::Settled && self.read_view {
            return false;
        }
        self.refmap.staged() || !self.imap_tree.dirty.is_empty() || self.imap.len() as u64 != self.root.next_inode
    }

    /// UNAFSWRITE (B825): this mount still holds `s`'s changes unlanded — a [`commit`](Self::commit) lands them.
    pub fn holds_staged(&self, s: &StagedCommit) -> bool {
        self.in_flight && s.instance == self.instance && s.unwinds == self.unwinds
    }

    /// UNAFSWRITE2 (rmbp-ledger B844): while on, the op's write_fresh blocks (inode, extents, data) are HELD in RAM —
    /// read back from there — and land with the commit: a whole [`commit`](Self::commit) writes them before its
    /// barrier, a [`stage`](Self::stage) carries them in its [`StagedCommit`] (written by `write_staged`, with the
    /// caller's lock released). Off on a fresh mount. Turning it off keeps what is held for the next commit.
    pub fn hold_fresh(&mut self, on: bool) {
        self.fresh_hold = on;
    }

    /// UNAFSWRITE2 (B844): blocks held by [`hold_fresh`](Self::hold_fresh) and not yet landed.
    pub fn fresh_held(&self) -> usize {
        self.fresh_held.len()
    }

    /// UNAFSWRITE3 (rmbp-ledger B872): the split op just run returned BEFORE it was done — `Some` = land what is staged
    /// (stage, write, flip), then [`resume_again`](Self::resume_again) and run the op again. Only a split op (hold on,
    /// autocommit off, nothing staged before it) ever sets it: a version drop on a full volume (DROPSPLIT) or one chunk
    /// of a write past [`CHUNK_BLOCKS`] (HELDCAP); the op itself returned `Ok`. Taking it clears the cursor.
    pub fn take_again(&mut self) -> Option<OpAgain> {
        self.chunk = None;
        self.again.take()
    }

    /// UNAFSWRITE3 (B872): hand [`take_again`](Self::take_again)'s answer back right before the rerun, once its commit
    /// LANDED (or, after a lost stage, the last landed answer): the op's first `write_data` resumes the cursor when it
    /// is the same write and the file's size says exactly its landed part is there; any other write starts fresh.
    pub fn resume_again(&mut self, a: OpAgain) {
        self.chunk = a.chunk;
    }

    /// UNAFSWRITE2 (B844): `refmap.decref`, and a block whose count reaches 0 loses its held copy — it may be
    /// re-allocated inside this transaction (to the btree store, written straight to the device), and a stale held
    /// copy must never land over it.
    fn free_block(&mut self, b: u64) {
        release_held(&mut self.device, &mut self.refmap, &mut self.fresh_held, b); // UNAFSWRITE2 (B861): the shared drop
    }

    /// Historical name for "make everything durable" — under CoW that is a
    /// commit. Kept for API compatibility (host tools call it).
    pub fn sync_metadata(&mut self) -> Result<(), FileSystemError> {
        self.commit()
    }

    fn alloc_block(&mut self) -> Result<u64, FileSystemError> {
        self.refmap.allocate(&mut self.device).ok_or(FileSystemError::NoSpace)
    }

    /// DISKRESERVE (SR152): a file DATA block — refused at the metadata
    /// reserve; every other allocation (`alloc_block`) may spend it.
    fn alloc_data_block(&mut self) -> Result<u64, FileSystemError> {
        let reserve = self.reserve_blocks();
        self.refmap.allocate_data(&mut self.device, reserve).ok_or(FileSystemError::NoSpace)
    }

    /// DISKRESERVE (SR152): run one public mutation; when it fails AFTER it
    /// changed a count or took an inode id (the refcount map's epoch moved
    /// and changes are still staged — an inner unwind already reloaded
    /// otherwise — or the inode map grew), unwind to the
    /// committed root as `create_files_batch` does. A refusal that staged
    /// nothing (a missing name, a taken name) unwinds nothing, so an
    /// auto-commit-off caller keeps its staged work on a plain refusal.
    ///
    /// UNAFSCONTRACT4 (SR10258): a refcount-map READ fault belongs to the call that met it. At entry, a fault recorded with
    /// nothing staged (a read outside any transaction) is dropped: no staged count can be incomplete. At exit, an `Err` with
    /// a fault recorded answers `Storage(Io)` instead of `NoSpace` (the volume is not known full), and when nothing was
    /// staged at entry the call's own transaction is unwound (the reload builds a map with no fault; the next call reads
    /// the leaf again). With a caller's transaction staged before the call nothing is unwound: its commit refuses at
    /// `take_fault` and answers NotLanded, which unwinds and clears the fault. A failed reload is Poisoned (`MustRemount`).
    fn txn_guard<T>(&mut self, op: impl FnOnce(&mut Self) -> Result<T, FileSystemError>) -> Result<T, FileSystemError> {
        if let Err(e) = self.write_gate() {
            // UNAFSPERMIT (SR10262, R2-6): a refused first call spends the permit too.
            if self.txn_depth == 0 {
                self.permit = None;
            }
            return Err(e); // VERSIONSCOMPAT (SR154): a read-only mount stages nothing
        }
        let staged0 = self.has_staged();
        if !staged0 && self.refmap.faulted() {
            let _ = self.refmap.take_fault();
        }
        let (epoch, ids) = (self.refmap.epoch(), self.imap.len());
        // UNAFSPERMIT (SR10262, R2-6): a permit belongs to the FIRST top-level call: cleared when that call returns,
        // whatever it did.
        let top = self.txn_depth == 0;
        self.txn_depth = self.txn_depth.saturating_add(1);
        let r = op(self);
        self.txn_depth = self.txn_depth.saturating_sub(1);
        if top {
            self.permit = None;
        }
        let faulted = self.refmap.faulted();
        let r = match r {
            Err(FileSystemError::NoSpace) if faulted => Err(FileSystemError::Storage(StorageError::Io("refcount map leaf unreadable".into()))),
            r => r,
        };
        let grew = self.imap.len() != ids;
        if r.is_err() {
            if faulted && !staged0 && self.standing == Standing::Settled {
                self.txn_unwind();
            } else if (self.refmap.epoch() != epoch || grew) && (self.refmap.staged() || grew) {
                self.txn_unwind();
            }
        }
        r
    }

    /// Write a freshly allocated block, counting it for the bench.
    fn write_fresh(&mut self, block: u64, buf: &[u8]) -> Result<(), FileSystemError> {
        if self.fresh_hold {
            // UNAFSWRITE2 (B844): held in RAM (newest copy per block) until the commit or the stage takes it — through
            // the ONE hold the node store shares (B861), which spills to the device past FRESH_HOLD_MAX.
            if matches!(hold_block(&mut self.device, &mut self.fresh_held, &mut self.written, block, buf)?, Held::Spilled) {
                self.stats.held_direct += 1;
            }
        } else {
            self.device.write_block(block, buf)?;
            self.written.note(block, buf); // UNAFSCONTRACT2 (SR10246)
        }
        self.txn_blocks += 1;
        self.stats.blocks_written += 1;
        Ok(())
    }

    /// UNAFSWRITE2 second half (rmbp-ledger B861): the btree node store over this mount. While the hold is on its node
    /// writes join the held set ([`hold_block`]) and travel in the stage like the op's write_fresh blocks; its reads look
    /// there first ([`read_held`]); its releases drop a held copy ([`release_held`]). Hold off: the device, as before.
    fn node_store(&mut self) -> DeviceStore<'_, D> {
        DeviceStore::held(
            &mut self.device,
            &mut self.refmap,
            HeldSet { blocks: &mut self.fresh_held, hold: self.fresh_hold, nodes: &mut self.fresh_nodes, direct: &mut self.stats.held_direct, written: &mut self.written },
        )
    }

    // =====================================================================
    // Inode primitives (logical ids through the inode map)
    // =====================================================================

    /// The CURRENT physical block an inode lives at (moves on every CoW
    /// write). `None` for unallocated ids. Exposed for consistency witnesses
    /// and corruption fixtures — never store it across a mutation.
    ///
    /// UNAFSCONTRACT2 (SR10246): `None` on a non-Settled instance until its read view is installed (the RAM inode map
    /// may then be the transaction in doubt).
    pub fn inode_block(&self, id: u64) -> Option<u64> {
        if self.standing != Standing::Settled && !self.read_view {
            return None;
        }
        match self.imap.get(id as usize).copied().unwrap_or(0) {
            0 => None,
            pb => Some(pb),
        }
    }

    /// Read an Inode by LOGICAL id.
    pub fn read_inode(&mut self, id: u64) -> Result<Inode, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let bc = self.superblock.block_count;
        let i = Self::read_inode_via(&mut self.device, &self.fresh_held, bc, &self.imap, id)?;
        Ok(self.of_later_build(i))
    }

    /// ROWDOUBT (SR10913): a volume with a ROCOMPAT bit this build does not know is read only here, and bytes after the parts it
    /// knows are a later build's, not damage.
    fn of_later_build(&self, mut inode: Inode) -> Inode {
        inode.unread &= !self.read_only();
        inode.stray &= !self.read_only();
        inode.torn &= !self.read_only();
        inode
    }

    /// FSCKFREE (SR10912): a repair lays the block of an inode with stray bytes down fresh. The caller has seen that nothing of
    /// it is missing: every block in use has its owner.
    pub(crate) fn rewrite_stray(&mut self, id: u64) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(id)?;
        (inode.unread, inode.stray, inode.torn) = (false, false, false);
        self.write_inode(&inode)
    }

    /// An inode and the blocks that hold its own metadata (fsck's walk).
    pub(crate) fn read_inode_index(&mut self, id: u64) -> Result<(Inode, ExtentList), FileSystemError> {
        self.read_gate()?;
        let bc = self.superblock.block_count;
        let (i, index) = Self::read_inode_full_via(&mut self.device, &self.fresh_held, bc, &self.imap, id)?;
        Ok((self.of_later_build(i), index))
    }

    /// FSCKFREE (SR10912): a retained inode map: its slots, and its own blocks.
    pub(crate) fn snapshot_map(&mut self, top: u64, leaves: u64) -> Result<(Vec<u64>, Vec<u64>), FileSystemError> {
        let (imap, tree) = Self::load_imap_via(&mut self.device, self.superblock.block_count, top, leaves, None, None)?;
        Ok((imap, tree.blocks().collect()))
    }

    /// [`read_inode_index`](Self::read_inode_index) through a retained inode map.
    pub(crate) fn read_inode_index_in(&mut self, imap: &[u64], id: u64) -> Result<(Inode, ExtentList), FileSystemError> {
        let bc = self.superblock.block_count;
        let (i, index) = Self::read_inode_full_via(&mut self.device, &self.fresh_held, bc, imap, id)?;
        Ok((self.of_later_build(i), index))
    }

    /// The bytes that `pieces` hold, from 0 to `len` (fsck's walk: a folder's entries, a row stored apart).
    pub(crate) fn bytes_of(&mut self, pieces: &ExtentList, len: u64) -> Result<Vec<u8>, FileSystemError> {
        Self::read_from_extents_via(&mut self.device, &self.fresh_held, self.superblock.block_count, pieces, 0, len, len)
    }

    /// The nodes of the two index trees a catalog inode names.
    pub(crate) fn catalog_blocks_of(&mut self, catalog: &Inode) -> Result<Vec<u64>, FileSystemError> {
        Self::catalog_tree_blocks_via(&mut self.device, &self.fresh_held, self.superblock.block_count, catalog)
    }

    /// FSCKFREE (SR10912): the inode a name is about to lose. One whose record does not parse is given as an empty one, not read
    /// whole: the name goes, and nothing is released on its word.
    fn read_doomed(&mut self, id: u64) -> Result<Inode, FileSystemError> {
        match self.read_inode(id) {
            Err(e) if crate::fsck::of_the_record(&e) => {
                let mut husk = Inode::new(id, FileKind::File);
                husk.unread = true;
                Ok(husk)
            }
            r => r,
        }
    }

    /// Read an Inode by LOGICAL id, resolving the id through an EXPLICIT inode
    /// map rather than `self.imap`. The single physical read primitive shared by
    /// the live mount (`imap == self.imap`) and a retained-root
    /// [`SnapshotView`] (`imap` == the snapshot's frozen map) — one code path,
    /// no parallel read logic. `device`/`imap` are borrowed as disjoint fields
    /// so a `&mut self` caller can pass `&mut self.device` and `&self.imap`.
    ///
    /// A SPILLED inode is reconstructed here: its overflow extents are read from
    /// the indirect blocks and appended to `chunks`, so the returned inode
    /// carries its COMPLETE extent list and every consumer above this layer is
    /// oblivious to the split.
    fn read_inode_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        id: u64,
    ) -> Result<Inode, FileSystemError> {
        let (inode, _index) = Self::read_inode_full_via(device, held, block_count, imap, id)?;
        Ok(inode)
    }

    /// Like [`read_inode_via`](Self::read_inode_via) but also returns the
    /// inode's INDIRECT INDEX extents (empty for an inline inode). Reachability
    /// (fsck) and snapshot enumeration need the index blocks — they are
    /// in-use metadata a naive extent walk would miss and report as leaked.
    fn read_inode_full_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        id: u64,
    ) -> Result<(Inode, ExtentList), FileSystemError> {
        let pb = imap.get(id as usize).copied().unwrap_or(0);
        if pb == 0 {
            return Err(FileSystemError::NotFound);
        }
        let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
        read_held(device, held, pb, &mut block)?; // UNAFSWRITE2 (B844)
        let (inode, index) = Self::reconstruct_inode(device, held, block_count, &block)?;
        if inode.id != id {
            return Err(FileSystemError::CorruptVolume("inode id mismatch"));
        }
        Ok((inode, index))
    }

    /// Turn a raw 4096 B inode block into (full inode, indirect index extents).
    /// For an inline inode the index is empty and `chunks` is complete as
    /// decoded. For a spilled inode the overflow extent list is read back from
    /// the indirect blocks (bounded against the volume span, BEFS-HARDEN) and
    /// appended to `chunks`; the index extents are returned for refcount
    /// accounting. Takes only the device + span, so both the live mount and the
    /// snapshot walk (which has no inode map, only a physical block) can call it.
    fn reconstruct_inode(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        block: &[u8],
    ) -> Result<(Inode, ExtentList), FileSystemError> {
        let (mut inode, trailer) = Inode::decode_block(block)?;
        let mut index = match trailer {
            None => ExtentList::new(),
            Some(t) => {
                if t.magic != crate::inode::INODE_SPILL_MAGIC {
                    return Err(FileSystemError::CorruptVolume("indirect trailer magic"));
                }
                let overflow_bytes = Self::read_from_extents_via(
                    device,
                    held,
                    block_count,
                    &t.index,
                    0,
                    t.overflow_len,
                    t.overflow_len,
                )?;
                let overflow: ExtentList = crate::codec::deserialize(&overflow_bytes)?;
                inode.chunks.extend(overflow);
                if inode.chunks.len() as u64 != t.total_extents {
                    return Err(FileSystemError::CorruptVolume("indirect extent count"));
                }
                Self::no_hole(&t.index, t.overflow_len)?;
                t.index
            }
        };
        // FILEVERSIONS (B714): an extent-backed `una:versions` payload is read back here (bounded like the
        // spill overflow), and its storage joins the returned index — it is inode metadata a snapshot pins.
        if let Some(store) = &inode.versions_store {
            inode.versions =
                Self::read_from_extents_via(device, held, block_count, &store.index, 0, store.len, store.len)?;
            if inode.versions.len() as u64 != store.len {
                return Err(FileSystemError::CorruptVolume("versions payload short"));
            }
            Self::no_hole(&store.index, store.len)?;
            index.extend(store.index.iter().cloned());
        }
        inode.unread |= !Inode::rising(&inode.chunks); // SR10912. (A row stored apart is carried over as it is by every write.)
        Ok((inode, index))
    }

    /// FSCKFREE (SR10912): an inode's own metadata has no holes. The reader fills one with zeros, and zeros decode as pieces.
    pub(crate) fn no_hole(index: &ExtentList, len: u64) -> Result<(), FileSystemError> {
        let mut at = 0u64;
        for e in index {
            if e.logical_offset != at {
                break;
            }
            at = at.saturating_add(e.length);
        }
        if at < len { Err(FileSystemError::CorruptVolume("inode metadata has a hole")) } else { Ok(()) }
    }

    /// Read the INDIRECT INDEX extents of the inode at physical block `pb`
    /// (empty if inline). Used to release an inode's indirect blocks when its
    /// block is dropped (CoW rewrite or unlink), so the extent list's overflow
    /// storage is never leaked.
    ///
    /// FILEVERSIONS (B714): an extent-backed `una:versions` trailer's storage is part of the same set — it
    /// belongs to the inode BLOCK (every inode write re-encodes it), so it is released, counted and pinned
    /// exactly where the spill index is.
    pub(crate) fn inode_index_extents_at(&mut self, pb: u64) -> Result<ExtentList, FileSystemError> {
        let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
        read_held(&mut self.device, &self.fresh_held, pb, &mut block)?; // UNAFSWRITE2 (B844)
        let (inode, trailer) = Inode::decode_block(&block)?;
        let mut out = trailer.map(|t| t.index).unwrap_or_default();
        if let Some(store) = inode.versions_store {
            out.extend(store.index);
        }
        Ok(out)
    }

    /// FSCKFREE (SR10912): the decisions of [`Ways`](crate::fsck::Ways), in one commit. No block is released here. The volume's own
    /// inodes first: the rest writes through them.
    pub(crate) fn decide(&mut self, ways: &crate::fsck::Ways) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| {
            let own = |id: &&u64| **id < crate::superblock::FIRST_USER_INODE_ID;
            for id in ways.accept.iter().filter(own) {
                fs.accept_record(*id)?;
            }
            if !ways.forget_snapshots.is_empty() {
                let mut index = fs.snapshot_index()?;
                for g in &ways.forget_snapshots {
                    let at = index.iter().position(|e| e.generation == *g).ok_or(FileSystemError::SnapshotNotFound(*g))?;
                    index.remove(at);
                }
                let bytes = crate::codec::serialize(&index)?;
                fs.rewrite_data_inner(SNAP_INDEX_INODE_ID, &bytes)?;
            }
            for (dir, name) in &ways.forget {
                let e = fs.ls(*dir)?.into_iter().find(|e| e.name == *name).ok_or(FileSystemError::NotFound)?;
                // ENTRYNUMBER (SR10912): a name that is not the inode's, or one of two it has: the name goes and the inode stays.
                if !fs.entry_right(*dir, &e)? || fs.named_twice(e.inode_id)? {
                    fs.drop_entry(*dir, name, e.inode_id)?;
                    continue;
                }
                if e.kind == FileKind::Directory {
                    return Err(FileSystemError::IsADirectory);
                }
                fs.forget_name(*dir, name)?;
                fs.forget_record(e.inode_id, name)?;
            }
            for id in &ways.forget_inodes {
                if own(&id) {
                    return Err(FileSystemError::CorruptVolume("one of the volume's own inodes: it can be accepted (made anew), not forgotten"));
                }
                // Every name it has in a folder that can be read; one in a folder that cannot goes when that is made anew.
                let mut called = String::new();
                for dir in fs.folders() {
                    for e in fs.ls(dir).unwrap_or_default().into_iter().filter(|e| e.inode_id == *id) {
                        fs.forget_name(dir, &e.name)?;
                        called = e.name;
                    }
                }
                fs.forget_record(*id, &called)?;
            }
            for id in ways.accept.iter().filter(|id| !own(id)) {
                fs.accept_record(*id)?;
            }
            fs.commit()
        })
    }

    /// The folders whose record can be read.
    fn folders(&mut self) -> Vec<u64> {
        (1..self.imap.len() as u64).filter(|id| self.imap[*id as usize] != 0 && self.read_inode(*id).is_ok_and(|i| i.kind == FileKind::Directory)).collect()
    }

    /// ENTRYNUMBER (SR10912): do two entries of the folders that can be read name `id`?
    fn named_twice(&mut self, id: u64) -> Result<bool, FileSystemError> {
        let mut n = 0;
        for dir in self.folders() {
            n += self.ls(dir).unwrap_or_default().iter().filter(|e| e.inode_id == id).count();
        }
        Ok(n > 1)
    }

    /// One entry goes, by name and number; the inode is not touched.
    fn drop_entry(&mut self, dir: u64, name: &str, id: u64) -> Result<(), FileSystemError> {
        let mut entries = self.ls(dir)?;
        entries.retain(|e| e.name != *name || e.inode_id != id);
        let bytes = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(dir, &bytes)
    }

    fn forget_name(&mut self, dir: u64, name: &str) -> Result<(), FileSystemError> {
        let mut entries = self.ls(dir)?;
        entries.retain(|e| e.name != *name);
        let bytes = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(dir, &bytes)
    }

    fn forget_record(&mut self, id: u64, name: &str) -> Result<(), FileSystemError> {
        if id < crate::superblock::FIRST_USER_INODE_ID {
            return Err(WRONG_ENTRY); // never one of the volume's own
        }
        if self.imap.get(id as usize).is_none_or(|pb| *pb == 0) {
            return Ok(());
        }
        let gone = self.read_doomed(id)?;
        let facts = self.unlink_facts(&gone, id, name)?;
        self.index_apply(&facts, &[])?;
        self.imap_clear(id);
        self.ledger_forget(id)
    }

    /// Does the content of one of the volume's own inodes, or of a folder, read whole?
    pub(crate) fn list_whole(&mut self, inode: &Inode) -> Result<bool, FileSystemError> {
        if inode.id == self.superblock.catalog_inode {
            return if self.superblock.indexed() { self.catalog_blocks_of(inode).map(|_| true) } else { Ok(true) };
        }
        if inode.size == 0 {
            return Ok(true);
        }
        let bytes = self.bytes_of(&inode.chunks, inode.size)?;
        Ok(match inode.id {
            SNAP_INDEX_INODE_ID => crate::codec::whole_list::<SnapshotEntry>(&bytes)?.is_some(),
            RECLAIM_INODE_ID => crate::codec::whole_list::<ReclaimEntry>(&bytes)?.is_some(),
            _ => crate::codec::whole_list::<DirEntry>(&bytes)?.is_some(),
        })
    }

    /// One accepted inode: laid down fresh if it was not read whole, without what no writer makes; a folder or one of the volume's
    /// own whose contents do not read whole is made anew. The old block and all it names stay counted.
    fn accept_record(&mut self, id: u64) -> Result<(), FileSystemError> {
        use crate::fsck::of_the_record;
        if self.imap.get(id as usize).is_none_or(|pb| *pb == 0) {
            return Err(FileSystemError::NotFound);
        }
        let mut inode = match self.read_inode(id) {
            Err(e) if of_the_record(&e) => return self.make_anew(id, None),
            r => r?,
        };
        let exact = !inode.unbroken() || inode.reach() == Some(inode.size);
        let bc = self.superblock.block_count;
        let inside = |e: &Extent| e.physical_block > ROOT_BLOCK && e.physical_block.checked_add(e.length.div_ceil(BLOCK_SIZE)).is_some_and(|end| end <= bc);
        let (mut at, unbroken, size) = (0u64, inode.unbroken(), inode.size);
        inode.chunks.retain(|e| {
            let good = e.length != 0 && inside(e) && if unbroken { e.logical_offset == at && at < size } else { e.logical_offset >= at };
            if good {
                at = e.logical_offset.saturating_add(e.length);
            }
            good
        });
        let (rows, mut access) = (inode.large_attributes.len(), false);
        inode.large_attributes.retain(|k, e| {
            let good = !e.is_empty() && Inode::rising(e) && e.iter().all(inside) && Self::no_hole(e, e.iter().fold(0u64, |n, e| n.saturating_add(e.length))).is_ok();
            access |= !good && is_access_row(k);
            good
        });
        // No parent and no time = the meta trailer was not behind the record, so the rows were not read to their end.
        let cut = access || (inode.unread && (inode.parent, inode.ctime) == (0, 0));
        let system = (CATALOG_INODE_ID..=RECLAIM_INODE_ID).contains(&id);
        if cut && !system && !inode.attributes.contains_key("owner") {
            inode.attributes.insert("owner".into(), AttributeValue::String("kernel".into()));
        }
        if unbroken {
            let whole = at == size && match self.list_whole(&inode) {
                Err(e) if of_the_record(&e) => false,
                r => r?,
            };
            if !whole {
                return self.make_anew(id, Some(inode));
            }
        }
        let dropped = rows != inode.large_attributes.len();
        if !inode.unread && exact && !dropped {
            return Ok(());
        }
        self.lay_down(&mut inode)?;
        if dropped && !system {
            self.index_scrub_ids(&BTreeSet::from([id]))?;
            self.index_again(&inode)?;
        }
        Ok(())
    }

    /// `inode` in a new block; the old one and all it names stay counted.
    fn lay_down(&mut self, inode: &mut Inode) -> Result<(), FileSystemError> {
        (inode.unread, inode.stray, inode.torn) = (false, false, false);
        let block = self.encode_inode_block(inode)?;
        let nb = self.alloc_block()?;
        self.write_fresh(nb, &block)?;
        let idx = inode.id as usize;
        self.imap_undo.entry(inode.id).or_insert(self.imap[idx]);
        self.imap[idx] = nb;
        self.imap_touch(inode.id);
        Ok(())
    }

    /// The index entries one inode calls for.
    fn index_again(&mut self, inode: &Inode) -> Result<(), FileSystemError> {
        let mut facts = self.facts_of(inode)?;
        if let Some(n) = inode.name.clone() {
            facts.extend(self.name_facts(inode.id, &n));
        }
        self.index_apply(&[], &facts)
    }

    /// FSCKFREE (SR10912): a folder, or one of the volume's own inodes, made anew. `was` = its record, if that could be read. A folder
    /// holds what its list still gives; the repair that follows puts back every inode that names it as its parent. One whose
    /// record is gone belongs to the kernel until someone sets its owner. The snapshot list keeps its entries if only their count
    /// was wrong, the queue is empty, the index is built again from the inodes.
    fn make_anew(&mut self, id: u64, was: Option<Inode>) -> Result<(), FileSystemError> {
        let system = (CATALOG_INODE_ID..=RECLAIM_INODE_ID).contains(&id);
        let known = was.is_some();
        let mut inode = match was {
            Some(i) => i,
            None => {
                let mut i = Inode::new(id, if system { FileKind::System } else { FileKind::Directory });
                if !system {
                    let mut child = id == ROOT_INODE_ID;
                    for dir in self.folders() {
                        if let Some(e) = self.ls(dir).unwrap_or_default().into_iter().find(|e| e.inode_id == id) {
                            if e.kind != FileKind::Directory {
                                return Err(FileSystemError::CorruptVolume("a file whose record cannot be read: it can only be forgotten"));
                            }
                            (i.parent, i.name, child) = (dir, Some(e.name), true);
                            break;
                        }
                    }
                    let mut others = 1..self.imap.len() as u64;
                    if !child && !others.any(|c| self.imap[c as usize] != 0 && self.read_inode(c).is_ok_and(|c| c.parent == id)) {
                        return Err(FileSystemError::CorruptVolume("nothing says that this was a folder: it can only be forgotten"));
                    }
                    if !child {
                        i.parent = ROOT_INODE_ID;
                    }
                    i.attributes.insert("owner".into(), AttributeValue::String("kernel".into()));
                }
                self.stamp_all(&mut i);
                i
            }
        };
        let old = if known { self.bytes_of(&inode.chunks, inode.size).unwrap_or_default() } else { Vec::new() };
        inode.chunks = ExtentList::new();
        inode.size = 0;
        if id == RECLAIM_INODE_ID && !known {
            inode.versions = Vec::new(); // the ledger is counted anew by the repair
        }
        self.lay_down(&mut inode)?;
        let bytes = match id {
            CATALOG_INODE_ID => return self.catalog_anew(),
            SNAP_INDEX_INODE_ID => {
                let l = crate::codec::uncounted_list::<SnapshotEntry>(&old).unwrap_or_default();
                crate::codec::serialize(&if l.iter().all(|e| e.imap_block > ROOT_BLOCK) { l } else { Vec::new() })?
            }
            RECLAIM_INODE_ID => crate::codec::serialize(&Vec::<ReclaimEntry>::new())?,
            _ => {
                let mut l = crate::codec::uncounted_list::<DirEntry>(&old).unwrap_or_default();
                l.retain(|e| !e.name.is_empty() && e.inode_id >= crate::superblock::FIRST_USER_INODE_ID && self.imap.get(e.inode_id as usize).is_some_and(|pb| *pb != 0));
                if !self.superblock.indexed() {
                    self.old_form_children(&mut l)?;
                }
                crate::codec::serialize(&l)?
            }
        };
        self.rewrite_data_inner(id, &bytes)
    }

    /// Before volume version 6 no inode says whose child it is: what no folder names is given to the one made anew.
    fn old_form_children(&mut self, list: &mut Vec<DirEntry>) -> Result<(), FileSystemError> {
        let mut named: BTreeSet<u64> = list.iter().map(|e| e.inode_id).collect();
        for dir in self.folders() {
            named.extend(self.ls(dir).unwrap_or_default().iter().map(|e| e.inode_id));
        }
        for id in crate::superblock::FIRST_USER_INODE_ID..self.imap.len() as u64 {
            if self.imap[id as usize] != 0 && !named.contains(&id) && let Ok(i) = self.read_inode(id) {
                list.push(DirEntry { name: free_name(list, id), inode_id: id, kind: i.kind });
            }
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(())
    }

    /// The attribute index built from the inodes.
    fn catalog_anew(&mut self) -> Result<(), FileSystemError> {
        if self.superblock.indexed() {
            let (eq_root, ord_root, written) = {
                let mut store = self.node_store();
                let (eq, ord) = (Btree::create(&mut store, LexCmp)?, Btree::create(&mut store, LexCmp)?);
                (eq.root(), ord.root(), store.written)
            };
            self.count_index_writes(written);
            self.rewrite_data_inner(CATALOG_INODE_ID, &CatalogRecord { eq_root, ord_root, entries: 0 }.to_bytes())?;
        }
        for id in crate::superblock::FIRST_USER_INODE_ID..self.imap.len() as u64 {
            if self.imap[id as usize] == 0 {
                continue;
            }
            match self.read_inode(id).and_then(|i| self.index_again(&i)) {
                Err(e) if !crate::fsck::of_the_record(&e) => return Err(e),
                _ => {} // one that cannot be read has no entries, and is named by the check
            }
        }
        if self.superblock.indexed() { self.name_index_mark_inner() } else { Ok(()) }
    }

    /// FSCKFREE (SR10912): inodes whose parent does not name them (`(inode, parent)`) get their name back, in one commit: in that
    /// folder, or, when it is no more, in the top one, and there they are the kernel's if they have no owner of their own.
    /// ENTRYNUMBER (SR10912): before that the entries go whose number is another inode's (`wrong`: folder, name, number), and the later of
    /// two of one name (`same`) gets a name of its own.
    pub(crate) fn name_again(&mut self, wrong: &[(u64, String, u64)], same: &[(u64, String, u64)], lost: &[(u64, u64)]) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| {
            for (dir, name, id) in wrong {
                fs.drop_entry(*dir, name, *id)?;
            }
            for (dir, name, id) in same {
                let mut entries = fs.ls(*dir)?;
                let new = free_name(&entries, *id);
                let Some(at) = entries.iter().rposition(|e| e.name == *name && e.inode_id == *id) else { continue };
                let copy = entries[..at].iter().any(|e| e.name == *name && e.inode_id == *id); // the same entry twice: one goes
                if copy {
                    entries.remove(at);
                } else {
                    entries[at].name = new.clone();
                    entries.sort_by(|a, b| a.name.cmp(&b.name));
                }
                let bytes = crate::codec::serialize(&entries)?;
                fs.rewrite_data_inner(*dir, &bytes)?;
                if !copy && fs.superblock.indexed() {
                    fs.relink_inode(*id, *dir, &new)?;
                }
            }
            for &(id, parent) in lost {
                let mut inode = fs.read_inode(id)?;
                let mut dir = parent;
                if dir == id
                    || !fs.imap.get(dir as usize).is_some_and(|pb| *pb != 0)
                    || fs.read_inode(dir)?.kind != FileKind::Directory
                    || (inode.kind == FileKind::Directory && fs.is_descendant_of(dir, id)?)
                {
                    dir = ROOT_INODE_ID;
                }
                let mut entries = fs.ls(dir)?;
                let free = |n: &String| !n.is_empty() && !entries.iter().any(|e| e.name == *n);
                let name = inode.name.clone().filter(free).unwrap_or_else(|| free_name(&entries, id));
                if dir != parent && !matches!(inode.row("owner"), Ok(Some(_))) {
                    let owner = AttributeValue::String("kernel".into());
                    fs.index_apply(&[], &[IndexFact::new("owner", &owner, id)])?;
                    inode.attributes.insert("owner".into(), owner);
                    fs.write_inode(&inode)?;
                }
                entries.push(DirEntry { name: name.clone(), inode_id: id, kind: inode.kind.clone() });
                entries.sort_by(|a, b| a.name.cmp(&b.name));
                let bytes = crate::codec::serialize(&entries)?;
                fs.rewrite_data_inner(dir, &bytes)?;
                if dir != parent || inode.name.as_ref() != Some(&name) {
                    fs.relink_inode(id, dir, &name)?;
                }
            }
            fs.commit()
        })
    }

    /// CoW-write an Inode: fresh block, remap, release the old block (and any
    /// indirect blocks the old version owned).
    ///
    /// If the inode's full extent list fits one block it is written inline,
    /// byte-identical to the pre-indirection format. Otherwise — on a
    /// spill-capable (v4) volume — the leading extents stay inline and the
    /// overflow spills to freshly allocated indirect blocks described by a
    /// trailer appended after the inode's bytes. On a v3 volume an oversized
    /// inode is rejected `InodeTooLarge`, exactly as before.
    fn write_inode(&mut self, inode: &Inode) -> Result<(), FileSystemError> {
        let idx = inode.id as usize;
        if idx >= self.imap.len() {
            return Err(FileSystemError::CorruptVolume("inode id beyond map"));
        }
        // FSCKFREE (SR10912): written back, the short list would be the only one, and a repair would free what it lost. Stray
        // bytes alone do not stop a write: it is what mends them.
        if inode.unread {
            return Err(FileSystemError::CorruptVolume("damaged inode record: it is not rewritten"));
        }
        let old = self.imap[idx];

        let mut whole = None;
        if self.superblock.indexed()
            && (inode.ctime_ns, inode.mtime_ns, inode.atime_ns) != (0, 0, 0)
            && !inode.ns_fits(inode.meta_bytes().len(), self.superblock.spill_capable())?
        {
            self.note_no_room(inode);
            let mut i = inode.clone();
            // FINETIMES2 (SR10902): only a time this change gave is rounded up. It is the volume's last one, or the ctime of a
            // change not committed yet. Another one, of an earlier change or of a program, keeps its second.
            let (last, c) = (self.last, Stamp { secs: i.ctime, ns: i.ctime_ns });
            let given = |t: Stamp| t == last || (t == c && c > self.root.last);
            let (m, a) = (Stamp { secs: i.mtime, ns: i.mtime_ns }, Stamp { secs: i.atime, ns: i.atime_ns });
            let (up_m, up_a) = (given(m), given(a));
            (i.ctime, i.ctime_ns) = (self.whole(c), 0);
            (i.mtime, i.mtime_ns) = (if up_m { self.whole(m) } else { m.secs }, 0);
            (i.atime, i.atime_ns) = (if up_a { self.whole(a) } else { a.secs }, 0);
            whole = Some(i);
        }
        let block = self.encode_inode_block(whole.as_ref().unwrap_or(inode))?;
        let nb = self.alloc_block()?;
        self.write_fresh(nb, &block)?;

        if old != 0 {
            // Release the previous version's indirect blocks (if any), then the
            // inode block itself — the standard CoW decref of the old record.
            let old_index = self.inode_index_extents_at(old)?;
            self.decref_extents(&old_index);
            self.free_block(old);
        }
        self.imap_undo.entry(idx as u64).or_insert(old);
        self.imap[idx] = nb;
        self.imap_touch(idx as u64);
        Ok(())
    }

    /// Build the 4096 B on-disk image of an inode, spilling its extent-list
    /// overflow to indirect blocks when it will not fit inline. Allocates and
    /// writes the indirect blocks as a side effect (they join the transaction).
    fn encode_inode_block(&mut self, inode: &Inode) -> Result<Vec<u8>, FileSystemError> {
        // v6: the meta trailer (parent, name, times) rides right after the
        // inode's unchanged §R6 record bytes. v3–v5: no trailer, bytes as before.
        let meta = if self.superblock.indexed() {
            inode.meta_bytes()
        } else {
            Vec::new()
        };
        // FILEVERSIONS (B714): the `una:versions` trailer rides LAST (§R17): inline when it fits beside the
        // record, else its payload goes to fresh storage blocks and the trailer names them. An inode with no
        // versions payload has no trailer — its block is byte-identical to before.
        let mut inline_vt = if inode.versions.is_empty() { Vec::new() } else { Inode::versions_inline_bytes(&inode.versions) };
        // SR10806: the times trailer follows it; `write_inode` has seen that there is room.
        let ns = if self.superblock.indexed() { inode.ns_bytes() } else { Vec::new() };
        inline_vt.extend_from_slice(&ns);
        // Fast path: the whole inode fits one block → inline, unchanged bytes.
        match inode.to_bytes() {
            Ok(bytes) if bytes.len() + meta.len() + inline_vt.len() <= BLOCK_SIZE as usize => {
                let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
                block[..bytes.len()].copy_from_slice(&bytes);
                block[bytes.len()..bytes.len() + meta.len()].copy_from_slice(&meta);
                let at = bytes.len() + meta.len();
                block[at..at + inline_vt.len()].copy_from_slice(&inline_vt);
                Ok(block)
            }
            Ok(bytes) if bytes.len() + meta.len() <= BLOCK_SIZE as usize => {
                let (mut vt, store) = self.versions_store_trailer(inode)?;
                vt.extend_from_slice(&ns);
                if bytes.len() + meta.len() + vt.len() <= BLOCK_SIZE as usize {
                    let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
                    let mut off = 0;
                    for part in [&bytes[..], &meta[..], &vt[..]] {
                        block[off..off + part.len()].copy_from_slice(part);
                        off += part.len();
                    }
                    return Ok(block);
                }
                if !self.superblock.spill_capable() {
                    self.decref_extents(&store);
                    return Err(InodeError::InodeTooLarge(0, BLOCK_SIZE).into());
                }
                self.encode_spilled_inode_block(inode, &meta, vt, store)
            }
            Ok(_) | Err(InodeError::InodeTooLarge(_, _)) => {
                if !self.superblock.spill_capable() {
                    // v3 volume: no spill format is declared — reject as before.
                    return Err(InodeError::InodeTooLarge(0, BLOCK_SIZE).into());
                }
                let (mut vt, store) = self.versions_store_trailer(inode)?;
                vt.extend_from_slice(&ns);
                self.encode_spilled_inode_block(inode, &meta, vt, store)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// FILEVERSIONS (B714): the extent-backed `una:versions` trailer for `inode` — its payload written to
    /// fresh blocks (part of the transaction) — and those blocks (for an undo). Empty for no payload.
    fn versions_store_trailer(&mut self, inode: &Inode) -> Result<(Vec<u8>, ExtentList), FileSystemError> {
        if inode.versions.is_empty() {
            return Ok((Vec::new(), ExtentList::new()));
        }
        let store = self.allocate_and_write_extents(&inode.versions)?;
        Ok((Inode::versions_store_bytes(inode.versions.len() as u64, &store), store))
    }

    /// Encode a spilled inode: keep the leading extents inline, serialize the
    /// overflow into indirect blocks, and append the [`IndirectTrailer`].
    ///
    /// FILEVERSIONS (B714): `vt` (the extent-backed versions trailer, empty for none) is placed LAST, after
    /// the spill trailer, and its room is reserved from the inline extents; `vstore` is released on refusal.
    fn encode_spilled_inode_block(
        &mut self,
        inode: &Inode,
        meta: &[u8],
        vt: Vec<u8>,
        vstore: ExtentList,
    ) -> Result<Vec<u8>, FileSystemError> {
        let k = inode.inline_extent_count_with(meta.len() + vt.len())?;
        if k >= inode.chunks.len() {
            // The inode is oversized for a reason other than extent count
            // (e.g. attributes) — spilling extents cannot help.
            self.decref_extents(&vstore);
            return Err(InodeError::InodeTooLarge(0, BLOCK_SIZE).into());
        }

        // Serialize the overflow extents and write them to fresh indirect
        // blocks; the coalescing allocator makes `index` a few extents when the
        // blocks land contiguously.
        let overflow: ExtentList = inode.chunks[k..].to_vec();
        let overflow_bytes = crate::codec::serialize(&overflow)?;
        let index = self.allocate_and_write_extents(&overflow_bytes)?;

        let trailer = crate::inode::IndirectTrailer {
            magic: crate::inode::INODE_SPILL_MAGIC,
            total_extents: inode.chunks.len() as u64,
            overflow_len: overflow_bytes.len() as u64,
            index: index.clone(),
        };

        let mut stub = inode.clone();
        stub.chunks.truncate(k);
        let inode_bytes = crate::codec::serialize(&stub)?;
        let trailer_bytes = crate::codec::serialize(&trailer)?;

        if inode_bytes.len() + meta.len() + trailer_bytes.len() + vt.len() > BLOCK_SIZE as usize {
            // The index fragmented past the reserve — undo the just-written
            // indirect blocks so nothing leaks, and fail gracefully.
            self.decref_extents(&index);
            self.decref_extents(&vstore);
            return Err(InodeError::InodeTooLarge(
                inode_bytes.len() + meta.len() + trailer_bytes.len() + vt.len(),
                BLOCK_SIZE,
            )
            .into());
        }

        let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
        let mut off = 0;
        for part in [&inode_bytes[..], meta, &trailer_bytes[..], &vt[..]] {
            block[off..off + part.len()].copy_from_slice(part);
            off += part.len();
        }
        Ok(block)
    }

    /// Allocate the next logical inode id and CoW-write a fresh inode there.
    /// `parent`/`name` are the v6 parent pointer (0/`None` for an unnamed
    /// object); every timestamp is stamped now.
    fn create_inode_inner(
        &mut self,
        kind: FileKind,
        attributes: BTreeMap<String, AttributeValue>,
        parent: u64,
        name: Option<&str>,
    ) -> Result<u64, FileSystemError> {
        let id = self.imap.len() as u64;
        if (id + 1).div_ceil(IMAP_ENTRIES_PER_LEAF) > self.imap_max_leaves() {
            return Err(FileSystemError::NoSpace);
        }
        self.imap.push(0);
        self.imap_touch(id);
        let mut inode = Inode::new(id, kind);
        inode.attributes = attributes;
        inode.parent = parent;
        inode.name = name.map(String::from);
        self.stamp_all(&mut inode);
        self.write_inode(&inode)?;
        Ok(id)
    }

    /// Create a bare File inode (public API; one transaction).
    pub fn create_inode(
        &mut self,
        attributes: BTreeMap<String, AttributeValue>,
    ) -> Result<u64, FileSystemError> {
        self.txn_guard(|fs| fs.create_inode_staged(attributes))
    }

    fn create_inode_staged(&mut self, attributes: BTreeMap<String, AttributeValue>) -> Result<u64, FileSystemError> {
        let facts: Vec<(String, AttributeValue)> =
            attributes.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let id = self.create_inode_inner(FileKind::File, attributes, 0, None)?;
        // Index the initial attributes exactly as `set_attribute` would (the
        // pre-v6 path never indexed them — a query could not find a bare
        // `create_inode` object by its creation attributes).
        let facts: Vec<IndexFact> = facts.iter().map(|(k, v)| IndexFact::new(k, v, id)).collect();
        self.index_apply(&[], &facts)?;
        self.maybe_commit()?;
        Ok(id)
    }

    // =====================================================================
    // Data path (CoW)
    // =====================================================================

    /// The volume's byte span, per its own superblock — the bound every
    /// disk-derived size/offset must respect (BEFS-HARDEN).
    fn volume_bytes(&self) -> u64 {
        self.superblock.block_count.saturating_mul(BLOCK_SIZE)
    }

    /// Materialize a file's logical-block → physical-block map from its
    /// extent list (bounded against the volume span; hostile geometry errs).
    fn file_block_map(&self, inode: &Inode, blocks: u64) -> Result<Vec<u64>, FileSystemError> {
        let cap = usize::try_from(blocks).map_err(|_| StorageError::AllocRefused(blocks))?;
        if blocks > self.superblock.block_count {
            return Err(FileSystemError::CorruptVolume("file exceeds volume"));
        }
        let mut map = Vec::new();
        map.try_reserve_exact(cap)
            .map_err(|_| StorageError::AllocRefused(blocks))?;
        map.resize(cap, 0u64);
        for extent in &inode.chunks {
            let end = extent
                .logical_offset
                .checked_add(extent.length)
                .ok_or(FileSystemError::CorruptVolume("extent span overflows"))?;
            if extent.logical_offset % BLOCK_SIZE != 0 {
                return Err(FileSystemError::CorruptVolume("unaligned extent"));
            }
            let first = extent.logical_offset / BLOCK_SIZE;
            let count = end.div_ceil(BLOCK_SIZE).saturating_sub(first);
            for i in 0..count {
                let idx = first + i;
                if idx >= blocks {
                    break;
                }
                let pb = extent
                    .physical_block
                    .checked_add(i)
                    .ok_or(FileSystemError::CorruptVolume("extent target overflows"))?;
                if pb >= self.superblock.block_count {
                    return Err(FileSystemError::CorruptVolume("extent points past volume"));
                }
                map[idx as usize] = pb;
            }
        }
        Ok(map)
    }

    /// Re-emit a coalesced extent list from a block map. Interior extents are
    /// whole blocks; the extent covering the file tail is trimmed so extent
    /// lengths sum to exactly `size` for a hole-free file (the spilled-
    /// attribute read path derives the value length from that sum).
    fn emit_extents(map: &[u64], size: u64) -> ExtentList {
        let mut out: ExtentList = Vec::new();
        for (idx, &pb) in map.iter().enumerate() {
            if pb == 0 {
                continue; // hole
            }
            let logical = idx as u64 * BLOCK_SIZE;
            let len = core::cmp::min(BLOCK_SIZE, size.saturating_sub(logical));
            if len == 0 {
                break;
            }
            match out.last_mut() {
                Some(last)
                    if last.length % BLOCK_SIZE == 0
                        && last.logical_offset + last.length == logical
                        && last.physical_block + last.length / BLOCK_SIZE == pb =>
                {
                    last.length += len;
                }
                _ => out.push(Extent {
                    logical_offset: logical,
                    physical_block: pb,
                    length: len,
                }),
            }
        }
        out
    }

    fn write_data_inner(
        &mut self,
        inode_id: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<(), FileSystemError> {
        if data.is_empty() {
            return Ok(());
        }
        let mut inode = self.read_inode(inode_id)?;
        let end = offset
            .checked_add(data.len() as u64)
            .ok_or(FileSystemError::CorruptVolume("write span overflows"))?;
        let new_size = core::cmp::max(inode.size, end);
        if new_size > self.volume_bytes() {
            return Err(FileSystemError::NoSpace);
        }
        let blocks = new_size.div_ceil(BLOCK_SIZE);
        let mut map = self.file_block_map(&inode, blocks)?;
        // FILEVERSIONS (B714): a write that replaces bytes of a file (it starts below the old size) keeps
        // the old contents as a version — its references are taken BEFORE the loop releases the live ones.
        let keep = self.versioning && inode.kind == FileKind::File && offset < inode.size;
        let held = if keep { Some(self.version_hold(&inode)) } else { None };
        let mut released = 0u64;

        let first_touched = offset / BLOCK_SIZE;
        let last_touched = (end - 1) / BLOCK_SIZE;
        let mut buf = alloc::vec![0u8; BLOCK_SIZE as usize];
        for idx in first_touched..=last_touched {
            let old = map[idx as usize];
            if old != 0 {
                read_held(&mut self.device, &self.fresh_held, old, &mut buf)?; // UNAFSWRITE2 (B844)
            } else {
                buf.fill(0);
            }
            // Overlay the slice of `data` covering this block.
            let block_start = idx * BLOCK_SIZE;
            let from = core::cmp::max(offset, block_start);
            let to = core::cmp::min(end, block_start + BLOCK_SIZE);
            let src = &data[(from - offset) as usize..(to - offset) as usize];
            buf[(from - block_start) as usize..(to - block_start) as usize].copy_from_slice(src);

            // NEVER overwrite in place: fresh block, release the old one.
            let nb = self.alloc_data_block()?;
            self.write_fresh(nb, &buf)?;
            if old != 0 {
                self.free_block(old);
                released += 1;
            }
            map[idx as usize] = nb;
        }

        inode.chunks = Self::emit_extents(&map, new_size);
        inode.size = new_size;
        self.stamp_data(&mut inode);
        if let Some(h) = held {
            self.version_keep(&mut inode, h, released)?;
        }
        self.write_inode(&inode)?;
        Ok(())
    }

    /// Write data to an Inode (grow-only size semantics, like the pre-K8
    /// path). One transaction. UNAFSPERMIT (SR10262): a full volume answers `NoSpace` and removes no version, unless the
    /// call runs inside [`with_room_permit`](Self::with_room_permit) and the listed versions make the room
    /// ([`nospace_room`](Self::nospace_room)).
    pub fn write_data(
        &mut self,
        inode_id: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| fs.write_data_staged(inode_id, offset, data))
    }

    fn write_data_staged(&mut self, inode_id: u64, offset: u64, data: &[u8]) -> Result<(), FileSystemError> {
        self.no_folder(inode_id)?;
        let (at, part) = self.chunk_span(inode_id, offset, data)?; // UNAFSWRITE3 HELDCAP (B872): this run's part
        let need = (part.len() as u64).div_ceil(BLOCK_SIZE).saturating_add(ROOM_MARGIN_WRITE_DATA);
        let need = self.room_need(offset.saturating_add(data.len() as u64), need);
        // UNAFSPERMIT (SR10262, condition 3): a write `chunk_span` split carries no permit (a drop for chunk 1 could not
        // cover chunk 2).
        let whole = at == 0 && part.len() == data.len();
        self.nospace_room(|_| Ok(need), whole, |fs| {
            fs.write_data_inner(inode_id, offset + at, part)?;
            fs.maybe_commit()
        })?;
        self.chunk_done(inode_id, offset, data.len() as u64, at, at + part.len() as u64);
        Ok(())
    }

    /// UNAFSWRITE3 HELDCAP (rmbp-ledger B872): the part of `data` this run writes, as `(at, data[at..])` — the whole of it
    /// unless the op is a split one (hold on, autocommit off, nothing staged) and `data` is longer than [`CHUNK_BLOCKS`]
    /// blocks: then the next chunk, from the cursor the driver handed back ([`resume_again`](Self::resume_again)) when it
    /// is this write and the file's size is exactly `offset + done`, else from 0 when the write EXTENDS the file
    /// (`offset >= size`). An overwrite past the cap is written whole, as before (its tail spills, HELDCAP-OVERWRITE).
    /// INVARIANT: a cut between chunks leaves the file `offset + k * CHUNK_BLOCKS * BLOCK_SIZE` bytes long holding a
    /// PREFIX of the write, never a torn one — each chunk's flip lands its extent map and the size together, and chunks
    /// only extend past the committed end of the file.
    fn chunk_span<'a>(&mut self, inode_id: u64, offset: u64, data: &'a [u8]) -> Result<(u64, &'a [u8]), FileSystemError> {
        let cursor = self.chunk.take();
        let n = data.len() as u64;
        let cap = CHUNK_BLOCKS * BLOCK_SIZE;
        if !self.fresh_hold || self.autocommit || n <= cap || self.has_staged() {
            return Ok((0, data));
        }
        let size = self.read_inode(inode_id)?.size;
        let at = match cursor {
            Some(c) if c.inode == inode_id && c.offset == offset && c.len == n && c.done < n && offset.checked_add(c.done) == Some(size) => c.done,
            _ if offset >= size => 0,
            _ => return Ok((0, data)),
        };
        let end = at.saturating_add(cap).min(n);
        Ok((at, &data[at as usize..end as usize]))
    }

    /// UNAFSWRITE3 HELDCAP (B872): after a run wrote `data[at..upto]` of the write `(inode, offset, len)`: more to come =
    /// keep the cursor and ask the driver for another run ([`take_again`](Self::take_again)). A run whose room went to a
    /// version drop instead (DROPSPLIT) wrote nothing: the cursor stays at `at`.
    fn chunk_done(&mut self, inode: u64, offset: u64, len: u64, at: u64, upto: u64) {
        if let Some(a) = self.again.as_mut() {
            if a.drop {
                a.chunk = (at > 0).then_some(ChunkAt { inode, offset, len, done: at });
                return;
            }
        }
        if upto < len {
            self.again = Some(OpAgain { drop: false, chunk: Some(ChunkAt { inode, offset, len, done: upto }) });
        }
    }

    /// FILEVERSIONS (B714) / UNAFSPERMIT (SR10262; R138, R141): run `op` (one whole transaction, its commit included).
    /// On `NoSpace` NOTHING is removed unless a [`RoomPermit`] is in force for this op (`permit_ok`: never a write
    /// `chunk_span` split). With one, the room is made ALL OR NOTHING, checked before the first removal (R2-1): the
    /// listed versions still kept, oldest `seq` first; the shortest prefix whose exactly-freeable blocks, less what the
    /// drop's own commit cannot give back, make the room, without the versions in it that free nothing
    /// ([`permit_pick`](Self::permit_pick); signed: the map's free count less the reserve, R3-B1(b)); no prefix ->
    /// `NoSpace`, nothing removed, no slot write. Else ONE drop commit removes that prefix (counted in
    /// `versions_permitted`), and `op` runs once more. The permit is taken by the first room-making. `need` is the verb's
    /// charge, an upper bound, read off the committed tree only when room is short.
    ///
    /// UNAFSWRITE3 DROPSPLIT (rmbp-ledger B872): a SPLIT op ([`hold_fresh`](Self::hold_fresh) on, autocommit off, nothing
    /// staged before it) returns `Ok` with the drop staged and [`take_again`](Self::take_again) set; the driver lands it
    /// and runs the op again. INVARIANT: a block freed by a drop is never re-allocated before the flip that lands its
    /// release (K8a) — that is why the drop must LAND before the retry can spend its room.
    fn nospace_room(
        &mut self,
        need: impl FnOnce(&mut Self) -> Result<u64, FileSystemError>,
        permit_ok: bool,
        mut op: impl FnMut(&mut Self) -> Result<(), FileSystemError>,
    ) -> Result<(), FileSystemError> {
        let own = self.autocommit || (self.fresh_hold && !self.has_staged()); // UNAFSWRITE2 (B861)
        self.again = None; // UNAFSWRITE3 (B872)
        let r0 = op(self);
        let r = self.no_space_or_fault(r0);
        if !matches!(r, Err(FileSystemError::NoSpace)) || !own || self.standing != Standing::Settled {
            return r;
        }
        // R141: no permit, nothing removed — the write stops with NoSpace.
        let permit = if permit_ok { self.permit.take() } else { None };
        let Some(permit) = permit else { return r };
        self.txn_unwind();
        if self.standing != Standing::Settled {
            return Err(FileSystemError::MustRemount);
        }
        let need = need(self)?;
        let prefix = match self.permit_prefix(permit.listed(), need)? {
            Some(p) => p,
            None => return Err(FileSystemError::NoSpace), // the whole list is short: nothing removed
        };
        if prefix.is_empty() {
            // R3 condition 2: the room was there and the op still answered NoSpace: the charge is wrong.
            debug_assert!(false, "nospace_room: the op answered NoSpace with its charge free ({need} blocks)");
            return Err(FileSystemError::NoSpace);
        }
        if let Err(e) = self.versions_remove_listed(&prefix) {
            self.txn_unwind();
            return Err(Self::drop_cause(self.standing, e));
        }
        if !self.autocommit {
            // UNAFSWRITE3 DROPSPLIT (B872): the split op's drop is a staged commit of its OWN.
            self.again = Some(OpAgain { drop: true, chunk: None });
            return Ok(());
        }
        if let Err(e) = self.commit_answer() {
            self.txn_unwind();
            return Err(self.drop_commit_error(e));
        }
        if self.standing != Standing::Settled {
            return Err(FileSystemError::MustRemount);
        }
        let r1 = op(self);
        self.no_space_or_fault(r1)
    }

    /// UNAFSPERMIT (SR10262, review): the charge of an op that leaves a file `end` bytes long. Past the volume's own size
    /// the op answers `NoSpace` whatever room is made, so no room is enough: `u64::MAX`, and nothing is removed for it.
    fn room_need(&self, end: u64, need: u64) -> u64 {
        if end > self.volume_bytes() { u64::MAX } else { need }
    }

    /// UNAFSCONTRACT2 (SR10246) / UNAFSCONTRACT5 (SR10261): a drop commit's failure as the caller's answer — its doubt
    /// handed back as the DROP's own (`DropInDoubt` / `DropVolumeAtRisk`), never the op's.
    fn drop_commit_error(&self, e: CommitError) -> FileSystemError {
        match e.fate {
            CommitFate::Unknown(d) if d.at_risk() => FileSystemError::DropVolumeAtRisk(alloc::boxed::Box::new(d)),
            CommitFate::Unknown(d) => FileSystemError::DropInDoubt(alloc::boxed::Box::new(d)),
            CommitFate::NotLanded | CommitFate::Refused => Self::drop_cause(self.standing, e.cause),
        }
    }

    /// UNAFSPERMIT (SR10262): a landed commit's permitted removals into the stats.
    fn permit_landed(&mut self) {
        self.stats.versions_permitted += core::mem::take(&mut self.txn_versions_permitted);
        if !self.txn_permitted.is_empty() {
            self.last_permitted = core::mem::take(&mut self.txn_permitted);
        }
    }

    /// UNAFSPERMIT (SR10262, R2-6): run ONE top-level op with `permit` in force. The permit is cleared when the first
    /// top-level mutating call `f` makes returns, whatever that call did (a call that needed no room spends it unused),
    /// and when `f` returns or unwinds (a guard). It is read only by the room-making of `write_data` (unsplit),
    /// `truncate_data`, `replace_data` and `replace_fresh`; never by `commit`, the migration, snapshots, `grow`,
    /// `recover` or `fsck`. Inside another permit's closure: `Err(RoomPermitNested)`, `f` not run. A verb that commits
    /// outside the transaction guard (`restore_version`, the snapshot verbs) neither reads nor spends the permit.
    ///
    /// TWO COMMITS, not one (review): the removal lands first, the save after it. A power cut between the two leaves the
    /// listed versions gone and the save not made, the file with its old contents, nothing half-removed and nothing
    /// leaked. In a split op (`hold_fresh`) the driver may release its lock between the two, so another writer can take
    /// the room and the save can then answer `NoSpace` with the versions already gone.
    pub fn with_room_permit<R>(&mut self, permit: RoomPermit, f: impl FnOnce(&mut Self) -> R) -> Result<R, FileSystemError> {
        if self.permit_scope {
            return Err(FileSystemError::RoomPermitNested);
        }
        self.permit_scope = true;
        self.permit = Some(permit);
        self.txn_depth = 0;
        let g = PermitGuard { fs: self };
        Ok(f(&mut *g.fs))
    }

    /// UNAFSPERMIT (SR10262, R2-4): a person's direct verb — remove exactly the listed versions that still exist, in ONE
    /// commit, and nothing else (pairs no longer kept are skipped). A commit in doubt answers as the room drop's:
    /// `Err(DropInDoubt(d))` / `Err(DropVolumeAtRisk(d))`, `d` naming the whole set. With autocommit off the removal is
    /// staged in the caller's transaction. Counted in `versions_permitted` and [`last_permitted`](Self::last_permitted)
    /// where it lands.
    pub fn drop_versions(&mut self, permit: RoomPermit) -> Result<DroppedVersions, FileSystemError> {
        self.txn_guard(|fs| {
            let present = fs.permit_present(permit.listed())?;
            let removed: Vec<(u64, u64)> = present.into_iter().map(|(seq, id, _)| (id, seq)).collect();
            if removed.is_empty() {
                return Ok(DroppedVersions { map_change: 0, data_free_change: 0, removed });
            }
            let (m0, d0) = (fs.refmap.free_blocks(), fs.free_blocks());
            if let Err(e) = fs.versions_remove_listed(&removed) {
                fs.txn_unwind();
                return Err(Self::drop_cause(fs.standing, e));
            }
            if fs.autocommit {
                if let Err(e) = fs.commit_answer() {
                    fs.txn_unwind();
                    return Err(fs.drop_commit_error(e));
                }
            }
            let (m1, d1) = (fs.refmap.free_blocks(), fs.free_blocks());
            Ok(DroppedVersions { map_change: (m1 as i128 - m0 as i128) as i64, data_free_change: d1.saturating_sub(d0), removed })
        })
    }

    /// UNAFSPERMIT (SR10262, R2-10): the (inode id, seq) pairs the last LANDED permitted commit removed (empty before
    /// any) — the face echoes them ("the versions you chose").
    pub fn last_permitted(&self) -> &[(u64, u64)] {
        &self.last_permitted
    }

    /// UNAFSPERMIT (SR10262): the listed versions still kept, as (seq, inode, extents), oldest `seq` first. A listed
    /// inode that no longer exists, or a seq its ring no longer holds, is skipped.
    fn permit_present(&mut self, listed: &[(u64, u64)]) -> Result<Vec<(u64, u64, ExtentList)>, FileSystemError> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < listed.len() {
            let id = listed[i].0;
            let mut j = i;
            while j < listed.len() && listed[j].0 == id {
                j += 1;
            }
            if id != RECLAIM_INODE_ID && (id as usize) < self.imap.len() && self.imap[id as usize] != 0 {
                let inode = self.read_inode(id)?;
                for e in versions::decode_ring(&inode.versions)? {
                    if listed[i..j].iter().any(|&(_, s)| s == e.seq) {
                        out.push((e.seq, id, e.extents));
                    }
                }
            }
            i = j;
        }
        out.sort_by_key(|&(seq, id, _)| (seq, id));
        Ok(out)
    }

    /// UNAFSPERMIT (SR10262, R2-1, R3-B1(b)(c), review L2): the listed versions to remove so that `need` blocks of room
    /// exist, as (inode, seq) pairs: `Some(empty)` when the room is already there, `None` when even the whole list is
    /// short (nothing is removed then). Signed: the map's free count less the reserve may be negative (`free_blocks`
    /// saturates). A refcount-map read fault answers `Storage(Io)`, nothing removed (UNAFSCONTRACT D6).
    fn permit_prefix(&mut self, listed: &[(u64, u64)], need: u64) -> Result<Option<Vec<(u64, u64)>>, FileSystemError> {
        let avail = self.refmap.free_blocks() as i128 - self.reserve_blocks() as i128;
        if avail >= need as i128 {
            return Ok(Some(Vec::new()));
        }
        let present = self.permit_present(listed)?;
        let (picked, _) = self.permit_pick(&present, Some(need as i128 - avail))?;
        Ok(picked.map(|p| p.into_iter().map(|k| (present[k].1, present[k].0)).collect()))
    }

    /// UNAFSPERMIT (SR10262): THE arithmetic of a permit, shared by the room pre-check
    /// ([`permit_prefix`](Self::permit_prefix)) and [`permit_frees`](Self::permit_frees). Over the oldest-first prefixes
    /// P of `present`, P frees exactly the blocks whose every reference is one of P's versions: `refcount(b) == m_P(b)`,
    /// `m_P(b)` = the references P's versions hold on `b`, each block counted once.
    ///
    /// With `short = Some(n)`: the first prefix that frees `n` blocks after the drop commit's own cost
    /// ([`drop_cost`](Self::drop_cost)), as indexes into `present`, WITHOUT the versions of it that free nothing (review
    /// L2 a: every block of theirs is pinned by a snapshot, the live file or an unlisted version; leaving one out changes
    /// no other block's answer). `None` = the whole list is short. With `short = None`: only the count. The second value
    /// is the freeable count of the last prefix walked. A refcount-map read fault is `Storage(Io)`.
    fn permit_pick(&mut self, present: &[(u64, u64, ExtentList)], short: Option<i128>) -> Result<(Option<Vec<usize>>, i128), FileSystemError> {
        let bc = self.superblock.block_count;
        // block -> (references the prefix holds, the block's refcount)
        let mut refs: alloc::collections::BTreeMap<u64, (u32, u32)> = alloc::collections::BTreeMap::new();
        let mut freeable = 0i128;
        for (k, (_, _, extents)) in present.iter().enumerate() {
            for b in extent_blocks(extents, bc) {
                let r = match refs.entry(b) {
                    alloc::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    alloc::collections::btree_map::Entry::Vacant(e) => e.insert((0, self.refmap.refcount(&mut self.device, b))),
                };
                freeable -= (r.0 > 0 && r.0 == r.1) as i128;
                r.0 += 1;
                freeable += (r.0 == r.1) as i128;
            }
            self.refmap_readable()?;
            let Some(n) = short else { continue };
            if freeable < n {
                continue;
            }
            let picked: Vec<usize> = (0..=k)
                .filter(|&i| extent_blocks(&present[i].2, bc).any(|b| refs.get(&b).is_some_and(|r| r.0 == r.1)))
                .collect();
            let ids = picked.iter().map(|&i| present[i].1).collect();
            if freeable - self.drop_cost(ids)? as i128 >= n {
                return Ok((Some(picked), freeable));
            }
        }
        Ok((None, freeable))
    }

    /// UNAFSPERMIT (SR10262, review L2 b): the blocks a commit that rewrites the inodes `ids` and the version ledger takes
    /// and does NOT give back: every inode block, spill and ring-store block, and inode-map node it replaces that another
    /// root still references (refcount over 1: a snapshot pins it), plus one per such inode (its rewrite may lay its spill
    /// out one block longer). 0 on a volume whose old metadata nothing pins: there the copy-on-write nets to zero.
    fn drop_cost(&mut self, mut ids: Vec<u64>) -> Result<u64, FileSystemError> {
        let bc = self.superblock.block_count;
        ids.push(RECLAIM_INODE_ID);
        ids.sort_unstable();
        ids.dedup();
        let mut cost = 0u64;
        let mut nodes: alloc::collections::BTreeSet<(usize, u64)> = alloc::collections::BTreeSet::new();
        for id in ids {
            let pb = self.imap.get(id as usize).copied().unwrap_or(0);
            if pb == 0 {
                continue;
            }
            let index = self.inode_index_extents_at(pb)?;
            let mut held = 0u64;
            for b in core::iter::once(pb).chain(extent_blocks(&index, bc)) {
                held += (self.refmap.refcount(&mut self.device, b) > 1) as u64;
            }
            cost += held + (held > 0) as u64;
            let mut i = id / IMAP_ENTRIES_PER_LEAF;
            nodes.insert((0, i));
            for level in 1..=self.imap_tree.depth() {
                i /= self.imap_tree.shape.fanout();
                nodes.insert((level, i));
            }
        }
        for (level, i) in nodes {
            let row = if level == 0 { Some(&self.imap_tree.leaves) } else { self.imap_tree.upper.get(level - 1) };
            let b = row.and_then(|r| r.get(i as usize)).map_or(0, |p| p.block);
            cost += (b != 0 && self.refmap.refcount(&mut self.device, b) > 1) as u64;
        }
        self.refmap_readable()?;
        Ok(cost)
    }

    /// A refcount-map leaf that could not be read makes every count above unreliable: an I/O error, never "nothing pinned".
    fn refmap_readable(&self) -> Result<(), FileSystemError> {
        if self.refmap.faulted() {
            return Err(FileSystemError::Storage(StorageError::Io("refcount map leaf unreadable".into())));
        }
        Ok(())
    }

    /// UNAFSPERMIT (SR10262, asked by the cloud seat): what removing `permit`'s listed versions would free, WITHOUT
    /// removing anything — the same arithmetic the room pre-check runs (one function, `permit_pick`), over the whole
    /// list. `data_free_change` is in blocks as a person can use them (the change [`free_blocks`](Self::free_blocks)
    /// would show: the reserve taken off). It counts the DATA blocks the listed versions alone reference, and nothing else:
    /// not the ring's own store (a long ring kept outside its inode may give back a block or two more), and not what the
    /// removal's own commit costs (inode blocks, inode-map nodes: written new, the old ones given back unless a snapshot
    /// pins them). So it is an estimate, not a promise: a drop can show a little more, and on a volume with snapshots
    /// less (see [`DroppedVersions::map_change`]). Read only: the committed tree on a non-Settled instance, like every read.
    pub fn permit_frees(&mut self, permit: &RoomPermit) -> Result<PermitFrees, FileSystemError> {
        self.read_gate()?;
        let present = self.permit_present(permit.listed())?;
        let (_, freeable) = self.permit_pick(&present, None)?;
        let (free, reserve) = (self.refmap.free_blocks(), self.reserve_blocks());
        let after = free.saturating_add(freeable.max(0) as u64).saturating_sub(reserve);
        let live = present.len() as u64;
        Ok(PermitFrees { data_free_change: after - free.saturating_sub(reserve), live, stale: permit.listed().len() as u64 - live })
    }
    /// UNAFSCONTRACT2 (SR10246): a version drop's error as the op's cause — the drop's own cause on a Settled instance,
    /// `MustRemount` on a non-Settled one (a drop commit in doubt never carries the op's changes). UNAFSCONTRACT4
    /// (SR10258): `VolumeAtRisk` is kept — the volume may not mount, and the op's answer must say so.
    fn drop_cause(standing: Standing, e: FileSystemError) -> FileSystemError {
        match e {
            FileSystemError::VolumeAtRisk => e,
            e if standing == Standing::Settled => e,
            _ => FileSystemError::MustRemount,
        }
    }

    /// UNAFSCONTRACT (SR10245, D6): a `NoSpace` that a refcount-map leaf READ FAULT produced (`RefMap::allocate` answers
    /// `None` when a leaf cannot be read, the fault recorded) is an I/O error, never "the volume is full" — so
    /// `nospace_room` never drops a version (other files' data) for a failed read. Found by the read-fault enumeration
    /// (`tests/replace_logic.rs`): one failed read inside a replace dropped the oldest version on the volume and landed.
    fn no_space_or_fault(&self, r: Result<(), FileSystemError>) -> Result<(), FileSystemError> {
        match r {
            Err(FileSystemError::NoSpace) if self.refmap.faulted() => {
                Err(FileSystemError::Storage(StorageError::Io("refcount map leaf unreadable".into())))
            }
            r => r,
        }
    }

    /// Set an inode's logical size to exactly `new_size`, IN PLACE: the inode
    /// (its id, attributes and ACL) is kept — the shrink primitive the VFS
    /// `truncate` verb lacked (SMALLFIX B380: `ftruncate` shrink on the UnaFS
    /// root returned EIO, SYSKAT2 check 19). Growing zero-extends through
    /// `write_data`; shrinking releases every block past the new end and CoWs
    /// a partial tail block with the bytes past `new_size` zeroed, so a later
    /// grow reads zeros, never the old tail. One transaction. The size the file already has gives it new times all the same.
    /// UNAFSPERMIT (SR10262): a full volume removes a version only inside a permit, as
    /// [`write_data`](Self::write_data).
    pub fn truncate_data(&mut self, inode_id: u64, new_size: u64) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| fs.truncate_data_staged(inode_id, new_size))
    }

    /// FSCKFREE (SR10912): the bytes of a folder are its list, and only the verbs that make, rename and delete write it.
    fn no_folder(&mut self, id: u64) -> Result<(), FileSystemError> {
        if self.read_inode(id)?.kind == FileKind::Directory { Err(FileSystemError::IsADirectory) } else { Ok(()) }
    }

    fn truncate_data_staged(&mut self, inode_id: u64, new_size: u64) -> Result<(), FileSystemError> {
        self.no_folder(inode_id)?;
        let size = self.read_inode(inode_id)?.size;
        let need = new_size.saturating_sub(size).div_ceil(BLOCK_SIZE).saturating_add(ROOM_MARGIN_TRUNCATE);
        let need = self.room_need(new_size, need);
        self.nospace_room(|_| Ok(need), true, |fs| fs.truncate_data_once(inode_id, new_size))
    }

    fn truncate_data_once(&mut self, inode_id: u64, new_size: u64) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(inode_id)?;
        if new_size == inode.size {
            // FINETIMES2 (SR10901): `: > stamp` on an empty stamp file. Nothing is replaced, so no version is kept; the times are.
            self.stamp_data(&mut inode);
            self.write_inode(&inode)?;
            return self.maybe_commit();
        }
        if new_size > inode.size {
            if new_size > self.volume_bytes() {
                return Err(FileSystemError::NoSpace);
            }
            let add = usize::try_from(new_size - inode.size).map_err(|_| FileSystemError::NoSpace)?;
            let zeros = alloc::vec![0u8; add];
            self.write_data_inner(inode_id, inode.size, &zeros)?;
            return self.maybe_commit();
        }
        let old_blocks = inode.size.div_ceil(BLOCK_SIZE);
        let keep = new_size.div_ceil(BLOCK_SIZE);
        let mut map = self.file_block_map(&inode, old_blocks)?;
        // FILEVERSIONS (B714): a shrink replaces the file's contents — keep them as a version (references
        // taken before the release below).
        let versioned = self.versioning && inode.kind == FileKind::File;
        let held = if versioned { Some(self.version_hold(&inode)) } else { None };
        let mut released = 0u64;
        for idx in keep..old_blocks {
            let pb = map[idx as usize];
            if pb != 0 {
                self.free_block(pb);
                released += 1;
            }
        }
        map.truncate(keep as usize);
        let tail = (new_size % BLOCK_SIZE) as usize;
        if tail != 0 {
            let last = (keep - 1) as usize;
            let old = map[last];
            if old != 0 {
                let mut buf = alloc::vec![0u8; BLOCK_SIZE as usize];
                read_held(&mut self.device, &self.fresh_held, old, &mut buf)?; // UNAFSWRITE2 (B844)
                buf[tail..].fill(0);
                let nb = self.alloc_block()?; // NEVER overwrite in place
                self.write_fresh(nb, &buf)?;
                self.free_block(old);
                released += 1;
                map[last] = nb;
            }
        }
        inode.chunks = Self::emit_extents(&map, new_size);
        inode.size = new_size;
        self.stamp_data(&mut inode);
        if let Some(h) = held {
            self.version_keep(&mut inode, h, released)?;
        }
        self.write_inode(&inode)?;
        self.maybe_commit()
    }

    /// UNAFSREPLACE (SR10243, SAFE-SAVE-PLAN S2): make `data` the WHOLE contents of file `inode_id` in ONE transaction —
    /// one commit, or inside a split op one staged commit. The inode keeps its id, its attributes (`owner`, `grants:*`,
    /// every other row), its index facts and every name; only its extents, size, times and (kept) versions change. Under
    /// the device contract and S ([`Doubt`]) a power cut at any point leaves the old contents or the new, whole; a failed
    /// write answers by [`Replaced`] (NotLanded = the old contents; Unknown = either, until its doubt is resolved) (host
    /// proof: `tests/replace_logic.rs`).
    ///
    /// `keep_version`: the replaced contents become ONE version of the file (decided here, whatever
    /// [`set_versioning`](Self::set_versioning) says; an empty file keeps none; the ring of 8 applies as to any version:
    /// a ninth removes the file's own oldest; it sets the ROCOMPAT `VERSIONS` bit like every kept version, and a failed replace's
    /// unwind takes the bit back). `false`: no new version (the file's existing versions stay). UNAFSPERMIT (SR10262,
    /// R2-5): the 10 % bound is a REPORTED figure ([`version_bound_blocks`](Self::version_bound_blocks)); it removes
    /// nothing.
    ///
    /// Room: until the commit the old contents still hold their blocks (K8a), so the new contents need free DATA blocks
    /// of their own (refused at the metadata reserve). A full volume answers `NotLanded { cause: NoSpace, .. }` with the
    /// committed tree unchanged. Inside [`with_room_permit`](Self::with_room_permit) it first removes the oldest listed
    /// versions that make the room (only those), as [`write_data`](Self::write_data) does: under autocommit the drop is its own commit,
    /// landed before the replace and kept whatever the replace answers; in a split op the drop is staged and the verb
    /// answers [`Replaced::RunAgain`].
    ///
    /// The answer ([`Replaced`], SR10245):
    /// * `Landed(())` — autocommit on: the new contents are the committed tree on the medium (the commit's root-slot write
    ///   and the flush after it returned Ok, or after a failed slot write a flush returned Ok and the read-back holds
    ///   exactly this commit's tree, which the instance reloaded).
    /// * `Staged(())` — autocommit off: the replace is in this instance's open transaction (the caller's, or the split
    ///   driver's); NOTHING is on the medium until that transaction's commit lands, and that commit's own answer
    ///   ([`commit_answer`](Self::commit_answer), [`flip_answer`](Self::flip_answer)) tells. Never read as landed.
    /// * `RunAgain` — split op on a full versioned volume: a version drop is staged instead, nothing of the replace.
    /// * `NotLanded { cause, unwound }` — the replace is not on the medium (no root-slot write issued for it, or after a
    ///   failed one a flush returned Ok and the slots hold the old root). `unwound = true`: the instance's open transaction was discarded to the committed root —
    ///   inside a caller's open transaction (autocommit off) that is the CALLER'S WHOLE transaction, everything it staged
    ///   before this call; `false`: a refusal that staged nothing. Then check [`standing`](Self::standing).
    /// * `Unknown { cause, doubt }` — the replace's root-slot write was issued and failed (or its flush did) and the medium
    ///   could not be settled: either tree may be on the medium. The instance refuses every change (`MustRemount`) until
    ///   remounted; [`Doubt::resolve`] settles it when the medium allows.
    ///
    /// Never chunked (it does not go through `write_data`'s chunking entry): a `truncate_data` + `write_data` pair on an
    /// EMPTY file would chunk a split write over 4 MiB, because the truncate stages nothing. Refusals (`NotLanded`,
    /// `unwound = false`): `NotFound` (no such inode, or not a file), `IsADirectory`, `MustRemount`, `ReadOnly`.
    pub fn replace_data(&mut self, inode_id: u64, data: &[u8], keep_version: bool) -> Replaced<()> {
        self.replace_txn(|fs, own| fs.replace_data_staged(inode_id, data, keep_version, own))
    }

    /// UNAFSCONTRACT (SR10245): THE answer of both replace verbs — `op` runs under `txn_guard` and records in [`Own`] the
    /// value once the replace body returned and the fate of its OWN commit; the mapping is section 3 of the design
    /// (docs/dev/evidence/wave36-local/unafsreplace/contract-design.md).
    fn replace_txn<T>(&mut self, op: impl FnOnce(&mut Self, &mut Own<T>) -> Result<(), FileSystemError>) -> Replaced<T> {
        let unwinds0 = self.unwinds;
        let mut own = Own { made: None, commit: None };
        let r = self.txn_guard(|fs| op(fs, &mut own));
        let unwound = self.unwinds != unwinds0;
        match (r, own.commit, own.made) {
            (Ok(()), _, _) if self.again.is_some_and(|a| a.drop) => Replaced::RunAgain,
            (Ok(()), Some(Landing::Landed), Some(v)) => Replaced::Landed(v),
            (Ok(()), None, Some(v)) => Replaced::Staged(v),
            (Err(_), Some(Landing::Landed), Some(v)) => Replaced::Landed(v),
            (Err(cause), Some(Landing::Unknown(doubt)), _) => Replaced::Unknown { cause, doubt },
            (Err(cause), _, _) => Replaced::NotLanded { cause, unwound },
            (Ok(()), _, _) => {
                debug_assert!(false, "replace: an Ok with no value and no drop");
                Replaced::NotLanded { cause: FileSystemError::CorruptVolume("replace: no answer"), unwound }
            }
        }
    }

    /// UNAFSCONTRACT (SR10245): `maybe_commit` for a replace — the commit's fate recorded in `fate` (`None` = autocommit
    /// off: the commit is the caller's).
    fn own_commit(&mut self, fate: &mut Option<Landing>) -> Result<(), FileSystemError> {
        if !self.autocommit {
            return Ok(());
        }
        // UNAFSCONTRACT2 (SR10246): the fate is the commit call's own answer (no standalone query).
        match self.commit_answer() {
            Ok(()) => {
                *fate = Some(Landing::Landed);
                Ok(())
            }
            Err(CommitError { cause, fate: f }) => {
                *fate = Some(match f {
                    CommitFate::Unknown(d) => Landing::Unknown(d),
                    CommitFate::NotLanded | CommitFate::Refused => Landing::NotLanded,
                });
                Err(cause)
            }
        }
    }

    fn replace_data_staged(&mut self, inode_id: u64, data: &[u8], keep_version: bool, own: &mut Own<()>) -> Result<(), FileSystemError> {
        self.chunk = None; // a driver's chunk cursor never outlives into a replace
        let need = (data.len() as u64).div_ceil(BLOCK_SIZE).saturating_add(ROOM_MARGIN_REPLACE_DATA);
        self.nospace_room(|_| Ok(need), true, |fs| {
            own.made = None;
            own.commit = None;
            fs.replace_data_once(inode_id, data, keep_version)?;
            own.made = Some(());
            fs.own_commit(&mut own.commit)
        })
    }

    fn replace_data_once(&mut self, inode_id: u64, data: &[u8], keep_version: bool) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(inode_id)?;
        match inode.kind {
            FileKind::File => {}
            FileKind::Directory => return Err(FileSystemError::IsADirectory),
            _ => return Err(FileSystemError::NotFound),
        }
        let new_size = data.len() as u64;
        if new_size > self.volume_bytes() {
            return Err(FileSystemError::NoSpace);
        }
        let map = self.file_block_map(&inode, inode.size.div_ceil(BLOCK_SIZE))?;
        // The version's references are taken before anything is released (as `write_data_inner`).
        let keep = keep_version && (inode.size > 0 || !inode.chunks.is_empty());
        let held = if keep { Some(self.version_hold(&inode)) } else { None };
        // THE WRITE first: fresh DATA blocks (refused at the reserve), never chunked.
        let chunks = self.allocate_and_write_extents_as(data, true)?;
        // THE TRUNCATE after it, in RAM: the old blocks released — no commit between (K8a keeps them unallocatable
        // until the flip, so the order inside the transaction is free; writing first keeps the reserve check exact).
        let mut released = 0u64;
        for pb in map {
            if pb != 0 {
                self.free_block(pb);
                released += 1;
            }
        }
        inode.chunks = chunks;
        inode.size = new_size;
        self.stamp_data(&mut inode);
        if let Some(h) = held {
            self.version_keep(&mut inode, h, released)?;
        }
        self.write_inode(&inode)?;
        Ok(())
    }

    /// UNAFSREPLACE (SR10243, SAFE-SAVE-PLAN S2): in ONE transaction, a NEW file inode with `attributes` folded into its
    /// first write (its `owner` row exists before any byte of data), filled with `data`, and the entry `name` in
    /// `parent_id` pointed at it. When `name` existed, its old inode is released exactly as [`unlink`](Self::unlink)
    /// releases one (its data, spilled attributes, versions, index facts; its id is never reused) AFTER the new link
    /// is written; when it did not, this is create-with-contents and the file is never visible empty. Under the device
    /// contract and S ([`Doubt`]) a power cut at any point leaves the old link with the old inode or the new link with the
    /// new inode — never neither, never both; a failed write answers by [`Replaced`] (host proof:
    /// `tests/replace_logic.rs`). The value of `Landed` / `Staged` is the NEW inode id;
    /// there is no id in any other answer (a split op's version drop is [`Replaced::RunAgain`], never an id 0).
    ///
    /// What the file is afterwards: a NEW inode — the old id is invalidated (`NotFound` from then on; ids are never
    /// reused), the creation time is the replace's, and its attributes are exactly `attributes` (nothing of the old
    /// inode's rows is carried). Room ([`replace_fresh_room`](Self::replace_fresh_room) answers it): the charge is the data, [`ROOM_MARGIN_REPLACE_FRESH`], every spilled attribute,
    /// the new inode's extent spill, the carried ring and the parent directory's rewrite; large attributes are metadata
    /// (`alloc_block`) and may spend the metadata reserve, the contents are data and may not. `NoSpace` and the answer as
    /// [`replace_data`](Self::replace_data); a version is removed for room only inside
    /// [`with_room_permit`](Self::with_room_permit).
    ///
    /// Versions (UNAFSPERMIT, SR10262): the old inode's ring is CARRIED to the new inode (each entry keeps its seq; the
    /// ledger row moves to the new id) and, while versioning is on, the replaced contents become the newest version —
    /// so a replace_fresh now KEEPS the replaced data blocks, and a volume that saves this way fills faster than before.
    /// At the ring's cap the push removes the file's own oldest version, counted in `versions_dropped` (never in
    /// `versions_permitted`, also inside a permit).
    ///
    /// Events (std builds; D5, SR10245): only on `Landed` — `Unlinked:<name>` on `inode:<old id>` when a name was
    /// replaced, then `Replaced:<name>` on `inode:<new id>`. `Staged` publishes nothing: the crate cannot see the flip that
    /// lands it (unlike [`unlink`](Self::unlink), which publishes after its `maybe_commit` also when staged).
    ///
    /// Refusals (`NotLanded`, `unwound = false`): `NotADirectory` (the parent), `IsADirectory` (`name` is a directory),
    /// `MustRemount`, `ReadOnly`. Not a rename: the new contents come from `data`.
    pub fn replace_fresh(
        &mut self,
        parent_id: u64,
        name: &str,
        attributes: &BTreeMap<String, AttributeValue>,
        data: &[u8],
    ) -> Replaced<u64> {
        let r = self.replace_txn(|fs, own| fs.replace_fresh_staged(parent_id, name, attributes, data, own));
        #[cfg(feature = "std")]
        {
            if let Replaced::Landed((id, old)) = &r {
                if let Some(old) = old {
                    let msg = SMessage::FileEvent { path: format!("inode:{}", old), event: format!("Unlinked:{}", name) };
                    let _ = self.publish("system/fs/change", msg);
                }
                let msg = SMessage::FileEvent { path: format!("inode:{}", id), event: format!("Replaced:{}", name) };
                let _ = self.publish("system/fs/change", msg);
            }
        }
        r.map(|(id, _)| id)
    }

    fn replace_fresh_staged(
        &mut self,
        parent_id: u64,
        name: &str,
        attributes: &BTreeMap<String, AttributeValue>,
        data: &[u8],
        own: &mut Own<(u64, Option<u64>)>,
    ) -> Result<(), FileSystemError> {
        self.chunk = None; // a driver's chunk cursor never outlives into a replace
        self.nospace_room(|fs| fs.replace_fresh_need(parent_id, name, attributes, data.len() as u64), true, |fs| {
            own.made = None;
            own.commit = None;
            own.made = Some(fs.replace_fresh_once(parent_id, name, attributes, data)?);
            fs.own_commit(&mut own.commit)
        })
    }

    /// UNAFSPERMIT (SR10262, review A1): the room [`replace_fresh`](Self::replace_fresh) of `data_len` bytes under these
    /// names and attributes asks for, in blocks as [`free_blocks`](Self::free_blocks) counts them: the very number the
    /// verb's own room check uses, so a list of versions that frees `replace_fresh_room - free_blocks` is not refused for
    /// being short. It is an upper bound (measured up to 5 blocks over what a small save takes). It holds for the
    /// volume as it is now: any commit in between can change it. Read only. `NotADirectory` for a parent that is not one.
    pub fn replace_fresh_room(
        &mut self,
        parent_id: u64,
        name: &str,
        attributes: &BTreeMap<String, AttributeValue>,
        data_len: u64,
    ) -> Result<u64, FileSystemError> {
        self.read_gate()?;
        if self.read_inode(parent_id)?.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        self.replace_fresh_need(parent_id, name, attributes, data_len)
    }

    /// UNAFSPERMIT (SR10262, R3-B1(a), condition 1): `replace_fresh`'s room charge, an upper bound of the blocks the op
    /// takes, read off the committed tree: the data blocks, [`ROOM_MARGIN_REPLACE_FRESH`], every spilled attribute
    /// ([`attr_spills`], its `codec` bytes), the new inode's own extent spill (its inline room after its inline
    /// attributes, at worst one extent per data block), the carried ring's store (the old inode's ring plus the
    /// replaced contents, R3-C-1) and the parent directory's rewrite (its record plus the new entry; metadata that the
    /// op allocates after its data).
    fn replace_fresh_need(
        &mut self,
        parent_id: u64,
        name: &str,
        attributes: &BTreeMap<String, AttributeValue>,
        data_len: u64,
    ) -> Result<u64, FileSystemError> {
        let blocks = |n: usize| (n as u64).div_ceil(BLOCK_SIZE);
        let data_blocks = data_len.div_ceil(BLOCK_SIZE);
        let mut need = data_blocks.saturating_add(ROOM_MARGIN_REPLACE_FRESH);
        let mut stub = Inode::new(0, FileKind::File);
        stub.parent = parent_id;
        stub.name = Some(String::from(name));
        let any = Extent { logical_offset: u64::MAX, physical_block: u64::MAX, length: u64::MAX };
        for (key, value) in attributes {
            if attr_spills(value) {
                let n = blocks(crate::codec::serialize(value)?.len());
                need = need.saturating_add(n);
                stub.large_attributes.insert(key.clone(), alloc::vec![any.clone(); n.max(1) as usize]);
            } else {
                stub.attributes.insert(key.clone(), value.clone());
            }
        }
        let parent = self.read_inode(parent_id)?;
        if parent.kind != FileKind::Directory {
            return Ok(need);
        }
        let entry = DirEntry { name: String::from(name), inode_id: u64::MAX, kind: FileKind::File };
        let entry_len = crate::codec::serialize(&alloc::vec![entry])?.len();
        need = need.saturating_add(blocks((parent.size as usize).saturating_add(entry_len)).saturating_add(1));
        let entries = self.ls(parent_id)?;
        let mut vt_extra = 0usize;
        if let Some(e) = entries.iter().find(|e| e.name == name && e.kind == FileKind::File) {
            let old = self.read_doomed(e.inode_id)?;
            let mut ring = if old.unread { Vec::new() } else { versions::decode_ring(&old.versions)? };
            if self.versioning && (old.size > 0 || !old.chunks.is_empty()) {
                ring.push(versions::VersionEntry { seq: u64::MAX, mtime: 0, size: old.size, kept: 0, extents: old.chunks.clone() });
            }
            if !ring.is_empty() {
                let rb = blocks(versions::encode_ring(&ring).len());
                need = need.saturating_add(rb);
                vt_extra = 36usize.saturating_add(crate::inode::EXTENT_ENC_LEN.saturating_mul(rb as usize));
            }
        }
        let meta = if self.superblock.indexed() { stub.meta_bytes().len() + crate::inode::INODE_NS_LEN } else { 0 };
        let inline = stub.inline_extent_count_with(meta.saturating_add(vt_extra))?;
        let worst = data_blocks as usize;
        if worst > inline {
            let overflow = crate::codec::serialize(&alloc::vec![any; worst - inline])?.len();
            need = need.saturating_add(blocks(overflow));
        }
        Ok(need)
    }

    fn replace_fresh_once(
        &mut self,
        parent_id: u64,
        name: &str,
        attributes: &BTreeMap<String, AttributeValue>,
        data: &[u8],
    ) -> Result<(u64, Option<u64>), FileSystemError> {
        let parent = self.read_inode(parent_id)?;
        if parent.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        let mut entries = self.ls(parent_id)?;
        let old = entries.iter().position(|e| e.name == name);
        if let Some(pos) = old {
            if entries[pos].kind == FileKind::Directory {
                return Err(FileSystemError::IsADirectory);
            }
            self.entry_checked(parent_id, &entries[pos])?;
        }
        plain_name(name)?;
        // 1. The new inode, its attributes in its FIRST write (before any data block exists).
        let mut facts: Vec<IndexFact> = Vec::new();
        let new_id = self.create_file_with_attrs_inner(attributes, parent_id, name, &mut facts)?;
        facts.extend(self.name_facts(new_id, name)); // NAMEINDEX (B432)
        // 2. Its contents (data blocks; no version: the inode is empty).
        if !data.is_empty() {
            self.write_data_inner(new_id, 0, data)?;
        }
        // 3. The index: the old inode's facts out, the new one's in.
        let old_inode = match old {
            Some(pos) => {
                let old_id = entries[pos].inode_id;
                let inode = self.read_doomed(old_id)?;
                Some((inode, old_id))
            }
            None => None,
        };
        let removes = match &old_inode {
            Some((inode, old_id)) => self.unlink_facts(inode, *old_id, name)?,
            None => Vec::new(),
        };
        self.index_apply(&removes, &facts)?;
        // 4. THE LINK: the one directory record naming `name` rewritten once.
        match old {
            Some(pos) => {
                entries[pos].inode_id = new_id;
                entries[pos].kind = FileKind::File;
            }
            None => {
                entries.push(DirEntry { name: String::from(name), inode_id: new_id, kind: FileKind::File });
                entries.sort_by(|a, b| a.name.cmp(&b.name));
            }
        }
        let dir_data = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(parent_id, &dir_data)?;
        // 5. The old inode released AFTER the link, exactly as `unlink` releases one; same transaction. UNAFSPERMIT
        // (SR10262, R3-C-1): first its ring moves to the new inode and (versioning on) its contents become the newest
        // kept version there — their references move, so the release below frees neither.
        let old_id = old_inode.as_ref().map(|(_, id)| *id);
        if let Some((mut inode, old_id)) = old_inode {
            let keep = self.versioning;
            self.versions_carry(&mut inode, new_id, keep)?;
            self.release_inode(&inode, old_id)?;
        }
        Ok((new_id, old_id))
    }

    /// Read data from an Inode.
    pub fn read_data(
        &mut self,
        inode_id: u64,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        Self::read_data_via(
            &mut self.device,
            &self.fresh_held,
            self.superblock.block_count,
            &self.imap,
            inode_id,
            offset,
            length,
        )
    }

    /// Read data from a logical inode resolved through an EXPLICIT inode map —
    /// the shared body of the live [`read_data`](Self::read_data) and a
    /// [`SnapshotView`] read. Reads only; `imap == self.imap` gives the live
    /// object, a snapshot's frozen map gives the retained bytes.
    fn read_data_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        inode_id: u64,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, FileSystemError> {
        let inode = Self::read_inode_via(device, held, block_count, imap, inode_id)?;
        Self::read_from_extents_via(device, held, block_count, &inode.chunks, offset, length, inode.size)
    }

    /// Internal helper to read data from a specific ExtentList.
    ///
    /// `total_size` and the extent geometry are disk-derived, so everything
    /// here is bounded (BEFS-HARDEN): `total_size` against the volume span,
    /// the output allocation via `try_reserve_exact`, extent arithmetic via
    /// `checked_add`, extent targets against the volume, and hole fills in
    /// bulk runs.
    fn read_from_extents(
        &mut self,
        chunks: &ExtentList,
        offset: u64,
        length: u64,
        total_size: u64,
    ) -> Result<Vec<u8>, FileSystemError> {
        Self::read_from_extents_via(
            &mut self.device,
            &self.fresh_held,
            self.superblock.block_count,
            chunks,
            offset,
            length,
            total_size,
        )
    }

    /// The extent-walking read body, parameterized on the device and volume
    /// span rather than `&self` — so a [`SnapshotView`] reuses the exact same
    /// bounded reader (BEFS-HARDEN bounds are on `block_count`, disk-derived).
    fn read_from_extents_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        chunks: &ExtentList,
        offset: u64,
        length: u64,
        total_size: u64,
    ) -> Result<Vec<u8>, FileSystemError> {
        let volume_bytes = block_count.saturating_mul(BLOCK_SIZE);
        if total_size > volume_bytes {
            return Err(FileSystemError::CorruptVolume("data size exceeds volume"));
        }

        let available = total_size.saturating_sub(offset);
        let to_read_total = core::cmp::min(length, available);
        let to_read_capacity = usize::try_from(to_read_total)
            .map_err(|_| StorageError::AllocRefused(to_read_total))?;

        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(to_read_capacity)
            .map_err(|_| StorageError::AllocRefused(to_read_total))?;

        let mut read_so_far = 0;
        let mut current_offset = offset;

        while read_so_far < to_read_total {
            let mut physical_block = 0;
            let mut found = false;
            let mut next_start = u64::MAX;

            for extent in chunks {
                let extent_end = extent
                    .logical_offset
                    .checked_add(extent.length)
                    .ok_or(FileSystemError::CorruptVolume("extent span overflows"))?;
                if current_offset >= extent.logical_offset && current_offset < extent_end {
                    let offset_in_extent = current_offset - extent.logical_offset;
                    let block_idx = offset_in_extent / BLOCK_SIZE;
                    physical_block = extent
                        .physical_block
                        .checked_add(block_idx)
                        .ok_or(FileSystemError::CorruptVolume("extent target overflows"))?;
                    found = true;
                    break;
                }
                if extent.logical_offset > current_offset && extent.logical_offset < next_start {
                    next_start = extent.logical_offset;
                }
            }

            if !found {
                let remaining = to_read_total - read_so_far;
                let gap = core::cmp::min(remaining, next_start.saturating_sub(current_offset));
                buffer.resize(buffer.len() + gap as usize, 0);
                read_so_far += gap;
                current_offset += gap;
                continue;
            }

            if physical_block >= block_count {
                return Err(FileSystemError::CorruptVolume("extent points past volume"));
            }

            let block_offset = (current_offset % BLOCK_SIZE) as usize;
            let to_read = core::cmp::min(
                BLOCK_SIZE as usize - block_offset,
                (to_read_total - read_so_far) as usize,
            );

            let mut block_buf = alloc::vec![0u8; BLOCK_SIZE as usize];
            read_held(device, held, physical_block, &mut block_buf)?; // UNAFSWRITE2 (B844)

            buffer.extend_from_slice(&block_buf[block_offset..block_offset + to_read]);

            read_so_far += to_read as u64;
            current_offset += to_read as u64;
        }

        Ok(buffer)
    }

    // =====================================================================
    // Namespace
    // =====================================================================

    pub fn ls(&mut self, inode_id: u64) -> Result<Vec<DirEntry>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        Self::ls_via(
            &mut self.device,
            &self.fresh_held,
            self.superblock.block_count,
            &self.imap,
            inode_id,
        )
    }

    /// ENTRYNUMBER (SR10912): is the inode of entry `e` (name, number) of folder `dir` the one that name was given to? `child` = its record;
    /// `None` = it does not parse, and nothing speaks against the entry. No name leads to the volume's own inodes, nor a folder's to itself.
    /// From volume version 6 on an inode says its folder and its name: when it says another place, and is named there, the entry is wrong;
    /// when it is not, the inode's own words are the damaged ones, and `fsck --repair` puts them right.
    fn entry_stands(device: &mut D, held: &[(u64, Vec<u8>)], block_count: u64, imap: &[u64], dir: u64, e: (&str, u64), child: Option<&Inode>) -> Result<bool, FileSystemError> {
        let (name, id) = e;
        if id < crate::superblock::FIRST_USER_INODE_ID || id == dir {
            return Ok(false);
        }
        let Some(c) = child else { return Ok(true) };
        let called = |n: &str| c.name.as_deref().is_none_or(|own| own == n);
        if c.parent == 0 || c.unread || (c.parent == dir && called(name)) {
            return Ok(true);
        }
        let mut list = |folder: u64| match Self::ls_via(device, held, block_count, imap, folder) {
            Err(e) if crate::fsck::of_the_record(&e) || matches!(e, FileSystemError::NotADirectory | FileSystemError::NotFound) => Ok(Vec::new()),
            r => r,
        };
        // Named where it says; or a second entry has this name, and a damaged name looks like that one's.
        let there = list(c.parent)?.iter().any(|o| o.inode_id == id && called(&o.name) && (c.parent != dir || o.name != name));
        Ok(!there && list(dir)?.iter().filter(|o| o.name == name).count() < 2)
    }

    fn entry_right(&mut self, dir: u64, e: &DirEntry) -> Result<bool, FileSystemError> {
        if e.inode_id < crate::superblock::FIRST_USER_INODE_ID {
            return Ok(false);
        }
        let child = match self.read_inode(e.inode_id) {
            Err(x) if crate::fsck::of_the_record(&x) => None,
            r => Some(r?),
        };
        Ok(child.as_ref().is_none_or(|c| c.kind == e.kind)
            && Self::entry_stands(&mut self.device, &self.fresh_held, self.superblock.block_count, &self.imap, dir, (&e.name, e.inode_id), child.as_ref())?)
    }

    /// ENTRYNUMBER (SR10912): asked before a verb changes or releases the inode of an entry. A refusal has changed nothing.
    fn entry_checked(&mut self, dir: u64, e: &DirEntry) -> Result<(), FileSystemError> {
        if self.entry_right(dir, e)? { Ok(()) } else { Err(WRONG_ENTRY) }
    }

    /// List a directory resolved through an EXPLICIT inode map — the shared
    /// body of live [`ls`](Self::ls) and a [`SnapshotView`] listing.
    fn ls_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        inode_id: u64,
    ) -> Result<Vec<DirEntry>, FileSystemError> {
        let inode = Self::read_inode_via(device, held, block_count, imap, inode_id)?;
        if inode.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        if inode.size == 0 {
            unlisted(&inode)?;
            return Ok(Vec::new());
        }
        let data = Self::read_data_via(device, held, block_count, imap, inode_id, 0, inode.size)?;
        crate::codec::whole_list(&data)?.ok_or(SHORT_LIST)
    }

    /// DIRFIND (LEDGER SR10886): the first entry called `name` in a folder, as its inode's logical id: the bytes [`ls_via`](Self::ls_via) reads,
    /// every entry looked at and refused for the same damage, but no `String` made of any (a folder of 3,816 files took 28 ms).
    fn find_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        inode: &Inode,
        name: &str,
    ) -> Result<Option<u64>, FileSystemError> {
        use crate::codec::{CodecError, Decode, ListName, Reader, MAX_RECORD_BYTES};
        let inode_id = inode.id;
        if inode.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        if inode.size == 0 {
            unlisted(&inode)?;
            return Ok(None);
        }
        let data = Self::read_data_via(device, held, block_count, imap, inode_id, 0, inode.size)?;
        let mut r = Reader::new(&data, MAX_RECORD_BYTES, DirEntry::LIST_NAME);
        let mut found = None;
        for _ in 0..r.len(DirEntry::LIST_FIELD, DirEntry::MIN_LEN).map_err(CodecError::from)? {
            let is = r.text("DirEntry.name").map_err(CodecError::from)? == name;
            let id = r.u64("DirEntry.inode_id").map_err(CodecError::from)?;
            FileKind::decode_field(&mut r, "DirEntry.kind").map_err(CodecError::from)?;
            if is && found.is_none() {
                found = Some(id);
            }
        }
        if found.is_none() && r.position() != data.len() {
            return Err(SHORT_LIST); // FSCKFREE (SR10912): not in what can be read of the list: not known to be absent
        }
        Ok(found)
    }

    /// MEMROOM (SBRKCEIL D1): [`ls`](Self::ls) one entry at a time. The blob is read in 64 KiB pieces and
    /// decoded with a carry for an entry that straddles two; `visit(name, kind)` returns true to stop. No
    /// `Vec<DirEntry>` and no buffer sized by the directory: the carry holds one piece plus at most one
    /// entry (an entry over the record budget is the decode's own `LimitExceeded`), reserved fallibly.
    pub fn ls_visit(
        &mut self,
        inode_id: u64,
        mut visit: impl FnMut(&str, FileKind) -> bool,
    ) -> Result<(), FileSystemError> {
        use crate::codec::{Decode, DecodeErrorKind, Reader, MAX_RECORD_BYTES};
        const PIECE: u64 = 64 * 1024;
        self.read_gate()?; // as `ls`: the committed tree only
        let bc = self.superblock.block_count;
        let inode = Self::read_inode_via(&mut self.device, &self.fresh_held, bc, &self.imap, inode_id)?;
        if inode.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        if inode.size == 0 {
            unlisted(&inode)?;
            return Ok(());
        }
        let mut buf: Vec<u8> = Vec::new();
        let mut at = 0u64; // blob bytes read so far
        let mut left: Option<u64> = None; // entries still to visit, once the count is read
        loop {
            let mut p = 0usize;
            loop {
                if left.is_none() {
                    if buf.len() - p < 8 {
                        break;
                    }
                    let n = u64::from_le_bytes(buf[p..p + 8].try_into().map_err(|_| FileSystemError::CorruptVolume("dir count"))?);
                    // `Reader::len`'s claim: n entries of at least MIN_LEN bytes must fit the blob.
                    if n.saturating_mul(DirEntry::MIN_LEN as u64) > inode.size - 8 {
                        return Err(FileSystemError::CorruptVolume("dir entry count exceeds the blob"));
                    }
                    left = Some(n);
                    p += 8;
                }
                if left == Some(0) {
                    return if at >= inode.size && p == buf.len() { Ok(()) } else if at >= inode.size || p < buf.len() { Err(SHORT_LIST) } else { break };
                }
                let mut r = Reader::new(&buf[p..], MAX_RECORD_BYTES, "DirEntry");
                match DirEntry::decode(&mut r) {
                    Ok(e) => {
                        p += r.position();
                        left = left.map(|n| n - 1);
                        if visit(&e.name, e.kind) {
                            return Ok(());
                        }
                    }
                    Err(e) if matches!(e.kind, DecodeErrorKind::Truncated { .. }) && at < inode.size => break,
                    Err(e) => return Err(crate::codec::CodecError::from(e).into()),
                }
            }
            if at >= inode.size {
                return Err(FileSystemError::CorruptVolume("dir blob ends inside its count"));
            }
            buf.drain(..p);
            let piece = Self::read_from_extents_via(&mut self.device, &self.fresh_held, bc, &inode.chunks, at, PIECE, inode.size)?;
            if piece.is_empty() {
                return Err(FileSystemError::CorruptVolume("dir blob read short"));
            }
            at += piece.len() as u64;
            buf.try_reserve(piece.len()).map_err(|_| StorageError::AllocRefused(piece.len() as u64))?;
            buf.extend_from_slice(&piece);
        }
    }

    pub fn mkdir(&mut self, parent_id: u64, name: String) -> Result<u64, FileSystemError> {
        self.txn_guard(|fs| fs.mkdir_staged(parent_id, name))
    }

    fn mkdir_staged(&mut self, parent_id: u64, name: String) -> Result<u64, FileSystemError> {
        self.add_entry(parent_id, name, FileKind::Directory)
    }

    pub fn create_file(&mut self, parent_id: u64, name: String) -> Result<u64, FileSystemError> {
        self.txn_guard(|fs| fs.create_file_staged(parent_id, name))
    }

    fn create_file_staged(&mut self, parent_id: u64, name: String) -> Result<u64, FileSystemError> {
        self.add_entry(parent_id, name, FileKind::File)
    }

    /// Bulk create+write path: stage many new files under ONE parent
    /// directory and land them in a SINGLE transaction. This is the vectored
    /// create/write API the VAIRE-2 baseline found missing. Where N individual
    /// `create_file` + `write_data` + M × `set_attribute` calls each
    /// re-serialize the parent directory and the attribute catalog and flip the
    /// root once per file (the 242-flip cold-sync regime — 97 % of the wall),
    /// this reads the parent directory once, folds every file's attributes into
    /// its creation inode write, appends all catalog entries in one pass, and
    /// rewrites the parent directory and catalog exactly ONCE.
    ///
    /// **Transaction shape.** Every staged create/write becomes visible
    /// together at the batch's single commit, or none does. With autocommit ON
    /// (default) the whole batch is one root flip; with autocommit OFF the batch
    /// stages into the caller's larger transaction and does not commit — the way
    /// a whole-tree sync drives many `create_files_batch` calls (one per
    /// directory) under a single outer [`commit`](Self::commit). Either way a
    /// power cut between staging and the flip leaves the mounted image at
    /// exactly the last committed root.
    ///
    /// **Failure = unwind to the committed root.** On ANY error mid-batch (a
    /// name collision, a full volume, an oversized inode) the whole batch is
    /// unwound via [`Self::txn_unwind`], which reloads ground truth from the
    /// committed root on disk — no partial file, name, or catalog entry
    /// survives, and the mount is closed to writes if even the reload fails
    /// (the K8b thaw-unwind precedent). NOTE: with autocommit OFF this unwinds
    /// the caller's ENTIRE outer transaction — everything staged since the last
    /// commit is discarded, not just this batch. There is no partial-commit-
    /// then-recover; a whole-tree sync that fails mid-way restarts from the
    /// last committed root by design. A name already present in the parent, or
    /// duplicated WITHIN the batch, fails closed with
    /// [`FileSystemError::FileExists`]; the mounted image is a true no-op.
    ///
    /// **Snapshots compose.** A `snapshot_create` taken AFTER a batch retains
    /// the whole batch (one commit = one atomic root); refcount/reclaim
    /// accounting is identical to the per-op path because the batch drives the
    /// same CoW primitives (`create_inode` / `write_data` / directory + catalog
    /// rewrites) — only the transaction boundary and metadata-churn are batched.
    ///
    /// Every child is a `File`. Returns the new logical inode ids in the order
    /// the files were supplied.
    pub fn create_files_batch(
        &mut self,
        parent_id: u64,
        files: Vec<BatchFile>,
    ) -> Result<Vec<u64>, FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        let ids = match self.create_files_batch_inner(parent_id, files) {
            Ok(ids) => ids,
            Err(e) => {
                self.txn_unwind();
                return Err(e);
            }
        };
        // An empty batch stages nothing — a true no-op, no root flip.
        if ids.is_empty() {
            return Ok(ids);
        }
        if let Err(e) = self.maybe_commit() {
            self.txn_unwind();
            return Err(e);
        }
        Ok(ids)
    }

    /// Stage the batch into the current transaction WITHOUT committing or
    /// unwinding — the fallible body of [`create_files_batch`](Self::create_files_batch),
    /// which owns the commit/unwind envelope.
    fn create_files_batch_inner(
        &mut self,
        parent_id: u64,
        files: Vec<BatchFile>,
    ) -> Result<Vec<u64>, FileSystemError> {
        let parent_inode = self.read_inode(parent_id)?;
        if parent_inode.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }

        if files.is_empty() {
            return Ok(Vec::new());
        }

        let mut entries = self.ls(parent_id)?;

        // Every file's index facts are collected and applied ONCE below (one
        // catalog-record rewrite for the whole batch on v6, one flat-list
        // rewrite on v3–v5).
        let mut facts: Vec<IndexFact> = Vec::new();

        let mut new_ids = Vec::with_capacity(files.len());
        for f in files {
            // Collision check covers both existing names and earlier files in
            // THIS batch (already pushed into `entries`); a hit unwinds to a
            // true no-op via the caller.
            if entries.iter().any(|e| e.name == f.name) {
                return Err(FileSystemError::FileExists);
            }
            plain_name(&f.name)?;
            let id = self.create_file_with_attrs_inner(&f.attributes, parent_id, &f.name, &mut facts)?;
            facts.extend(self.name_facts(id, &f.name)); // NAMEINDEX (B432)
            if !f.data.is_empty() {
                self.write_data_inner(id, 0, &f.data)?;
            }
            entries.push(DirEntry {
                name: f.name,
                inode_id: id,
                kind: FileKind::File,
            });
            new_ids.push(id);
        }

        // ONE parent-directory rewrite for the whole batch.
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let dir_data = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(parent_id, &dir_data)?;

        // ONE index application for the whole batch.
        self.index_apply(&[], &facts)?;

        Ok(new_ids)
    }

    /// Create one `File` inode with its attributes folded into a SINGLE inode
    /// write, appending each attribute's catalog entry to `catalog` (which the
    /// batch rewrites once). Small attributes ride inline; large ones spill to
    /// fresh extents — the same split [`set_attribute`](Self::set_attribute)
    /// makes. Stages only; the caller commits.
    fn create_file_with_attrs_inner(
        &mut self,
        attributes: &BTreeMap<String, AttributeValue>,
        parent_id: u64,
        name: &str,
        facts: &mut Vec<IndexFact>,
    ) -> Result<u64, FileSystemError> {
        let id = self.imap.len() as u64;
        if (id + 1).div_ceil(IMAP_ENTRIES_PER_LEAF) > self.imap_max_leaves() {
            return Err(FileSystemError::NoSpace);
        }
        self.imap.push(0);
        self.imap_touch(id);

        let mut inode = Inode::new(id, FileKind::File);
        inode.parent = parent_id;
        inode.name = Some(String::from(name));
        self.stamp_all(&mut inode);
        for (key, value) in attributes {
            if attr_spills(value) { // UNAFSPERMIT (SR10262): the one spill test the room charge reads too
                let data = crate::codec::serialize(value)?;
                let extents = self.allocate_and_write_extents(&data)?;
                inode.large_attributes.insert(key.clone(), extents);
            } else {
                inode.attributes.insert(key.clone(), value.clone());
            }
            facts.push(IndexFact::new(key, value, id));
        }
        self.write_inode(&inode)?;
        Ok(id)
    }

    /// Resolves a path string to an Inode ID.
    pub fn resolve_path(&mut self, path: &str) -> Result<u64, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        Self::resolve_path_via(
            &mut self.device,
            &self.fresh_held,
            self.superblock.block_count,
            &self.imap,
            self.superblock.root_inode,
            path,
        )
    }

    /// Resolve a path through an EXPLICIT inode map — the shared body of live
    /// [`resolve_path`](Self::resolve_path) and a [`SnapshotView`] lookup.
    fn resolve_path_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        root_inode: u64,
        path: &str,
    ) -> Result<u64, FileSystemError> {
        let path = path.trim_start_matches('/');
        if path.is_empty() {
            return Ok(root_inode);
        }

        let parts: Vec<&str> = path.split('/').collect();
        let mut current_id = root_inode;
        let mut folder: Option<Inode> = None;

        for part in parts {
            if part.is_empty() {
                continue;
            }

            let dir = match folder.take() {
                Some(i) => i,
                None => Self::read_inode_via(device, held, block_count, imap, current_id)?,
            };
            let next = Self::find_via(device, held, block_count, imap, &dir, part)?.ok_or(FileSystemError::RootMissing)?;
            // READSIDEFIX (LEDGER SR10249, F4): a name that EXISTS in its directory and names an inode the map does not
            // hold is DAMAGE, never absence — read later it would be `NotFound` and every caller (the kernel's
            // `native_miss`, `/system/USERS.DAT`) would take it for "no such file". Decided here, the one lookup.
            if imap.get(next as usize).copied().unwrap_or(0) == 0 {
                return Err(FileSystemError::CorruptVolume("directory entry names an inode not in the map"));
            }
            // ENTRYNUMBER (SR10912): one read more for a path, that of the object itself.
            folder = match Self::read_inode_via(device, held, block_count, imap, next) {
                Err(e) if crate::fsck::of_the_record(&e) => None, // it can still be named, to be taken away
                r => Some(r?),
            };
            if !Self::entry_stands(device, held, block_count, imap, current_id, (part, next), folder.as_ref())? {
                return Err(WRONG_ENTRY);
            }
            current_id = next;
        }

        Ok(current_id)
    }

    /// Create a named child (file or directory) under `parent_id` — the new
    /// inode AND the parent-directory rewrite land in ONE transaction, so a
    /// power cut leaves both or neither (under the device contract and S, [`Doubt`]).
    fn add_entry(
        &mut self,
        parent_id: u64,
        name: String,
        kind: FileKind,
    ) -> Result<u64, FileSystemError> {
        let parent_inode = self.read_inode(parent_id)?;
        if parent_inode.kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }

        let mut entries = self.ls(parent_id)?;

        if entries.iter().any(|e| e.name == name) {
            return Err(FileSystemError::FileExists);
        }
        plain_name(&name)?;

        let new_id = self.create_inode_inner(kind, BTreeMap::new(), parent_id, Some(&name))?;
        let name_facts = self.name_facts(new_id, &name); // NAMEINDEX (B432): the core stamps the name, never a caller
        self.index_apply(&[], &name_facts)?;

        entries.push(DirEntry {
            name,
            inode_id: new_id,
            kind,
        });
        entries.sort_by(|a, b| a.name.cmp(&b.name));

        let data = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(parent_id, &data)?;
        self.maybe_commit()?;

        Ok(new_id)
    }

    // =====================================================================
    // Attribute engine
    // =====================================================================

    pub fn set_attribute(
        &mut self,
        inode_id: u64,
        key: String,
        value: AttributeValue,
    ) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| fs.set_attribute_staged(inode_id, key, value))
    }

    /// UNLINKRING-SAVE (SR10262, review N2): attributes set (`Some`) or removed (`None`; an absent one is no error) inside the
    /// caller's transaction, no commit of their own.
    fn set_rows(&mut self, inode_id: u64, rows: &[(String, Option<AttributeValue>)]) -> Result<(), FileSystemError> {
        for (key, value) in rows {
            match value {
                Some(v) => self.set_attribute_once(inode_id, key, v)?,
                None => match self.remove_attribute_once(inode_id, key) {
                    Err(FileSystemError::AttributeNotFound) => {}
                    r => r?,
                },
            }
        }
        Ok(())
    }

    fn set_attribute_staged(&mut self, inode_id: u64, key: String, value: AttributeValue) -> Result<(), FileSystemError> {
        self.set_attribute_once(inode_id, &key, &value)?;
        self.maybe_commit()?;

        #[cfg(feature = "std")]
        {
            let msg = SMessage::FileEvent {
                path: format!("inode:{}", inode_id),
                event: format!("AttributeSet:{}", key),
            };
            let _ = self.publish("system/fs/change", msg);
        }
        Ok(())
    }

    fn set_attribute_once(&mut self, inode_id: u64, key: &str, value: &AttributeValue) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(inode_id)?;

        // The value being replaced (if any) leaves the index: read it BEFORE
        // its spilled extents are released.
        let old = self.old_value(&inode, key)?;

        if let Some(extents) = inode.large_attributes.remove(key) {
            self.decref_extents(&extents);
        }

        let is_large = match value {
            AttributeValue::Vector(v) => v.len() > 64, // > 256 bytes
            AttributeValue::Blob(b) => b.len() > 256,
            AttributeValue::String(s) => s.len() > 256,
            _ => false,
        };

        if is_large {
            let data = crate::codec::serialize(value)?;
            let extents = self.allocate_and_write_extents(&data)?;
            inode.large_attributes.insert(String::from(key), extents);
            inode.attributes.remove(key);
        } else {
            inode.attributes.insert(String::from(key), value.clone());
            inode.large_attributes.remove(key);
        }
        self.stamp_meta(&mut inode);

        self.write_inode(&inode)?;
        let removes: Vec<IndexFact> = old
            .iter()
            .map(|v| IndexFact::new(key, v, inode_id))
            .collect();
        self.index_apply(&removes, &[IndexFact::new(key, value, inode_id)])
    }

    pub fn get_attribute(
        &mut self,
        inode_id: u64,
        key: &str,
    ) -> Result<Option<AttributeValue>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let found = Self::get_attribute_via(
            &mut self.device,
            &self.fresh_held,
            self.superblock.block_count,
            &self.imap,
            inode_id,
            key,
        )?;
        if found.is_none() && is_access_row(key) {
            self.read_inode(inode_id)?.row(key)?; // ROWDOUBT (SR10913): of an inode not read whole, a doubt and not "none"
        }
        Ok(found)
    }

    /// Read one attribute of an inode resolved through an EXPLICIT inode map —
    /// the shared body of live [`get_attribute`](Self::get_attribute) and a
    /// [`SnapshotView`] attribute read (attrs AS-OF the snapshot).
    fn get_attribute_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        imap: &[u64],
        inode_id: u64,
        key: &str,
    ) -> Result<Option<AttributeValue>, FileSystemError> {
        let inode = Self::read_inode_via(device, held, block_count, imap, inode_id)?;

        if let Some(val) = inode.attributes.get(key) {
            return Ok(Some(val.clone()));
        }

        if let Some(extents) = inode.large_attributes.get(key) {
            let total_size = checked_extent_total(extents)?;
            let data = Self::read_from_extents_via(device, held, block_count, extents, 0, total_size, total_size)?;
            let val: AttributeValue = crate::codec::deserialize(&data)
                .map_err(|_| FileSystemError::InvalidAttributeData)?;
            return Ok(Some(val));
        }

        Ok(None)
    }

    // =====================================================================
    // Mutation engine — under CoW every op below is ONE transaction: all of
    // its rewrites become visible at a single root flip, or none do. The
    // pre-K8 crash windows (unindexed-but-named, named-in-neither-directory,
    // leaked extents) are gone by construction.
    // =====================================================================

    /// Remove `name` from directory `parent_id`: the directory entry, every
    /// catalog index entry for the inode, the inode's data and spilled-
    /// attribute blocks, its inode block, and its inode-map slot all go —
    /// atomically, at the transaction's root flip. Returns the freed
    /// (logical) inode id.
    ///
    /// Only `File` and `Symlink` entries can be unlinked; a directory is
    /// refused with [`FileSystemError::IsADirectory`].
    ///
    /// # Open-handle semantics (honest note)
    /// unafs has no open-file table — callers address files by inode id.
    /// `unlink` invalidates the id immediately: later calls with the stale id
    /// fail with `NotFound` (the map slot is cleared; logical ids are never
    /// recycled, so a stale id can never alias a NEW file).
    pub fn unlink(&mut self, parent_id: u64, name: &str) -> Result<u64, FileSystemError> {
        self.txn_guard(|fs| fs.unlink_staged(parent_id, name))
    }

    fn unlink_staged(&mut self, parent_id: u64, name: &str) -> Result<u64, FileSystemError> {
        let mut entries = self.ls(parent_id)?;
        let pos = entries
            .iter()
            .position(|e| e.name == name)
            .ok_or(FileSystemError::NotFound)?;
        if entries[pos].kind == FileKind::Directory {
            return Err(FileSystemError::IsADirectory);
        }
        self.entry_checked(parent_id, &entries[pos])?;
        let inode_id = entries[pos].inode_id;

        // Read the doomed inode up front.
        let inode = self.read_doomed(inode_id)?;

        // 1. Scrub the attribute index (by the inode's own keys) and the name index.
        let removes = self.unlink_facts(&inode, inode_id, name)?;
        self.index_apply(&removes, &[])?;

        // 2. Unhook the name.
        entries.remove(pos);
        let dir_data = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(parent_id, &dir_data)?;

        // 3. Release everything the inode owned. The frozen view keeps the
        //    old tree intact until the flip.
        self.release_inode(&inode, inode_id)?;

        self.maybe_commit()?;

        #[cfg(feature = "std")]
        {
            let msg = SMessage::FileEvent {
                path: format!("inode:{}", inode_id),
                event: format!("Unlinked:{}", name),
            };
            let _ = self.publish("system/fs/change", msg);
        }

        Ok(inode_id)
    }

    /// UNAFSREPLACE (SR10243): `unlink`'s step 1 — the index facts a named inode takes with it (its attribute facts and
    /// the name's facts). Shared by [`unlink`](Self::unlink) and [`replace_fresh`](Self::replace_fresh).
    fn unlink_facts(&mut self, inode: &Inode, inode_id: u64, name: &str) -> Result<Vec<IndexFact>, FileSystemError> {
        let mut removes = self.facts_of(inode)?;
        removes.extend(self.name_facts(inode_id, name)); // NAMEINDEX (B432)
        Ok(removes)
    }

    /// UNAFSREPLACE (SR10243): `unlink`'s step 3, moved here verbatim — release everything the inode owned (its spilled
    /// attributes, its data, its versions, its spill index, its inode block) and clear its inode-map slot. Stages only;
    /// the frozen view keeps the committed tree's blocks until the flip. Shared by [`unlink`](Self::unlink) and
    /// [`replace_fresh`](Self::replace_fresh), so a replaced inode is released exactly as an unlinked one.
    ///
    /// FSCKFREE (SR10912): of an inode that was not read whole only its own block is released. The rest stays counted until a
    /// repair, on a volume where every other record is read whole, shows that nobody owns it.
    fn release_inode(&mut self, inode: &Inode, inode_id: u64) -> Result<(), FileSystemError> {
        if inode.unread {
            let pb = self.imap.get(inode_id as usize).copied().unwrap_or(0);
            if pb != 0 {
                self.free_block(pb);
            }
            self.imap_clear(inode_id);
            return self.ledger_forget(inode_id);
        }
        for extents in inode.large_attributes.values() {
            self.decref_extents(extents);
        }
        self.decref_extents(&inode.chunks);
        self.versions_release(inode)?; // FILEVERSIONS (B714): its versions go with it (the ring's storage goes with the inode block below)
        let pb = self.imap.get(inode_id as usize).copied().unwrap_or(0);
        if pb != 0 {
            // Release the inode's indirect (extent-spill) blocks before the
            // inode block itself — otherwise a spilled file's overflow storage
            // would leak on unlink.
            let index = self.inode_index_extents_at(pb)?;
            self.decref_extents(&index);
            self.free_block(pb);
        }
        self.imap_clear(inode_id);
        Ok(())
    }

    /// RMDIR (SO18): remove the EMPTY directory `name` from directory
    /// `parent_id` — the directory entry, the child's own (empty) entry-list
    /// blocks, its spilled attributes, its inode block and its inode-map slot,
    /// all in ONE CoW transaction, exactly as [`unlink`](Self::unlink) does for
    /// a file. Returns the freed (logical) inode id.
    ///
    /// # Why this is `unlink`'s twin and not a new mechanism
    /// A UnaFS directory IS an object with a serialized `Vec<DirEntry>` for its
    /// data; nothing about unhooking its NAME differs from unhooking a file's.
    /// The only thing `unlink` could not decide is whether removing it is
    /// SAFE, so it refused every directory unconditionally
    /// ([`IsADirectory`](FileSystemError::IsADirectory)). This verb answers
    /// that question — the directory must be EMPTY — and then runs the same
    /// removal. There is no orphan window: the emptiness test and the removal
    /// are both inside the one transaction that the closing
    /// [`maybe_commit`](Self::maybe_commit) flips.
    ///
    /// # Refusals
    /// * [`NotFound`](FileSystemError::NotFound) — no such name in `parent_id`.
    /// * [`NotADirectory`](FileSystemError::NotADirectory) — the name is a file
    ///   or a symlink (use [`unlink`](Self::unlink)).
    /// * [`DirectoryNotEmpty`](FileSystemError::DirectoryNotEmpty) — the child
    ///   still holds entries. Recursion is a CALLER's verb (`rm -r` composes
    ///   `read_dir` + `unlink` + this one); the primitive removes exactly one
    ///   empty directory so a half-walked tree can never be half-deleted here.
    /// * [`IsADirectory`](FileSystemError::IsADirectory) — the target is the
    ///   VOLUME ROOT. The root has no parent entry to unhook and the superblock
    ///   names it, so it is unremovable by construction; the guard is kept
    ///   anyway because a corrupt parent listing could otherwise name it.
    ///
    /// # Open-handle semantics
    /// Identical to [`unlink`](Self::unlink): the id is invalidated at once and
    /// logical ids are never recycled, so a stale id can never alias a new
    /// object.
    ///
    /// # ACL
    /// Deliberately NOT evaluated here, exactly as `unlink` does not evaluate
    /// it: the U6 `owner`/`grants:<principal>` rows are attributes this crate
    /// stores but does not interpret, and the ONE write-side evaluator lives in
    /// the kernel VFS adapter (`fs/vfs.rs::native_write_authz`), which authorizes
    /// BEFORE calling this. A second copy of the rule here is how two divergent
    /// ACLs happen.
    pub fn rmdir(&mut self, parent_id: u64, name: &str) -> Result<u64, FileSystemError> {
        self.txn_guard(|fs| fs.rmdir_staged(parent_id, name))
    }

    fn rmdir_staged(&mut self, parent_id: u64, name: &str) -> Result<u64, FileSystemError> {
        let mut entries = self.ls(parent_id)?;
        let pos = entries
            .iter()
            .position(|e| e.name == name)
            .ok_or(FileSystemError::NotFound)?;
        if entries[pos].kind != FileKind::Directory {
            return Err(FileSystemError::NotADirectory);
        }
        self.entry_checked(parent_id, &entries[pos])?;
        let inode_id = entries[pos].inode_id;
        if inode_id == self.superblock.root_inode {
            return Err(FileSystemError::IsADirectory);
        }

        // EMPTINESS IS PROVEN, NOT ASSUMED FROM `size`. A directory that once
        // held entries and had them all removed carries a non-zero `size` (the
        // serialized EMPTY vector), so a `size == 0` test would refuse a
        // legitimately empty directory. `ls` is the one reader that answers the
        // question the verb actually asks.
        if !self.ls(inode_id)?.is_empty() {
            return Err(FileSystemError::DirectoryNotEmpty);
        }

        // From here down this is `unlink`'s body verbatim, on a directory inode.
        let inode = self.read_inode(inode_id)?;

        // 1. Scrub the attribute index (a directory carries owner/grants rows) and the name index.
        let mut removes = self.facts_of(&inode)?;
        removes.extend(self.name_facts(inode_id, name)); // NAMEINDEX (B432)
        self.index_apply(&removes, &[])?;

        // 2. Unhook the name from the parent.
        entries.remove(pos);
        let dir_data = crate::codec::serialize(&entries)?;
        self.rewrite_data_inner(parent_id, &dir_data)?;

        // 3. Release everything the inode owned — including the blocks holding
        //    its own (now empty) entry list.
        self.release_inode(&inode, inode_id)?;

        self.maybe_commit()?;

        #[cfg(feature = "std")]
        {
            let msg = SMessage::FileEvent {
                path: format!("inode:{}", inode_id),
                event: format!("DirRemoved:{}", name),
            };
            let _ = self.publish("system/fs/change", msg);
        }

        Ok(inode_id)
    }

    /// Rename `old_name` in `parent_id` to `new_name` in `new_parent_id` —
    /// a same-directory rename when the parents match, a cross-directory
    /// move otherwise. Only directory entries change; the inode, its data,
    /// and the catalog (which keys on the stable logical id) are untouched.
    /// Both directory rewrites land in ONE transaction, so the pre-K8
    /// "in neither directory" crash window no longer exists.
    ///
    /// `new_name` must not already exist (`FileExists`; deliberate divergence
    /// from POSIX overwrite). Renaming an entry to its own name is a no-op
    /// `Ok`. Moving a DIRECTORY into itself or a descendant is refused with
    /// `DirectoryLoop`.
    pub fn rename(
        &mut self,
        parent_id: u64,
        old_name: &str,
        new_parent_id: u64,
        new_name: &str,
    ) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| fs.rename_staged(parent_id, old_name, new_parent_id, new_name))
    }

    fn rename_staged(&mut self, parent_id: u64, old_name: &str, new_parent_id: u64, new_name: &str) -> Result<(), FileSystemError> {
        if parent_id == new_parent_id && old_name == new_name {
            return Ok(());
        }
        let (_moved, _) = self.rename_once(parent_id, old_name, new_parent_id, new_name, None, &[])?;
        self.maybe_commit()?;
        #[cfg(feature = "std")]
        self.renamed_event(_moved, old_name, new_name);
        Ok(())
    }

    #[cfg(feature = "std")]
    fn renamed_event(&mut self, id: u64, old_name: &str, new_name: &str) {
        let msg = SMessage::FileEvent { path: format!("inode:{}", id), event: format!("Renamed:{}->{}", old_name, new_name) };
        let _ = self.publish("system/fs/change", msg);
    }

    /// The body [`rename`](Self::rename) and [`rename_over`](Self::rename_over) share, staged only: the entry moved, the
    /// inode's parent and name, the name facts. `over`: `None` = an existing `new_name` is `FileExists`; `Some(keep)` = an
    /// existing FILE there is replaced, its ring carried to the moved inode and, with `keep`, its contents added to it.
    /// Returns the moved inode id and the replaced one. The two entries are never the same one (the callers answer that).
    fn rename_once(
        &mut self,
        parent_id: u64,
        old_name: &str,
        new_parent_id: u64,
        new_name: &str,
        over: Option<bool>,
        rows: &[(String, Option<AttributeValue>)],
    ) -> Result<(u64, Option<u64>), FileSystemError> {
        plain_name(new_name)?;
        let same_dir = parent_id == new_parent_id;
        let mut src_entries = self.ls(parent_id)?;
        let pos = src_entries
            .iter()
            .position(|e| e.name == old_name)
            .ok_or(FileSystemError::NotFound)?;
        let moved = src_entries[pos].clone();
        self.entry_checked(parent_id, &moved)?;

        // `ls` also validates that the destination IS a directory.
        let taken = if same_dir {
            src_entries.iter().find(|e| e.name == new_name).cloned()
        } else {
            let dst_entries = self.ls(new_parent_id)?;
            dst_entries.into_iter().find(|e| e.name == new_name)
        };
        if let Some(d) = &taken {
            if over.is_none() {
                return Err(FileSystemError::FileExists);
            }
            match (moved.kind, d.kind) {
                (FileKind::File, FileKind::File) => {}
                (_, FileKind::Directory) => return Err(FileSystemError::IsADirectory),
                (FileKind::Directory, _) => return Err(FileSystemError::NotADirectory),
                _ => return Err(FileSystemError::NotFound), // a symlink on either side: no contents to keep or carry to
            }
        }
        if !same_dir
            && moved.kind == FileKind::Directory
            && (moved.inode_id == new_parent_id
                || self.is_descendant_of(new_parent_id, moved.inode_id)?)
        {
            return Err(FileSystemError::DirectoryLoop);
        }
        let replaced = match &taken {
            Some(d) => {
                self.entry_checked(new_parent_id, d)?;
                let inode = self.read_inode(d.inode_id)?;
                let facts = self.unlink_facts(&inode, d.inode_id, new_name)?;
                self.index_apply(&facts, &[])?;
                Some(inode)
            }
            None => None,
        };

        if same_dir {
            src_entries[pos].name = new_name.into();
            src_entries.retain(|e| e.name != new_name || e.inode_id == moved.inode_id);
            // Names are unique, so the order is the stable sort's, without its 4 KiB buffer on the stack (over 20 entries).
            src_entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
            let data = crate::codec::serialize(&src_entries)?;
            self.rewrite_data_inner(parent_id, &data)?;
        } else {
            src_entries.remove(pos);
            let src_data = crate::codec::serialize(&src_entries)?;
            self.rewrite_data_inner(parent_id, &src_data)?;

            let mut dst_entries = self.ls(new_parent_id)?;
            dst_entries.retain(|e| e.name != new_name);
            dst_entries.push(DirEntry {
                name: new_name.into(),
                inode_id: moved.inode_id,
                kind: moved.kind,
            });
            dst_entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
            let dst_data = crate::codec::serialize(&dst_entries)?;
            self.rewrite_data_inner(new_parent_id, &dst_data)?;
        }

        // v6: the moved inode's parent pointer + name follow it (same
        // transaction — a power cut leaves the old link or the new one).
        if self.superblock.indexed() {
            let mut inode = self.read_inode(moved.inode_id)?;
            inode.parent = new_parent_id;
            inode.name = Some(String::from(new_name));
            self.stamp_meta(&mut inode);
            self.write_inode(&inode)?;
        }
        if old_name != new_name {
            // NAMEINDEX (B432): the name facts follow the name, in the same transaction.
            let (gone, born) = (self.name_facts(moved.inode_id, old_name), self.name_facts(moved.inode_id, new_name));
            self.index_apply(&gone, &born)?;
        }
        self.set_rows(moved.inode_id, rows)?;
        // UNLINKRING-SAVE (SR10262): the replaced file released AFTER the link, its ring moved first (as `replace_fresh`).
        let old_id = replaced.as_ref().map(|i| i.id);
        if let Some(mut old) = replaced {
            self.versions_carry(&mut old, moved.inode_id, over == Some(true))?;
            let id = old.id;
            self.release_inode(&old, id)?;
        }
        Ok((moved.inode_id, old_id))
    }

    /// UNLINKRING-SAVE (SR10262): [`rename`](Self::rename) that may land ON an existing file, whose history the moved file
    /// INHERITS. In ONE transaction the entry `old_name` of `parent_id` becomes `new_name` of `new_parent_id`; when a file
    /// was there, its version ring moves to the moved inode, with `keep_version` its contents become the newest kept
    /// version, and its inode is released. With no such name this is `rename`. `Landed` / `Staged` carry the moved inode's
    /// id, which does not change; the replaced file's id is invalid from then on.
    ///
    /// ATTRIBUTES (review N2): the replaced file's go with its inode; the moved file keeps its own, changed by `rows` in this
    /// same transaction: `Some` sets one, `None` removes it (an absent one is no error). A caller whose access rows are
    /// attributes MUST pass them: the moved file inherits the replaced file's history, and a moved file with rows of its own,
    /// or none, would show that history to other people. `rows` apply whether or not `new_name` held a file. They publish no
    /// `AttributeSet` event (`std`), as [`set_attribute`](Self::set_attribute) does.
    ///
    /// A POWER CUT at any point leaves one of two states, whole: both names as they were, each with its own ring, or
    /// `new_name` holding the moved file with the ring that includes the replaced contents, and `old_name` gone. There is no
    /// state in which `new_name` is absent, or holds a file without the history it had. Under a permit the removal of the
    /// listed versions is a commit of its own before it ([`with_room_permit`](Self::with_room_permit)).
    ///
    /// The ring: the replaced file's entries keep their numbers. When the moved file has versions of its own, both rings
    /// become one, oldest number first (an entry whose number the moved file already uses gets a new one). Past the cap of 8
    /// the oldest go, counted in `versions_dropped`. `keep_version = false` is for a store that must not grow a history: the
    /// contents replaced are released, an existing ring is still carried.
    ///
    /// Room: metadata only (the directories, the inode, the ring), which may spend the metadata reserve, so it lands on a
    /// volume too full for data. When even that is short: `NotLanded` with `NoSpace`, both files as they were, unless the
    /// call runs inside [`with_room_permit`](Self::with_room_permit) and the listed versions make the room.
    ///
    /// Refusals (`NotLanded`): `NotFound` (no `old_name`; or a symlink on either side), `IsADirectory` (`new_name` is one),
    /// `NotADirectory` (a directory over a file), `DirectoryLoop`, `MustRemount`, `ReadOnly`. Onto its own name: `rows` are
    /// applied and nothing else changes, `Landed` (`Staged` with autocommit off).
    pub fn rename_over(
        &mut self,
        parent_id: u64,
        old_name: &str,
        new_parent_id: u64,
        new_name: &str,
        keep_version: bool,
        rows: &[(String, Option<AttributeValue>)],
    ) -> Replaced<u64> {
        let r = self.replace_txn(|fs, own| {
            fs.chunk = None; // as `replace_fresh`: a driver's chunk cursor never outlives into a replace
            if parent_id == new_parent_id && old_name == new_name {
                let entries = fs.ls(parent_id)?;
                let e = entries.iter().find(|e| e.name == old_name).ok_or(FileSystemError::NotFound)?;
                fs.entry_checked(parent_id, e)?;
                let id = e.inode_id;
                if rows.is_empty() {
                    own.made = Some((id, None));
                    own.commit = fs.autocommit.then_some(Landing::Landed); // nothing to commit
                    return Ok(());
                }
                return fs.nospace_room(|fs| fs.rename_over_need(parent_id, new_parent_id, new_name, old_name, rows), true, |fs| {
                    own.made = None;
                    own.commit = None;
                    fs.set_rows(id, rows)?;
                    own.made = Some((id, None));
                    fs.own_commit(&mut own.commit)
                });
            }
            fs.nospace_room(|fs| fs.rename_over_need(parent_id, new_parent_id, new_name, old_name, rows), true, |fs| {
                own.made = None;
                own.commit = None;
                own.made = Some(fs.rename_once(parent_id, old_name, new_parent_id, new_name, Some(keep_version), rows)?);
                fs.own_commit(&mut own.commit)
            })
        });
        #[cfg(feature = "std")]
        if let Replaced::Landed((id, old)) = &r {
            if let Some(old) = old {
                let msg = SMessage::FileEvent { path: format!("inode:{}", old), event: format!("Unlinked:{}", new_name) };
                let _ = self.publish("system/fs/change", msg);
            }
            if parent_id != new_parent_id || old_name != new_name {
                self.renamed_event(*id, old_name, new_name);
            }
        }
        r.map(|(id, _)| id)
    }

    /// UNLINKRING-SAVE (SR10262, review N1): the room [`rename_over`](Self::rename_over) of these names and rows asks for, in blocks as
    /// [`free_blocks`](Self::free_blocks) counts them: the very number the verb's own room check uses under a permit, as
    /// [`replace_fresh_room`](Self::replace_fresh_room) is for its verb. For the volume as it is now: any commit in
    /// between can change it. An upper bound but for the index blocks that many `rows` rewrite, which it does not count (the
    /// metadata reserve carries them). The rename itself may still land with less, since its blocks are metadata and may
    /// spend the reserve. Read only. `NotADirectory` for a parent that is not one, `NotFound` with no `old_name`.
    pub fn rename_over_room(
        &mut self,
        parent_id: u64,
        old_name: &str,
        new_parent_id: u64,
        new_name: &str,
        rows: &[(String, Option<AttributeValue>)],
    ) -> Result<u64, FileSystemError> {
        self.read_gate()?;
        if !self.ls(parent_id)?.iter().any(|e| e.name == old_name) {
            return Err(FileSystemError::NotFound);
        }
        self.rename_over_need(parent_id, new_parent_id, new_name, old_name, rows)
    }

    /// UNLINKRING-SAVE (SR10262): [`rename_over`](Self::rename_over)'s room charge, an upper bound read off the committed tree
    /// when room is short: the inode and ledger blocks, both rings with the replaced contents as one, the moved inode's own
    /// extents if the ring or the rows push them out of its block, the spilled rows, and both directories' rewrites. All of it is metadata, charged as
    /// data is (above the reserve), so a permit is refused rather than spent for nothing.
    fn rename_over_need(
        &mut self,
        parent_id: u64,
        new_parent_id: u64,
        new_name: &str,
        old_name: &str,
        rows: &[(String, Option<AttributeValue>)],
    ) -> Result<u64, FileSystemError> {
        let blocks = |n: usize| (n as u64).div_ceil(BLOCK_SIZE);
        let mut need = ROOM_MARGIN_REPLACE_FRESH;
        let mut ring = Vec::new();
        for (dir, name, moved) in [(parent_id, old_name, true), (new_parent_id, new_name, false)] {
            let (entries, size) = (self.ls(dir)?, self.read_inode(dir)?.size);
            need = need.saturating_add(blocks((size as usize).saturating_add(new_name.len() + 64))).saturating_add(1);
            let Some(e) = entries.iter().find(|e| e.name == name && e.kind == FileKind::File) else { continue };
            let inode = self.read_inode(e.inode_id)?;
            ring.extend(versions::decode_ring(&inode.versions)?);
            if moved {
                need = need.saturating_add(blocks(crate::codec::serialize(&inode.chunks)?.len()));
            } else {
                ring.push(versions::VersionEntry { seq: u64::MAX, mtime: 0, size: inode.size, kept: 0, extents: inode.chunks });
            }
        }
        for v in rows.iter().filter_map(|(_, v)| v.as_ref()).filter(|v| attr_spills(v)) {
            need = need.saturating_add(blocks(crate::codec::serialize(v)?.len()));
        }
        Ok(need.saturating_add(blocks(versions::encode_ring(&ring).len())))
    }

    /// Remove attribute `key` from `inode_id`: the inline or spilled value
    /// and every catalog entry for the (inode, key) pair go, atomically.
    pub fn remove_attribute(&mut self, inode_id: u64, key: &str) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| fs.remove_attribute_staged(inode_id, key))
    }

    fn remove_attribute_staged(&mut self, inode_id: u64, key: &str) -> Result<(), FileSystemError> {
        self.remove_attribute_once(inode_id, key)?;
        self.maybe_commit()?;

        #[cfg(feature = "std")]
        {
            let msg = SMessage::FileEvent {
                path: format!("inode:{}", inode_id),
                event: format!("AttributeRemoved:{}", key),
            };
            let _ = self.publish("system/fs/change", msg);
        }

        Ok(())
    }

    fn remove_attribute_once(&mut self, inode_id: u64, key: &str) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(inode_id)?;
        if !inode.attributes.contains_key(key) && !inode.large_attributes.contains_key(key) {
            return Err(FileSystemError::AttributeNotFound);
        }

        let old = self.old_value(&inode, key)?;
        let removes: Vec<IndexFact> = old.iter().map(|v| IndexFact::new(key, v, inode_id)).collect();
        self.index_apply(&removes, &[])?;

        inode.attributes.remove(key);
        let spilled = inode.large_attributes.remove(key);
        self.stamp_meta(&mut inode);
        self.write_inode(&inode)?;

        if let Some(extents) = spilled {
            self.decref_extents(&extents);
        }
        Ok(())
    }

    // =====================================================================
    // Snapshot index + reclaim queue (the future shape, on disk today)
    // =====================================================================

    /// UNAFSPERMIT (SR10262, R3-D): every block this snapshot pins, metadata included: data, version rings, inode
    /// blocks, the spill index; as merged runs (start, length), sorted, not overlapping within one generation. Runs of
    /// two generations may overlap, because snapshots share blocks. Read only. `SnapshotNotFound(generation)` for an
    /// unknown generation. (The cloud computes what dropping a snapshot returns from every retained generation's runs
    /// plus its live walk; the one gap is the live tree's spill-index blocks, which its walk does not see.)
    pub fn snapshot_blocks(&mut self, generation: u64) -> Result<Vec<(u64, u64)>, FileSystemError> {
        let entry = self.snapshot_index()?.into_iter().find(|e| e.generation == generation).ok_or(FileSystemError::SnapshotNotFound(generation))?;
        let mut blocks = self.snapshot_reach(entry.imap_block, entry.imap_leaves)?;
        blocks.sort_unstable();
        blocks.dedup();
        let mut runs: Vec<(u64, u64)> = Vec::new();
        for b in blocks {
            match runs.last_mut() {
                Some((start, len)) if *start + *len == b => *len += 1,
                _ => runs.push((b, 1)),
            }
        }
        Ok(runs)
    }

    /// The snapshot index (retained roots). v1 policy cap: [`SNAPSHOT_CAP`].
    pub fn snapshot_index(&mut self) -> Result<Vec<SnapshotEntry>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(SNAP_INDEX_INODE_ID)?;
        let data = self.read_data(SNAP_INDEX_INODE_ID, 0, inode.size)?;
        if data.is_empty() {
            return Ok(Vec::new());
        }
        crate::codec::whole_list(&data)?.ok_or(SHORT_LIST)
    }

    /// Load a retained root's INODE MAP (logical id → physical inode block) into
    /// RAM, exactly as [`load_committed`](Self::load_committed) loads the live
    /// map, but from a snapshot's `(imap_block, imap_leaves)` rather than the
    /// active root. The returned vector is indexed by logical inode id;
    /// unallocated slots are `0` (imap leaves are zero-filled beyond the last
    /// retained id, so trailing zeros are harmless — a lookup there resolves to
    /// `NotFound`). Every pointer is bounded against the volume span (the
    /// on-disk imap is untrusted input): an out-of-range pointer is a
    /// `CorruptVolume` error, never a slice panic.
    fn snapshot_imap(
        &mut self,
        imap_block: u64,
        imap_leaves: u64,
    ) -> Result<Vec<u64>, FileSystemError> {
        let block_count = self.superblock.block_count;
        let (imap, _) =
            Self::load_imap_via(&mut self.device, block_count, imap_block, imap_leaves, None, None)?;
        Ok(imap)
    }

    /// Open a retained root (snapshot) by its `generation` stamp for READING —
    /// the K8c read path. Returns a [`SnapshotView`], a strictly read-only
    /// handle: it resolves paths, lists directories, reads data, and reads
    /// attributes AS THEY WERE when the snapshot was taken, and it has NO write
    /// method at all — read-only is a property of the type, not a runtime check.
    ///
    /// The view borrows the mount for its lifetime and reads through the
    /// snapshot's frozen inode map (loaded once here), sharing the exact same
    /// bounded read primitives (`read_inode_via`/`ls_via`/`read_data_via`/…) the
    /// live mount uses — one read code path, live and frozen. Reading a snapshot
    /// NEVER touches refcounts, the reclaim queue, or the live root: the view
    /// holds its own map and only issues `read_block`s.
    ///
    /// # Authority (K8c ruling, not enforced here)
    /// The crate view is pure bytes — it applies NO access control. The K8c
    /// current-ACL rule ("a principal that cannot read the live object cannot
    /// read any snapshot of it; revocation reaches the past") is enforced one
    /// layer up, at the kernel verb / ACL seam, by checking the LIVE object's
    /// current ACL before handing bytes out. Keeping policy out of the crate is
    /// deliberate: there is exactly one enforcement path (the live one), and the
    /// snapshot read defers to it.
    ///
    /// Fails with [`FileSystemError::SnapshotNotFound`] if no retained root
    /// carries that generation (e.g. it was dropped) — a dangling view is
    /// unrepresentable.
    pub fn open_snapshot(&mut self, generation: u64) -> Result<SnapshotView<'_, D>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let index = self.snapshot_index()?;
        let entry = index
            .into_iter()
            .find(|e| e.generation == generation)
            .ok_or(FileSystemError::SnapshotNotFound(generation))?;
        let imap = self.snapshot_imap(entry.imap_block, entry.imap_leaves)?;
        let block_count = self.superblock.block_count;
        let root_inode = self.superblock.root_inode;
        Ok(SnapshotView {
            device: &mut self.device,
            block_count,
            root_inode,
            imap,
            generation,
        })
    }

    /// Every block a root reaches THROUGH ITS INODE MAP: the imap index block,
    /// its leaf blocks, and — for every allocated inode — the inode block plus
    /// every data/spilled-attribute extent block it owns. This is the exact
    /// set a retained snapshot holds a reference to; refcount correctness under
    /// retention rests on [`snapshot_create`] increfing precisely this set and
    /// [`snapshot_drop`]'s drain decrefing precisely this set (perfect
    /// symmetry — a block shared by the live tree and/or other snapshots keeps
    /// exactly one refcount per referencing root, so drop frees a block iff no
    /// remaining root reaches it). Refcount- and refmap-map blocks are NOT
    /// included: a snapshot retains the DATA tree, not the allocator (the live
    /// refmap is never snapshotted; BOOT80/UNAFSMAP: its clean leaves keep their blocks, the dirty ones
    /// rewritten, every commit).
    ///
    /// Bounded against the volume span (the on-disk imap is untrusted input);
    /// a pointer out of range is a `CorruptVolume` error, never a slice panic,
    /// so a partial walk never drives an incref/decref.
    pub(crate) fn snapshot_reach(
        &mut self,
        imap_block: u64,
        imap_leaves: u64,
    ) -> Result<Vec<u64>, FileSystemError> {
        Ok(self.snapshot_reach_seen(imap_block, imap_leaves)?.0)
    }

    /// [`snapshot_reach`](Self::snapshot_reach), and whether every inode in it was read whole. FSCKFREE (SR10912): one that was
    /// not gives its own block only, so no list of blocks to free is ever made from it.
    pub(crate) fn snapshot_reach_seen(&mut self, imap_block: u64, imap_leaves: u64) -> Result<(Vec<u64>, bool), FileSystemError> {
        let block_count = self.superblock.block_count;
        // UNAFSMAP: the retained map's own shape (a snapshot taken before a
        // v6 → v7 migration keeps its legacy map) — sniffed off its top node.
        let (imap, tree) =
            Self::load_imap_via(&mut self.device, block_count, imap_block, imap_leaves, None, None)?;
        let mut blocks: Vec<u64> = tree.blocks().collect();
        let whole = self.reach_each(&imap, &mut |b| {
            blocks.extend_from_slice(b);
            true
        })?;
        Ok((blocks, whole))
    }

    /// The blocks of each inode of `imap`, its own first, given to `each` until that says no. `false` = not every one was read whole,
    /// or `each` ended it.
    fn reach_each(&mut self, imap: &[u64], each: &mut dyn FnMut(&[u64]) -> bool) -> Result<bool, FileSystemError> {
        let block_count = self.superblock.block_count;
        let (mut whole, mut blocks) = (true, Vec::new());
        {
            for &inode_pb in imap {
                // Unallocated inode-map slots are zero (imap leaves are
                // zero-filled beyond the last live id) — nothing to reach.
                if inode_pb == 0 {
                    continue;
                }
                if inode_pb >= block_count {
                    return Err(FileSystemError::CorruptVolume(
                        "snapshot imap entry out of bounds",
                    ));
                }
                blocks.clear();
                blocks.push(inode_pb);
                let mut ib = alloc::vec![0u8; BLOCK_SIZE as usize];
                self.device.read_block(inode_pb, &mut ib)?;
                // Reconstruct so a SPILLED inode contributes its overflow DATA
                // blocks (in the completed `chunks`) and its INDIRECT index
                // blocks — a snapshot references every block its root reaches,
                // and missing either would let a later drop free live storage.
                let upto = blocks.len();
                match self.reach_of(&ib, &mut blocks) {
                    Ok(true) => {}
                    Ok(false) => whole = false,
                    Err(e) if crate::fsck::of_the_record(&e) => {
                        blocks.truncate(upto); // FSCKFREE (SR10912): a record that does not parse names nothing
                        whole = false;
                    }
                    Err(e) => return Err(e),
                }
                if !each(&blocks) {
                    return Ok(false);
                }
            }
        }
        Ok(whole)
    }

    /// The blocks one inode block of a snapshot names, beside itself. `false` (and none) = it was not read whole.
    fn reach_of(&mut self, ib: &[u8], blocks: &mut Vec<u64>) -> Result<bool, FileSystemError> {
        let block_count = self.superblock.block_count;
        let (inode, index) = Self::reconstruct_inode(&mut self.device, &self.fresh_held, block_count, ib)?;
        if inode.unread && !self.read_only() {
            return Ok(false);
        }
        Self::push_extent_blocks(&inode.chunks, block_count, blocks)?;
        Self::push_extent_blocks(&index, block_count, blocks)?;
        for extents in inode.large_attributes.values() {
            Self::push_extent_blocks(extents, block_count, blocks)?;
        }
        // FILEVERSIONS (B714): a retained root pins its files' versions too (one entry per version,
        // matching the one reference each holds; the ring's storage is in `index`).
        Self::push_extent_blocks(&versions::ring_extents(&inode.versions)?, block_count, blocks)?;
        // v6: the catalog inode owns its two index trees' nodes — a
        // snapshot pins the index AS-OF, exactly like file data.
        if inode.id == CATALOG_INODE_ID && self.superblock.indexed() {
            blocks.extend(self.catalog_blocks_of(&inode)?);
        }
        Ok(true)
    }

    /// Append every block an extent list covers to `out`, bounded to the
    /// volume span (a hostile extent errs rather than pointing past the disk).
    fn push_extent_blocks(
        extents: &ExtentList,
        block_count: u64,
        out: &mut Vec<u64>,
    ) -> Result<(), FileSystemError> {
        for extent in extents {
            let count = extent.length.div_ceil(BLOCK_SIZE);
            for i in 0..count {
                let pb = extent
                    .physical_block
                    .checked_add(i)
                    .ok_or(FileSystemError::CorruptVolume("snapshot extent overflows"))?;
                if pb >= block_count {
                    return Err(FileSystemError::CorruptVolume(
                        "snapshot extent points past volume",
                    ));
                }
                out.push(pb);
            }
        }
        Ok(())
    }

    /// Retain the CURRENT committed root as a snapshot (design V1): record a
    /// generation-stamped [`SnapshotEntry`] (name + creator principal +
    /// timestamp, K6 typed attrs) in the on-disk snapshot index, and — the
    /// security core — incref EVERY block the retained root reaches so no
    /// later mutation can reallocate a block the snapshot still lives on. The
    /// incref and the index write land in ONE commit (atomic: a crash yields
    /// the volume with or without the snapshot, never a half-retained tree).
    ///
    /// v1 policy caps retention at [`SNAPSHOT_CAP`] entries — refused cleanly
    /// with [`FileSystemError::SnapshotCapReached`], no format change (the
    /// index is an unbounded growable object; the cap is policy).
    ///
    /// Returns the snapshot's generation stamp — its unique, never-recycled id
    /// (monotone commit generation), the key [`snapshot_drop`] takes.
    ///
    /// **Failure is clean (lens A fix):** on ANY error after the tree-wide
    /// incref (e.g. `NoSpace` persisting the index or committing on a tight
    /// volume — a supported regime) the whole in-RAM transaction is unwound
    /// via [`Self::txn_unwind`], which RELOADS the imap/refmap/map-block state
    /// from the committed root on disk (ground truth — the root never flipped
    /// on the failing path), so the mount stays refcount-consistent and fully
    /// usable regardless of any prior in-RAM residue.
    pub fn snapshot_create(
        &mut self,
        name: String,
        creator: String,
        timestamp: u64,
    ) -> Result<u64, FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        match self.snapshot_create_inner(name, creator, timestamp) {
            Ok(generation) => {
                self.stats.snapshots_created += 1;
                Ok(generation)
            }
            Err(e) => {
                self.txn_unwind();
                Err(e)
            }
        }
    }

    fn snapshot_create_inner(
        &mut self,
        name: String,
        creator: String,
        timestamp: u64,
    ) -> Result<u64, FileSystemError> {
        let mut index = self.snapshot_index()?;
        if index.len() >= SNAPSHOT_CAP {
            return Err(FileSystemError::SnapshotCapReached(SNAPSHOT_CAP));
        }

        // Capture the committed root (on disk in full right now — autocommit
        // leaves no in-flight txn between public ops).
        let generation = self.root.generation;
        let imap_block = self.root.imap_block;
        let imap_leaves = self.root.imap_leaves;

        // The security core: pin every block the retained root reaches. Walk
        // and incref BEFORE the index write so the commit that persists this
        // snapshot (which decrefs the old live imap blocks) leaves the shared
        // blocks at a refcount the snapshot still holds.
        let (blocks, whole) = self.snapshot_reach_seen(imap_block, imap_leaves)?;
        if !whole {
            // FSCKFREE (SR10912): counted short now and read whole later, its drop would release what it never counted.
            return Err(FileSystemError::CorruptVolume("a damaged inode: no snapshot is made over it"));
        }
        for &b in &blocks {
            self.refmap.incref(&mut self.device, b);
        }

        index.push(SnapshotEntry {
            generation,
            imap_block,
            imap_leaves,
            name,
            creator,
            timestamp,
        });
        let bytes = crate::codec::serialize(&index)?;
        self.rewrite_data_inner(SNAP_INDEX_INODE_ID, &bytes)?;
        self.commit()?;
        Ok(generation)
    }

    /// Unwind a FAILED (uncommitted) transaction by RELOADING the in-RAM
    /// state (root record, inode map, refcount map, map-block lists) from the
    /// COMMITTED root on disk. The root never flipped on any failing path, so
    /// the on-disk committed tree is ground truth BY DEFINITION — this makes
    /// the unwind correct regardless of any residue prior operations left in
    /// RAM, structurally rather than by discipline.
    ///
    /// **Rejected alternative (lens A composition finding, 2026-07-16):** an
    /// entry-snapshot restore (save imap/map-blocks at txn entry + `thaw()`)
    /// was strictly WORSE when composed with an earlier un-unwound failed
    /// write (K8a residue: in-RAM imap pointing at fresh blocks backed only by
    /// `current` refcounts). Restoring that contaminated entry state while
    /// thaw discarded the backing refcounts left reachable blocks at refcount
    /// 0 in BOTH views — the allocator could then legally hand out live
    /// blocks and overwrite committed data. Reloading from disk cannot
    /// reproduce that class: it never trusts anything in RAM.
    ///
    /// If even the reload fails (device error mid-unwind), the mount is
    /// poisoned: fail closed by keeping the refmap fully thawed AND marking
    /// every block used in the current view, so no further allocation can hand
    /// out anything — reads still work, a remount recovers.
    ///
    /// UNAFSCONTRACT (SR10245): a root-slot write that `commit_flip` armed and that answered an error is settled FIRST by
    /// reading the root slots back ([`Doubt::resolve`]): its fate moves `standing` (Unknown, with `doubt` kept) on its
    /// own, then the call's answer. A failed reload makes the instance
    /// `Poisoned`. A non-Settled instance is never reloaded again (a later read that works must not un-poison it): only
    /// a new mount is Settled. Every unwind ends with the ROCOMPAT word of the root this instance holds as committed —
    /// the word at transaction start (D4: a version kept by the failed transaction no longer leaves its bit for the next
    /// unrelated commit).
    ///
    /// UNAFSCONTRACT2 (SR10246): the armed doubt carries the transaction's identity ([`Written`]) and is settled by
    /// [`Doubt::resolve`] (a flush first, then the read-back, then the identity). Returns `true` when it settled Landed:
    /// then `root = doubt.new` and `commits += 1` BEFORE the reload (true even if the reload fails), the call's
    /// `call_landed` is set, and — when the reload worked — `unwinds` does not move (the RAM is the landed root; a
    /// staged commit's `flip` answers Landed as after a flush that returned Ok). On a non-Settled instance an unwind drops
    /// the read view (the next read rebuilds it from the medium).
    /// UNAFSCONTRACT2 (SR10246): [`txn_unwind`](Self::txn_unwind) for the sibling modules (fsck's repair).
    pub(crate) fn txn_unwind_pub(&mut self) {
        let _ = self.txn_unwind();
    }

    fn txn_unwind(&mut self) -> bool {
        let armed = self.armed.take();
        let mut landed = false;
        let mut reloaded = false;
        if self.standing == Standing::Settled {
            let mut reload = true;
            if let Some(a) = armed {
                // UNAFSCONTRACT4 (SR10258): the PLAIN doubt of this commit (never `carried`: "this commit landed" stays apart
                // from "the call's save is on the medium", R1), bound to block 0 as the instance knows it.
                let d = Doubt {
                    old: a.old,
                    new: a.new,
                    ident: self.written.ident(),
                    b0: b0_bind(&self.b0),
                    b0_alt: None,
                    write_failed: a.write_failed,
                    carried: None,
                    why: None,
                };
                let mut l = d.resolve(&mut self.device);
                // R0: the slot write itself failed and the root block holds no valid old or new record (other bytes over
                // it, or an older record left active): put the OLD record back into its own slot once, then look again.
                // Never the slot of a valid old or new record: this runs only when neither is active.
                if let Landing::Unknown(u) = &l {
                    if a.write_failed && matches!(u.why, Some(Unsettled::NoRoot) | Some(Unsettled::Behind)) {
                        let why = u.why;
                        // UNAFSCONTRACT5 (SR10261): look again whatever the put-back answered — a put-back that erred may have
                        // landed; under F the look after an Ok flush reads what is final.
                        let _ = why;
                        let _ = crate::root::write_slot(&mut self.device, self.active_slot, &a.old).and_then(|_| self.device.flush());
                        l = d.resolve(&mut self.device);
                    }
                }
                // UNAFSCONTRACT5 (SR10261): CLASSIFY, never settle. The answering look failed at its flush or a read after the
                // slot write itself failed: up to two more looks decide only how at risk the doubt is (the answer stays
                // Unknown with this doubt; its own resolve settles it). WHOLE clears `write_failed`; NoRoot / Behind runs
                // the R0 put-back once and looks again; damage seen after it is recorded; anything else leaves it UNCHECKED.
                if let Landing::Unknown(u) = &mut l {
                    if a.write_failed && matches!(u.why, Some(Unsettled::Flush) | Some(Unsettled::Read)) {
                        let mut put_back = false;
                        for _ in 0..3 {
                            match u.whole_look(&mut self.device) {
                                Ok(()) => {
                                    u.write_failed = false;
                                    break;
                                }
                                Err(w @ (Unsettled::NoRoot | Unsettled::Behind)) if !put_back => {
                                    put_back = true;
                                    let _ = w;
                                    let _ = crate::root::write_slot(&mut self.device, self.active_slot, &a.old).and_then(|_| self.device.flush());
                                }
                                Err(w) if w.is_damage() => {
                                    u.why = Some(w);
                                    break;
                                }
                                Err(Unsettled::Flush | Unsettled::Read) => {}
                                Err(_) => break, // M4-1: any other outcome leaves it UNCHECKED, `why` unchanged
                            }
                        }
                    }
                }
                match l {
                    Landing::Landed => {
                        landed = true;
                        self.root = a.new;
                        self.stats.commits += 1;
                        self.stats.versions_dropped += core::mem::take(&mut self.txn_versions_dropped); // UNAFSCONTRACT5
                        self.permit_landed(); // UNAFSPERMIT (SR10262)
                        self.readbacks += 1;
                        self.call_landed = true;
                    }
                    Landing::NotLanded => {}
                    Landing::Unknown(mut u) => {
                        if self.call_landed {
                            // R1: a commit of this call already landed the call's change (its root is this commit's old).
                            u.carried = Some(self.landed_written.ident());
                        }
                        self.standing = Standing::Unknown;
                        reload = false;
                        if u.at_risk() {
                            crate::warnlog::warn("[UNAFS] :: root slot write failed and the root block could not be shown whole — the volume may not mount");
                        } else {
                            crate::warnlog::warn("[UNAFS] :: root slot write in doubt and not settled — changes refused until remount");
                        }
                        self.doubt = Some(u);
                    }
                }
            }
            if reload {
                match Self::load_committed(&mut self.device, &self.superblock) {
                    Ok(loaded) => {
                        if loaded.grow_lag {
                            self.root_flags |= crate::root::ROOT_FLAG_GROW;
                        }
                        self.adopt(loaded);
                        reloaded = true;
                    }
                    Err(_) => {
                        crate::warnlog::warn(
                            "[UNAFS] :: txn unwind reload failed — allocator poisoned closed until remount",
                        );
                        self.standing = Standing::Poisoned;
                    }
                }
            }
            if self.standing != Standing::Settled {
                self.refmap.poison(); // the second wall: nothing allocatable, even on a path past the gate
                self.view_saved(landed);
            }
        } else {
            self.read_view = false; // UNAFSCONTRACT2 (SR10246): RAM may have moved since the view; the next read rebuilds it
            self.view_saved(false); // UNWINDPOISON (SR10338): for an owner that reads the saved state from RAM
        }
        self.rocompat = self.root.rocompat(); // UNAFSCONTRACT D4 (SR10245): the word at transaction start
        self.drop_txn();
        if !(landed && reloaded) {
            self.unwinds = self.unwinds.wrapping_add(1);
        }
        landed
    }

    /// Take a loaded committed state whole: root, inode map, refcount map.
    fn adopt(&mut self, loaded: LoadedState) {
        self.take_last(loaded.root.last);
        self.root = loaded.root;
        self.active_slot = loaded.active_slot;
        self.imap = loaded.imap;
        self.new_view();
        self.imap_undo.clear();
        self.imap_tree = loaded.imap_tree;
        self.refmap = loaded.refmap.carrying(&self.refmap);
        self.refmap.set_budget(self.map_budget);
        self.migrate_pending = loaded.migrate;
    }

    /// Forget the transaction in RAM.
    fn drop_txn(&mut self) {
        self.txn_blocks = 0;
        self.txn_versions_dropped = 0; // UNAFSCONTRACT5 (SR10261): what did not land removed nothing
        self.txn_versions_permitted = 0; // UNAFSPERMIT (SR10262)
        self.txn_permitted.clear();
        // UNAFSWRITE (B825): a staged commit's RAM is gone — its flip answers `Lost`.
        self.in_flight = false;
        self.fresh_held.clear(); // UNAFSWRITE2 (B844): unreferenced by the reloaded tree — never written
        self.fresh_nodes = 0; // UNAFSWRITE2 (B861)
        self.written.clear(); // UNAFSCONTRACT2 (SR10246): the transaction is over
    }

    /// MASKEDBIND (SR10299): bring this mount back to the COMMITTED state on the device without dropping it — what a
    /// fresh mount would hold, less the reclaim drain. For an owner that wants an open transaction gone and cannot
    /// afford a mount (the kernel's one shared mount, inside a syscall).
    ///
    /// Reads only, block 0 included: a grow that failed may have left the superblock in RAM ahead of the medium. A
    /// pending reclaim queue stays on the medium for the next mount or snapshot drop. The device and its installed
    /// cipher, [`set_versioning`](Self::set_versioning), the counters and the map budget are kept; autocommit is on
    /// again, and a commit staged before the reload answers `Lost`.
    ///
    /// It is a new mount in every other respect, so it also ends a standing that is not `Settled` (UNAFSCONTRACT): the owner
    /// asks for it in place of the remount `MustRemount` calls for, block 0 and the root are read again, and nothing of the
    /// commit in doubt is kept here (a [`Doubt`] the caller holds still resolves against the medium).
    ///
    /// `Err`: nothing changed — the open transaction included, so the caller must not use the mount until a later
    /// reload succeeds.
    #[inline(never)]
    pub fn reload(&mut self) -> Result<(), FileSystemError> {
        self.reload_after(|_| ())
    }

    /// [`reload`](Self::reload), after `forget` has dropped what the device layer itself caches (its read-ahead). The device is
    /// lent for that call only: `forget` writes nothing, or every answer about the medium is void.
    #[inline(never)]
    pub fn reload_after(&mut self, forget: impl FnOnce(&mut D)) -> Result<(), FileSystemError> {
        if self.view {
            return Err(FileSystemError::MustRemount); // before `forget`: nothing of the view changes
        }
        forget(&mut self.device);
        let (superblock, key_slot, _, b0) = Self::read_block0(&mut self.device)?;
        self.reload_under(superblock, key_slot, b0)
    }

    #[inline(never)]
    fn reload_under(&mut self, superblock: Superblock, key_slot: Option<crate::keyslot::KeySlot>, b0: Vec<u8>) -> Result<(), FileSystemError> {
        let loaded = Self::load_committed(&mut self.device, &superblock)?;
        self.root_flags = if loaded.grow_lag { crate::root::ROOT_FLAG_GROW } else { 0 };
        self.rocompat = loaded.root.rocompat();
        self.adopt(loaded);
        self.superblock = superblock;
        self.key_slot = key_slot;
        self.b0 = b0;
        self.drop_txn();
        self.unwinds = self.unwinds.wrapping_add(1);
        self.standing = Standing::Settled;
        self.doubt = None;
        self.armed = None;
        self.call_landed = false;
        self.landed_written.clear();
        self.read_view = false;
        self.permit = None;
        self.permit_scope = false;
        self.txn_depth = 0;
        self.autocommit = true;
        self.fresh_hold = false;
        self.again = None;
        self.chunk = None;
        self.flush_owed = true; // UNWINDPOISON (SR10338): as a fresh mount: the medium's cache may hold the last root
        self.flush_held = false;
        Ok(())
    }

    /// UNWINDPOISON (SR10338): is this mount closed to writes (its standing is not [`Standing::Settled`])? Reads go on; the
    /// owner opens it again with [`reopen_writes`](Self::reopen_writes) when the disk answers.
    pub fn writes_closed(&self) -> bool {
        self.standing != Standing::Settled
    }

    /// UNWINDPOISON (SR10338): a mount closed to writes asks the disk for its last saved state again: [`reload`](Self::reload),
    /// the one road out of a non-Settled standing without a remount. `Ok` = the volume takes writes (at once when it was
    /// never closed); `Err` = the disk's own answer, still closed, reads as before.
    pub fn reopen_writes(&mut self) -> Result<(), FileSystemError> {
        if !self.writes_closed() {
            return Ok(());
        }
        self.reload()?;
        crate::warnlog::warn("[UNAFS] :: the last saved state was read again: the volume takes writes");
        Ok(())
    }

    /// UNWINDPOISON (SR10338): on = a write on a closed mount asks the disk itself, first. Off (a fresh mount): only
    /// [`reopen_writes`](Self::reopen_writes) does, so the owner asks at its own pace and `MustRemount` stands until then.
    pub fn set_auto_reopen(&mut self, on: bool) {
        self.auto_reopen = on && !self.view;
    }

    /// UNWINDPOISON (SR10338): on = while the mount is closed, reads answer the last saved state this instance KNOWS, from
    /// RAM, and do not ask the disk which root it holds: for an owner whose disk is busy and whose reads must go on. The
    /// root of a commit in doubt may still turn out to have landed; the next [`reopen_writes`](Self::reopen_writes) shows it.
    /// Off (a fresh mount): the read view of the medium, or `MustRemount` ([`standing`](Self::standing)).
    pub fn set_saved_reads(&mut self, on: bool) {
        self.saved_reads = on;
    }

    /// UNWINDPOISON (SR10338): how many writes this mount refused because it is closed.
    pub fn gate_hits(&self) -> u64 {
        self.gate_hits
    }

    /// UNWINDPOISON (SR10338): the disk said that the last commit is out of its cache.
    pub fn flush_settled(&self) -> bool {
        !self.flush_owed
    }

    /// UNWINDPOISON (SR10338): an owed flush the disk refused holds every write.
    pub fn flush_held(&self) -> bool {
        self.flush_held
    }

    /// UNWINDPOISON (SR10338): this mount's identity (a remount has another).
    pub fn mount_instance(&self) -> u64 {
        self.instance
    }

    /// UNWINDPOISON (SR10338): a root record this mount wrote with an `Ok` is in doubt (the flush after it was refused): it may
    /// be on the medium, so an owner that runs refused calls again must not run that one.
    pub fn root_write_in_doubt(&self) -> bool {
        self.standing == Standing::Unknown && self.doubt.as_ref().is_some_and(|d| !d.write_failed)
    }

    /// UNWINDPOISON (SR10338): close the mount to writes (a disk that reads and fails every write). What was staged is
    /// undone first.
    pub fn close_writes(&mut self) {
        if self.standing == Standing::Settled && (self.has_staged() || self.in_flight) {
            self.txn_unwind();
        }
        if self.standing == Standing::Settled {
            self.standing = Standing::Poisoned;
            self.refmap.poison();
            self.view_saved(false);
        }
    }

    /// A mount that just closed, for an owner that asked for [`set_saved_reads`](Self::set_saved_reads): the failed transaction
    /// leaves RAM (its blocks are never reused before a commit), and what is left is the read view. `landed` = the RAM
    /// holds the tree of a commit that landed: nothing is undone.
    fn view_saved(&mut self, landed: bool) {
        if !self.saved_reads {
            return;
        }
        self.imap.truncate(self.root.next_inode as usize);
        self.new_view();
        for (id, old) in core::mem::take(&mut self.imap_undo) {
            if let (false, Some(e)) = (landed, self.imap.get_mut(id as usize)) {
                *e = old;
            }
        }
        self.read_view = true;
    }

    /// The flush the last root record still owes, before anything is written ([`flush_owed`](Self::flush_owed)).
    fn settle_flush(&mut self) -> Result<(), FileSystemError> {
        if self.flush_owed {
            self.flush_held = true;
            self.device.flush()?;
            self.flush_owed = false;
            self.flush_held = false;
        }
        Ok(())
    }

    /// UNWINDPOISON (SR10338): this mount's RAM is exactly the committed tree (nothing staged, held, in flight, closed or
    /// unreadable). A caller whose read met a busy disk keeps such a mount and asks again; any other it must discard.
    pub fn ram_clean(&self) -> bool {
        self.standing == Standing::Settled && !self.has_staged() && !self.in_flight && self.fresh_held.is_empty() && !self.refmap.faulted()
    }

    /// Drop a retained snapshot by its `generation` stamp (design V2): remove
    /// the index entry and enqueue the snapshot's block set onto the persistent
    /// reclaim queue in ONE commit, then eagerly drain (v1 policy). Dropping
    /// NEVER frees a block directly — the drain decrefs, and a block survives
    /// iff the live root or another retained root still reaches it.
    ///
    /// Crash-safe (under the device contract and S, [`Doubt`]): the index-removal + enqueue is one transaction, so a
    /// power cut leaves either the intact snapshot or the entry on the
    /// queue for the next mount's drain (no block is lost, none double-freed).
    ///
    /// UNAFSCONTRACT3 (SR10250): a MULTI-COMMIT op — the enqueue commit (it carries the drop), then the drain commit. Its
    /// answer, read with [`CommitStats::commits`] taken before the call: `Ok` = both landed; `Err` with `commits` moved =
    /// the drop is on the medium (the enqueue commit landed; the blocks drain at a later `reclaim_drain` or the next
    /// mount); `Err`, `commits` unmoved, standing Unknown and a cause that is not `MustRemount` = the enqueue commit is in
    /// doubt (the drop may or may not be on the medium); any other `Err` = the snapshot is still on the medium.
    ///
    /// This is the destructive MECHANISM; owner-or-kernel authority
    /// ([`SnapshotEntry::drop_permitted`]) is enforced by the calling verb.
    pub fn snapshot_drop(&mut self, generation: u64) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        self.snapshot_drop_enqueue(generation)?;
        // Eager drain (v1): decref the enqueued blocks, empty the queue, commit.
        self.reclaim_drain_looked(false)
    }

    /// The FIRST, atomic half of [`snapshot_drop`]: remove the index entry and
    /// enqueue its block set in ONE commit, WITHOUT draining. After this
    /// returns the snapshot is gone from the index and its blocks sit on the
    /// persistent reclaim queue, still ref-held — exactly the crash state a
    /// power cut mid-drop leaves. Public so the crash-mid-drain path can be
    /// exercised directly (drop the mount here → the next mount's eager drain
    /// resumes and converges). Bumps the drop counter (the drain that follows,
    /// whether eager or on a later mount, does the freeing).
    ///
    /// Failure is clean: any error before the commit unwinds the in-RAM
    /// transaction ([`Self::txn_unwind`]) — same discipline as
    /// [`snapshot_create`](Self::snapshot_create).
    pub fn snapshot_drop_enqueue(&mut self, generation: u64) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        match self.snapshot_drop_enqueue_inner(generation) {
            Ok(()) => {
                self.stats.snapshots_dropped += 1;
                Ok(())
            }
            Err(e) => {
                self.txn_unwind();
                Err(e)
            }
        }
    }

    fn snapshot_drop_enqueue_inner(&mut self, generation: u64) -> Result<(), FileSystemError> {
        let mut index = self.snapshot_index()?;
        let pos = index
            .iter()
            .position(|e| e.generation == generation)
            .ok_or(FileSystemError::SnapshotNotFound(generation))?;
        let entry = index.remove(pos);

        // The blocks the snapshot referenced (identical set to the create-time
        // incref — symmetry is the safety property).
        let blocks = self.snapshot_reach(entry.imap_block, entry.imap_leaves)?;

        // Atomic: index loses the entry AND the queue gains it, one root flip.
        let index_bytes = crate::codec::serialize(&index)?;
        self.rewrite_data_inner(SNAP_INDEX_INODE_ID, &index_bytes)?;
        let mut queue = self.reclaim_queue()?;
        queue.push(ReclaimEntry { generation, blocks });
        let queue_bytes = crate::codec::serialize(&queue)?;
        self.rewrite_data_inner(RECLAIM_INODE_ID, &queue_bytes)?;
        self.commit()?;
        Ok(())
    }

    /// The persistent reclaim queue's current entries.
    pub fn reclaim_queue(&mut self) -> Result<Vec<ReclaimEntry>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(RECLAIM_INODE_ID)?;
        let data = self.read_data(RECLAIM_INODE_ID, 0, inode.size)?;
        if data.is_empty() {
            return Ok(Vec::new());
        }
        crate::codec::whole_list(&data)?.ok_or(SHORT_LIST)
    }

    /// Enqueue a dropped root's blocks for reclamation, durably (one
    /// transaction), WITHOUT freeing anything. K8b's snapshot-drop calls
    /// this; the eager drain then runs immediately (v1 policy). Public so
    /// the host suite can prove the crash-safe drain independently.
    pub fn reclaim_enqueue(&mut self, entry: ReclaimEntry) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        let mut queue = self.reclaim_queue()?;
        queue.push(entry);
        let bytes = crate::codec::serialize(&queue)?;
        self.rewrite_data_inner(RECLAIM_INODE_ID, &bytes)?;
        self.maybe_commit()
    }

    /// Drain the reclaim queue to empty (v1 eager policy): decref every
    /// enqueued block, empty the queue, ONE commit. Crash-safe (under the device contract and S, [`Doubt`]): a power cut
    /// before the flip leaves the full queue for the next mount.
    ///
    /// Failure is clean: any error before the commit unwinds the in-RAM
    /// transaction ([`Self::txn_unwind`] reloads from the committed root) —
    /// the decrefs are discarded and the queue stays intact on disk and in
    /// RAM for a retry or the next mount.
    pub fn reclaim_drain(&mut self) -> Result<(), FileSystemError> {
        self.standing_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        let r = self.reclaim_drain_inner();
        if r.is_err() {
            self.txn_unwind();
        }
        r
    }

    /// QUEUECHECK (SR10912): the drain, unless the queue names a block somebody else has: one flipped bit in it, or in an inode of the
    /// snapshot before the drop, would give a live block back. Then nothing is freed, the queue stays, and that is no error. So it is with a
    /// record nobody can read, which can be the owner. No time for the look: the mount leaves the queue to the next one (`waits`), a drop
    /// goes on as it always did.
    fn reclaim_drain_looked(&mut self, waits: bool) -> Result<(), FileSystemError> {
        self.standing_gate()?;
        let queue = self.reclaim_queue()?;
        if queue.is_empty() {
            return Ok(());
        }
        // Whatever ends the look early, the device too, is no ground to free and none to refuse the mount.
        match self.queue_is_sound(&queue).unwrap_or(Some(false)) {
            Some(false) => {
                crate::warnlog::warn("[UNAFS] :: work left, held back: the blocks of a deleted snapshot stay in use, for one of them can be a live file's; `unafs fsck` says what to do");
                Ok(())
            }
            None if waits => {
                crate::warnlog::warn("[UNAFS] :: work left, held back: no time now to look through the volume; the blocks of a deleted snapshot stay in use until a later mount or `unafs fsck --repair`");
                Ok(())
            }
            _ => self.reclaim_drain(),
        }
    }

    /// Is every block of the queue that the live tree or a kept snapshot names too counted for all of them and the queue, and every record
    /// read whole? (One that nobody else names can be given back whatever its count.) One walk of the volume, reads only; its memory is the queue's and one inode's. `None` = no time, or not here.
    fn queue_is_sound(&mut self, queue: &[ReclaimEntry]) -> Result<Option<bool>, FileSystemError> {
        use crate::refmap::REFS_PER_LEAF;
        let Some(from) = crate::clock::look_from() else { return Ok(None) };
        let block_count = self.superblock.block_count;
        let mut want: Vec<(u64, u64, u64)> = Vec::new(); // block, times in the queue, times elsewhere
        want.try_reserve_exact(queue.iter().map(|e| e.blocks.len()).sum()).map_err(|_| FileSystemError::OutOfMemory)?;
        // One the drain passes over frees nothing.
        want.extend(queue.iter().flat_map(|e| &e.blocks).filter(|b| **b > ROOT_BLOCK && **b < block_count).map(|b| (*b, 1, 0)));
        want.sort_unstable();
        want.dedup_by(|b, a| a.0 == b.0 && { a.1 = a.1.saturating_add(b.1); true });
        fn name(want: &mut [(u64, u64, u64)], blocks: &[u64]) {
            for b in blocks {
                if let Ok(i) = want.binary_search_by_key(b, |w| w.0) {
                    want[i].2 = want[i].2.saturating_add(1);
                }
            }
        }
        let own: Vec<u64> = self.map_blocks().collect();
        name(&mut want, &own);
        let live = self.imap_ref().to_vec();
        let mut late = false;
        let mut each = |blocks: &[u64]| {
            name(&mut want, blocks);
            late = !crate::clock::look_on(from);
            !late
        };
        let mut whole = self.reach_each(&live, &mut each)?;
        for snap in self.snapshot_index()? {
            let (imap, own) = self.snapshot_map(snap.imap_block, snap.imap_leaves)?;
            whole = whole && each(&own) && self.reach_each(&imap, &mut each)?;
        }
        if late {
            return Ok(None);
        }
        let (mut leaf, mut counts) = (u64::MAX, Vec::new());
        for (b, queued, others) in want.into_iter().filter(|w| w.2 != 0) {
            if b / REFS_PER_LEAF != leaf {
                leaf = b / REFS_PER_LEAF;
                counts = self.refmap.leaf_counts(&mut self.device, leaf)?;
            }
            whole = whole && counts.get((b % REFS_PER_LEAF) as usize).is_some_and(|c| u64::from(*c) >= queued.saturating_add(others));
        }
        Ok(Some(whole))
    }

    fn reclaim_drain_inner(&mut self) -> Result<(), FileSystemError> {
        let queue = self.reclaim_queue()?;
        if queue.is_empty() {
            return Ok(());
        }
        self.snapshot_index()?; // FSCKFREE (SR10912): with the list of snapshots in doubt nothing is released
        self.settle_flush()?; // UNWINDPOISON (SR10338): the drain writes
        crate::warnlog::warn("[UNAFS] :: pending reclaim queue found — draining (eager v1)");
        for entry in &queue {
            for &b in &entry.blocks {
                if b > ROOT_BLOCK && b < self.superblock.block_count {
                    self.free_block(b);
                }
            }
        }
        let empty: Vec<ReclaimEntry> = Vec::new();
        let bytes = crate::codec::serialize(&empty)?;
        self.rewrite_data_inner(RECLAIM_INODE_ID, &bytes)?;
        self.commit()
    }

    // =====================================================================
    // Query engine
    // =====================================================================

    /// Semantic query engine (F4, B302): parse, gather index candidates,
    /// verify every candidate against the inode's real values, and name each
    /// hit by its path. no_std-capable: the similarity path routes its
    /// floating-point `sqrt` through `libm`, so kernel (`no_std`) and host
    /// (`std`) builds score along the same code path. Hits are in ascending
    /// inode-id order.
    pub fn query(&mut self, query_str: &str) -> Result<Vec<QueryHit>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let matched = self.query_matches(query_str)?;
        let mut names: Option<BTreeMap<u64, String>> = None;
        let mut out = Vec::with_capacity(matched.len());
        for (inode, score) in matched {
            let path = if self.superblock.indexed() {
                self.path_of(inode.id)?
            } else {
                // v3–v5 carry no parent pointers: one name-tree walk per query.
                if names.is_none() {
                    names = Some(self.path_map()?);
                }
                names
                    .as_ref()
                    .and_then(|m| m.get(&inode.id).cloned())
                    .unwrap_or_default()
            };
            out.push(QueryHit { inode_id: inode.id, path, score });
        }
        Ok(out)
    }

    /// [`query`](Self::query) returning the matched inodes themselves (the
    /// pre-B302 shape: callers that read data/attributes off each hit).
    pub fn query_inodes(&mut self, query_str: &str) -> Result<Vec<(Inode, f32)>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        self.query_matches(query_str)
    }

    /// MEMROOM (SBRKCEIL D3, CONDITIONS-R3 1): [`query`](Self::query) that stops collecting at `limit` hits — the
    /// result set is never sized by stored data beyond the caller's own bound. `(hits, more)`: `more` = a hit past
    /// `limit` exists (the caller's buffer cannot take the answer). Every result vector is `try_reserve`d;
    /// refused = [`FileSystemError::OutOfMemory`]. On a v3–v5 volume the name walk ([`path_map`](Self::path_map))
    /// is still built once when a hit is named (sized by the volume's names, not by the hits).
    pub fn query_limited(&mut self, query_str: &str, limit: usize) -> Result<(Vec<QueryHit>, bool), FileSystemError> {
        let (matched, more) = self.query_matches_upto(query_str, limit)?;
        let mut names: Option<BTreeMap<u64, String>> = None;
        let mut out: Vec<QueryHit> = Vec::new();
        out.try_reserve_exact(matched.len()).map_err(|_| FileSystemError::OutOfMemory)?;
        for (inode, score) in matched {
            let path = if self.superblock.indexed() {
                self.path_of(inode.id)?
            } else {
                if names.is_none() {
                    names = Some(self.path_map()?);
                }
                names.as_ref().and_then(|m| m.get(&inode.id).cloned()).unwrap_or_default()
            };
            out.push(QueryHit { inode_id: inode.id, path, score });
        }
        Ok((out, more))
    }

    // =====================================================================
    // Helpers
    // =====================================================================

    /// Release every block an extent list covers (decref — the frozen view
    /// keeps the committed tree's blocks unallocatable until the next flip).
    /// Bounded like the read path: hostile extents release nothing real.
    pub(crate) fn decref_extents(&mut self, extents: &ExtentList) {
        for extent in extents {
            let blocks = extent.length.div_ceil(BLOCK_SIZE);
            for i in 0..blocks {
                let block = match extent.physical_block.checked_add(i) {
                    Some(b) if b < self.superblock.block_count => b,
                    _ => break,
                };
                if block > ROOT_BLOCK {
                    self.free_block(block); // no record owns the first two (SR10912)
                }
            }
        }
    }

    /// Replace an inode's entire data contents (CoW): fresh extents for the
    /// new bytes, remap the inode, release the old extents. Part of the
    /// caller's transaction — becomes visible only at the root flip. Unlike
    /// `write_data`, the logical size shrinks to exactly `data.len()`.
    fn rewrite_data_inner(&mut self, inode_id: u64, data: &[u8]) -> Result<(), FileSystemError> {
        let new_chunks = if data.is_empty() {
            Vec::new()
        } else {
            self.allocate_and_write_extents(data)?
        };
        let mut inode = self.read_inode(inode_id)?;
        let old_chunks = core::mem::replace(&mut inode.chunks, new_chunks);
        inode.size = data.len() as u64;
        self.stamp_data(&mut inode);
        self.write_inode(&inode)?;
        self.decref_extents(&old_chunks);
        Ok(())
    }

    /// Depth-first walk: does directory `dir_id` live anywhere inside the
    /// subtree rooted at `root_id`?
    fn is_descendant_of(&mut self, dir_id: u64, root_id: u64) -> Result<bool, FileSystemError> {
        // HELDHOME (SR10305): by the parent ids, up from `dir_id` — a few reads, where the walk below lists the whole tree
        // under `root_id`. An object with no recorded parent (an earlier volume version) still takes the walk.
        let mut up = dir_id;
        for _ in 0..4096 {
            if up == root_id {
                return Ok(dir_id != root_id);
            }
            if up == self.superblock.root_inode {
                return Ok(false);
            }
            up = self.read_inode(up)?.parent;
            if up == 0 {
                break;
            }
        }
        let mut stack = alloc::vec![root_id];
        while let Some(id) = stack.pop() {
            for entry in self.ls(id)? {
                if entry.kind == FileKind::Directory {
                    if entry.inode_id == dir_id {
                        return Ok(true);
                    }
                    stack.push(entry.inode_id);
                }
            }
        }
        Ok(false)
    }

    /// Write `data` to freshly allocated extents (always fresh — this IS the
    /// CoW allocation primitive), coalescing contiguous runs.
    fn allocate_and_write_extents(&mut self, data: &[u8]) -> Result<ExtentList, FileSystemError> {
        self.allocate_and_write_extents_as(data, false)
    }

    /// UNAFSREPLACE (SR10243): [`allocate_and_write_extents`](Self::allocate_and_write_extents) with the block class
    /// named — `file_data` = a file's contents (`alloc_data_block`, refused at the metadata reserve, DISKRESERVE SR152),
    /// else metadata (`alloc_block`, as every existing caller).
    fn allocate_and_write_extents_as(&mut self, data: &[u8], file_data: bool) -> Result<ExtentList, FileSystemError> {
        let mut extents: ExtentList = Vec::new();
        let mut data_written = 0;
        let mut current_logical = 0;

        while data_written < data.len() {
            let block_id = if file_data { self.alloc_data_block()? } else { self.alloc_block()? };
            let to_write = core::cmp::min(BLOCK_SIZE as usize, data.len() - data_written);

            let mut block = alloc::vec![0u8; BLOCK_SIZE as usize];
            block[..to_write].copy_from_slice(&data[data_written..data_written + to_write]);
            self.write_fresh(block_id, &block)?;

            match extents.last_mut() {
                Some(last)
                    if last.length % BLOCK_SIZE == 0
                        && last.logical_offset + last.length == current_logical
                        && last.physical_block + last.length / BLOCK_SIZE == block_id =>
                {
                    last.length += to_write as u64;
                }
                _ => extents.push(Extent {
                    logical_offset: current_logical,
                    physical_block: block_id,
                    length: to_write as u64,
                }),
            }

            data_written += to_write;
            current_logical += to_write as u64;
        }

        Ok(extents)
    }
}

impl<D: BlockDevice> Drop for UnaFS<D> {
    fn drop(&mut self) {
        // Under CoW every completed public op has already committed (unless
        // the caller disabled autocommit — the crash-simulation seam, whose
        // whole point is that dropping models a power cut). Just flush.
        let _ = self.device.flush();
    }
}

/// A strictly READ-ONLY handle onto a retained root (snapshot), obtained from
/// [`UnaFS::open_snapshot`]. It reads paths, directories, data, and attributes
/// AS THEY WERE at snapshot time, through the snapshot's frozen inode map — and
/// it exposes NO mutating method, so "a snapshot cannot be written" is a fact of
/// the type, not a runtime policy check (the K8c read-only constraint made
/// unrepresentable).
///
/// The view borrows the mount (`&mut UnaFS`, via its device) for its lifetime,
/// carrying its own frozen `imap`; every read routes through the SAME bounded
/// primitives the live mount uses (`UnaFS::*_via`). Reads never touch the
/// refcount map, the reclaim queue, or the live/active root — the view only
/// issues `read_block`s against blocks the snapshot pins.
///
/// Access control lives one layer up (the kernel verb / ACL seam enforces the
/// K8c current-ACL rule against the LIVE object); this handle is pure bytes.
pub struct SnapshotView<'a, D: BlockDevice> {
    device: &'a mut D,
    block_count: u64,
    root_inode: u64,
    /// The snapshot's frozen inode map (logical id → physical inode block).
    imap: Vec<u64>,
    generation: u64,
}

impl<'a, D: BlockDevice> SnapshotView<'a, D> {
    /// The generation stamp of the retained root this view reads.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Resolve a path to a logical inode id AS OF the snapshot.
    pub fn resolve_path(&mut self, path: &str) -> Result<u64, FileSystemError> {
        UnaFS::<D>::resolve_path_via(
            self.device,
            &[],
            self.block_count,
            &self.imap,
            self.root_inode,
            path,
        )
    }

    /// Read an inode AS OF the snapshot (size, kind, attributes at snapshot time).
    pub fn read_inode(&mut self, inode_id: u64) -> Result<Inode, FileSystemError> {
        UnaFS::<D>::read_inode_via(self.device, &[], self.block_count, &self.imap, inode_id)
    }

    /// List a directory AS OF the snapshot.
    pub fn ls(&mut self, inode_id: u64) -> Result<Vec<DirEntry>, FileSystemError> {
        UnaFS::<D>::ls_via(self.device, &[], self.block_count, &self.imap, inode_id)
    }

    /// Read file data AS OF the snapshot — the OLD bytes, even after the live
    /// object was overwritten or deleted (block-sharing + never-overwrite).
    pub fn read_data(
        &mut self,
        inode_id: u64,
        offset: u64,
        length: u64,
    ) -> Result<Vec<u8>, FileSystemError> {
        UnaFS::<D>::read_data_via(
            self.device,
            &[],
            self.block_count,
            &self.imap,
            inode_id,
            offset,
            length,
        )
    }

    /// Read one attribute of an inode AS OF the snapshot.
    pub fn get_attribute(
        &mut self,
        inode_id: u64,
        key: &str,
    ) -> Result<Option<AttributeValue>, FileSystemError> {
        UnaFS::<D>::get_attribute_via(
            self.device,
            &[],
            self.block_count,
            &self.imap,
            inode_id,
            key,
        )
    }
}

#[cfg(feature = "std")]
impl<D: BlockDevice> BandyMember for UnaFS<D> {
    fn publish(&self, topic: &str, msg: SMessage) -> anyhow::Result<()> {
        println!("[UNAFS] Broadcasting event to '{}': {:?}", topic, msg);
        Ok(())
    }
}

/// Cosine similarity between two `f32` vectors.
///
/// The square roots go through [`libm::sqrtf`] on every build — `std` and
/// `no_std` alike — so there is exactly ONE scoring path: a query answered by
/// the kernel over a mounted volume and the same query answered by a host
/// tool produce bit-identical scores. (`libm::sqrtf` is correctly rounded per
/// IEEE 754, matching `f32::sqrt` on hosts; `tests/query_kats.rs` pins both
/// facts with golden vectors.)
///
/// Mismatched lengths and zero-magnitude inputs score `0.0`.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let mag_a: f32 = libm::sqrtf(a.iter().map(|x| x * x).sum::<f32>());
    let mag_b: f32 = libm::sqrtf(b.iter().map(|x| x * x).sum::<f32>());
    if mag_a == 0.0 || mag_b == 0.0 {
        return 0.0;
    }
    dot / (mag_a * mag_b)
}

/// FSCKFREE (SR10912): a list that ends before its contents do.
const SHORT_LIST: FileSystemError = FileSystemError::CorruptVolume("a damaged list: it ends before its contents do");

/// ENTRYNUMBER (SR10912): an entry whose number is another inode's.
const WRONG_ENTRY: FileSystemError = FileSystemError::CorruptVolume("a damaged entry: its number is another file's");

/// `found-<id>`, or `found-<id>-2` and so on: the first that `list` does not have.
fn free_name(list: &[DirEntry], id: u64) -> String {
    let mut n = format!("found-{id}");
    let mut k = 1u64;
    while list.iter().any(|e| e.name == n) {
        k += 1; // ends: the list is finite
        n = format!("found-{id}-{k}");
    }
    n
}

/// FSCKFREE (SR10912): a folder of size 0 never had an entry. With pieces it has lost its size.
fn unlisted(folder: &Inode) -> Result<(), FileSystemError> {
    if folder.chunks.is_empty() { Ok(()) } else { Err(SHORT_LIST) }
}

/// FSCKFREE (SR10912): a name holds no NUL. In an inode block one reads as damage (a name whose length grew over a trailer).
fn plain_name(name: &str) -> Result<(), FileSystemError> {
    if name.contains('\0') { Err(InodeError::BadMeta("a name holds a NUL").into()) } else { Ok(()) }
}

/// ROWDOUBT (SR10913): the rows that say who may use an object.
pub(crate) fn is_access_row(key: &str) -> bool {
    key == "owner" || key.starts_with("grants:")
}

/// Sum a disk-derived extent list's lengths with overflow checking
/// (BEFS-HARDEN): a hostile volume's spilled-attribute extents drive the
/// allocation in `read_from_extents`, so a wrapping sum must be a graceful
/// `Err`, never a silently small (or debug-panicking) total.
fn checked_extent_total(extents: &ExtentList) -> Result<u64, FileSystemError> {
    extents
        .iter()
        .try_fold(0u64, |acc, e| acc.checked_add(e.length))
        .ok_or(FileSystemError::CorruptVolume("extent lengths overflow"))
}

// =========================================================================
// B302: the indexed catalog, the query planner, paths, timestamps
// =========================================================================

/// One query hit: the inode, its path, and its score (1.0 for boolean
/// predicates, the cosine similarity for a similarity predicate; `AND`
/// multiplies, `OR` takes the max).
///
/// `path` is absolute (`/a/b/c`, `/` for the root). It is EMPTY for an
/// object no directory names (a bare [`UnaFS::create_inode`]).
#[derive(Debug, Clone, PartialEq)]
pub struct QueryHit {
    pub inode_id: u64,
    pub path: String,
    pub score: f32,
}

/// What [`UnaFS::stat`] reports: the inode's identity, kind, size, parent
/// link and timestamps (unix seconds; all 0 on a pre-v6 volume, which has
/// nowhere to keep them).
#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    pub inode_id: u64,
    pub kind: FileKind,
    pub size: u64,
    pub parent: u64,
    pub ctime: u64,
    pub mtime: u64,
    pub atime: u64,
    /// The nanoseconds of the three.
    pub ctime_ns: u32,
    pub mtime_ns: u32,
    pub atime_ns: u32,
}

/// Longest parent chain [`UnaFS::path_of`] follows before calling the volume
/// corrupt (a cycle or a forged chain can never spin it forever).
pub const MAX_PATH_DEPTH: usize = 4096;

impl From<BtreeError> for FileSystemError {
    fn from(e: BtreeError) -> Self {
        match e {
            BtreeError::Storage(s) => FileSystemError::Storage(s),
            BtreeError::NoSpace => FileSystemError::NoSpace,
            BtreeError::BadMagic(_) => FileSystemError::CorruptVolume("index node: bad magic"),
            BtreeError::BadVersion(_, _) => FileSystemError::CorruptVolume("index node: bad version"),
            BtreeError::BadChecksum(_) => FileSystemError::CorruptVolume("index node: bad checksum"),
            BtreeError::Malformed(_, why) => FileSystemError::CorruptVolume(why),
            BtreeError::Corrupt(why) => FileSystemError::CorruptVolume(why),
            BtreeError::KeyTooLarge(_) => FileSystemError::CorruptVolume("index key too large"),
            BtreeError::ValueTooLarge(_) => FileSystemError::CorruptVolume("index value too large"),
            BtreeError::NodeOverflow(_) => FileSystemError::CorruptVolume("index node overflow"),
        }
    }
}

/// Where a query's candidates come from: the v6 trees, or the v3–v5 flat list.
enum CandidateSource {
    Tree(CatalogRecord),
    Flat(Vec<CatalogEntry>),
}

impl<D: BlockDevice> UnaFS<D> {
    /// Account index-node writes in the bench counters (the tree writes
    /// through its own store, not `write_fresh`).
    fn count_index_writes(&mut self, written: u64) {
        self.txn_blocks += written;
        self.stats.blocks_written += written;
    }

    /// The v6 catalog record (`None` on a v3–v5 volume, whose catalog is the
    /// flat list).
    pub fn catalog_record(&mut self) -> Result<Option<CatalogRecord>, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        if !self.superblock.indexed() {
            return Ok(None);
        }
        let id = self.superblock.catalog_inode;
        let inode = self.read_inode(id)?;
        let data = self.read_data(id, 0, inode.size)?;
        CatalogRecord::from_bytes(&data, self.superblock.block_count)
            .map(Some)
            .ok_or(FileSystemError::CorruptVolume("catalog record invalid"))
    }

    /// One attribute's value off an already-read inode (inline, or spilled —
    /// read from its extents).
    fn attribute_of(
        &mut self,
        inode: &Inode,
        key: &str,
    ) -> Result<Option<AttributeValue>, FileSystemError> {
        if let Some(v) = inode.attributes.get(key) {
            return Ok(Some(v.clone()));
        }
        if let Some(extents) = inode.large_attributes.get(key) {
            let total = checked_extent_total(extents)?;
            let data = self.read_from_extents(extents, 0, total, total)?;
            let val: AttributeValue = crate::codec::deserialize(&data)
                .map_err(|_| FileSystemError::InvalidAttributeData)?;
            return Ok(Some(val));
        }
        Ok(None)
    }

    /// The value a set, a remove or a delete takes out of the index. ROWDOUBT (SR10913): one that cannot be decoded is `None`, or
    /// nobody could mend the row or delete the file. Its index entry stays behind; a query asks the inode again, and
    /// `fsck --repair` scrubs what a deleted inode left.
    fn old_value(&mut self, inode: &Inode, key: &str) -> Result<Option<AttributeValue>, FileSystemError> {
        match self.attribute_of(inode, key) {
            Err(FileSystemError::InvalidAttributeData | FileSystemError::CorruptVolume(_)) => Ok(None),
            r => r,
        }
    }

    /// Every index fact an inode contributes (one per attribute).
    fn facts_of(&mut self, inode: &Inode) -> Result<Vec<IndexFact>, FileSystemError> {
        let mut out = Vec::new();
        for (k, v) in &inode.attributes {
            out.push(IndexFact::new(k, v, inode.id));
        }
        for k in inode.large_attributes.keys().cloned().collect::<Vec<_>>() {
            if inode.attributes.contains_key(&k) {
                continue;
            }
            if let Some(v) = self.old_value(inode, &k)? {
                out.push(IndexFact::new(&k, &v, inode.id));
            }
        }
        Ok(out)
    }

    /// Remove then insert index facts, inside the caller's transaction.
    ///
    /// v6: log-time B+tree removes/inserts on both trees (path-copy CoW through
    /// the volume's refcount map) and ONE catalog-record rewrite when a root
    /// moved. v3–v5: the flat list, read once, filtered by `(inode, key)`,
    /// appended, rewritten once (the legacy O(n) path those volumes keep).
    fn index_apply(
        &mut self,
        removes: &[IndexFact],
        inserts: &[IndexFact],
    ) -> Result<(), FileSystemError> {
        if removes.is_empty() && inserts.is_empty() {
            return Ok(());
        }
        let catalog_id = self.superblock.catalog_inode;
        if catalog_id == 0 {
            return Ok(());
        }
        let Some(rec) = self.catalog_record()? else {
            let inode = self.read_inode(catalog_id)?;
            let data = self.read_data(catalog_id, 0, inode.size)?;
            let mut entries = deserialize_catalog(&data)?;
            entries.retain(|e| {
                !removes
                    .iter()
                    .any(|f| f.inode_id == e.inode_id && f.key_hash == e.key_hash)
            });
            for f in inserts {
                entries.push(CatalogEntry {
                    key_hash: f.key_hash,
                    val_hash: hash_value(&f.value),
                    inode_id: f.inode_id,
                });
            }
            let new_data = serialize_catalog(&entries)?;
            if new_data != data {
                self.rewrite_data_inner(catalog_id, &new_data)?;
            }
            return Ok(());
        };

        let mut eq = Btree::open(rec.eq_root, LexCmp);
        let mut ord = Btree::open(rec.ord_root, LexCmp);
        let mut entries = rec.entries;
        let written = {
            let mut store = self.node_store(); // UNAFSWRITE2 (B861)
            for f in removes {
                // NAMEINDEX (B432): a name fact lives in the ORDERED tree only — `entries` stays the attribute count.
                if !nameindex::is_name_fact(f) && eq.remove(&mut store, &f.eq_key())?.is_some() {
                    entries = entries.saturating_sub(1);
                }
                if let Some(k) = f.ord_key() {
                    ord.remove(&mut store, &k)?;
                }
            }
            for f in inserts {
                if !nameindex::is_name_fact(f) && eq.insert(&mut store, &f.eq_key(), &[])?.is_none() {
                    entries = entries.saturating_add(1);
                }
                if let Some(k) = f.ord_key() {
                    ord.insert(&mut store, &k, &[])?;
                }
            }
            store.written
        };
        self.count_index_writes(written);
        let new = CatalogRecord {
            eq_root: eq.root(),
            ord_root: ord.root(),
            entries,
        };
        if new != rec {
            self.rewrite_data_inner(catalog_id, &new.to_bytes())?;
        }
        Ok(())
    }

    /// Every block the catalog inode's two index trees reach (v6), read
    /// through an explicit device — shared by the live fsck walk and the
    /// snapshot walk. Empty for a catalog without a record.
    fn catalog_tree_blocks_via(
        device: &mut D,
        held: &[(u64, Vec<u8>)],
        block_count: u64,
        catalog: &Inode,
    ) -> Result<Vec<u64>, FileSystemError> {
        if catalog.size == 0 {
            return Ok(Vec::new());
        }
        let data = Self::read_from_extents_via(
            device,
            held,
            block_count,
            &catalog.chunks,
            0,
            catalog.size,
            catalog.size,
        )?;
        let rec = CatalogRecord::from_bytes(&data, block_count)
            .ok_or(FileSystemError::CorruptVolume("catalog record invalid"))?;
        let mut store = ReadStore { device, held };
        let mut out = Btree::open(rec.eq_root, LexCmp).reachable_blocks(&mut store)?;
        out.extend(Btree::open(rec.ord_root, LexCmp).reachable_blocks(&mut store)?);
        for &b in &out {
            if b >= block_count {
                return Err(FileSystemError::CorruptVolume("index node past volume"));
            }
        }
        Ok(out)
    }

    /// Every `(inode id, eq-key, ord-key?)` the index holds — fsck's orphan
    /// scan. v3–v5: the flat list's ids.
    pub(crate) fn index_inode_ids(&mut self) -> Result<BTreeSet<u64>, FileSystemError> {
        let mut ids = BTreeSet::new();
        match self.candidate_source()? {
            Some(CandidateSource::Flat(entries)) => {
                ids.extend(entries.iter().map(|e| e.inode_id));
            }
            Some(CandidateSource::Tree(rec)) => {
                let mut store = ReadStore { device: &mut self.device, held: &self.fresh_held };
                for root in [rec.eq_root, rec.ord_root] {
                    for (k, _) in Btree::open(root, LexCmp).range(&mut store, None, None, false)? {
                        if let Some(id) = crate::index::inode_of_key(&k) {
                            ids.insert(id);
                        }
                    }
                }
            }
            None => {}
        }
        Ok(ids)
    }

    /// Scrub every index entry naming an inode in `dead` (fsck repair), in the
    /// caller's transaction. Returns the number of equality / flat entries
    /// removed (one per indexed attribute).
    pub(crate) fn index_scrub_ids(&mut self, dead: &BTreeSet<u64>) -> Result<usize, FileSystemError> {
        let catalog_id = self.superblock.catalog_inode;
        match self.candidate_source()? {
            Some(CandidateSource::Flat(mut entries)) => {
                let before = entries.len();
                entries.retain(|e| !dead.contains(&e.inode_id));
                let n = before - entries.len();
                if n > 0 {
                    let data = serialize_catalog(&entries)?;
                    self.rewrite_data_inner(catalog_id, &data)?;
                }
                Ok(n)
            }
            Some(CandidateSource::Tree(rec)) => {
                let mut doomed: [Vec<Vec<u8>>; 2] = [Vec::new(), Vec::new()];
                {
                    let mut store = ReadStore { device: &mut self.device, held: &self.fresh_held };
                    for (i, root) in [rec.eq_root, rec.ord_root].into_iter().enumerate() {
                        for (k, _) in Btree::open(root, LexCmp).range(&mut store, None, None, false)? {
                            if crate::index::inode_of_key(&k).is_some_and(|id| dead.contains(&id)) {
                                doomed[i].push(k);
                            }
                        }
                    }
                }
                let n = doomed[0].len();
                if n == 0 && doomed[1].is_empty() {
                    return Ok(0);
                }
                let mut eq = Btree::open(rec.eq_root, LexCmp);
                let mut ord = Btree::open(rec.ord_root, LexCmp);
                let written = {
                    let mut store = self.node_store(); // UNAFSWRITE2 (B861)
                    for k in &doomed[0] {
                        eq.remove(&mut store, k)?;
                    }
                    for k in &doomed[1] {
                        ord.remove(&mut store, k)?;
                    }
                    store.written
                };
                self.count_index_writes(written);
                let new = CatalogRecord {
                    eq_root: eq.root(),
                    ord_root: ord.root(),
                    entries: rec.entries.saturating_sub(n as u64),
                };
                self.rewrite_data_inner(catalog_id, &new.to_bytes())?;
                Ok(n)
            }
            None => Ok(0),
        }
    }

    fn candidate_source(&mut self) -> Result<Option<CandidateSource>, FileSystemError> {
        let catalog_id = self.superblock.catalog_inode;
        if catalog_id == 0 {
            return Ok(None);
        }
        if let Some(rec) = self.catalog_record()? {
            return Ok(Some(CandidateSource::Tree(rec)));
        }
        let inode = self.read_inode(catalog_id)?;
        let data = self.read_data(catalog_id, 0, inode.size)?;
        Ok(Some(CandidateSource::Flat(deserialize_catalog(&data)?)))
    }

    /// The candidate inode ids for one predicate: a SUPERSET of its matches
    /// (the verifier decides). Equality is one prefix range of the equality
    /// tree; `!=` and similarity take every inode carrying the key; the
    /// ordering operators are ordered-tree range scans.
    fn predicate_candidates(
        &mut self,
        src: &CandidateSource,
        p: &Predicate,
    ) -> Result<BTreeSet<u64>, FileSystemError> {
        let kh = crate::hash::hash_bytes(p.key.as_bytes());
        let mut out = BTreeSet::new();
        match src {
            CandidateSource::Flat(entries) => {
                let vh = matches!(p.op, QueryOp::Eq).then(|| hash_value(&p.value));
                for e in entries {
                    if e.key_hash == kh && vh.is_none_or(|v| v == e.val_hash) {
                        out.insert(e.inode_id);
                    }
                }
            }
            CandidateSource::Tree(rec) => {
                let mut store = ReadStore { device: &mut self.device, held: &self.fresh_held };
                let ranges: Vec<(u64, Vec<u8>, Vec<u8>)> = match &p.op {
                    QueryOp::Eq => {
                        let (lo, hi) = crate::index::eq_range(kh, Some(hash_value(&p.value)));
                        alloc::vec![(rec.eq_root, lo, hi)]
                    }
                    QueryOp::Neq | QueryOp::SimilarityGt(_) => {
                        let (lo, hi) = crate::index::eq_range(kh, None);
                        alloc::vec![(rec.eq_root, lo, hi)]
                    }
                    QueryOp::Gt | QueryOp::Ge => crate::index::ordered_scans(kh, Some(&p.value), None)
                        .into_iter()
                        .map(|s| (rec.ord_root, s.lo, s.hi))
                        .collect(),
                    QueryOp::Lt | QueryOp::Le => crate::index::ordered_scans(kh, None, Some(&p.value))
                        .into_iter()
                        .map(|s| (rec.ord_root, s.lo, s.hi))
                        .collect(),
                    QueryOp::Range { .. } => {
                        crate::index::ordered_scans(kh, Some(&p.value), p.value_hi.as_ref())
                            .into_iter()
                            .map(|s| (rec.ord_root, s.lo, s.hi))
                            .collect()
                    }
                };
                for (root, lo, hi) in ranges {
                    let tree = Btree::open(root, LexCmp);
                    for (k, _) in tree.range(&mut store, Some(&lo), Some(&hi), false)? {
                        if let Some(id) = crate::index::inode_of_key(&k) {
                            out.insert(id);
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// `AND` intersects, `OR` unions, a predicate asks the index.
    fn expr_candidates(
        &mut self,
        src: &CandidateSource,
        e: &Expr,
    ) -> Result<BTreeSet<u64>, FileSystemError> {
        match e {
            Expr::Pred(p) => self.predicate_candidates(src, p),
            Expr::And(v) => {
                let mut acc: Option<BTreeSet<u64>> = None;
                for c in v {
                    let set = self.expr_candidates(src, c)?;
                    acc = Some(match acc {
                        None => set,
                        Some(a) => a.intersection(&set).copied().collect(),
                    });
                    if acc.as_ref().is_some_and(|a| a.is_empty()) {
                        break;
                    }
                }
                Ok(acc.unwrap_or_default())
            }
            Expr::Or(v) => {
                let mut acc = BTreeSet::new();
                for c in v {
                    acc.extend(self.expr_candidates(src, c)?);
                }
                Ok(acc)
            }
        }
    }

    /// Parse, gather candidates, verify. The shared body of
    /// [`query`](Self::query) and [`query_inodes`](Self::query_inodes).
    fn query_matches(&mut self, query_str: &str) -> Result<Vec<(Inode, f32)>, FileSystemError> {
        self.query_matches_upto(query_str, usize::MAX).map(|(v, _)| v)
    }

    /// [`query_matches`](Self::query_matches) stopping at `limit` hits (`true` = a further hit exists); `limit`
    /// below `usize::MAX` reserves each push fallibly (MEMROOM, CONDITIONS-R3 1).
    fn query_matches_upto(&mut self, query_str: &str, limit: usize) -> Result<(Vec<(Inode, f32)>, bool), FileSystemError> {
        let query = Query::parse(query_str).map_err(FileSystemError::Query)?;
        let Some(src) = self.candidate_source()? else {
            return Ok((Vec::new(), false));
        };
        let candidates = self.expr_candidates(&src, &query.expr)?;
        let bounded = limit != usize::MAX;
        let mut keys: Vec<String> = query.expr.predicates().iter().map(|p| p.key.clone()).collect();
        keys.sort();
        keys.dedup();

        let mut results = Vec::new();
        for id in candidates {
            let inode = match self.read_inode(id) {
                Ok(i) => i,
                Err(FileSystemError::NotFound) => continue, // stale index entry
                Err(e) => return Err(e),
            };
            let mut values: BTreeMap<&str, AttributeValue> = BTreeMap::new();
            for k in &keys {
                // A spilled value that fails to decode is "absent", as before.
                match self.attribute_of(&inode, k) {
                    Ok(Some(v)) => {
                        values.insert(k.as_str(), v);
                    }
                    Ok(None) | Err(FileSystemError::InvalidAttributeData) => {}
                    Err(e) => return Err(e),
                }
            }
            if let Some(score) = query.expr.eval(&mut |k: &str| values.get(k).cloned()) {
                if results.len() >= limit {
                    return Ok((results, true));
                }
                if bounded {
                    results.try_reserve(1).map_err(|_| FileSystemError::OutOfMemory)?;
                }
                results.push((inode, score));
            }
        }
        Ok((results, false))
    }

    /// The absolute path of `inode_id`, derived from the v6 parent pointers
    /// in O(depth) inode reads — no name-tree walk. `/` for the root; EMPTY
    /// for an unnamed object (a bare `create_inode`, a system inode). On a
    /// v3–v5 volume (no parent pointers) this walks the name tree once.
    pub fn path_of(&mut self, inode_id: u64) -> Result<String, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let root = self.superblock.root_inode;
        if inode_id == root {
            return Ok(String::from("/"));
        }
        if !self.superblock.indexed() {
            return Ok(self.path_map()?.remove(&inode_id).unwrap_or_default());
        }
        let mut parts: Vec<String> = Vec::new();
        let mut cur = inode_id;
        for _ in 0..MAX_PATH_DEPTH {
            if cur == root {
                let mut path = String::new();
                for p in parts.iter().rev() {
                    path.push('/');
                    path.push_str(p);
                }
                return Ok(path);
            }
            let inode = self.read_inode(cur)?;
            if inode.parent == 0 {
                return Ok(String::new());
            }
            let name = match inode.name {
                Some(n) => n,
                // A name too long for the trailer: the parent's listing has it.
                None => match self.ls(inode.parent)?.into_iter().find(|e| e.inode_id == cur) {
                    Some(e) => e.name,
                    None => return Ok(String::new()),
                },
            };
            parts.push(name);
            cur = inode.parent;
        }
        Err(FileSystemError::CorruptVolume("parent chain too deep or cyclic"))
    }

    /// Every name-reachable inode's absolute path, by one walk of the name
    /// tree (the v3–v5 fallback; the first name found wins).
    fn path_map(&mut self) -> Result<BTreeMap<u64, String>, FileSystemError> {
        let root = self.superblock.root_inode;
        let mut map: BTreeMap<u64, String> = BTreeMap::new();
        map.insert(root, String::from("/"));
        let mut stack: Vec<(u64, String)> = alloc::vec![(root, String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            for e in self.ls(dir)? {
                if map.contains_key(&e.inode_id) {
                    continue; // a corrupt volume's cycle: first name wins
                }
                let path = format!("{}/{}", prefix, e.name);
                map.insert(e.inode_id, path.clone());
                if e.kind == FileKind::Directory {
                    stack.push((e.inode_id, path));
                }
            }
        }
        Ok(map)
    }

    /// Restamp an inode's parent pointer and name (fsck repair), inside the
    /// caller's transaction.
    pub(crate) fn relink_inode(&mut self, id: u64, parent: u64, name: &str) -> Result<(), FileSystemError> {
        let mut inode = self.read_inode(id)?;
        let old = inode.name.clone();
        inode.parent = parent;
        inode.name = Some(String::from(name));
        self.write_inode(&inode)?;
        // NAMEINDEX (B432): a restamped name restamps its facts.
        let gone = old.map(|o| self.name_facts(id, &o)).unwrap_or_default();
        let born = self.name_facts(id, name);
        self.index_apply(&gone, &born)
    }

    /// Record `parent` and `name` on an object of an earlier volume version that has neither, so that it is found by its
    /// parent like the rest (HELDHOME SR10305). One transaction.
    pub fn relink(&mut self, id: u64, parent: u64, name: &str) -> Result<(), FileSystemError> {
        self.txn_guard(|fs| {
            fs.relink_inode(id, parent, name)?;
            fs.maybe_commit()
        })
    }

    /// Identity, size, parent link and timestamps of an inode (the kernel's
    /// `DirEnt.mtime` source).
    pub fn stat(&mut self, inode_id: u64) -> Result<Stat, FileSystemError> {
        self.read_gate()?; // UNAFSCONTRACT2 (SR10246): the committed tree only
        let inode = self.read_inode(inode_id)?;
        Ok(Stat {
            inode_id,
            kind: inode.kind,
            size: inode.size,
            parent: inode.parent,
            ctime: inode.ctime,
            mtime: inode.mtime,
            atime: inode.atime,
            ctime_ns: inode.ctime_ns,
            mtime_ns: inode.mtime_ns,
            atime_ns: inode.atime_ns,
        })
    }

    /// GEODEMETA (LEDGER SR148): set an inode's three §R7 times to exactly these values — the one write
    /// that does not stamp from [`crate::clock::now`]. It is the restore seam of an archive's unpack
    /// (`handlers/geode`): create, write and `set_attribute` stamp the clock, so the archived times are
    /// put back last. Nothing else in the record changes and nothing is indexed (times are not catalog
    /// facts). A v3–v5 volume has no meta trailer, so there the times are not kept, as on every write.
    /// One transaction.
    pub fn set_times(&mut self, inode_id: u64, ctime: u64, mtime: u64, atime: u64) -> Result<(), FileSystemError> {
        let at = |secs| Stamp { secs, ns: 0 };
        self.txn_guard(|fs| fs.set_times_staged(inode_id, at(ctime), at(mtime), at(atime)))
    }

    /// [`set_times`](Self::set_times) with nanoseconds. A file whose inode has no room for them keeps the seconds given, which
    /// is said. "Now" is [`stamp`](Self::stamp), asked in the same hold and handed on unchanged: a time equal to
    /// [`last_stamp`](Self::last_stamp) is the volume's own, and without room it is the next whole second, as for every change.
    pub fn set_stamps(&mut self, inode_id: u64, ctime: Stamp, mtime: Stamp, atime: Stamp) -> Result<(), FileSystemError> {
        let before = self.before;
        self.last_in_use = ctime == self.last;
        if self.last_in_use {
            self.before = None; // the time asked for is used here (SR10916)
        }
        let r = self.txn_guard(|fs| fs.set_times_staged(inode_id, ctime, mtime, atime));
        self.last_in_use = false;
        if r.is_err() || self.has_staged() {
            self.before = self.before.max(before);
        }
        r
    }

    fn set_times_staged(&mut self, inode_id: u64, ctime: Stamp, mtime: Stamp, atime: Stamp) -> Result<(), FileSystemError> {
        if [ctime, mtime, atime].iter().any(|t| t.ns >= 1_000_000_000) {
            return Err(InodeError::BadMeta("nanoseconds past the second").into());
        }
        let mut inode = self.read_inode(inode_id)?;
        let mut t = [ctime, mtime, atime];
        if self.superblock.indexed() && !inode.ns_fits(inode.meta_bytes().len(), self.superblock.spill_capable())? {
            // FINETIMES2 (SR10903): "now" is the time the volume gave last: `write_inode` rounds it up. One a program chose is cut.
            let mut cut = false;
            for t in t.iter_mut().filter(|t| **t != self.last && t.ns != 0) {
                (t.ns, cut) = (0, true);
            }
            if cut {
                self.note_no_room(&inode);
            }
        }
        (inode.ctime, inode.mtime, inode.atime) = (t[0].secs, t[1].secs, t[2].secs);
        (inode.ctime_ns, inode.mtime_ns, inode.atime_ns) = (t[0].ns, t[1].ns, t[2].ns);
        self.write_inode(&inode)?;
        self.maybe_commit()
    }
}

/// XTS (B689): the superblock's `version` field (§R2: bytes 5..9 of block 0, after the 5-byte magic) as it
/// sits on the disk.
fn stamp_of(block0: &[u8]) -> u32 {
    u32::from_le_bytes([block0[5], block0[6], block0[7], block0[8]])
}

/// XTS (B689): write the superblock's `version` field in place.
fn set_stamp(block0: &mut [u8], version: u32) {
    block0[5..9].copy_from_slice(&version.to_le_bytes());
}

/// XTS (rmbp-ledger B689, VOLKEY M2): ENCIPHER — copy the UNKEYED v7 volume on `src`, block for block, into
/// `dst` as a KEYED, CIPHERED volume (unafs-records.md §R2b): every block but block 0 AES-256-XTS under `key`
/// (tweak = block number, [`VolumeCipher`](crate::storage::VolumeCipher)), then block 0 LAST — the
/// superblock byte-identical but for its stamp ([`VERSION_CIPHERED`](crate::keyslot::VERSION_CIPHERED)) and
/// `slot` in sector 1 — then a flush. `slot` and `key` come from one
/// [`KeySlot::seal_ciphered`](crate::keyslot::KeySlot::seal_ciphered).
///
/// A copy, never in place: a cut mid-way leaves `src` whole and `dst` without a superblock (block 0 is
/// written last), so no crash can leave a half-ciphered volume. The caller makes `dst` the volume
/// afterwards (`tools/unafs key --cipher`: a sibling file, then an atomic rename). `key` is CALLER-TRUSTED:
/// nothing here checks it against `slot` (both come from one `seal_ciphered`). `src` must be
/// committed (unmounted, or mounted and idle) and v7: an older volume migrates first. Returns the blocks
/// written.
pub fn encipher<S: BlockDevice, T: BlockDevice>(
    src: &mut S,
    dst: &mut T,
    slot: &crate::keyslot::KeySlot,
    key: &crate::keyslot::VolumeKey,
) -> Result<u64, FileSystemError> {
    if slot.cipher != crate::keyslot::CIPHER_AES256_XTS {
        return Err(FileSystemError::KeySlot(crate::keyslot::KeySlotError::Unsupported));
    }
    let mut b0 = alloc::vec![0u8; BLOCK_SIZE as usize];
    src.read_block(0, &mut b0)?;
    let sb = Superblock::from_bytes(&b0)?;
    if crate::keyslot::KeySlot::parse(&b0).map_err(FileSystemError::KeySlot)?.is_some() {
        return Err(FileSystemError::KeySlot(crate::keyslot::KeySlotError::AlreadyKeyed));
    }
    if sb.version != crate::superblock::VERSION_PAGED_MAPS {
        return Err(SuperblockError::InvalidVersion(sb.version).into());
    }
    let n = sb.block_count;
    let room = dst.block_count();
    if room != 0 && room < n {
        return Err(SuperblockError::Geometry("encipher: the destination is smaller than the volume").into());
    }
    let mut cipher = crate::storage::VolumeCipher::new(key)?;
    let mut buf = alloc::vec![0u8; BLOCK_SIZE as usize];
    for id in 1..n {
        src.read_block(id, &mut buf)?;
        dst.write_block(id, cipher.seal(id, 0, &buf)?)?;
    }
    set_stamp(&mut b0, crate::keyslot::VERSION_CIPHERED);
    slot.encode_into(&mut b0);
    dst.write_block(0, &b0)?;
    dst.flush()?;
    Ok(n)
}

// =========================================================================
// UNAFSGROW (rmbp-ledger B347): grow a volume in place to a larger block count.
// =========================================================================

/// What a grow did: the block counts before and after, and the free-block
/// counts either side (the difference is the added blocks minus the refcount
/// map's own growth).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrowReport {
    pub from: u64,
    pub to: u64,
    pub free_before: u64,
    pub free_after: u64,
}

/// Mount the volume on `device` and grow it to `new_block_count` 4 KiB blocks
/// ([`UnaFS::grow`]); returns the mounted, grown filesystem and the report.
/// The one implementation behind `tools/unafs grow`, the kernel installer and
/// `tests unafsgrow`.
pub fn grow<D: BlockDevice>(
    device: D,
    new_block_count: u64,
) -> Result<(UnaFS<D>, GrowReport), FileSystemError> {
    let mut fs = UnaFS::mount(device)?;
    let report = fs.grow(new_block_count)?;
    Ok((fs, report))
}

impl<D: BlockDevice> UnaFS<D> {
    /// GROW the volume to `new_block_count` blocks, in place, crash-safe (under the device contract and S, [`Doubt`]).
    ///
    /// There is no bitmap and no inode table to extend under the CoW format:
    /// allocation is the refcount map (its leaf count is a function of the
    /// block count) and inodes hang from the inode map (sized by inode ids,
    /// not by the volume). So the grow extends the map and rewrites block 0 —
    /// NEW STRUCTURES FIRST, SUPERBLOCK LAST:
    ///
    /// 1. refuse a shrink, a size the map cannot address
    ///    ([`Superblock::validate`]: past two map levels, or past one on a
    ///    pre-v5 volume), and a device whose last block is not readable;
    /// 2. extend the in-RAM map with the allocation ceiling at the OLD end;
    /// 3. commit with [`ROOT_FLAG_GROW`](crate::root::ROOT_FLAG_GROW): the map
    ///    for the new size lands in blocks below the old end, the root flips;
    /// 4. rewrite block 0 with the new `block_count`, flush;
    /// 5. lift the ceiling and commit again with the flag clear.
    ///
    /// A power cut before 3's flip leaves the old volume; between 3 and 4,
    /// mount reads the volume at the old size (the flag admits the larger map)
    /// and a re-run finishes the grow; after 4 the volume is the new size.
    /// Growing to the current size is a no-op. Needs auto-commit on (no
    /// transaction in flight).
    ///
    /// UNAFSCONTRACT2 (SR10246): a multi-commit op, OUTSIDE the one-commit rule of the other Result ops. When the GROW
    /// commit's slot write (or its flush) answered an error and the read-back settled it Landed on a Settled instance,
    /// the RAM is what a new mount of that medium loads (the interrupted-grow state) and `grow` re-runs itself once from
    /// the top, as a re-run after a new mount does. `Err` with [`CommitStats::commits`] moved across the call = a
    /// commit of the grow landed (the v6 -> v7 migration's or the GROW root): a new mount and `grow` finish it.
    /// UNAFSCONTRACT3 (SR10250): `Err`, `commits` unmoved, standing Unknown and a cause that is not `MustRemount` = its
    /// first commit is in doubt (may or may not have landed); any other `Err` = no commit of the grow landed. A
    /// non-Settled instance answers `MustRemount`.
    pub fn grow(&mut self, new_block_count: u64) -> Result<GrowReport, FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246)
        let rb = self.readbacks;
        let free_before = self.free_blocks();
        match self.grow_once(new_block_count) {
            Err(_) if self.readbacks != rb && self.standing == Standing::Settled => {
                self.grow_once(new_block_count).map(|g| GrowReport { free_before, ..g })
            }
            r => r,
        }
    }

    fn grow_once(&mut self, new_block_count: u64) -> Result<GrowReport, FileSystemError> {
        let from = self.superblock.block_count;
        let free_before = self.free_blocks();
        if new_block_count < from {
            return Err(SuperblockError::Geometry("grow refuses a shrink").into());
        }
        if new_block_count == from {
            return Ok(GrowReport { from, to: from, free_before, free_after: free_before });
        }
        if !self.autocommit || self.txn_blocks != 0 {
            return Err(SuperblockError::Geometry("grow needs a committed volume (auto-commit on)").into());
        }
        // UNAFSMAP: a v6 volume migrates to the paged maps first (its first
        // commit does), so the grow is sized against the v7 wall.
        if self.migrate_pending {
            self.commit()?;
        }
        let mut grown = self.superblock.clone();
        grown.block_count = new_block_count;
        grown.validate()?;
        // VOLKEY (B684): block 0 is built here, before any write, through `block0` — a keyed volume keeps
        // its slot across the grow.
        let sb_block = self.block0(&grown)?;
        let dev_blocks = self.device.block_count();
        if dev_blocks != 0 && dev_blocks < new_block_count {
            return Err(SuperblockError::Geometry("grow past the end of the device").into());
        }
        // The device must reach the new last block (a short image file or a
        // partition span that stops early is refused here, before any write).
        let mut probe = alloc::vec![0u8; BLOCK_SIZE as usize];
        self.device.read_block(new_block_count - 1, &mut probe)?;

        // 2 + 3: the map for the new size, written below the old end.
        self.refmap.try_grow(new_block_count, from)?;
        self.root_flags = crate::root::ROOT_FLAG_GROW;
        let rb = self.readbacks;
        if let Err(e) = self.commit() {
            self.root_flags = 0;
            self.txn_unwind();
            return Err(e);
        }
        if self.readbacks != rb {
            // UNAFSCONTRACT2 (SR10246): the GROW root landed by read-back and the RAM was reloaded from it (or the reload
            // failed: Poisoned) — never go on from that RAM; `grow` re-runs from the top on a Settled instance.
            return Err(FileSystemError::MustRemount);
        }
        // 4: the superblock, last.
        // UNAFSCONTRACT4 (SR10258): through the one block-0 rewrite (R0): a failed write is read back and put back.
        if let Err(e) = self.rewrite_block0_op(sb_block) {
            // On disk: the old superblock under a GROW root — mountable at the old size; re-derive RAM from the disk. Or
            // VolumeAtRisk: the instance is Unknown (the unwind below only drops its read view).
            self.root_flags = 0;
            self.txn_unwind();
            return Err(e);
        }
        self.superblock = grown;
        // 5: lift the ceiling, clear the flag.
        self.refmap.set_limit(new_block_count);
        self.root_flags = 0;
        if let Err(e) = self.commit() {
            self.txn_unwind();
            return Err(e);
        }
        Ok(GrowReport {
            from,
            to: new_block_count,
            free_before,
            free_after: self.free_blocks(),
        })
    }

    /// UNAFSGROW test seam: run a grow's steps 1–3 only (the GROW root flips,
    /// block 0 is NOT rewritten) — exactly a power cut between the root flip
    /// and the superblock write. The instance must be dropped afterwards.
    #[doc(hidden)]
    pub fn grow_interrupted_before_superblock(&mut self, new_block_count: u64) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT2 (SR10246): refused before any I/O on a non-Settled instance
        let from = self.superblock.block_count;
        let mut grown = self.superblock.clone();
        grown.block_count = new_block_count;
        grown.validate()?;
        self.refmap.try_grow(new_block_count, from)?;
        self.root_flags = crate::root::ROOT_FLAG_GROW;
        self.commit()
    }

    /// UNAFSMAP test seam: run the v6 → v7 migration's first step only (the
    /// paged maps commit under a MIGRATE root; block 0 is NOT rewritten) —
    /// a power cut between the root flip and the superblock write. The
    /// instance must be dropped afterwards.
    #[doc(hidden)]
    pub fn migrate_interrupted_before_superblock(&mut self) -> Result<(), FileSystemError> {
        self.write_gate()?; // UNAFSCONTRACT (SR10245): it reaches `commit_flip`
        self.call_landed = false; // UNAFSCONTRACT2 (SR10246): a commit call like `commit`
        self.landed_written.clear(); // UNAFSCONTRACT4 (SR10258): R1 is per call
        if self.refmap.shape() == Shape::Legacy {
            self.refmap.convert_to_paged(&mut self.device)?;
            for b in self.imap_tree.convert_to_paged()? {
                self.free_block(b);
            }
        }
        self.migrate_pending = false;
        self.root_flags |= crate::root::ROOT_FLAG_MIGRATE;
        self.commit_inner()
    }
}

// QUARRY3 (rmbp-ledger B413)'s name search walk is gone: `find_names` is ONE range scan over the name
// index (NAMEINDEX B432, `nameindex.rs`).

#[cfg(test)]
mod dangling_entry {
    //! READSIDEFIX (LEDGER SR10249, F4): a directory entry whose inode is not in the map is damage, not absence.
    use super::*;
    use crate::storage::MemDevice;

    fn volume() -> UnaFS<MemDevice> {
        let mut dev = MemDevice::new();
        let blocks = 16 * 1024 * 1024 / BLOCK_SIZE;
        dev.write_block(blocks - 1, &alloc::vec![0u8; BLOCK_SIZE as usize]).unwrap();
        UnaFS::format(dev, 16).unwrap()
    }

    #[test]
    fn an_entry_whose_inode_is_not_in_the_map_is_corrupt_not_absent() {
        let mut fs = volume();
        let root = fs.superblock.root_inode;
        let sys = fs.mkdir(root, "system".into()).unwrap();
        let f = fs.create_file(sys, "USERS.DAT".into()).unwrap();
        fs.commit().unwrap();
        assert_eq!(fs.resolve_path("/system/USERS.DAT").unwrap(), f);
        // build the damaged volume: the entry stays, its inode leaves the map; committed and mounted fresh
        fs.imap_clear(f);
        fs.commit().unwrap();
        let mut back = UnaFS::mount(fs.device.clone()).unwrap();
        assert!(matches!(back.resolve_path("/system/USERS.DAT"), Err(FileSystemError::CorruptVolume(_))));
        // a true miss is still absence
        assert!(matches!(back.resolve_path("/system/NOPE.DAT"), Err(FileSystemError::RootMissing)));
        // an intermediate directory with no inode is damage too
        let mut fs = volume();
        let root = fs.superblock.root_inode;
        let sys = fs.mkdir(root, "system".into()).unwrap();
        let _ = fs.create_file(sys, "USERS.DAT".into()).unwrap();
        fs.commit().unwrap();
        fs.imap_clear(sys);
        fs.commit().unwrap();
        assert!(matches!(fs.resolve_path("/system/USERS.DAT"), Err(FileSystemError::CorruptVolume(_))));
    }
}
