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

//! SR10806: file times with nanoseconds. A build asks "is the source newer than what was made from it?", also inside one second.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};

use unafs::clock::{self, Now, Stamp};
use unafs::inode::{INODE_NS_MAGIC, Inode};
use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::{AttributeValue, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
const T: u64 = 1_790_000_000;

static ONE: Mutex<()> = Mutex::new(());
static NS: AtomicU64 = AtomicU64::new(0);
static SURE: AtomicBool = AtomicBool::new(true);

fn clock_now() -> Now {
    let n = NS.load(SeqCst);
    Now { at: Stamp { secs: n / 1_000_000_000, ns: (n % 1_000_000_000) as u32 }, fine: true, sure: SURE.load(SeqCst) }
}

/// The clock at `T` + `ns`; the tests of this file take turns with it.
fn at(ns: u64, sure: bool) -> MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    set(ns as i64);
    SURE.store(sure, SeqCst);
    clock::set_fine_clock_hook(clock_now);
    g
}

fn set(ns: i64) {
    NS.store((T as i64 * 1_000_000_000 + ns) as u64, SeqCst);
}

fn volume() -> (UnaFS<MemDevice>, u64) {
    let fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let root = fs.superblock().root_inode;
    (fs, root)
}

fn mtime(fs: &mut UnaFS<MemDevice>, id: u64) -> Stamp {
    let s = fs.stat(id).unwrap();
    Stamp { secs: s.mtime, ns: s.mtime_ns }
}

fn again(fs: UnaFS<MemDevice>) -> UnaFS<MemDevice> {
    UnaFS::mount(fs.into_device()).unwrap()
}

/// Attributes until the record leaves no room for 24 bytes more; the file stays writable.
fn fill(fs: &mut UnaFS<MemDevice>, id: u64) {
    for step in [200usize, 20, 1] {
        for n in 0..400 {
            let i = fs.read_inode(id).unwrap();
            if !i.ns_fits(i.meta_bytes().len(), true).unwrap() {
                return;
            }
            if fs.set_attribute(id, format!("{step}.{n}"), AttributeValue::String("x".repeat(step))).is_err() {
                break;
            }
        }
    }
    panic!("the inode never filled");
}

#[test]
fn inside_one_second_what_is_written_later_is_newer() {
    let _g = at(0, true);
    let (mut fs, root) = volume();
    let src = fs.create_file(root, "main.rs".into()).unwrap();
    let out = fs.create_file(root, "main".into()).unwrap();
    // The clock does not move at all.
    fs.write_data(src, 0, b"one").unwrap();
    fs.write_data(out, 0, b"made of one").unwrap();
    assert!(mtime(&mut fs, out) > mtime(&mut fs, src));
    fs.write_data(src, 0, b"two").unwrap();
    assert!(mtime(&mut fs, src) > mtime(&mut fs, out));
    assert_eq!(mtime(&mut fs, src).secs, T);
    let was = (mtime(&mut fs, src), mtime(&mut fs, out));
    let mut fs = again(fs);
    assert_eq!((mtime(&mut fs, src), mtime(&mut fs, out)), was, "a remount keeps them");
}

#[test]
fn a_restart_with_the_clock_behind_still_orders_an_edit_after_the_outputs() {
    for (back, sure) in [(3600i64, false), (20 * 365 * 86400, false), (1, false), (1, true)] {
        let _g = at(500, true);
        let (mut fs, root) = volume();
        let src = fs.create_file(root, "main.rs".into()).unwrap();
        let out = fs.create_file(root, "main".into()).unwrap();
        fs.write_data(out, 0, b"made").unwrap();
        let mut fs = again(fs);
        set(-back * 1_000_000_000);
        SURE.store(sure, SeqCst);
        fs.write_data(src, 0, b"edit").unwrap();
        assert!(mtime(&mut fs, src) > mtime(&mut fs, out), "{back} s back, sure={sure}");
    }
}

