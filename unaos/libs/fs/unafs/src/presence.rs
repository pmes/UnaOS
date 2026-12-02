// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! READSIDEFIX (LEDGER SR10249): this crate's errors in the words of the ONE absence test
//! (`wholefile_core::presence`). The kernel's `fs::unafs::answer_of(&MountError)` maps its own four variants and hands
//! the rest here, so every reader of a UnaFS volume decides "absent" by one table.

use crate::adapter::PartError;
use crate::fs::FileSystemError;
use crate::superblock::SuperblockError;
pub use wholefile_core::presence::Answer;

/// A partition-table answer. A table no parser accepts means no UnaFS volume is reachable there (a superfloppy FAT, an
/// installer stick, a blank disk): `NoVolume`. Only the device's own failure is `Failed` (a kernel caller that knows a
/// device error was its busy refusal says so before calling this).
pub fn of_part(e: &PartError) -> Answer {
    match e {
        PartError::NoSignature | PartError::BadGptSignature | PartError::Malformed(_) | PartError::OutOfBounds(_) => {
            Answer::NoVolume
        }
        PartError::Device(_) => Answer::Failed,
    }
}

/// A mount's refusal. A superblock without the magic is no volume (SECURITY's whole-volume doubt rule, unchanged); a
/// version or an INCOMPAT bit this build does not know, or a read-only refusal, is `Foreign`; a key is `Keyed`; a
/// structure that read and is wrong is `Damaged`; every other refusal (the storage's own error) is `Failed`. Name misses (`NotFound`, `RootMissing`) are not
/// store answers: a mount never returns them, and a caller asking about a NAME keeps its own rule.
pub fn of_fs(e: &FileSystemError) -> Answer {
    match e {
        FileSystemError::Superblock(SuperblockError::InvalidMagic) => Answer::NoVolume,
        FileSystemError::Superblock(SuperblockError::InvalidVersion(_))
        | FileSystemError::Incompatible(_)
        | FileSystemError::ReadOnly(_) => Answer::Foreign,
        FileSystemError::KeyRequired | FileSystemError::KeySlot(_) => Answer::Keyed,
        // READSIDEFIX (SR10249, D5): a structure that read and is wrong is DAMAGE; only the storage's own error is a read error
        FileSystemError::CorruptVolume(_)
        | FileSystemError::Superblock(SuperblockError::Geometry(_) | SuperblockError::BlockSizeMismatch(..) | SuperblockError::TooLarge(_) | SuperblockError::Serialization(_))
        | FileSystemError::Serialization(_)
        | FileSystemError::Inode(_)
        | FileSystemError::InvalidAttributeData => Answer::Damaged,
        _ => Answer::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::SectorError;
    use alloc::string::String;

    #[test]
    fn a_partition_sector_the_parser_rejects_is_no_volume() {
        // the review's F2 cases: a FAT medium whose sector 0 the UnaFS parser rejects
        assert_eq!(of_part(&PartError::NoSignature), Answer::NoVolume);
        assert_eq!(of_part(&PartError::Malformed("entry")), Answer::NoVolume);
        assert_eq!(of_part(&PartError::OutOfBounds(9)), Answer::NoVolume);
        assert_eq!(of_part(&PartError::BadGptSignature), Answer::NoVolume);
        assert_eq!(of_part(&PartError::Device(SectorError::Io(String::from("x")))), Answer::Failed);
    }

    #[test]
    fn mount_refusals() {
        assert_eq!(of_fs(&FileSystemError::Superblock(SuperblockError::InvalidMagic)), Answer::NoVolume);
        assert_eq!(of_fs(&FileSystemError::Superblock(SuperblockError::InvalidVersion(99))), Answer::Foreign);
        assert_eq!(of_fs(&FileSystemError::Incompatible(1 << 40)), Answer::Foreign);
        assert_eq!(of_fs(&FileSystemError::ReadOnly(1)), Answer::Foreign);
        assert_eq!(of_fs(&FileSystemError::KeyRequired), Answer::Keyed);
        assert_eq!(of_fs(&FileSystemError::CorruptVolume("x")), Answer::Damaged);
        assert_eq!(of_fs(&FileSystemError::Superblock(SuperblockError::Geometry("x"))), Answer::Damaged);
        assert_eq!(of_fs(&FileSystemError::NoSpace), Answer::Failed);
    }
}
