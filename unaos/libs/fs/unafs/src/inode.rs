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

use crate::storage::BLOCK_SIZE;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use thiserror::Error;

/// Error types related to Inode operations.
#[derive(Error, Debug)]
pub enum InodeError {
    #[error("Inode too large: {0} bytes (max {1})")]
    InodeTooLarge(usize, u64),
    #[error("Serialization error: {0}")]
    Serialization(#[from] crate::codec::CodecError),
    #[error("Malformed inode meta trailer: {0}")]
    BadMeta(&'static str),
}

/// The type of file represented by an Inode.
#[derive(Debug, Clone, PartialEq, PartialOrd, Copy)]
pub enum FileKind {
    File,
    Directory,
    Symlink,
    /// A system-internal file (e.g., Attribute Catalog).
    System,
}

/// Represents a contiguous chunk of data on the disk.
///
/// Extents allow for efficient storage of large files by mapping logical offsets
/// to physical blocks and lengths.
#[derive(Debug, Clone, PartialEq)]
pub struct Extent {
    /// The logical offset within the file where this extent begins.
    pub logical_offset: u64,
    /// The starting physical block ID on the device.
    pub physical_block: u64,
    /// The length of the extent in bytes.
    pub length: u64,
}

/// A list of extents defining the data layout of a file.
pub type ExtentList = Vec<Extent>;

/// Serialized byte cost of one [`Extent`] under the frozen codec (three
/// fixed-width little-endian `u64`s). Pinned by the KAT vectors; used to size
/// the inline extent budget when an inode spills.
pub const EXTENT_ENC_LEN: usize = 24;

/// Magic tag opening a spilled inode's indirect trailer. Non-zero and
/// distinctive, so it can never collide with the zero padding that follows a
/// plain (inline) inode inside its 4096 B block — that is what lets the reader
/// tell "there is a trailer here" from "this is just padding".
pub const INODE_SPILL_MAGIC: u64 = 0x554E_4146_5358_5054; // "UNAFSXPT"

/// Bytes reserved at the tail of a spilled inode's block for the indirect
/// trailer (magic + counts + the small index extent list). When an inode's full
/// extent list will not fit inline, the leading extents are kept inline up to
/// `BLOCK_SIZE - SPILL_TRAILER_RESERVE`, and the overflow spills to indirect
/// blocks described by the trailer. The index is itself extent-coalesced, so in
/// the common case (indirect blocks allocated contiguously) it is a handful of
/// extents that fits this reserve with room to spare.
pub const SPILL_TRAILER_RESERVE: usize = 1024;

/// The indirect trailer of a SPILLED inode, serialized immediately after the
/// inode's own bytes inside its 4096 B block.
///
/// A file whose extent list fits inline has NO trailer — its inode block is
/// byte-identical to the pre-indirection format. When the list overflows, the
/// leading extents stay in [`Inode::chunks`] and the remainder is serialized as
/// an [`ExtentList`] into freshly allocated INDIRECT blocks; `index` maps those
/// blocks (coalesced) and `overflow_len` is the exact serialized length to read
/// back. On read the overflow is decoded and appended to `chunks`, so every
/// consumer above the inode layer sees one complete extent list — the split is
/// invisible.
#[derive(Debug, Clone, PartialEq)]
pub struct IndirectTrailer {
    /// Always [`INODE_SPILL_MAGIC`] — the presence discriminator.
    pub magic: u64,
    /// Total extents in the FULL list (inline + overflow); a corruption check.
    pub total_extents: u64,
    /// Byte length of the serialized overflow [`ExtentList`] stored in `index`.
    pub overflow_len: u64,
    /// Extents mapping the serialized overflow bytes (the indirect blocks).
    pub index: ExtentList,
}

/// The value of a metadata attribute attached to an Inode.
///
/// Supports various primitives including Vectors for AI embeddings.
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeValue {
    /// A 64-bit signed integer.
    Int(i64),
    /// A 64-bit floating point number.
    Float(f64),
    /// A UTF-8 string.
    String(String),
    /// A binary blob (e.g., thumbnail).
    Blob(Vec<u8>),
    /// A vector of 32-bit floats (e.g., AI embedding).
    /// Used for small vectors that fit in the Inode.
    /// Larger vectors are stored in `large_attributes`.
    Vector(Vec<f32>),
}

/// The atomic unit of metadata in UnaFS.
///
/// An Inode represents a file or directory and contains its metadata and data mapping.
/// It is designed to fit within a single block when serialized.
#[derive(Debug, Clone, PartialEq)]
pub struct Inode {
    /// Unique identifier for the Inode.
    pub id: u64,
    /// The type of file (File, Directory, Symlink, System).
    pub kind: FileKind,
    /// The logical size of the file data in bytes.
    pub size: u64,
    /// List of data extents.
    pub chunks: ExtentList,
    /// Key-value map of small semantic attributes.
    pub attributes: BTreeMap<String, AttributeValue>,
    /// Key-value map of large attributes stored in external blocks.
    /// Used for large vectors or blobs (> 256 bytes).
    pub large_attributes: BTreeMap<String, ExtentList>,
    /// v6 META TRAILER fields (B302 M3/M4). NOT part of the §R6 record (the
    /// encoding above is unchanged: every inode golden holds); on a v6 volume
    /// these ride the hand-packed trailer after the inode's bytes
    /// ([`INODE_META_MAGIC`]), on a v3–v5 volume they are never written and
    /// read back as zero/`None`.
    ///
    /// The parent directory's logical id (0 = no parent: the root, the system
    /// inodes, a bare `create_inode`). UnaFS has no hard links, so one parent
    /// is the whole truth.
    pub parent: u64,
    /// This inode's name in `parent` (`None` when unnamed or longer than
    /// [`INODE_META_NAME_MAX`] — the path walk then asks the parent's listing).
    pub name: Option<String>,
    /// Unix seconds of the last metadata change (create, attribute, rename).
    pub ctime: u64,
    /// Unix seconds of the last data change (create, write, directory edit).
    pub mtime: u64,
    /// Unix seconds of the last access WRITE (noatime: stamped at create and
    /// write only — under CoW a read that wrote would cost a commit).
    pub atime: u64,
    /// The nanoseconds of the three times (SR10806), in the block's last trailer ([`INODE_NS_MAGIC`]).
    pub ctime_ns: u32,
    pub mtime_ns: u32,
    pub atime_ns: u32,
    /// FILEVERSIONS (rmbp-ledger B714): the payload of the inode block's `una:versions` trailer
    /// (unafs-records.md §R17) — empty = no trailer. NOT part of the §R6 record (an older reader stops
    /// before it); the crate's `fs::versions` module owns its meaning (a file's version ring, or the
    /// volume's version ledger on the reclaim-queue inode). Filled by `decode_block` for the inline form
    /// and by the mount's inode reconstruction for the extent-backed form.
    pub versions: Vec<u8>,
    /// FILEVERSIONS (B714): where an extent-backed `una:versions` payload sat in the block this inode was
    /// decoded from (`None` for none or inline). Read-side only: every inode write re-encodes the trailer
    /// fresh (inline, or new storage), and the old block's storage is released with the old block, exactly
    /// like the spill trailer's indirect blocks.
    pub versions_store: Option<VersionsStore>,
    /// FSCKFREE (SR10912): the block this inode was decoded from holds bytes this build could not account for, where a part
    /// that names blocks can have been (unafs-records.md §R3). What it owns is then not known: it is read as far as it goes,
    /// never rewritten, its blocks never released, and `fsck` holds the whole volume. Read-side only.
    pub unread: bool,
    /// FSCKFREE (SR10912): the block holds stray bytes, which are of no part (unafs-records.md §R3). Not `unread` as well = no
    /// part that names blocks can be among them: any write of the inode lays the block down fresh, and that mends it.
    /// Read-side only.
    pub stray: bool,
    /// FSCKFREE (SR10912): bytes that some build reads were changed, and no block can be missing for it: one bit of a trailer's magic,
    /// put right here, or a times trailer that is lost. Any write lays the block down whole. Read-side only.
    pub torn: bool,
}

/// FSCKFREE (SR10912): is it `magic` with one bit flipped?
fn one_bit_off(bytes: Option<&[u8]>, magic: u64) -> bool {
    bytes.is_some_and(|m| m.iter().zip(magic.to_le_bytes()).map(|(a, b)| (a ^ b).count_ones()).sum::<u32>() == 1)
}

/// FILEVERSIONS (B714): an extent-backed `una:versions` payload (§R17 form 1): `len` bytes across `index`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VersionsStore {
    /// The payload's exact byte length.
    pub len: u64,
    /// The blocks holding it (coalesced).
    pub index: ExtentList,
}

/// FILEVERSIONS (B714): magic opening the `una:versions` trailer ("UNAFSVR1", little-endian u64). It sits
/// LAST in the inode block — after the meta trailer, and after the spill trailer when one is present — so a
/// reader built before it (which looks for the spill magic right after the meta trailer and stops after
/// the spill trailer) never meets it: the record is additive and the version stamp does not move.
pub const INODE_VERSIONS_MAGIC: u64 = u64::from_le_bytes(*b"UNAFSVR1");
/// Fixed bytes of the versions trailer: magic, form `u32`, reserved `u32`, payload length `u64`.
pub const INODE_VERSIONS_FIXED: usize = 24;
/// The largest payload the trailer may name (the extent-backed record budget, §R1).
pub const INODE_VERSIONS_MAX: u64 = 4 * 1024 * 1024;

/// Magic tag opening a v6 inode's META TRAILER ("UNAFSMT1", little-endian
/// u64). Like [`INODE_SPILL_MAGIC`] it can never collide with the zero
/// padding after a plain inode, so presence is self-describing.
pub const INODE_META_MAGIC: u64 = u64::from_le_bytes(*b"UNAFSMT1");
/// Fixed bytes of the meta trailer before the name: magic, parent, ctime,
/// mtime, atime (u64 each) + name length (u16).
pub const INODE_META_FIXED: usize = 42;
/// Longest name the trailer stores inline; longer names store `0xFFFF`.
pub const INODE_META_NAME_MAX: usize = 255;
/// The name-length sentinel for "name not stored".
pub const INODE_META_NO_NAME: u16 = 0xFFFF;

/// SR10806: magic opening the TIMES trailer ("UNAFSNS1"): the last part of an inode block, after the versions trailer. Then its
/// own length `u32` ([`INODE_NS_LEN`], and no other: the next form is the seal of CURES.md, not a longer trailer) and the nanoseconds of
/// ctime, mtime and atime, `u32` each. A block without it holds times of whole seconds. A reader built before it stops at the
/// versions trailer, or where that would be.
pub const INODE_NS_MAGIC: u64 = u64::from_le_bytes(*b"UNAFSNS1");
/// Bytes of the times trailer this build writes.
pub const INODE_NS_LEN: usize = 24;

/// FSCKFREE (SR10912): can a part that names blocks lie unread in this inode block? `rest` = what follows the last part found;
/// the writers leave zeros there. The spill and the versions trailer both hold a byte that is not 0 at 24 or later (the index
/// count; the payload's tag or the index count), so a remnant that ends before 24 is of the name or of the times, and names no
/// block. A name whose length grew can also have swallowed a trailer whole: it then goes on after a NUL.
///
/// A lost part leaves TWO such bytes or more, because whatever names a block has a block number and a length, and neither is 0.
/// One alone is damage to the zeros. The answer: (stray, can hold a lost part, the times can be lost).
fn owner_lost(rest: &[u8], name: Option<&str>) -> (bool, bool, bool) {
    let swallowed = name.is_some_and(|n| n.trim_end_matches('\0').contains('\0'));
    let far = rest.iter().skip(INODE_NS_LEN).filter(|b| **b != 0).take(2).count();
    let times = rest.starts_with(&INODE_NS_MAGIC.to_le_bytes()); // a times trailer this build does not read
    let near = if times { 0 } else { rest.iter().take(INODE_NS_LEN).filter(|b| **b != 0).count() };
    (near != 0 || far != 0, swallowed || far > 1, swallowed || near > 1)
}

impl Inode {
    /// The times trailer; empty when all three times are whole seconds.
    pub fn ns_bytes(&self) -> Vec<u8> {
        let ns = [self.ctime_ns, self.mtime_ns, self.atime_ns];
        let mut out = Vec::new();
        if ns != [0; 3] {
            out.extend_from_slice(&INODE_NS_MAGIC.to_le_bytes());
            out.extend_from_slice(&(INODE_NS_LEN as u32).to_le_bytes());
            for n in ns {
                out.extend_from_slice(&n.to_le_bytes());
            }
        }
        out
    }

