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

//! The 22 probes of the independent reader of SR10806's file times (docs/dev/evidence/cloud-read/advtime on
//! `exec-rmbp-advtime`: REPORT.md, `adv_probe.rs.txt`), taken in as they are but for their assertions: there each one held when
//! the FAULT was shown, here each one holds when the behaviour is right. a07, c01, c02 and d01 showed something that holds and
//! are unchanged; a12 shows what a copy tool does and judges nothing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};
use unafs::clock::{self, Now, Stamp};
use unafs::hash::hash_bytes;
use unafs::inode::{INODE_NS_MAGIC, Inode};
use unafs::storage::{BlockDevice, Error, MemDevice, BLOCK_SIZE};
use unafs::{AttributeValue as A, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
const T: u64 = 1_790_000_000;
const S1: i64 = 1_000_000_000;
static NS: AtomicU64 = AtomicU64::new(0);
static ZERO: AtomicBool = AtomicBool::new(false);
static SURE: AtomicBool = AtomicBool::new(true);
static ONE: Mutex<()> = Mutex::new(());
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn said() -> MutexGuard<'static, Vec<String>> { SAID.lock().unwrap_or_else(|e| e.into_inner()) }

fn now() -> Now {
    if ZERO.load(SeqCst) {
        return Now { at: Stamp::default(), fine: true, sure: false }; // what the kernel hook answers with no clock
    }
    let n = NS.load(SeqCst);
    Now { at: Stamp { secs: n / 1_000_000_000, ns: (n % 1_000_000_000) as u32 }, fine: true, sure: SURE.load(SeqCst) }
}
fn set(ns: i64) { NS.store((T as i64 * S1 + ns) as u64, SeqCst); }
/// The clock at `T` + `ns`, by a hook of its own.
fn start(ns: i64, sure: bool) {
    ZERO.store(false, SeqCst);
    SURE.store(sure, SeqCst);
    set(ns);
    clock::set_fine_clock_hook(now);
    said().clear();
    unafs::warnlog::set_warn_hook(|l| said().push(l.into()));
}
/// The tests of this file take turns with the clock.
fn turn() -> MutexGuard<'static, ()> { ONE.lock().unwrap_or_else(|e| e.into_inner()) }
type Fs = UnaFS<MemDevice>;
fn vol() -> (Fs, u64) {
    let fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let r = fs.superblock().root_inode;
    (fs, r)
}
fn m<D: BlockDevice>(fs: &mut UnaFS<D>, id: u64) -> Stamp { let s = fs.stat(id).unwrap(); Stamp { secs: s.mtime, ns: s.mtime_ns } }
fn c(fs: &mut Fs, id: u64) -> Stamp { let s = fs.stat(id).unwrap(); Stamp { secs: s.ctime, ns: s.ctime_ns } }
fn again(fs: Fs) -> Fs { UnaFS::mount(fs.into_device()).unwrap() }
fn p(t: Stamp) -> String { format!("T{:+}.{:09}", t.secs as i128 - T as i128, t.ns) }
/// Fill until exactly the next small attribute would take the room; returns with room still there.
fn nearly(fs: &mut Fs, id: u64) {
    let mut n = 0;
    loop {
        let i = fs.read_inode(id).unwrap();
        let mut j = i.clone();
        j.attributes.insert(format!("f{n:03}"), A::String("x".repeat(200)));
        if !j.ns_fits(j.meta_bytes().len(), true).unwrap() { return; }
        fs.set_attribute(id, format!("f{n:03}"), A::String("x".repeat(200))).unwrap();
        n += 1;
    }
}
fn take_room(fs: &mut Fs, id: u64) {
    for l in (1..=250).step_by(1) {
        let i = fs.read_inode(id).unwrap();
        let mut j = i.clone();
        j.attributes.insert("last".into(), A::String("x".repeat(l)));
        if !j.ns_fits(j.meta_bytes().len(), true).unwrap() {
            fs.set_attribute(id, "last".into(), A::String("x".repeat(l))).unwrap();
            return;
        }
    }
    panic!("no");
}
fn full(fs: &mut Fs, id: u64) { fs.write_data(id, 0, &[0]).unwrap(); nearly(fs, id); take_room(fs, id); }
/// The kernel's utimensat(NOW, NOW) (meta.rs:106-112).
fn touch(fs: &mut Fs, id: u64) -> Stamp { let n = fs.stamp(); fs.set_stamps(id, n, n, n).unwrap(); n }
/// What an older build's commit leaves: neither slot's sector holds the last time; `strip` = the inodes it rewrote.
fn older(fs: Fs, strip: &[u64]) -> Fs {
    let at: Vec<u64> = strip.iter().map(|i| fs.inode_block(*i).unwrap()).collect();
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(1, &mut b).unwrap();
    for s in [0, 512] { b[s + 80..s + 512].fill(0); }
    d.write_block(1, &b).unwrap();
    for a in at {
        d.read_block(a, &mut b).unwrap();
        let pos = b.windows(8).position(|w| w == INODE_NS_MAGIC.to_le_bytes()).unwrap();
        b[pos..pos + 24].fill(0);
        d.write_block(a, &b).unwrap();
    }
    UnaFS::mount(d).unwrap()
}
fn poke_last(fs: Fs, secs: u64, ns: u32, good: bool) -> MemDevice {
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(1, &mut b).unwrap();
    for s in [0usize, 512] {
        if b[s..s + 8] != *b"UNAFSRT1" { continue; }
        b[s + 80..s + 88].copy_from_slice(b"UNAFSHS1");
        b[s + 88..s + 96].copy_from_slice(&secs.to_le_bytes());
        b[s + 96..s + 100].copy_from_slice(&ns.to_le_bytes());
        b[s + 100..s + 104].fill(0);
        let h = hash_bytes(&b[s + 80..s + 104]) ^ (!good as u64);
        b[s + 104..s + 112].copy_from_slice(&h.to_le_bytes());
    }
    d.write_block(1, &b).unwrap();
    d
}

#[test]
fn a01_an_attribute_moves_the_mtime_of_an_output_past_a_later_edit() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    nearly(&mut fs, out);
    set(300_000_000);
    fs.write_data(out, 0, b"built").unwrap();
    set(500_000_000);
    fs.write_data(src, 0, b"edit").unwrap();
    let (s, o) = (m(&mut fs, src), m(&mut fs, out));
    assert!(s > o, "needs building");
    set(30 * S1); // half a minute later somebody tags the output
    take_room(&mut fs, out);
    let o2 = m(&mut fs, out);
    println!("a01 src {} out {} -> after set_attribute(out) mtime {} (last {})", p(s), p(o), p(o2), p(fs.last_stamp()));
    assert!(o2 < s, "the edit is still newer than the output");
    // a time a program gave, then an attribute
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "cp-p".into()).unwrap();
    nearly(&mut fs, f);
    let given = Stamp { secs: T - 5000, ns: 1 };
    let n = fs.stamp();
    fs.set_stamps(f, n, given, given).unwrap();
    take_room(&mut fs, f);
    println!("a01b given {} -> {}", p(given), p(m(&mut fs, f)));
    assert_eq!(m(&mut fs, f), Stamp { secs: T - 5000, ns: 0 }, "a time a program gave is never raised");
}