/// A person or a time server set the clock back: the volume follows, once, and goes on in order from there.
#[test]
fn a_clock_that_was_set_back_is_followed() {
    let _g = at(0, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    set(-3600 * 1_000_000_000);
    fs.write_data(a, 0, b"1").unwrap();
    let first = mtime(&mut fs, a);
    assert_eq!(first, Stamp { secs: T - 3600, ns: 0 });
    fs.write_data(a, 0, b"2").unwrap();
    assert!(mtime(&mut fs, a) > first);
    let mut fs = again(fs);
    fs.write_data(a, 0, b"3").unwrap();
    assert_eq!(mtime(&mut fs, a), Stamp { secs: T - 3600, ns: 2 });
}

/// No room in the inode: it still takes every change, and its whole seconds stay in the volume's order, both ways.
#[test]
fn an_inode_without_room_takes_changes_and_keeps_the_order() {
    let _g = at(7, true);
    let (mut fs, root) = volume();
    let src = fs.create_file(root, "src".into()).unwrap();
    let empty = fs.create_file(root, "empty".into()).unwrap();
    fill(&mut fs, empty);
    fs.set_attribute(empty, "200.0".into(), AttributeValue::String("y".repeat(200))).unwrap();
    fs.rename(root, "empty", root, "EMPTY").unwrap();
    fs.set_times(empty, 5, 5, 5).unwrap();
    for data in [1usize, 3] {
        let out = fs.create_file(root, format!("out{data}")).unwrap();
        for n in 0..data {
            fs.write_data(out, (n * 3 * BLK) as u64, &[1; BLK]).unwrap();
        }
        fill(&mut fs, out);
        set(10_000_000_000 * (data as i64 + 1) + 7);
        fs.write_data(src, 0, b"edit").unwrap();
        assert_ne!(mtime(&mut fs, src).ns, 0);
        fs.write_data(out, 0, &[2; 10]).unwrap();
        let (s, o) = (mtime(&mut fs, src), mtime(&mut fs, out));
        assert!(o > s && o.ns == 0 && o.secs == s.secs + 1, "an output after its source: {o:?} {s:?}");
        fs.write_data(src, 0, b"again").unwrap();
        assert!(mtime(&mut fs, src) > o, "an edit after that output");
        fs.set_attribute(out, "200.0".into(), AttributeValue::String("y".repeat(200))).unwrap();
        fs.rename(root, &format!("out{data}"), root, &format!("OUT{data}")).unwrap();
        fs.set_times(out, 5, 5, 5).unwrap();
        fs.set_stamps(out, Stamp { secs: 6, ns: 9 }, Stamp { secs: 6, ns: 9 }, Stamp { secs: 6, ns: 9 }).unwrap();
        assert_eq!(mtime(&mut fs, out), Stamp { secs: 6, ns: 0 }, "a time a program sets is cut, not raised");
    }
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// Such files cannot run away from the clock.
#[test]
fn whole_seconds_stay_near_the_clock() {
    let _g = at(7, true);
    let (mut fs, root) = volume();
    let out = fs.create_file(root, "out".into()).unwrap();
    fs.write_data(out, 0, &[1]).unwrap();
    fill(&mut fs, out);
    set(60_000_000_007);
    for n in 0..50u8 {
        fs.write_data(out, 0, &[n]).unwrap();
        let m = mtime(&mut fs, out);
        assert!((T + 60..=T + 62).contains(&m.secs) && m.ns == 0, "{n}: {m:?}");
    }
    set(70_000_000_007);
    fs.write_data(out, 0, &[1]).unwrap();
    assert_eq!(mtime(&mut fs, out).secs, T + 71);
}

/// What an older build sees: it stops before the trailer, so the block it knows is the one with whole seconds.
#[test]
fn an_older_reader_sees_the_same_seconds() {
    let _g = at(7, true);
    let (mut fs, root) = volume();
    fs.set_versioning(true);
    for (name, extents, over) in [("plain", 1u64, false), ("versions", 1, true), ("spilled", 200, false), ("both", 200, true)] {
        let f = fs.create_file(root, name.into()).unwrap();
        fs.set_versioning(false);
        for n in 0..extents {
            fs.write_data(f, n * 2 * BLK as u64, &[n as u8; 16]).unwrap();
        }
        fs.set_versioning(true);
        if over {
            fs.write_data(f, 0, &[9; 16]).unwrap();
        }
    }
    let n = fs.superblock().block_count;
    let mut dev = fs.into_device();
    let mut kinds = [0u32; 4];
    for b in 2..n {
        let mut block = vec![0u8; BLK];
        if dev.read_block(b, &mut block).is_err() {
            continue;
        }
        let Some(pos) = block.windows(8).position(|w| w == INODE_NS_MAGIC.to_le_bytes()) else { continue };
        let Ok((new, spill)) = Inode::decode_block(&block) else { continue };
        assert_eq!(new.ctime_ns, u32::from_le_bytes(block[pos + 12..pos + 16].try_into().unwrap()));
        assert_eq!(block[pos + 8..pos + 12], 24u32.to_le_bytes());
        assert!(block[pos + 24..].iter().all(|b| *b == 0), "it is the last part");
        block[pos..].fill(0);
        let (old, old_spill) = Inode::decode_block(&block).unwrap();
        assert_eq!((old.ctime, old.mtime, old.atime, old.ctime_ns, old.mtime_ns), (new.ctime, new.mtime, new.atime, 0, 0));
        assert_eq!((old.versions, old.chunks, old.name, old_spill.is_some()), (new.versions.clone(), new.chunks, new.name, spill.is_some()));
        kinds[spill.is_some() as usize * 2 + (!new.versions.is_empty() || new.versions_store.is_some()) as usize] += 1;
    }
    assert!(kinds.iter().all(|k| *k > 0), "plain, versions, spilled, both: {kinds:?}");
}

/// A longer trailer is of a later build: what this one knows is read, the tail is passed over. A broken one is refused.
#[test]
fn a_longer_trailer_is_read_and_a_broken_one_refused() {
    let mut i = Inode::new(5, unafs::FileKind::File);
    (i.mtime, i.mtime_ns) = (T, 42);
    let mut b = i.to_bytes().unwrap();
    b.extend(i.meta_bytes());
    let head = b.len();
    b.extend(i.ns_bytes());
    let with = |len: u32, ns: u32| {
        let mut b = b.clone();
        b.extend([0xAA; 16]);
        b[head + 8..head + 12].copy_from_slice(&len.to_le_bytes());
        b[head + 16..head + 20].copy_from_slice(&ns.to_le_bytes());
        Inode::decode_block(&b).map(|(i, _)| i.mtime_ns)
    };
    assert_eq!((with(24, 42).unwrap(), with(40, 42).unwrap()), (42, 42));
    assert!(with(23, 42).is_err() && with(41, 42).is_err() && with(24, 1_000_000_000).is_err());
}

/// An older build writes the root's sector without the last time: the next change of a file is still above that file.
#[test]
fn a_volume_an_older_build_wrote_has_no_last_time() {
    let _g = at(500, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    let was = mtime(&mut fs, a);
    let mut dev = fs.into_device();
    let mut block = vec![0u8; BLK];
    dev.read_block(1, &mut block).unwrap();
    for slot in [0, 512] {
        block[slot + 80..slot + 512].fill(0);
    }
    dev.write_block(1, &block).unwrap();
    let mut fs = UnaFS::mount(dev).unwrap();
    set(-1_000_000_000);
    fs.write_data(a, 0, b"x").unwrap();
    assert!(mtime(&mut fs, a) > was);
}