    /// Read a times trailer at the head of `bytes`; absent = whole seconds. The length it takes. One that is not whole shuts nothing
    /// (SR10912): one bit of the magic or of the length word is put right, a value past the second is lost, and the inode is `torn`.
    fn apply_ns(&mut self, bytes: &[u8]) -> usize {
        let word = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let exact = bytes.starts_with(&INODE_NS_MAGIC.to_le_bytes());
        let (true, Some(len), Some(c), Some(m), Some(a)) = (exact || one_bit_off(bytes.get(..8), INODE_NS_MAGIC), word(8), word(12), word(16), word(20)) else {
            return 0;
        };
        let off = (len ^ INODE_NS_LEN as u32).count_ones();
        let good = |n: u32| if off < 2 && n < 1_000_000_000 { n } else { 0 };
        (self.ctime_ns, self.mtime_ns, self.atime_ns) = (good(c), good(m), good(a));
        self.torn |= !exact || off != 0 || (self.ctime_ns, self.mtime_ns, self.atime_ns) != (c, m, a);
        INODE_NS_LEN
    }

    /// Can the block of this inode, written now, hold a times trailer beside `meta` bytes of meta trailer? Said before anything is
    /// allocated, for the most pieces its other parts can come in.
    pub fn ns_fits(&self, meta: usize, spill: bool) -> Result<bool, InodeError> {
        let mut bare = Self::new(self.id, self.kind.clone());
        bare.attributes = self.attributes.clone();
        bare.large_attributes = self.large_attributes.clone();
        let fixed = crate::codec::serialize(&bare)?.len().saturating_add(meta).saturating_add(INODE_NS_LEN);
        let extents = self.chunks.len().saturating_mul(EXTENT_ENC_LEN);
        let (inline, stored) = match self.versions.len() {
            0 => (0, 0),
            n => (INODE_VERSIONS_FIXED + n, INODE_VERSIONS_FIXED + 8 + n.div_ceil(BLOCK_SIZE as usize) * EXTENT_ENC_LEN),
        };
        let fits = |rest: usize| fixed.saturating_add(rest) <= BLOCK_SIZE as usize;
        Ok(fits(extents.saturating_add(inline))
            || fits(extents.saturating_add(stored))
            || (spill && !self.chunks.is_empty() && fits(stored + SPILL_TRAILER_RESERVE)))
    }