#[test]
fn a02_touch_of_a_file_without_room_goes_back() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    full(&mut fs, src);
    set(10 * S1 + 200_000_000);
    fs.write_data(out, 0, b"built").unwrap();
    set(10 * S1 + 900_000_000);
    let gave = touch(&mut fs, src);
    let (s, o) = (m(&mut fs, src), m(&mut fs, out));
    println!("a02 out {} touch gave {} stored {}", p(o), p(gave), p(s));
    assert!(s > o, "touched after the output was made");
    // against its own earlier time
    fs.write_data(src, 0, b"x").unwrap();
    let (m1, c1) = (m(&mut fs, src), c(&mut fs, src));
    set(10 * S1 + 950_000_000);
    touch(&mut fs, src);
    println!("a02b write {}/{} then touch {}/{} warned {:?} under {}", p(m1), p(c1), p(m(&mut fs, src)), p(c(&mut fs, src)), said().len(), fs.no_room_under(r));
    assert!(m(&mut fs, src) >= m1 && c(&mut fs, src) >= c1);
    // chmod-like: ctime alone through set_stamps, after the clock moved
    set(20 * S1);
    fs.write_data(src, 0, b"y").unwrap();
    let c1 = c(&mut fs, src);
    set(20 * S1 + 900_000_000);
    fs = again(fs);
    said().clear();
    let i = fs.read_inode(src).unwrap();
    let n = fs.stamp();
    fs.set_stamps(src, n, Stamp { secs: i.mtime, ns: 0 }, Stamp { secs: i.atime, ns: 0 }).unwrap();
    let c2 = c(&mut fs, src);
    println!("a02c ctime {} -> {} ; said {} no_room_under {}", p(c1), p(c2), said().len(), fs.no_room_under(r));
    assert!(c2 > c1);
    assert!(fs.no_room_under(r), "written without room, and reported");
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 4"]
fn a03_an_older_build_drops_ns_of_a_source_it_only_renamed() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    set(500_000_000);
    fs.write_data(out, 0, b"built").unwrap();
    set(900_000_000);
    fs.write_data(src, 0, b"edit").unwrap();
    assert!(m(&mut fs, src) > m(&mut fs, out));
    let mut fs = older(fs, &[src]);
    println!("a03 after an older build rewrote src's inode: src {} out {}", p(m(&mut fs, src)), p(m(&mut fs, out)));
    assert!(m(&mut fs, src) > m(&mut fs, out));
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 4"]
fn a04_the_fallback_looks_at_the_wrong_file() {
    let _g = turn();
    // the clock stands 1 s behind (< 2 s) the outputs, the mark is gone (one commit of an older build)
    for first in [false, true] {
        start(0, true);
        let (mut fs, r) = vol();
        let src = fs.create_file(r, "src".into()).unwrap();
        set(100 * S1);
        let out = fs.create_file(r, "out".into()).unwrap();
        fs.write_data(out, 0, b"built").unwrap();
        let mut fs = older(fs, &[]);
        set(99 * S1);
        if first { fs.create_file(r, "other".into()).unwrap(); }
        fs.write_data(src, 0, b"edit").unwrap();
        println!("a04 first={first} last-less: out {} edited src {}", p(m(&mut fs, out)), p(m(&mut fs, src)));
        assert!(m(&mut fs, src) > m(&mut fs, out));
    }
    // even the file itself, when any other file is touched first
    start(0, true);
    let (mut fs, r) = vol();
    set(100 * S1);
    let a = fs.create_file(r, "a".into()).unwrap();
    let was = m(&mut fs, a);
    let b = fs.create_file(r, "b".into()).unwrap();
    fs.set_times(b, 5, 5, 5).unwrap();
    let mut fs = older(fs, &[]);
    set(99 * S1);
    fs.write_data(b, 0, b"x").unwrap();
    fs.write_data(a, 0, b"x").unwrap();
    println!("a04c a {} -> {}", p(was), p(m(&mut fs, a)));
    assert!(m(&mut fs, a) > was);
    // utimensat(NOW) asks no fallback at all
    let (mut fs, r) = { start(100 * S1, true); vol() };
    let a = fs.create_file(r, "a".into()).unwrap();
    let was = m(&mut fs, a);
    let mut fs = older(fs, &[]);
    set(99 * S1);
    touch(&mut fs, a);
    println!("a04d touch a {} -> {}", p(was), p(m(&mut fs, a)));
    assert!(m(&mut fs, a) > was);
    // no clock and no mark: the edit's time is 1970
    start(100 * S1, true);
    let (mut fs, r) = vol();
    let a = fs.create_file(r, "a".into()).unwrap();
    let was = m(&mut fs, a);
    let mut fs = older(fs, &[]);
    ZERO.store(true, SeqCst);
    fs.write_data(a, 0, b"x").unwrap();
    println!("a04e no clock, no mark: edited file's mtime = {:?}", m(&mut fs, a));
    assert!(m(&mut fs, a) > was);
}

