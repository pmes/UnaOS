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
    for (back, sure) in [(3600i64, false), (20 * 365 * 86400, false), (1, false), (1, true), (3600, true), (86_399, true)] {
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

/// A clock set back by a day or more says the volume's times were wrong: the volume follows, once, and goes on in order from there.
#[test]
fn a_clock_set_back_by_a_day_is_followed() {
    let _g = at(0, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    set(-86_401 * 1_000_000_000);
    fs.write_data(a, 0, b"1").unwrap();
    let first = mtime(&mut fs, a);
    assert_eq!(first, Stamp { secs: T - 86_401, ns: 0 });
    fs.write_data(a, 0, b"2").unwrap();
    assert!(mtime(&mut fs, a) > first);
    let mut fs = again(fs);
    fs.write_data(a, 0, b"3").unwrap();
    assert_eq!(mtime(&mut fs, a), Stamp { secs: T - 86_401, ns: 2 });
}

/// The clock goes back by 1 s, 10 s or 2 hours between two builds: the edit after it is newer than the outputs, what is built from it is
/// newer still, and so is the next edit 3 s later, with a restart between or without.
#[test]
fn every_edit_after_a_clock_set_back_is_built() {
    let _g = at(0, true);
    for back in [1i64, 10, 7200] {
        for (sure, restart) in [(true, false), (true, true), (false, false), (false, true)] {
            set(5);
            SURE.store(sure, SeqCst);
            let (mut fs, root) = volume();
            let src = fs.create_file(root, "src".into()).unwrap();
            let out = fs.create_file(root, "out".into()).unwrap();
            fs.write_data(out, 0, b"built").unwrap();
            set(-back * 1_000_000_000);
            for edit in 0..3i64 {
                if restart {
                    fs = again(fs);
                }
                fs.write_data(src, 0, &[edit as u8]).unwrap();
                assert!(mtime(&mut fs, src) > mtime(&mut fs, out), "{back} s back, sure={sure} restart={restart}: edit {edit} not built");
                fs.write_data(out, 0, &[edit as u8]).unwrap();
                assert!(mtime(&mut fs, out) > mtime(&mut fs, src), "built again with nothing changed");
                set((-back + 3 * (edit + 1)) * 1_000_000_000);
            }
        }
    }
}

/// The bounds are held to the nanosecond, not to the whole seconds of the two times.
#[test]
fn a_bound_is_not_met_a_nanosecond_early() {
    let _g = at(0, true);
    unafs::warnlog::set_warn_hook(|l| SAID.lock().unwrap().push(l.into()));
    let said = |w: &str| SAID.lock().unwrap().iter().filter(|l| l.contains(w)).count();
    let day = 86_400_000_000_000i64;
    for (back, says, follows) in [(1_001_000_000, 0, false), (1_999_999_998, 0, false), (2_000_000_000, 1, false), (day - 1, 1, false), (day, 1, true)] {
        set(0);
        let (mut fs, root) = volume();
        let a = fs.create_file(root, "a".into()).unwrap();
        let (last, before) = (fs.last_stamp(), said("behind the last file time"));
        set(i64::from(last.ns) - back);
        fs.write_data(a, 0, b"1").unwrap();
        assert_eq!((said("behind the last file time") - before, fs.last_stamp() < last), (says, follows), "{back} ns back");
    }
}

/// What fills an inode is attributes. A file made without them has room for exact times whatever its name, its pieces and its kept
/// versions, and still has it with the rows that say who may use it.
#[test]
fn a_file_starts_with_room_and_only_attributes_take_it() {
    let _g = at(7, true);
    unafs::warnlog::set_warn_hook(|l| SAID.lock().unwrap().push(l.into()));
    let mut fs = UnaFS::format(MemDevice::new(), 64).unwrap();
    let root = fs.superblock().root_inode;
    let target = fs.mkdir(root, "target".into()).unwrap();
    let (deps, other) = (fs.mkdir(target, "deps".into()).unwrap(), fs.mkdir(root, "other".into()).unwrap());
    let name = "n".repeat(255);
    let id = fs.create_file(deps, name).unwrap();
    assert_ne!(mtime(&mut fs, id).ns, 0, "at birth");
    for n in 0..400u64 {
        fs.write_data(id, n * 3 * BLK as u64, &[1; 16]).unwrap();
    }
    fs.set_attribute(id, "owner".into(), AttributeValue::String("p".repeat(64))).unwrap();
    for g in 0..8 {
        fs.set_attribute(id, format!("grants:{}{g}", "q".repeat(63)), AttributeValue::Int(3)).unwrap();
    }
    fs.write_data(id, 0, &[2; 16]).unwrap();
    let i = fs.read_inode(id).unwrap();
    assert!(i.chunks.len() > 200, "{} pieces", i.chunks.len());
    assert!(i.ns_fits(i.meta_bytes().len(), true).unwrap() && mtime(&mut fs, id).ns != 0);
    // The most a ring of versions can take of the record is its stored form.
    let mut ring = i.clone();
    ring.versions = vec![0; 8 * BLK];
    assert!(ring.ns_fits(ring.meta_bytes().len(), true).unwrap(), "with a ring of versions");

    assert!(!fs.no_room_under(target) && !fs.no_room_under(root));
    let said = |w: &str| SAID.lock().unwrap().iter().filter(|l| l.contains(w)).count();
    let full = fs.create_file(deps, "full".into()).unwrap();
    fs.write_data(full, 0, &[1]).unwrap();
    let before = said("full (inode"); // the list is shared by every test of this file
    fill(&mut fs, full);
    set(9);
    for n in 0..3 {
        fs.write_data(full, 0, &[n]).unwrap();
    }
    assert_eq!(said("full (inode") - before, 1, "said once, by name");
    assert!(fs.no_room_under(target) && fs.no_room_under(deps) && fs.no_room_under(root) && !fs.no_room_under(other));
    assert!(!again(fs).no_room_under(target), "asked of this mount only");
}

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Set back by less, the times go on from the last one, and each mount says once how far the clock is behind.
#[test]
fn a_clock_behind_is_said_once_a_mount() {
    let _g = at(0, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    set(-7200 * 1_000_000_000);
    unafs::warnlog::set_warn_hook(|l| SAID.lock().unwrap().push(l.into()));
    let said = || SAID.lock().unwrap().iter().filter(|l| l.contains("the clock is 7200 s behind")).count();
    let before = said();
    for n in 0..5 {
        fs.write_data(a, 0, &[n]).unwrap();
    }
    assert_eq!((said() - before, mtime(&mut fs, a).secs), (1, T));
    let mut fs = again(fs);
    fs.write_data(a, 0, b"x").unwrap();
    fs.write_data(a, 0, b"y").unwrap();
    assert_eq!(said() - before, 2);
}

/// A time a program gives (cp -p, tar, cargo) is stored as given, however far the volume is ahead, and moves nothing.
#[test]
fn a_given_time_is_kept_exactly_and_is_no_mark() {
    let _g = at(0, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    set(-3600 * 1_000_000_000);
    for given in [Stamp { secs: T - 9000, ns: 1 }, Stamp { secs: T + 900_000, ns: 999_999_999 }] {
        let now = fs.stamp();
        fs.set_stamps(a, now, given, given).unwrap();
        assert_eq!(mtime(&mut fs, a), given);
        assert_eq!(fs.last_stamp(), now);
        fs.write_data(b, 0, b"x").unwrap();
        assert_eq!(mtime(&mut fs, b).secs, T);
    }
}

/// N changes with the clock standing still put the volume N ns ahead of it, no more.
#[test]
fn a_change_moves_a_volume_one_nanosecond_past_a_clock_that_stands() {
    let _g = at(5, true);
    let (mut fs, root) = volume();
    let a = fs.create_file(root, "a".into()).unwrap();
    let from = fs.last_stamp();
    for n in 0..1000u32 {
        fs.write_data(a, 0, &[n as u8]).unwrap();
    }
    let moved = fs.last_stamp().ns - from.ns;
    assert!(fs.last_stamp().secs == T && (1000..=2000).contains(&moved), "{moved} ns for 1000 writes");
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

/// Such files cannot run away from the clock: 1,000 writes inside one second leave the volume less than 2 s ahead, the first two get
/// the next two whole seconds, all the others the second of these again. A long run of them, 50 a second for a minute, the same.
#[test]
fn whole_seconds_stay_near_the_clock() {
    let _g = at(7, true);
    let (mut fs, root) = volume();
    let out = fs.create_file(root, "out".into()).unwrap();
    fs.write_data(out, 0, &[1]).unwrap();
    fill(&mut fs, out);
    set(60_000_000_007);
    for n in 0..1000u32 {
        fs.write_data(out, 0, &[n as u8]).unwrap();
        assert_eq!(mtime(&mut fs, out), Stamp { secs: T + 61 + (n > 0) as u64, ns: 0 }, "{n}");
    }
    let last = fs.last_stamp();
    assert!(last.secs == T + 62 && last.ns < 2000, "{last:?}");
    for n in 0..3000i64 {
        let ms = 70_000 + n * 20;
        set(ms * 1_000_000);
        fs.write_data(out, 0, &[n as u8]).unwrap();
        let (m, last) = (mtime(&mut fs, out), fs.last_stamp());
        let ahead = (last.secs - T) as i64 * 1000 - ms;
        assert!(ahead <= 2000 && (m.secs - T) as i64 * 1000 - ms <= 2000, "{n}: {ahead} ms ahead");
    }
    set(200_000_000_007);
    fs.write_data(out, 0, &[1]).unwrap();
    assert_eq!(mtime(&mut fs, out).secs, T + 201);
}

/// The cap holds over mounts, the clock an hour behind, and those round-ups are not taken for the clock's doing: a set-back just short of
/// a day does not take the volume back, before a mount or after it; one of a day does.
#[test]
fn the_cap_and_the_day_hold_over_mounts() {
    let _g = at(500_000_000, true);
    let hour = 3600 * 1_000_000_000i64;
    let (mut fs, root) = volume();
    let full = fs.create_file(root, "full".into()).unwrap();
    fs.write_data(full, 0, &[1]).unwrap();
    fill(&mut fs, full);
    set(10_500_000_000); // past the round-ups of the filling
    fs.create_file(root, "roomy".into()).unwrap();
    let from = fs.last_stamp();
    assert_eq!(from.secs, T + 10);
    set(-hour);
    for n in 0..50u8 {
        for _ in 0..3 {
            fs.write_data(full, 0, &[n]).unwrap();
        }
        fs = again(fs);
    }
    let last = fs.last_stamp();
    assert!(last.secs == from.secs + 2 && last.ns < 1000, "{from:?} -> {last:?}");
    // `from` is the clock's: 86,399.9 s before it is less than a day, though the mark is more than one ahead.
    for (back, follows) in [(86_399_900_000_000i64, false), (86_402_500_000_000, true)] {
        set(10_500_000_000 - back);
        fs = again(fs);
        let g = fs.create_file(root, format!("{back}")).unwrap();
        assert_eq!(mtime(&mut fs, g) < last, follows, "{back} ns back");
    }
}

/// No clock is set, or its lock is held: the order is kept over a mount, no time is 0, and the clock's own time follows when it comes.
#[test]
fn a_volume_without_a_clock_keeps_the_order() {
    let _g = at(0, false);
    unafs::warnlog::set_warn_hook(|l| SAID.lock().unwrap().push(l.into()));
    let said = || SAID.lock().unwrap().iter().filter(|l| l.contains("no clock is set") || l.contains("behind the last")).count();
    for sure in [false, true] {
        SURE.store(sure, SeqCst); // with a reading of 0, sure = `Now::UNREAD`
        NS.store(0, SeqCst);
        let before = said();
        let (mut fs, root) = volume();
        let mut was = Stamp { secs: 1_767_225_600, ns: 0 }; // 2026-01-01
        for n in 0..6 {
            let id = fs.create_file(root, format!("{n}")).unwrap();
            assert!(mtime(&mut fs, id) > was, "{n}");
            was = mtime(&mut fs, id);
            if n == 2 {
                fs = again(fs);
            }
        }
        assert_eq!(said() - before, if sure { 0 } else { 2 }, "once a mount, and not for a held lock");
        set(5);
        let id = fs.create_file(root, "late".into()).unwrap();
        assert_eq!(mtime(&mut fs, id), Stamp { secs: T, ns: 5 });
        NS.store(0, SeqCst);
        fs.write_data(id, 0, b"x").unwrap();
        assert_eq!(mtime(&mut fs, id).secs, T, "it goes on from the last time, not from the day of the system");
    }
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

/// There is one length (SR10912): one bit off is put right, more loses the nanoseconds, a value past the second is lost alone, and
/// nothing is refused for it.
#[test]
fn a_broken_trailer_is_torn_and_not_refused() {
    let mut i = Inode::new(5, unafs::FileKind::File);
    (i.mtime, i.mtime_ns) = (T, 42);
    let mut b = i.to_bytes().unwrap();
    b.extend(i.meta_bytes());
    let head = b.len();
    b.extend(i.ns_bytes());
    let with = |len: u32, ns: u32| {
        let mut b = b.clone();
        b[head + 8..head + 12].copy_from_slice(&len.to_le_bytes());
        b[head + 16..head + 20].copy_from_slice(&ns.to_le_bytes());
        Inode::decode_block(&b).map(|(i, _)| (i.mtime_ns, i.torn))
    };
    assert_eq!((with(24, 42).unwrap(), with(25, 42).unwrap()), ((42, false), (42, true)));
    assert_eq!((with(40, 42).unwrap(), with(24, 1_000_000_000).unwrap()), ((0, true), (0, true)));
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