    /// ROWDOUBT (SR10913): the attribute `key` as a rule about access must ask for it. `Err` = the row is there, or can have
    /// been, and is not in its place (stored apart, or the record was not read whole): a doubt, never "none".
    pub fn row(&self, key: &str) -> Result<Option<&AttributeValue>, InodeError> {
        match self.attributes.get(key) {
            Some(v) => Ok(Some(v)),
            None if self.unread || self.large_attributes.contains_key(key) => Err(InodeError::BadMeta("an attribute row in doubt")),
            None => Ok(None),
        }
    }

    /// [`row`](Self::row) as one level of an owner walk: is it here, or in doubt?
    pub fn has_row(&self, key: &str) -> Result<bool, ()> {
        self.row(key).map(|r| r.is_some()).map_err(|_| ())
    }

    /// Create a new Inode with the given ID and default File kind.
    pub fn new(id: u64, kind: FileKind) -> Self {
        Self {
            id,
            kind,
            size: 0,
            chunks: Vec::new(),
            attributes: BTreeMap::new(),
            large_attributes: BTreeMap::new(),
            parent: 0,
            name: None,
            ctime: 0,
            mtime: 0,
            atime: 0,
            ctime_ns: 0,
            mtime_ns: 0,
            atime_ns: 0,
            versions: Vec::new(),
            versions_store: None,
            unread: false,
            stray: false,
            torn: false,
        }
    }