#[test]
fn a05_a_fresh_volume_without_a_clock_has_no_order() {
    let _g = turn();
    start(0, false);
    ZERO.store(true, SeqCst);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    fs.write_data(out, 0, b"built").unwrap();
    fs.write_data(src, 0, b"edit").unwrap();
    println!("a05 src {:?} out {:?} last {:?} said {}", m(&mut fs, src), m(&mut fs, out), fs.last_stamp(), said().len());
    assert!(m(&mut fs, src) > m(&mut fs, out));
}

#[test]
fn a06_each_mount_gives_two_more_roundings() {
    let _g = turn();
    start(0, false);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    full(&mut fs, f);
    set(60 * S1 + 7);
    for _ in 0..50 {
        for n in 0..3u8 { fs.write_data(f, 0, &[n]).unwrap(); }
        fs = again(fs);
    }
    let l = fs.last_stamp();
    println!("a06 clock T+60.000000007, 50 mounts: last {} = {} s ahead", p(l), l.secs - T - 60);
    assert!(l.secs - T - 60 <= 2);
}

#[test]
fn a07_three_saves_without_room_in_one_second() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let ids: Vec<u64> = ["src", "out", "src2"].iter().map(|n| fs.create_file(r, (*n).into()).unwrap()).collect();
    for i in &ids { full(&mut fs, *i); }
    set(10 * S1 + 7);
    let mut v = vec![];
    for f in &ids { fs.truncate_data(*f, 0).unwrap(); fs.write_data(*f, 0, b"new").unwrap(); v.push(m(&mut fs, *f)); }
    println!("a07 three saves (truncate, write), none with room: {} {} {} (the text says so)", p(v[0]), p(v[1]), p(v[2]));
    assert!(v[0] < v[1] && v[1] == v[2]);
}

#[test]
fn a10_the_volume_s_own_rounding_sets_off_the_day_exception() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    full(&mut fs, f);
    let g = fs.create_file(r, "g".into()).unwrap();
    set(100 * S1);
    fs.write_data(g, 0, b"0").unwrap(); // the volume stands at the clock
    set(100 * S1 - 86_399 * S1); // set back by less than a day: an edit is never missed for it
    fs.write_data(g, 0, b"built").unwrap();
    let was = m(&mut fs, g);
    for n in 0..3 { fs.write_data(f, 0, &[n]).unwrap(); }
    let h = fs.create_file(r, "h".into()).unwrap();
    println!("a10 clock set back 86399 s and not moved since: g {} then a new file {} ; {:?}", p(was), p(m(&mut fs, h)), said().iter().filter(|l| l.contains("go back")).count());
    assert!(m(&mut fs, h) > was);
}

