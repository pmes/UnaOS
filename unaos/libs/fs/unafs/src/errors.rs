//! What the crate's five error enums say, and how they convert: `Display`, `core::error::Error` and `From`, by hand
//! (SELFCUT, SR2196: they were the `thiserror` derive's, a host program the kernel's build had to load). The enums stay
//! where they are raised. `tests/error_messages.rs` pins every text and every `source()` chain.
//!
//! `core::error::Error` is the trait `std::error::Error` re-exports, so one impl serves the host and the kernel.
//! CHARTER: Matrix — shared-core

use crate::btree::{BtreeError, MAX_KEY_LEN, MAX_VALUE_LEN, NODE_USABLE, NODE_VERSION};
use crate::codec::CodecError;
use crate::fs::FileSystemError;
use crate::inode::InodeError;
use crate::storage::Error as StorageError;
use crate::superblock::SuperblockError;
use core::error::Error;
use core::fmt::{Display, Formatter, Result};

impl Display for StorageError {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::BadBlockSize(got, want) => write!(f, "Buffer size {got} does not match block size {want}"),
            Self::Io(why) => write!(f, "IO Error: {why}"),
            Self::OutOfBounds(block) => write!(f, "Block out of bounds: {block}"),
            Self::AllocRefused(len) => write!(f, "Allocation of {len} bytes refused (corrupt or hostile geometry)"),
            Self::NoCipher => f.write_str("This block device cannot carry the volume cipher (XTS)"),
        }
    }
}

impl Error for StorageError {}

impl Display for SuperblockError {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::InvalidMagic => f.write_str("Invalid magic number"),
            Self::InvalidVersion(v) => write!(f, "Invalid version: {v}"),
            Self::BlockSizeMismatch(want, got) => write!(f, "Block size mismatch: expected {want}, found {got}"),
            Self::Serialization(e) => write!(f, "Serialization error: {e}"),
            Self::Storage(e) => write!(f, "Storage error: {e}"),
            Self::TooLarge(len) => write!(f, "Superblock too large: {len} bytes"),
            Self::Geometry(why) => write!(f, "Superblock geometry invalid: {why}"),
        }
    }
}

impl Error for SuperblockError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Serialization(e) => Some(e),
            Self::Storage(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CodecError> for SuperblockError {
    fn from(e: CodecError) -> Self {
        Self::Serialization(e)
    }
}

impl From<StorageError> for SuperblockError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

impl Display for InodeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::InodeTooLarge(len, max) => write!(f, "Inode too large: {len} bytes (max {max})"),
            Self::Serialization(e) => write!(f, "Serialization error: {e}"),
            Self::BadMeta(why) => write!(f, "Malformed inode meta trailer: {why}"),
        }
    }
}

impl Error for InodeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Serialization(e) => Some(e),
            _ => None,
        }
    }
}

impl From<CodecError> for InodeError {
    fn from(e: CodecError) -> Self {
        Self::Serialization(e)
    }
}

impl Display for BtreeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Storage(e) => write!(f, "storage: {e}"),
            Self::NoSpace => f.write_str("no space for a fresh node"),
            Self::BadMagic(block) => write!(f, "block {block}: not a B+tree node (bad magic)"),
            Self::BadVersion(block, v) => {
                write!(f, "block {block}: unsupported node version {v} (expected {NODE_VERSION})")
            }
            Self::BadChecksum(block) => write!(f, "block {block}: node checksum mismatch"),
            Self::Malformed(block, why) => write!(f, "block {block}: malformed node ({why})"),
            Self::Corrupt(why) => write!(f, "corrupt tree: {why}"),
            Self::KeyTooLarge(len) => write!(f, "key of {len} bytes exceeds the {MAX_KEY_LEN} byte limit"),
            Self::ValueTooLarge(len) => write!(f, "value of {len} bytes exceeds the {MAX_VALUE_LEN} byte limit"),
            Self::NodeOverflow(len) => {
                write!(f, "node overflow: {len} bytes exceed the {NODE_USABLE} byte node capacity")
            }
        }
    }
}

impl Error for BtreeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e),
            _ => None,
        }
    }
}

impl From<StorageError> for BtreeError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

impl Display for FileSystemError {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        let plain = match self {
            Self::Storage(e) => return write!(f, "Storage error: {e}"),
            Self::Superblock(e) => return write!(f, "Superblock error: {e}"),
            Self::Inode(e) => return write!(f, "Inode error: {e}"),
            Self::Serialization(e) => return write!(f, "Serialization error: {e}"),
            Self::Query(why) => return write!(f, "Query error: {why}"),
            Self::CorruptVolume(why) => return write!(f, "Corrupt volume: {why}"),
            Self::SnapshotCapReached(max) => return write!(f, "Snapshot retention cap reached ({max} max)"),
            Self::SnapshotNotFound(gen_) => return write!(f, "Snapshot not found (generation {gen_})"),
            Self::KeySlot(e) => return write!(f, "Key slot: {e}"),
            Self::ReadOnly(bits) => {
                return write!(
                    f,
                    "The volume is read-only here: it uses features this build does not know (rocompat {bits:#x})"
                );
            }
            Self::Incompatible(bits) => {
                return write!(
                    f,
                    "The volume cannot be opened here: it uses features this build does not know (incompat {bits:#x})"
                );
            }
            Self::NoSpace => "No free space available",
            Self::RootMissing => "Root inode missing",
            Self::NotADirectory => "Not a directory",
            Self::FileExists => "File already exists",
            Self::AttributeTooLarge => "Attribute too large for inline storage",
            Self::InvalidAttributeData => "Invalid Attribute Data",
            Self::NotFound => "Entry not found",
            Self::IsADirectory => "Is a directory",
            Self::DirectoryNotEmpty => "Directory not empty",
            Self::AttributeNotFound => "Attribute not found",
            Self::DirectoryLoop => "Cannot move a directory into itself or its descendants",
            Self::KeyRequired => "The volume is keyed: it opens only with its password or recovery key",
        };
        f.write_str(plain)
    }
}

/// `KeySlot` has no source, as before: its text is already the whole of what the slot said.
impl Error for FileSystemError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e),
            Self::Superblock(e) => Some(e),
            Self::Inode(e) => Some(e),
            Self::Serialization(e) => Some(e),
            _ => None,
        }
    }
}

impl From<StorageError> for FileSystemError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

impl From<SuperblockError> for FileSystemError {
    fn from(e: SuperblockError) -> Self {
        Self::Superblock(e)
    }
}

impl From<InodeError> for FileSystemError {
    fn from(e: InodeError) -> Self {
        Self::Inode(e)
    }
}

impl From<CodecError> for FileSystemError {
    fn from(e: CodecError) -> Self {
        Self::Serialization(e)
    }
}
