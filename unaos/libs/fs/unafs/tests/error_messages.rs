//! SELFCUT (SR2196): the text of every unafs error, the `source()` chains and the `From` conversions, pinned as literals.
//! Written against the `thiserror` derive before it left the crate. The kernel's wire, `tools/unafs` and the installer
//! print these; a changed character is a red here. Each `slot` is a match with no wildcard: a new variant does not compile
//! until it has a number, and then `check` asks for its row.

use core::error::Error;
use unafs::btree::BtreeError;
use unafs::codec::{CodecError, DecodeError, DecodeErrorKind};
use unafs::fs::FileSystemError as Fs;
use unafs::inode::InodeError;
use unafs::keyslot::KeySlotError;
use unafs::storage::Error as Storage;
use unafs::superblock::SuperblockError as Super;

/// Every row prints its text, whatever width, fill or precision the caller asks for; its chain is `chain`; and the rows
/// cover slots 0..n, each once.
fn check<E: Error>(slot: fn(&E) -> usize, n: usize, rows: Vec<(E, &str, &[&str])>) {
    let mut seen = vec![0; n];
    for (e, text, chain) in &rows {
        assert_eq!(e.to_string(), *text);
        assert_eq!(format!("{e:*>200}"), *text, "a width does not pad it");
        assert_eq!(format!("{e:.3}"), *text, "a precision does not cut it");
        let mut got = Vec::new();
        let mut s = e.source();
        while let Some(x) = s {
            got.push(x.to_string());
            s = x.source();
        }
        assert_eq!(got, *chain, "{text}: the source chain");
        seen[slot(e)] += 1;
    }
    assert_eq!(seen, vec![1; n], "one row per variant");
}

fn codec() -> CodecError {
    CodecError::Decode(DecodeError {
        record: "Inode",
        field: "size",
        offset: 24,
        kind: DecodeErrorKind::Truncated { need: 8, have: 3 },
    })
}
const CODEC: &str = "decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain";

#[test]
fn storage_messages() {
    let slot = |e: &Storage| match e {
        Storage::BadBlockSize(..) => 0,
        Storage::Io(_) => 1,
        Storage::OutOfBounds(_) => 2,
        Storage::AllocRefused(_) => 3,
        Storage::NoCipher => 4,
    };
    check(slot, 5, vec![
        (Storage::BadBlockSize(512, 4096), "Buffer size 512 does not match block size 4096", &[]),
        (Storage::Io("disk gone".into()), "IO Error: disk gone", &[]),
        (Storage::OutOfBounds(77), "Block out of bounds: 77", &[]),
        (Storage::AllocRefused(u64::MAX), "Allocation of 18446744073709551615 bytes refused (corrupt or hostile geometry)", &[]),
        (Storage::NoCipher, "This block device cannot carry the volume cipher (XTS)", &[]),
    ]);
}

#[test]
fn superblock_messages() {
    let slot = |e: &Super| match e {
        Super::InvalidMagic => 0,
        Super::InvalidVersion(_) => 1,
        Super::BlockSizeMismatch(..) => 2,
        Super::Serialization(_) => 3,
        Super::Storage(_) => 4,
        Super::TooLarge(_) => 5,
        Super::Geometry(_) => 6,
    };
    check(slot, 7, vec![
        (Super::InvalidMagic, "Invalid magic number", &[]),
        (Super::InvalidVersion(99), "Invalid version: 99", &[]),
        (Super::BlockSizeMismatch(4096, 512), "Block size mismatch: expected 4096, found 512", &[]),
        (Super::Serialization(codec()),
            "Serialization error: decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain", &[CODEC]),
        (Super::Storage(Storage::OutOfBounds(3)), "Storage error: Block out of bounds: 3", &["Block out of bounds: 3"]),
        (Super::TooLarge(5000), "Superblock too large: 5000 bytes", &[]),
        (Super::Geometry("block count is zero"), "Superblock geometry invalid: block count is zero", &[]),
    ]);
}