// a08 runs the kernel's own hook: tests/kernel_hook.rs (SR10918).

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 9"]
fn a09_one_wild_reading_of_an_unsure_clock_is_kept_for_ever() {
    let _g = turn();
    start(0, false);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    set(73 * 365 * 86400 * S1);
    fs.write_data(f, 0, b"x").unwrap();
    set(S1);
    fs = again(fs);
    let g = fs.create_file(r, "g".into()).unwrap();
    println!("a09 unsure clock T+1, a new file is dated {}", p(m(&mut fs, g)));
    assert!(m(&mut fs, g).secs < T + 86_400);
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 6"]
fn b01_the_mark_can_be_lost_without_a_word() {
    let _g = turn();
    start(100 * S1, true);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    fs.write_data(out, 0, b"x").unwrap();
    let d = poke_last(fs, T, 0, false); // its checksum broken
    let mut fs = UnaFS::mount(d).unwrap();
    let clean = fs.fsck(false).unwrap().is_clean();
    println!("b01 mark lost: last {:?} fsck clean={clean} said={}", fs.last_stamp(), said().len());
    set(90 * S1);
    fs.write_data(src, 0, b"edit").unwrap();
    assert!(!clean && m(&mut fs, src) > m(&mut fs, out));
    // a mark that is below the files it stands over, valid
    start(100 * S1, true);
    let (mut fs, r) = vol();
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    let d = poke_last(fs, T, 0, true);
    let mut fs = UnaFS::mount(d).unwrap();
    let clean = fs.fsck(false).unwrap().is_clean();
    set(90 * S1);
    fs.write_data(src, 0, b"edit").unwrap();
    println!("b01b stale mark trusted: fsck clean={clean} src {} out {}", p(m(&mut fs, src)), p(m(&mut fs, out)));
    assert!(!clean && m(&mut fs, src) > m(&mut fs, out));
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 9"]
fn b02_a_hostile_mark() {
    let _g = turn();
    for (secs, ns, sure) in [(u64::MAX, 999_999_999, false), (T + 86_399, 0, true), (u64::MAX, 999_999_999, true)] {
        start(0, sure);
        let (fs, r) = vol();
        let mut fs = UnaFS::mount(poke_last(fs, secs, ns, true)).unwrap();
        let a = fs.create_file(r, "a".into()).unwrap();
        fs.write_data(a, 0, b"x").unwrap();
        let t1 = m(&mut fs, a);
        full(&mut fs, a);
        fs.write_data(a, 0, b"x").unwrap();
        println!("b02 mark ({secs},{ns}) sure={sure}: a file made now {:?} as i64 {} ; without room {:?}; last {:?}", t1, t1.secs as i64, m(&mut fs, a), fs.last_stamp());
        assert!(t1.secs as i64 > 0, "a date a program can read");
    }
    // order inside the last second there is
    start(0, false);
    let (fs, r) = vol();
    let mut fs = UnaFS::mount(poke_last(fs, u64::MAX, 999_999_990, true)).unwrap();
    let mut v = vec![];
    for n in 0..4 { if let Ok(id) = fs.create_file(r, format!("{n}")) { v.push(m(&mut fs, id)); } } // an error is an answer
    println!("b02b at the end of time: {:?}", v);
    assert!(v.windows(2).all(|w| w[1] > w[0]), "never back");
}

#[test]
fn b03_one_bad_ns_shuts_the_file_and_the_checker() {
    let _g = turn();
    start(7, true);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, b"precious").unwrap();
    let at = fs.inode_block(f).unwrap();
    let q = fs.inode_block(4).unwrap();
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(at, &mut b).unwrap();
    let pos = b.windows(8).position(|w| w == INODE_NS_MAGIC.to_le_bytes()).unwrap();
    b[pos + 23] |= 0x40; // atime's nanoseconds, one bit
    d.write_block(at, &b).unwrap();
    let bytes = |d: &mut MemDevice| { let mut v = vec![]; let n = d.block_count(); for i in 0..n { let mut b = vec![0u8; BLK]; let _ = d.read_block(i, &mut b); v.extend(b); } v };
    let img = bytes(&mut d);
    let mut fs = UnaFS::mount(d).unwrap();
    println!("b03 read {:?} stat {:?}", fs.read_data(f, 0, 8).err().map(|e| e.to_string()), fs.stat(f).is_err());
    let (f1, f2) = (fs.fsck(false).map(|_| ()), fs.fsck(true).map(|_| ()));
    println!("b03 fsck {:?} repair {:?}", f1.as_ref().err().map(|e| e.to_string()), f2.as_ref().err().map(|e| e.to_string()));
    assert!(f1.is_ok() && f2.is_ok());
    assert_eq!(fs.read_data(f, 0, 8).unwrap(), b"precious");
    // Before any repair as well: read, dated, written, deleted.
    let mut raw = UnaFS::mount(MemDevice::from_bytes(img.clone())).unwrap();
    assert_eq!(raw.read_data(f, 0, 8).unwrap(), b"precious");
    raw.set_times(f, 1, 1, 1).unwrap();
    raw.write_data(f, 0, b"y").unwrap();
    raw.unlink(r, "f").unwrap();
    assert!(raw.fsck(false).unwrap().is_clean());
    // the same bit in the reclaim queue's inode: the whole volume
    let mut d = MemDevice::from_bytes(img);
    d.read_block(q, &mut b).unwrap();
    let pos = b.windows(8).position(|w| w == INODE_NS_MAGIC.to_le_bytes()).unwrap();
    b[pos + 23] |= 0x40;
    d.write_block(q, &b).unwrap();
    let r = UnaFS::mount(d).map(|_| ()).err().map(|e| e.to_string());
    println!("b03b the same bit in inode 4: mount {:?}", r);
    assert!(r.is_none());
}

/// A device whose next write of the root block lands `cut` bytes of the sector and errors.
struct Tear { d: MemDevice, cut: Option<usize> }
impl BlockDevice for Tear {
    fn read_block(&mut self, i: u64, b: &mut [u8]) -> Result<(), Error> { self.d.read_block(i, b) }
    fn write_block(&mut self, i: u64, b: &[u8]) -> Result<(), Error> { self.d.write_block(i, b) }
    fn block_count(&self) -> u64 { self.d.block_count() }
    fn flush(&mut self) -> Result<(), Error> { self.d.flush() }
    fn write_sector_in_block(&mut self, i: u64, s: usize, b: &[u8]) -> Result<(), Error> {
        let mut k = vec![0u8; BLK];
        self.d.read_block(i, &mut k)?;
        let n = self.cut.take();
        let l = n.unwrap_or(512);
        k[s * 512..s * 512 + l].copy_from_slice(&b[..l]);
        self.d.write_block(i, &k)?;
        if n.is_some() { Err(Error::Io("torn".into())) } else { Ok(()) }
    }
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 6"]
fn b04_a_slot_write_that_errs_between_record_and_mark() {
    let _g = turn();
    for cut in [80usize, 96, 112] {
        start(0, true);
        let mut fs = UnaFS::format(Tear { d: MemDevice::new(), cut: None }, 16).unwrap();
        let r = fs.superblock().root_inode;
        let a = fs.create_file(r, "a".into()).unwrap();
        set(50 * S1);
        fs.write_data(a, 0, b"1").unwrap();
        set(100 * S1);
        fs.test_device_mut().cut = Some(cut);
        let ans = fs.replace_data(a, b"new contents", false);
        let what = match &ans { unafs::Replaced::Landed(_) => "Landed".to_string(), unafs::Replaced::Unknown { doubt, .. } => format!("Unknown why={:?} at_risk={} resolve again={:?}", doubt.why(), doubt.at_risk(), fs.resolve_doubt(doubt)).chars().take(160).collect(), _ => "other".into() };
        let standing = format!("{:?}", fs.standing());
        let d = std::mem::replace(&mut fs.test_device_mut().d, MemDevice::new());
        drop(fs);
        let mut fs = UnaFS::mount(d).unwrap();
        println!("b04 cut at {cut}: {what} standing={standing}; remount: {:?} mtime {} mark {}", String::from_utf8_lossy(&fs.read_data(a, 0, 20).unwrap()), p(m(&mut fs, a)), p(fs.last_stamp()));
        assert!(!what.contains("resolve again=Unknown") && fs.last_stamp() >= m(&mut fs, a), "cut at {cut}");
    }
}

#[test]
fn b05_truncate_of_an_empty_file_is_no_change() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let stampf = fs.create_file(r, "stamp".into()).unwrap();
    let t0 = m(&mut fs, stampf);
    set(100 * S1);
    fs.truncate_data(stampf, 0).unwrap(); // open(O_TRUNC) of an empty file
    println!("b05 before {} after {}", p(t0), p(m(&mut fs, stampf)));
    assert!(m(&mut fs, stampf) > t0);
}

/// What was wrong was the text: it said 3.6 KB for every file. This holds the measured bound (SR10907): record without its pieces and
/// meta trailer together 3,048 bytes, or 2,992 with a ring of versions. The reader's case, a record of 3,119 bytes, is past it.
#[test]
fn b06_pieces_do_take_the_room() {
    let _g = turn();
    start(7, true);
    for (most, ring) in [(3048usize, false), (2992, true)] {
        for over in [0usize, 1] {
            let mut fs = UnaFS::format(MemDevice::new(), 64).unwrap();
            let r = fs.superblock().root_inode;
            let f = fs.create_file(r, "f".into()).unwrap();
            let fixed = |fs: &mut Fs| {
                let mut i = fs.read_inode(f).unwrap();
                i.chunks.clear();
                unafs::codec::encoded_len(&i) as usize + i.meta_bytes().len()
            };
            let mut n = 0;
            while fixed(&mut fs) + 250 < most {
                fs.set_attribute(f, format!("k{n:02}"), A::String("x".repeat(100))).unwrap();
                n += 1;
            }
            fs.set_attribute(f, "pad".into(), A::String(String::new())).unwrap();
            let pad = most + over - fixed(&mut fs);
            fs.set_attribute(f, "pad".into(), A::String("x".repeat(pad))).unwrap();
            assert_eq!(fixed(&mut fs), most + over);
            let mut k = 0u64;
            while k < 300 {
                let mut i = fs.read_inode(f).unwrap();
                if ring {
                    i.versions = vec![0; BLK]; // stored apart: 56 bytes of the record
                }
                if !i.ns_fits(i.meta_bytes().len(), true).unwrap() { break; }
                fs.write_data(f, k * 3 * BLK as u64, &[1; 9]).unwrap();
                k += 1;
            }
            println!("b06 {} bytes, ring {ring}: room for {k} pieces; ns {}", most + over, m(&mut fs, f).ns);
            assert_eq!(k == 300, over == 0, "{most} + {over}, ring {ring}: {k} pieces");
        }
    }
}

#[test]
fn b07_a_failed_change_after_a_day_back() {
    let _g = turn();
    start(3 * 86400 * S1, true);
    let (mut fs, r) = vol();
    let a = fs.create_file(r, "a".into()).unwrap();
    set(0);
    fs.set_autocommit(false);
    for n in 0..5 {
        fs.write_data(a, 0, &[n]).unwrap();
        fs.reload().unwrap(); // an abandoned change
        fs.set_autocommit(false);
    }
    println!("b07 said the volume goes back {} times; last {}", said().iter().filter(|l| l.contains("go back")).count(), p(fs.last_stamp()));
    assert_eq!(said().iter().filter(|l| l.contains("go back")).count(), 1);
}

#[test]
fn c01_held_trailer_forms_never_panic() {
    let _g = turn();
    start(7, true);
    let mut i = Inode::new(5, unafs::FileKind::File);
    (i.mtime, i.mtime_ns, i.name) = (T, 42, Some("n".into()));
    let mut b = i.to_bytes().unwrap();
    b.extend(i.meta_bytes());
    let head = b.len();
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    let (mut ok, mut err) = (0u32, 0u32);
    for tail in 0..80usize { for len in [0u32, 1, 23, 24, 25, 40, 79, 80, 4096, u32::MAX, 0x8000_0000] {
        let mut v = b.clone();
        let mut t = i.ns_bytes();
        t[8..12].copy_from_slice(&len.to_le_bytes());
        t.resize(80, 0xAA);
        v.extend(&t[..tail]);
        if Inode::decode_block(&v).is_ok() { ok += 1 } else { err += 1 }
    } }
    for _ in 0..2_000_000u32 {
        let mut v = b.clone();
        v.extend(Inode::versions_inline_bytes(b"RING"));
        v.extend(i.ns_bytes());
        v.resize(head + 28 + 24 + (rnd() % 40) as usize, 0);
        for _ in 0..1 + rnd() % 4 { let k = head + (rnd() as usize) % (v.len() - head); v[k] = rnd() as u8; }
        if let Ok((g, _)) = Inode::decode_block(&v) { ok += 1; assert!(g.ctime_ns < 1_000_000_000 && g.mtime_ns < 1_000_000_000 && g.atime_ns < 1_000_000_000) } else { err += 1 }
    }
    println!("c01 ok {ok} refused {err}, no panic");
}

#[test]
fn c02_held_order_over_random_clocks_with_room() {
    let _g = turn();
    let mut x = 88172645463325252u64;
    let mut rnd = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    for seed in 0..40 {
        start(0, seed % 2 == 0);
        let (mut fs, r) = vol();
        let ids: Vec<u64> = (0..4).map(|n| fs.create_file(r, format!("{n}")).unwrap()).collect();
        let mut top = fs.last_stamp();
        let mut t = 0i64;
        for _ in 0..150 {
            t += (rnd() % 3_000_000_000) as i64 - 1_400_000_000;
            t = t.max(-80_000 * S1);
            set(t);
            let id = ids[(rnd() % 4) as usize];
            match rnd() % 6 {
                0 => fs = again(fs),
                1 => { fs.set_attribute(id, "k".into(), A::Int(rnd() as i64)).unwrap(); assert!(c(&mut fs, id) > top); }
                2 => { let g = touch(&mut fs, id); assert!(g > top && m(&mut fs, id) == g); }
                _ => { fs.write_data(id, 0, &[1]).unwrap(); assert!(m(&mut fs, id) > top); }
            }
            top = fs.last_stamp();
        }
    }
    println!("c02 held: strict order over 6,000 random steps with a clock that jumps (< 1 day) and remounts");
}

#[test]
fn d01_lookup() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let d = fs.mkdir(r, "Dir".into()).unwrap();
    let mut res = vec![];
    for n in ["", "a/b", "nul\0x", ".", "..", "e\u{301}", "\u{e9}", "A", "a"] { res.push((n, fs.create_file(d, n.into()).map_err(|e| e.to_string()))); }
    println!("d01 create: {res:?}");
    for n in ["", "a/b", "nul\0x", ".", "..", "e\u{301}", "\u{e9}", "A", "a", "a/", "a//"] { println!("d01 resolve {:?} = {:?}", n, fs.resolve_path(&format!("/Dir/{n}")).map_err(|e| e.to_string())); }
    let long = "l".repeat(100_000);
    println!("d01 long name create {:?} resolve {:?}", fs.create_file(d, long.clone()).is_ok(), fs.resolve_path(&format!("Dir/{long}")).is_ok());
    let bad = fs.create_file(d, "victim".into()).unwrap();
    // a hostile folder: an entry naming its own folder, one naming a missing inode, a wrong kind, two of one name
    let e = |n: &str, id, k| unafs::DirEntry { name: n.into(), inode_id: id, kind: k };
    use unafs::FileKind::*;
    let list = vec![e("self", d, Directory), e("gone", 9999, File), e("max", u64::MAX, File), e("sys", 2, File), e("two", bad, File), e("two", r, File)];
    let ino = fs.read_inode(d).unwrap();
    let raw = unafs::codec::serialize(&list).unwrap();
    let at = ino.chunks[0].physical_block;
    let size = ino.size;
    let mut dev = fs.into_device();
    let mut b = vec![0u8; BLK];
    b[..raw.len()].copy_from_slice(&raw);
    dev.write_block(at, &b).unwrap();
    println!("d01 folder blob {size} B, its first block replaced");
    let mut fs = UnaFS::mount(dev).unwrap();
    for q in ["Dir/self", "Dir/gone", "Dir/max", "Dir/sys", "Dir/two", "Dir/none"] { println!("d01 hostile {q}: {:?}", fs.resolve_path(q).map_err(|e| e.to_string())); }
    println!("d01 cycle depth 3000: {:?}", fs.resolve_path(&format!("Dir{}", "/self".repeat(3000))).is_ok());
    // For every mutation of the head: find answers what stands in the part of the list that can be read, and for a name that does not,
    // never "no such name", for this list ends before its contents do (SR10912), which is why ls refuses it whole.
    let mut x = 1234567u64;
    let mut rnd = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    let mut diff = 0;
    for _ in 0..20_000 {
        let mut c = b.clone();
        for _ in 0..1 + rnd() % 3 { c[(rnd() as usize) % raw.len()] = rnd() as u8; }
        fs.test_device_mut().write_block(at, &c).unwrap();
        let bytes = fs.read_data(d, 0, size).unwrap();
        let lenient = unafs::codec::deserialize::<Vec<unafs::DirEntry>>(&bytes);
        for n in ["self", "gone", "two", "none"] {
            assert!(fs.ls(d).is_err());
            let want = lenient.as_ref().map(|v| v.iter().find(|e| e.name == n).map(|e| e.inode_id));
            let got = fs.resolve_path(&format!("Dir/{n}"));
            let same = match (&want, &got) { (Err(_), Err(_)) => true, (Ok(None), Err(e)) => matches!(e, unafs::fs::FileSystemError::CorruptVolume(_)), (Ok(Some(i)), Ok(j)) => i == j && *i > 4 && *i != d, (Ok(Some(i)), Err(_)) => *i < 5 || *i == d || fs.inode_block(*i).is_none(), _ => false }; // ENTRYNUMBER
            if !same { diff += 1; }
        }
    }
    println!("d01 80,000 lookups in damaged folders: {diff} differ from the list as far as it reads");
    assert_eq!(diff, 0);
}

