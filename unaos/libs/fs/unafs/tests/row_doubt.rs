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

//! ROWDOUBT (SR10913): an access row that is there and cannot be read in its place is a doubt, never "none"; and an attribute whose
//! value is damaged holds neither the file nor the row. What the kernel's owner walk does with the answer is its own code
//! (`fs/unafs.rs` `unsealed_row`, `sealed_above`), which no host test reaches; `Inode::has_row` is what it asks at each level.

use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::{AttributeValue as A, UnaFS};

type Fs = UnaFS<MemDevice>;

fn vol() -> (Fs, u64, u64) {
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let r = fs.superblock().root_inode;
    let f = fs.create_file(r, "private".into()).unwrap();
    fs.write_data(f, 0, b"mine").unwrap();
    (fs, r, f)
}
fn long(s: &str) -> A {
    A::String(format!("{s}{}", "x".repeat(300)))
}
/// One bit of the stored value: its tag then names no type.
fn damage(fs: Fs, f: u64, key: &str) -> Fs {
    let mut fs = fs;
    let at = fs.read_inode(f).unwrap().large_attributes[key][0].physical_block;
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLOCK_SIZE as usize];
    d.read_block(at, &mut b).unwrap();
    b[0] ^= 0x80;
    d.write_block(at, &b).unwrap();
    UnaFS::mount(d).unwrap()
}

#[test]
fn an_owner_row_stored_apart_is_a_doubt_and_not_public() {
    let (mut fs, _, f) = vol();
    assert_eq!(fs.read_inode(f).unwrap().has_row("owner"), Ok(false), "no row: as before");
    fs.set_attribute(f, "owner".into(), A::String("alice".into())).unwrap();
    assert_eq!(fs.read_inode(f).unwrap().has_row("owner"), Ok(true));
    fs.set_attribute(f, "owner".into(), long("alice")).unwrap();
    for harmed in [false, true] {
        if harmed {
            fs = damage(fs, f, "owner");
        }
        assert_eq!(fs.read_inode(f).unwrap().has_row("owner"), Err(()), "harmed={harmed}");
        let rep = fs.fsck(true).unwrap();
        assert_eq!((rep.damaged_rows.clone(), rep.is_clean()), (vec![(f, "owner".to_string())], false));
    }
    // The way back: the system sets the row anew.
    fs.set_attribute(f, "owner".into(), A::String("alice".into())).unwrap();
    assert_eq!(fs.read_inode(f).unwrap().has_row("owner"), Ok(true));
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn a_damaged_attribute_can_be_set_removed_and_its_file_deleted() {
    for way in ["set", "remove", "delete", "save over"] {
        let (mut fs, r, f) = vol();
        fs.set_attribute(f, "note".into(), long("n")).unwrap();
        let mut fs = damage(fs, f, "note");
        let rep = fs.fsck(false).unwrap();
        assert_eq!((rep.damaged_rows.clone(), rep.in_doubt(), rep.is_clean()), (vec![(f, "note".to_string())], false, false), "{way}");
        match way {
            "set" => fs.set_attribute(f, "note".into(), A::Int(1)).unwrap(),
            "remove" => fs.remove_attribute(f, "note").unwrap(),
            "delete" => drop(fs.unlink(r, "private").unwrap()),
            _ => {
                fs.create_file(r, "new".into()).unwrap();
                assert!(matches!(fs.rename_over(r, "new", r, "private", true, &[]), unafs::fs::Replaced::Landed(_)));
            }
        }
        fs.fsck(true).unwrap();
        let rep = fs.fsck(false).unwrap();
        assert!(rep.is_clean(), "{way}: {rep:?}");
    }
}

#[test]
fn a_record_not_read_whole_has_no_absent_rows() {
    let (mut fs, _, f) = vol();
    fs.set_attribute(f, "owner".into(), A::String("alice".into())).unwrap();
    let mut i = fs.read_inode(f).unwrap();
    i.unread = true;
    assert_eq!((i.has_row("owner"), i.has_row("grants:bob")), (Ok(true), Err(())));
}

/// Bytes after the last part known: damage, but for a volume that says a later build wrote it (a ROCOMPAT bit unknown here).
#[test]
fn a_later_builds_part_is_no_damage() {
    let (mut fs, _, f) = vol();
    let at = fs.inode_block(f).unwrap();
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLOCK_SIZE as usize];
    d.read_block(at, &mut b).unwrap();
    b[4056..4064].copy_from_slice(b"UNAFSEA1");
    d.write_block(at, &b).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    // Every block has its owner, so nothing is lost and the volume is not in doubt; it is not clean either.
    let rep = fs.fsck(false).unwrap();
    assert_eq!((fs.read_inode(f).unwrap().unread, rep.in_doubt(), rep.is_clean(), rep.stray_inodes), (true, false, false, vec![f]));
    let mut d = fs.into_device();
    let (mut rec, slot) = unafs::root::read_active(&mut d).unwrap().unwrap();
    rec.flags |= 1 << 33;
    unafs::root::write_slot(&mut d, slot, &rec).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    assert!(fs.read_only());
    assert_eq!((fs.read_inode(f).unwrap().has_row("owner"), fs.fsck(false).unwrap().in_doubt()), (Ok(false), false));
}