    /// FILEVERSIONS (B714): the `una:versions` trailer, inline form (0): the fixed part, then the payload.
    pub fn versions_inline_bytes(payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(INODE_VERSIONS_FIXED + payload.len());
        out.extend_from_slice(&INODE_VERSIONS_MAGIC.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    /// FILEVERSIONS (B714): the `una:versions` trailer, extent-backed form (1): the fixed part, then the
    /// storage index as a §R1 `Vec<Extent>`.
    pub fn versions_store_bytes(len: u64, index: &ExtentList) -> Vec<u8> {
        let mut out = Vec::with_capacity(INODE_VERSIONS_FIXED + 8 + index.len() * EXTENT_ENC_LEN);
        out.extend_from_slice(&INODE_VERSIONS_MAGIC.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(index.len() as u64).to_le_bytes());
        for e in index {
            out.extend_from_slice(&e.logical_offset.to_le_bytes());
            out.extend_from_slice(&e.physical_block.to_le_bytes());
            out.extend_from_slice(&e.length.to_le_bytes());
        }
        out
    }

    /// FILEVERSIONS (B714): parse a versions trailer at the head of `bytes` into this inode
    /// (`versions` for the inline form, `versions_store` for the extent-backed one). The length it takes; 0 when
    /// its magic is absent; bounded refusals otherwise (form, reserved word, lengths against the bytes left and
    /// the record budget) — never a panic, never an allocation past the block.
    pub fn apply_versions(&mut self, bytes: &[u8]) -> Result<usize, InodeError> {
        if bytes.len() < 8 || u64::from_le_bytes(bytes[0..8].try_into().unwrap()) != INODE_VERSIONS_MAGIC {
            return Ok(0);
        }
        if bytes.len() < INODE_VERSIONS_FIXED {
            return Err(InodeError::BadMeta("truncated versions trailer"));
        }
        let form = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let reserved = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        if reserved != 0 || len > INODE_VERSIONS_MAX {
            return Err(InodeError::BadMeta("versions trailer header"));
        }
        let rest = &bytes[INODE_VERSIONS_FIXED..];
        match form {
            0 => {
                if len as usize > rest.len() {
                    return Err(InodeError::BadMeta("versions payload past the block"));
                }
                self.versions = rest[..len as usize].to_vec();
                self.versions_store = None;
                Ok(INODE_VERSIONS_FIXED + len as usize)
            }
            1 => {
                if rest.len() < 8 {
                    return Err(InodeError::BadMeta("truncated versions index"));
                }
                let n = u64::from_le_bytes(rest[0..8].try_into().unwrap());
                if n > ((rest.len() - 8) / EXTENT_ENC_LEN) as u64 {
                    return Err(InodeError::BadMeta("versions index past the block"));
                }
                let rd = |o: usize| u64::from_le_bytes(rest[o..o + 8].try_into().unwrap());
                let mut index = Vec::with_capacity(n as usize);
                for i in 0..n as usize {
                    let o = 8 + i * EXTENT_ENC_LEN;
                    index.push(Extent { logical_offset: rd(o), physical_block: rd(o + 8), length: rd(o + 16) });
                }
                self.versions = Vec::new();
                self.versions_store = Some(VersionsStore { len, index });
                Ok(INODE_VERSIONS_FIXED + 8 + n as usize * EXTENT_ENC_LEN)
            }
            _ => Err(InodeError::BadMeta("versions trailer form")),
        }
    }

    /// The hand-packed v6 META TRAILER (little-endian):
    ///
    /// ```text
    ///   off len  field
    ///     0   8  magic "UNAFSMT1"
    ///     8   8  parent (logical id)
    ///    16   8  ctime   24 8 mtime   32 8 atime   (unix seconds)
    ///    40   2  name_len (0xFFFF = not stored)
    ///    42   n  name bytes (UTF-8, n ≤ 255)
    /// ```
    pub fn meta_bytes(&self) -> Vec<u8> {
        let name = self
            .name
            .as_deref()
            .filter(|n| n.len() <= INODE_META_NAME_MAX);
        let mut out = Vec::with_capacity(INODE_META_FIXED + name.map_or(0, |n| n.len()));
        out.extend_from_slice(&INODE_META_MAGIC.to_le_bytes());
        out.extend_from_slice(&self.parent.to_le_bytes());
        out.extend_from_slice(&self.ctime.to_le_bytes());
        out.extend_from_slice(&self.mtime.to_le_bytes());
        out.extend_from_slice(&self.atime.to_le_bytes());
        match name {
            Some(n) => {
                out.extend_from_slice(&(n.len() as u16).to_le_bytes());
                out.extend_from_slice(n.as_bytes());
            }
            None => out.extend_from_slice(&INODE_META_NO_NAME.to_le_bytes()),
        }
        out
    }

    /// Parse a meta trailer at the head of `bytes` into this inode's meta
    /// fields. Returns the trailer's length, `Ok(None)` when no trailer is
    /// present (the magic is absent), or an error when the magic is present
    /// but the trailer is malformed (bounded: the name length is checked
    /// against both the cap and the bytes available).
    pub fn apply_meta(&mut self, bytes: &[u8]) -> Result<Option<usize>, InodeError> {
        if bytes.len() < 8 || u64::from_le_bytes(bytes[0..8].try_into().unwrap()) != INODE_META_MAGIC {
            return Ok(None);
        }
        if bytes.len() < INODE_META_FIXED {
            return Err(InodeError::BadMeta("truncated meta trailer"));
        }
        let rd = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());
        let parent = rd(8);
        let (ctime, mtime, atime) = (rd(16), rd(24), rd(32));
        let name_len = u16::from_le_bytes([bytes[40], bytes[41]]);
        let (name, len) = if name_len == INODE_META_NO_NAME {
            (None, INODE_META_FIXED)
        } else {
            let n = name_len as usize;
            if n > INODE_META_NAME_MAX || bytes.len() < INODE_META_FIXED + n {
                return Err(InodeError::BadMeta("meta name length out of range"));
            }
            let s = core::str::from_utf8(&bytes[INODE_META_FIXED..INODE_META_FIXED + n])
                .map_err(|_| InodeError::BadMeta("meta name not UTF-8"))?;
            (Some(String::from(s)), INODE_META_FIXED + n)
        };
        self.parent = parent;
        self.name = name;
        self.ctime = ctime;
        self.mtime = mtime;
        self.atime = atime;
        Ok(Some(len))
    }

    /// Serializes the Inode to bytes, ensuring it fits within a block.
    pub fn to_bytes(&self) -> Result<Vec<u8>, InodeError> {
        let bytes = crate::codec::serialize(self)?;
        if bytes.len() as u64 > BLOCK_SIZE {
            return Err(InodeError::InodeTooLarge(bytes.len(), BLOCK_SIZE));
        }
        Ok(bytes)
    }

    /// Deserializes an Inode from bytes.
    ///
    /// An inode is a block-sized record, so this uses the block-budgeted
    /// decode: a crafted length prefix inside the block fails instead of
    /// pre-allocating (BEFS-HARDEN, K3-PARSE-3).
    ///
    /// This decodes only the INLINE part of the record; a spilled inode's
    /// [`chunks`](Self::chunks) here holds just the leading extents. Callers
    /// that need the full extent list use [`decode_block`](Self::decode_block)
    /// and reconstruct the overflow. Pre-indirection callers (the v1 migration
    /// reader) only ever meet inline inodes, so this stays correct for them.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, InodeError> {
        let (mut inode, len): (Self, usize) = crate::codec::deserialize_block_prefix(bytes)?;
        if bytes.len() > len {
            inode.apply_meta(&bytes[len..])?;
        }
        Ok(inode)
    }