#[test]
#[ignore = "red: docs/dev/evidence/finetimes/CURES.md, fault 4"]
fn a11_a_program_s_time_within_two_seconds_ahead_becomes_the_mark() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let a = fs.create_file(r, "a".into()).unwrap();
    let g = Stamp { secs: T + 1, ns: 999_999_999 };
    fs.set_stamps(a, g, g, g).unwrap();
    let mut fs = older(fs, &[]);
    fs.write_data(a, 0, b"x").unwrap();
    println!("a11 no mark, a program's time {} -> mark {}", p(g), p(fs.last_stamp()));
    assert!(fs.last_stamp() < g, "a time a program gave is no mark");
}

#[test]
fn a12_migrate_drops_times() {
    let _g = turn();
    start(0, true);
    let (mut fs, r) = vol();
    let a = fs.create_file(r, "a".into()).unwrap();
    fs.set_times(a, 1000, 1000, 1000).unwrap();
    let mut to = UnaFS::format(MemDevice::new(), 16).unwrap();
    let rep = unafs::legacy::migrate_k8_into(&mut fs, &mut to).unwrap();
    let b = to.resolve_path("/a").unwrap();
    println!("a12 {:?} -> {:?} ({rep:?})", m(&mut fs, a), m(&mut to, b));
}