#[test]
fn inode_messages() {
    let slot = |e: &InodeError| match e {
        InodeError::InodeTooLarge(..) => 0,
        InodeError::Serialization(_) => 1,
        InodeError::BadMeta(_) => 2,
    };
    check(slot, 3, vec![
        (InodeError::InodeTooLarge(5000, 4096), "Inode too large: 5000 bytes (max 4096)", &[]),
        (InodeError::Serialization(codec()),
            "Serialization error: decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain", &[CODEC]),
        (InodeError::BadMeta("short"), "Malformed inode meta trailer: short", &[]),
    ]);
}

#[test]
fn btree_messages() {
    let slot = |e: &BtreeError| match e {
        BtreeError::Storage(_) => 0,
        BtreeError::NoSpace => 1,
        BtreeError::BadMagic(_) => 2,
        BtreeError::BadVersion(..) => 3,
        BtreeError::BadChecksum(_) => 4,
        BtreeError::Malformed(..) => 5,
        BtreeError::Corrupt(_) => 6,
        BtreeError::KeyTooLarge(_) => 7,
        BtreeError::ValueTooLarge(_) => 8,
        BtreeError::NodeOverflow(_) => 9,
    };
    check(slot, 10, vec![
        (BtreeError::Storage(Storage::Io("x".into())), "storage: IO Error: x", &["IO Error: x"]),
        (BtreeError::NoSpace, "no space for a fresh node", &[]),
        (BtreeError::BadMagic(9), "block 9: not a B+tree node (bad magic)", &[]),
        (BtreeError::BadVersion(9, 7), "block 9: unsupported node version 7 (expected 1)", &[]),
        (BtreeError::BadChecksum(9), "block 9: node checksum mismatch", &[]),
        (BtreeError::Malformed(9, "slot extent"), "block 9: malformed node (slot extent)", &[]),
        (BtreeError::Corrupt("no root"), "corrupt tree: no root", &[]),
        (BtreeError::KeyTooLarge(400), "key of 400 bytes exceeds the 384 byte limit", &[]),
        (BtreeError::ValueTooLarge(401), "value of 401 bytes exceeds the 384 byte limit", &[]),
        (BtreeError::NodeOverflow(5000), "node overflow: 5000 bytes exceed the 4032 byte node capacity", &[]),
    ]);
}