    /// Decode an inode block into its inline inode and, if present, the
    /// indirect trailer that follows it.
    ///
    /// The inline inode is decoded first; its consumed length locates the
    /// trailer. A trailer is present iff the eight bytes at that offset spell
    /// [`INODE_SPILL_MAGIC`] — an inline inode leaves zero padding there, which
    /// can never match. The overflow extents themselves are NOT read here (that
    /// needs the device); the caller uses `trailer.index`/`overflow_len` to read
    /// them back and append them to `chunks`.
    ///
    /// A v6 block carries the META TRAILER first (at the inline inode's end);
    /// the spill trailer, if any, follows it.
    ///
    /// FILEVERSIONS (B714): the `una:versions` trailer (§R17), when present, is the LAST part — right after
    /// the spill trailer, or after the meta trailer when the inode is inline.
    pub fn decode_block(bytes: &[u8]) -> Result<(Self, Option<IndirectTrailer>), InodeError> {
        let (mut inode, mut len): (Self, usize) = crate::codec::deserialize_block_prefix(bytes)?;
        // FSCKFREE (SR10912): the meta trailer with one bit of its magic flipped is the meta trailer: nothing else a writer puts
        // there is that near, and without it a folder reads as one that has lost everything behind its record.
        let mut put_right = Vec::new();
        let near = one_bit_off(bytes.get(len..len + 8), INODE_META_MAGIC);
        if near {
            put_right.extend_from_slice(bytes);
            put_right[len..len + 8].copy_from_slice(&INODE_META_MAGIC.to_le_bytes());
        }
        let bytes = if near { &put_right[..] } else { bytes };
        let mut meta = false;
        if bytes.len() > len
            && let Some(m) = inode.apply_meta(&bytes[len..])?
        {
            (len, meta) = (len + m, true);
        }
        let mut spill = None;
        if bytes.len() >= len + 8 {
            let tag = u64::from_le_bytes(bytes[len..len + 8].try_into().unwrap());
            if tag == INODE_SPILL_MAGIC {
                let trailer: IndirectTrailer = crate::codec::deserialize_block(&bytes[len..])?;
                len = len.saturating_add(32 + trailer.index.len() * EXTENT_ENC_LEN);
                spill = Some(trailer);
            }
        }
        if bytes.len() > len {
            len += inode.apply_versions(&bytes[len..])?;
            len += inode.apply_ns(bytes.get(len..).unwrap_or_default());
        }
        let (lost, times);
        (inode.stray, lost, times) = owner_lost(bytes.get(len..).unwrap_or_default(), inode.name.as_deref());
        inode.torn |= near || times;
        // FSCKFREE (SR10912): a folder or a system inode has no holes and keeps no versions that name blocks. With its meta
        // trailer right behind the record (so the attributes are whole) and contents to the end, nothing of it is missing.
        inode.unread = lost && !(meta && inode.unbroken() && (spill.is_some() || inode.reach() >= Some(inode.size)));
        Ok((inode, spill))
    }