/// What an older build's commit leaves: no last time in either slot.
fn no_mark(fs: Fs) -> Fs {
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(1, &mut b).unwrap();
    for s in [0, 512] { b[s + 80..s + 512].fill(0); }
    d.write_block(1, &b).unwrap();
    UnaFS::mount(d).unwrap()
}
static HELD: AtomicBool = AtomicBool::new(false);
fn held() -> Now { if HELD.load(SeqCst) { Now::UNREAD } else { now() } }

/// The second report's e08 (SR10915), turned round, and what follows it: the second file, the folder, a new file.
#[test]
fn e08_no_mark_and_no_reading_never_goes_below_what_the_volume_shows() {
    let _g = turn();
    for unread in [true, false] {
        start(100 * S1, true);
        clock::set_fine_clock_hook(held);
        let (mut fs, r) = vol();
        let a = fs.create_file(r, "a".into()).unwrap();
        set(200 * S1);
        let b = fs.create_file(r, "b".into()).unwrap();
        let was = (m(&mut fs, a), m(&mut fs, b));
        let mut fs = no_mark(fs);
        HELD.store(unread, SeqCst);
        ZERO.store(!unread, SeqCst);
        fs.write_data(a, 0, b"edit").unwrap();
        fs.write_data(b, 0, b"edit").unwrap();
        let n = fs.create_file(r, "new".into()).unwrap();
        let t = fs.stamp_of(b).unwrap();
        HELD.store(false, SeqCst);
        ZERO.store(false, SeqCst);
        println!("e08 held={unread}: a {} -> {}, b {} -> {}", p(was.0), p(m(&mut fs, a)), p(was.1), p(m(&mut fs, b)));
        assert!(m(&mut fs, a) > was.0 && m(&mut fs, b) > was.1);
        assert!(m(&mut fs, b) > m(&mut fs, a) && m(&mut fs, n) > m(&mut fs, b) && t > m(&mut fs, n));
    }
}