#[test]
fn filesystem_messages() {
    let slot = |e: &Fs| match e {
        Fs::Storage(_) => 0,
        Fs::Superblock(_) => 1,
        Fs::Inode(_) => 2,
        Fs::Serialization(_) => 3,
        Fs::NoSpace => 4,
        Fs::RootMissing => 5,
        Fs::NotADirectory => 6,
        Fs::FileExists => 7,
        Fs::AttributeTooLarge => 8,
        Fs::InvalidAttributeData => 9,
        Fs::Query(_) => 10,
        Fs::NotFound => 11,
        Fs::IsADirectory => 12,
        Fs::DirectoryNotEmpty => 13,
        Fs::AttributeNotFound => 14,
        Fs::DirectoryLoop => 15,
        Fs::CorruptVolume(_) => 16,
        Fs::SnapshotCapReached(_) => 17,
        Fs::SnapshotNotFound(_) => 18,
        Fs::KeyRequired => 19,
        Fs::KeySlot(_) => 20,
        Fs::ReadOnly(_) => 21,
        Fs::Incompatible(_) => 22,
    };
    check(slot, 23, vec![
        (Fs::Storage(Storage::OutOfBounds(5)), "Storage error: Block out of bounds: 5", &["Block out of bounds: 5"]),
        // Three deep: the filesystem, the superblock, the device.
        (Fs::Superblock(Super::Storage(Storage::Io("y".into()))), "Superblock error: Storage error: IO Error: y",
            &["Storage error: IO Error: y", "IO Error: y"]),
        (Fs::Inode(InodeError::Serialization(codec())),
            "Inode error: Serialization error: decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain",
            &["Serialization error: decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain", CODEC]),
        (Fs::Serialization(codec()),
            "Serialization error: decode error: Inode: field `size` at byte 24: needs 8 bytes, 3 remain", &[CODEC]),
        (Fs::NoSpace, "No free space available", &[]),
        (Fs::RootMissing, "Root inode missing", &[]),
        (Fs::NotADirectory, "Not a directory", &[]),
        (Fs::FileExists, "File already exists", &[]),
        (Fs::AttributeTooLarge, "Attribute too large for inline storage", &[]),
        (Fs::InvalidAttributeData, "Invalid Attribute Data", &[]),
        (Fs::Query("bad token".into()), "Query error: bad token", &[]),
        (Fs::NotFound, "Entry not found", &[]),
        (Fs::IsADirectory, "Is a directory", &[]),
        (Fs::DirectoryNotEmpty, "Directory not empty", &[]),
        (Fs::AttributeNotFound, "Attribute not found", &[]),
        (Fs::DirectoryLoop, "Cannot move a directory into itself or its descendants", &[]),
        (Fs::CorruptVolume("two roots"), "Corrupt volume: two roots", &[]),
        (Fs::SnapshotCapReached(8), "Snapshot retention cap reached (8 max)", &[]),
        (Fs::SnapshotNotFound(12), "Snapshot not found (generation 12)", &[]),
        (Fs::KeyRequired, "The volume is keyed: it opens only with its password or recovery key", &[]),
        (Fs::KeySlot(KeySlotError::KeyRefused), "Key slot: the key does not unlock this volume", &[]),
        (Fs::ReadOnly(0x100),
            "The volume is read-only here: it uses features this build does not know (rocompat 0x100)", &[]),
        (Fs::Incompatible(0x2f),
            "The volume cannot be opened here: it uses features this build does not know (incompat 0x2f)", &[]),
    ]);
}

/// The eight conversions `?` runs through, each to its own variant with the value kept.
#[test]
fn from_conversions() {
    fn io() -> Storage {
        Storage::Io("z".into())
    }
    assert!(matches!(Super::from(codec()), Super::Serialization(e) if e == codec()));
    assert!(matches!(Super::from(io()), Super::Storage(Storage::Io(s)) if s == "z"));
    assert!(matches!(InodeError::from(codec()), InodeError::Serialization(e) if e == codec()));
    assert!(matches!(BtreeError::from(io()), BtreeError::Storage(Storage::Io(s)) if s == "z"));
    assert!(matches!(Fs::from(io()), Fs::Storage(Storage::Io(s)) if s == "z"));
    assert!(matches!(Fs::from(Super::InvalidMagic), Fs::Superblock(Super::InvalidMagic)));
    assert!(matches!(Fs::from(InodeError::BadMeta("m")), Fs::Inode(InodeError::BadMeta("m"))));
    assert!(matches!(Fs::from(codec()), Fs::Serialization(e) if e == codec()));
}

/// Every error crosses a thread and boxes as std's `dyn Error` (what `tools/unafs` and the installer do with it).
#[test]
fn boxes_as_a_std_error() {
    fn boxed<E: std::error::Error + Send + Sync + 'static>(e: E) -> String {
        let b: Box<dyn std::error::Error + Send + Sync> = Box::new(e);
        b.to_string()
    }
    assert_eq!(boxed(Storage::NoCipher), "This block device cannot carry the volume cipher (XTS)");
    assert_eq!(boxed(Super::InvalidMagic), "Invalid magic number");
    assert_eq!(boxed(InodeError::BadMeta("m")), "Malformed inode meta trailer: m");
    assert_eq!(boxed(BtreeError::NoSpace), "no space for a fresh node");
    assert_eq!(boxed(Fs::NotFound), "Entry not found");
}