    /// FSCKFREE (SR10912): is it of a kind whose contents are always written whole, from 0 and without a hole?
    pub(crate) fn unbroken(&self) -> bool {
        matches!(self.kind, FileKind::Directory | FileKind::System)
    }

    /// FSCKFREE (SR10912): no writer makes a piece of length 0, one at block 0, or one that starts before the last one ends. A
    /// sector of the block that reads as zeros makes just those.
    pub(crate) fn rising(pieces: &[Extent]) -> bool {
        let mut at = 0u64;
        pieces.iter().all(|e| {
            let sound = e.length != 0 && e.physical_block != 0 && e.logical_offset >= at;
            at = e.logical_offset.saturating_add(e.length);
            sound
        })
    }

    /// How far the contents go from 0 without a hole; `None`: the pieces are not one after the other.
    pub(crate) fn reach(&self) -> Option<u64> {
        self.chunks.iter().try_fold(0u64, |at, e| if e.logical_offset == at { at.checked_add(e.length) } else { None })
    }

    /// The number of leading extents that stay inline when this inode spills:
    /// the largest `k` such that the inode with `chunks[0..k]` plus the reserved
    /// trailer budget fits one block. Each [`Extent`] costs a fixed
    /// [`EXTENT_ENC_LEN`] bytes, so this is exact arithmetic, not a search.
    pub fn inline_extent_count(&self) -> Result<usize, InodeError> {
        self.inline_extent_count_with(0)
    }