/// The second report's e12 (SR10916), turned round.
#[test]
fn e12_an_abandoned_change_leaves_the_mark() {
    let _g = turn();
    for go in ["reload", "failed write"] {
        start(0, true);
        let (mut fs, r) = vol();
        let src = fs.create_file(r, "src".into()).unwrap();
        let out = fs.create_file(r, "out".into()).unwrap();
        set(100 * S1);
        fs.write_data(out, 0, b"built").unwrap();
        set(100 * S1 - 2 * 86_400 * S1); // a server answers two days wrong; one change is begun and given up
        if go == "reload" {
            fs.set_autocommit(false);
            fs.write_data(src, 0, b"never lands").unwrap();
            fs.reload().unwrap();
            fs.set_autocommit(true);
        } else {
            fs.stamp();
        }
        set(99 * S1);
        fs.write_data(src, 0, b"edit").unwrap();
        println!("e12 {go}: out {} src {}", p(m(&mut fs, out)), p(m(&mut fs, src)));
        assert!(m(&mut fs, src) > m(&mut fs, out));
    }
}

/// A `touch` whose time took the volume back with the clock is a change that landed: the last time stays back (SR10916).
#[test]
fn e12b_a_touch_that_takes_the_volume_back_stays() {
    let _g = turn();
    start(3 * 86_400 * S1, true);
    clock::set_fine_clock_hook(held);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    set(0);
    touch(&mut fs, f);
    HELD.store(true, SeqCst);
    fs.write_data(f, 0, b"x").unwrap();
    HELD.store(false, SeqCst);
    assert_eq!(p(m(&mut fs, f)), "T+0.000000001");
}

/// REPORT-3, R8: a change made while a clock nobody set stood in 2099 is given up. Its time is on no disk, so the next file does not
/// go on from it once the clock reads right again (SR10916). A step of less than a day goes on: a program can have read it.
#[test]
fn e12c_a_forward_change_given_up_takes_its_mark_with_it() {
    let _g = turn();
    for go in ["reload", "only asked"] {
        for (ahead, back) in [(70 * 365 * 86_400 * S1, true), (3600 * S1, false)] {
            start(0, false);
            let (mut fs, r) = vol();
            let f = fs.create_file(r, "f".into()).unwrap();
            set(ahead);
            if go == "reload" {
                fs.set_autocommit(false);
                fs.write_data(f, 0, b"never lands").unwrap();
                fs.reload().unwrap();
                fs.set_autocommit(true);
            } else {
                fs.stamp();
            }
            set(10 * S1);
            fs.write_data(f, 0, b"edit").unwrap();
            println!("e12c {go} {ahead}: {}", p(m(&mut fs, f)));
            assert_eq!(p(m(&mut fs, f)) == "T+10.000000000", back, "{go}");
            // One that landed stands: the volume holds that time.
            set(ahead);
            fs.write_data(f, 0, b"lands").unwrap();
            let landed = m(&mut fs, f);
            set(20 * S1);
            fs.write_data(f, 0, b"later").unwrap();
            assert!(m(&mut fs, f) > landed, "{go}");
        }
    }
}

/// REPORT-4, 4: `utimensat` asks for the time and hands it back in a change of its own. On a volume years ahead of a clock nobody
/// set, the gate of that change is not to take the time for one given up: the next edit got the same.
#[test]
fn e13_a_touch_on_a_volume_far_ahead_is_in_order() {
    let _g = turn();
    start(70 * 365 * 86_400 * S1, false);
    let (mut fs, r) = vol();
    let (src, out) = (fs.create_file(r, "src".into()).unwrap(), fs.create_file(r, "out".into()).unwrap());
    set(0);
    for _ in 0..20 {
        touch(&mut fs, out);
        fs.write_data(src, 0, b"edit").unwrap();
        assert!(m(&mut fs, src) > m(&mut fs, out), "out {} src {}", p(m(&mut fs, out)), p(m(&mut fs, src)));
    }
    assert!(!said().iter().any(|l| l.contains("given up")), "{:?}", said());
}

