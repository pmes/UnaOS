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

//! UnaFS: The Holy Grail of storage systems.
//!
//! This library implements a database disguised as a file system, capable of handling
//! massive streams and semantic queries.
//!
//! # no_std
//!
//! The crate is `#![no_std]` + `alloc` by default-off: the on-disk format types,
//! the [`codec`] serialization seam, the [`storage::BlockDevice`] trait, the
//! in-memory [`storage::MemDevice`], and the semantic query engine
//! ([`Query`] parsing, [`UnaFS::query`], and [`cosine_similarity`] — FP `sqrt`
//! routed through `libm`) compile without `std`. The host-native backends —
//! the `FileDevice` file backend, the [`io`] memory-map reader, and the bandy
//! event bus — live behind the default-on `std` feature.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg_attr(not(feature = "std"), macro_use)]
extern crate alloc;

pub mod adapter;
pub mod btree;
pub mod clock;
pub mod entropy; // DISKCIPHER: where a new volume's key comes from
pub mod catalog;
pub mod codec;
pub mod format;
pub mod fs;
pub mod fsck;
pub mod hash;
pub mod index;
pub mod inode;
pub mod keyslot; // VOLKEY (B684): the volume key slot, block 0 sector 1 (unafs-records.md §R2a)
#[cfg(feature = "std")]
pub mod io;
pub mod legacy;
pub mod maptree;
pub mod query;
pub mod readahead;
pub mod refmap;
pub mod presence; // READSIDEFIX (SR10249): this crate's errors in the ONE absence test's words
pub mod root;
pub mod storage;
pub mod superblock;
pub mod warnlog;

pub use adapter::{
    BlockAdapter, MemSectorDevice, Partition, PartitionScheme, PartitionSpan, PartitionTable,
    SECTOR_SIZE, SECTORS_PER_BLOCK, SectorDevice, SectorError, locate_unafs, parse_partitions,
};
pub use btree::{
    AsciiFoldCmp, Btree, BtreeError, Cursor, DeviceStore, KeyCmp, LexCmp, Node, NodeKind,
    NodeStore, TreeStats, U64Cmp,
};
pub use catalog::{CatalogEntry, deserialize_catalog, serialize_catalog};
pub use fs::{
    BatchFile, CommitError, CommitFate, CommitStats, DirEntry, Doubt, GrowReport, Landing, QueryHit, ReclaimEntry, Replaced, SNAPSHOT_CAP, SnapshotEntry,
    ROOM_MARGIN_REPLACE_DATA, ROOM_MARGIN_REPLACE_FRESH, ROOM_MARGIN_TRUNCATE, ROOM_MARGIN_WRITE_DATA, // UNAFSPERMIT (SR10262)
    Standing,
    DroppedVersions, PermitFrees, RoomPermit, // UNAFSPERMIT (SR10262)
    SnapshotView, Stat, UnaFS, cosine_similarity, grow,
};
pub use index::CatalogRecord;
pub use fs::nameindex::{NAME_KEY, NAME_SRC, NameFind, NameHit, NameIndexCheck, name_keys, name_match}; // NAMEINDEX (B432)
pub use fs::versions::{BOUND_PCT, RING_MAX, VersionCensus, VersionInfo}; // FILEVERSIONS (B714)
pub use format::{FormatParams, Formatted, format, format_partition};
pub use fsck::FsckReport;
pub use keyslot::{KdfParams, KeySlot, KeySlotError, RecoveryWords, Unlock, VolumeKey};
pub use inode::{AttributeValue, Extent, ExtentList, FileKind, Inode, InodeError, VersionsStore};
pub use query::{Expr, Predicate, Query, QueryOp, parse_value};
pub use root::{ROOT_RECORD_SIZE, RootRecord, RootSlot};
#[cfg(feature = "std")]
pub use storage::FileDevice;
pub use storage::{BLOCK_SIZE, BlockDevice, MemDevice};
pub use superblock::Superblock;

/// The default FileSystem type backed by a host file.
#[cfg(feature = "std")]
pub type FileSystem = UnaFS<FileDevice>;