    /// [`inline_extent_count`](Self::inline_extent_count) with `extra` more
    /// bytes reserved inline (the v6 meta trailer rides between the inode and
    /// the spill trailer).
    pub fn inline_extent_count_with(&self, extra: usize) -> Result<usize, InodeError> {
        let mut stub = self.clone();
        stub.chunks.clear();
        let fixed = crate::codec::serialize(&stub)?.len().saturating_add(extra);
        let budget = (BLOCK_SIZE as usize)
            .saturating_sub(SPILL_TRAILER_RESERVE)
            .saturating_sub(fixed);
        Ok(budget / EXTENT_ENC_LEN)
    }
}

// ---------------------------------------------------------------------------
// UNAFSCODEC (SR53): the spec §R encodings of the inode-block records
// (docs/dev/OS/09_FILESYSTEM/unafs-records.md §R3–§R6).
// ---------------------------------------------------------------------------

use crate::codec::{Decode, DecodeError, Encode, Reader, Writer};

/// §R3 `FileKind`: a `u32` discriminant, no payload.
impl Encode for FileKind {
    fn encode(&self, w: &mut Writer) {
        w.u32(match self {
            FileKind::File => 0,
            FileKind::Directory => 1,
            FileKind::Symlink => 2,
            FileKind::System => 3,
        });
    }
}

impl FileKind {
    pub(crate) fn decode_field(r: &mut Reader<'_>, field: &'static str) -> Result<Self, DecodeError> {
        Ok(match r.variant(field, 4)? {
            0 => FileKind::File,
            1 => FileKind::Directory,
            2 => FileKind::Symlink,
            _ => FileKind::System,
        })
    }
}

impl Decode for FileKind {
    const NAME: &'static str = "FileKind";
    const MIN_LEN: usize = 4;
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        FileKind::decode_field(r, "FileKind")
    }
}