/// REPORT-5, 7: one flipped bit in the magic of the times trailer: the nanoseconds are read all the same, and `fsck` says it. More
/// than one bit: they are lost, and that is said too.
#[test]
fn e14_a_flipped_bit_does_not_lose_the_nanoseconds() {
    let _g = turn();
    start(1_800_000_000 * S1 + 123_456_789, true);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, b"x").unwrap();
    let (was, at) = (m(&mut fs, f), fs.inode_block(f).unwrap());
    let d = fs.into_device();
    for bit in 0..65 {
        let mut d = d.clone();
        let mut b = vec![0u8; 4096];
        d.read_block(at, &mut b).unwrap();
        let k = b.windows(8).position(|w| w == b"UNAFSNS1").unwrap();
        if bit < 64 { b[k + bit / 8] ^= 1 << (bit % 8) } else { b[k] ^= 3 }
        d.write_block(at, &b).unwrap();
        let mut fs = UnaFS::mount(d).unwrap();
        let rep = fs.fsck(false).unwrap();
        assert_eq!((rep.is_clean(), rep.in_doubt()), (false, false), "bit {bit}");
        assert_eq!(m(&mut fs, f) == was, bit < 64, "bit {bit}");
        fs.fsck(true).unwrap();
        assert!(fs.fsck(false).unwrap().is_clean());
        assert_eq!(m(&mut fs, f) == was, bit < 64, "bit {bit}: after the repair");
    }
}

/// REPORT-7: the other words of the times trailer. A flip in the length word (32) is put right; one that takes a value past the
/// second (6) loses that value only. Neither shuts the file nor holds a repair.
#[test]
fn e15_a_flip_in_the_times_trailer_shuts_nothing() {
    let _g = turn();
    start(1_800_000_000 * S1 + 123_456_789, true);
    let (mut fs, r) = vol();
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, b"precious").unwrap();
    let (was, at) = (fs.read_inode(f).unwrap(), fs.inode_block(f).unwrap());
    let was = [was.ctime_ns, was.mtime_ns, was.atime_ns];
    let d = fs.into_device();
    let mut wrong = Vec::new();
    for bit in (64..96).chain((96..192).filter(|b| b % 32 >= 30)) {
        let mut d = d.clone();
        let mut b = vec![0u8; BLK];
        d.read_block(at, &mut b).unwrap();
        let k = b.windows(8).position(|w| w == INODE_NS_MAGIC.to_le_bytes()).unwrap();
        b[k + bit / 8] ^= 1 << (bit % 8);
        d.write_block(at, &b).unwrap();
        let mut want = was;
        if bit >= 96 { want[bit / 32 - 3] = 0 }
        let mut fs = UnaFS::mount(d).unwrap();
        let ns = |fs: &mut Fs| fs.read_inode(f).map(|i| [i.ctime_ns, i.mtime_ns, i.atime_ns]).ok();
        let rep = fs.fsck(false).unwrap();
        let first = (rep.is_clean(), rep.in_doubt(), ns(&mut fs)) == (false, false, Some(want));
        let mended = fs.fsck(true).is_ok_and(|r| r.repaired) && fs.fsck(false).unwrap().is_clean() && ns(&mut fs) == Some(want);
        if !(first && mended && fs.read_data(f, 0, 8).is_ok_and(|v| v == b"precious")) { wrong.push(bit) }
    }
    assert!(wrong.is_empty(), "{} of 38: {wrong:?}", wrong.len());
}

/// REPORT-6, 2 and REPORT-7: a volume really written by this crate under a fine clock, with rows, rows stored apart, versions, a
/// file of 150 pieces, a moved folder and a snapshot: nothing torn, nothing stray, clean.
#[test]
fn e16_a_volume_written_with_fine_times_is_clean() {
    let _g = turn();
    start(1_800_000_000 * S1 + 123_456_789, true);
    let (mut fs, r) = vol();
    fs.set_versioning(true);
    let home = fs.mkdir(r, "home".into()).unwrap();
    let (a, b) = (fs.create_file(home, "a".into()).unwrap(), fs.create_file(home, "b".into()).unwrap());
    for k in 0..150u64 {
        fs.write_data(a, k * 2 * BLK as u64, &[k as u8; 100]).unwrap();
        fs.write_data(b, 0, &[k as u8; 5000]).unwrap();
    }
    fs.set_attribute(b, "note".into(), unafs::AttributeValue::String("n".repeat(9000))).unwrap();
    fs.set_attribute(home, "owner".into(), unafs::AttributeValue::String("user:una#1".into())).unwrap();
    fs.rename(r, "home", r, "moved").unwrap();
    fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    fs.write_data(b, 0, b"after").unwrap();
    let fine = [r, home, a, b].iter().filter(|i| fs.read_inode(**i).unwrap().mtime_ns != 0).count();
    assert_eq!((fine, fs.read_inode(a).unwrap().chunks.len()), (4, 150));
    let mut fs = UnaFS::mount(fs.into_device()).unwrap();
    let rep = fs.fsck(false).unwrap();
    assert!(rep.is_clean() && rep.stray_inodes.is_empty() && rep.stray_snapshots.is_empty(), "{rep:?}");
}

/// The other seat's F6: a program's own time for a file (`touch -d`) does not become the volume's, with no last time and no clock.
#[test]
fn e17_a_programs_time_is_not_the_volumes() {
    let _g = turn();
    start(100 * S1, true);
    clock::set_fine_clock_hook(held);
    let (mut fs, r) = vol();
    let a = fs.create_file(r, "a".into()).unwrap();
    let far = Stamp { secs: 4_070_908_800 - 86_400, ns: 5 }; // 2098
    let now = fs.stamp();
    fs.set_stamps(a, now, far, far).unwrap();
    let mut fs = no_mark(fs);
    HELD.store(true, SeqCst);
    fs.write_data(a, 0, b"x").unwrap();
    let n = fs.create_file(r, "new".into()).unwrap();
    HELD.store(false, SeqCst);
    println!("e17 a {} new {}", p(m(&mut fs, a)), p(m(&mut fs, n)));
    assert!(m(&mut fs, a) > now && m(&mut fs, a).secs < T + 200 && m(&mut fs, n) > m(&mut fs, a) && m(&mut fs, n).secs < T + 200);
}