/// §R4 `Extent`: three `u64` (24 bytes, [`EXTENT_ENC_LEN`]).
impl Encode for Extent {
    fn encode(&self, w: &mut Writer) {
        w.u64(self.logical_offset);
        w.u64(self.physical_block);
        w.u64(self.length);
    }
}

impl Decode for Extent {
    const NAME: &'static str = "Extent";
    const MIN_LEN: usize = EXTENT_ENC_LEN;
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Extent {
            logical_offset: r.u64("Extent.logical_offset")?,
            physical_block: r.u64("Extent.physical_block")?,
            length: r.u64("Extent.length")?,
        })
    }
}

crate::codec::list_name!(Extent => "Extent");

/// §R5 `AttributeValue`: a `u32` discriminant then the payload.
impl Encode for AttributeValue {
    fn encode(&self, w: &mut Writer) {
        match self {
            AttributeValue::Int(i) => {
                w.u32(0);
                w.i64(*i);
            }
            AttributeValue::Float(f) => {
                w.u32(1);
                w.f64(*f);
            }
            AttributeValue::String(s) => {
                w.u32(2);
                w.str(s);
            }
            AttributeValue::Blob(b) => {
                w.u32(3);
                w.bytes(b);
            }
            AttributeValue::Vector(v) => {
                w.u32(4);
                w.len(v.len());
                for f in v {
                    w.f32(*f);
                }
            }
        }
    }
}

impl Decode for AttributeValue {
    const NAME: &'static str = "AttributeValue";
    const MIN_LEN: usize = 12;
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(match r.variant("AttributeValue.tag", 5)? {
            0 => AttributeValue::Int(r.i64("AttributeValue.Int")?),
            1 => AttributeValue::Float(r.f64("AttributeValue.Float")?),
            2 => AttributeValue::String(r.string("AttributeValue.String")?),
            3 => AttributeValue::Blob(r.bytes("AttributeValue.Blob")?),
            _ => {
                let n = r.len("AttributeValue.Vector", 4)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(r.f32("AttributeValue.Vector[]")?);
                }
                AttributeValue::Vector(v)
            }
        })
    }
}

/// §R6 `Inode` (the record proper; the v6 meta trailer and the spill
/// trailer that follow it are hand-packed, §R7/§R8). The in-RAM-only fields
/// (`parent`, `name`, `ctime`, `mtime`, `atime`) are NOT part of this record.
impl Encode for Inode {
    fn encode(&self, w: &mut Writer) {
        w.u64(self.id);
        self.kind.encode(w);
        w.u64(self.size);
        w.seq(&self.chunks);
        w.map(&self.attributes);
        w.map(&self.large_attributes);
    }
}

impl Decode for Inode {
    const NAME: &'static str = "Inode";
    const MIN_LEN: usize = 44;
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let id = r.u64("Inode.id")?;
        let kind = FileKind::decode_field(r, "Inode.kind")?;
        let size = r.u64("Inode.size")?;
        let chunks = r.seq("Inode.chunks")?;
        let attributes = r.map("Inode.attributes")?;
        let large_attributes = r.map("Inode.large_attributes")?;
        Ok(Inode {
            id,
            kind,
            size,
            chunks,
            attributes,
            large_attributes,
            parent: 0,
            name: None,
            ctime: 0,
            mtime: 0,
            atime: 0,
            ctime_ns: 0,
            mtime_ns: 0,
            atime_ns: 0,
            versions: Vec::new(),
            versions_store: None,
            unread: false,
            stray: false,
            torn: false,
        })
    }
}

/// §R8 `IndirectTrailer`: three `u64` then the index extent list.
impl Encode for IndirectTrailer {
    fn encode(&self, w: &mut Writer) {
        w.u64(self.magic);
        w.u64(self.total_extents);
        w.u64(self.overflow_len);
        w.seq(&self.index);
    }
}

impl Decode for IndirectTrailer {
    const NAME: &'static str = "IndirectTrailer";
    const MIN_LEN: usize = 32;
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(IndirectTrailer {
            magic: r.u64("IndirectTrailer.magic")?,
            total_extents: r.u64("IndirectTrailer.total_extents")?,
            overflow_len: r.u64("IndirectTrailer.overflow_len")?,
            index: r.seq("IndirectTrailer.index")?,
        })
    }
}
