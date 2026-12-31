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

//! The kernel's own clock hook, its source file included, under a clock this test holds (the reader's a08 held a copy of the hook, and
//! stayed green when the kernel's went wrong). One test: a hook is for the whole process.

/// What the hook asks of the kernel: the anchor's lock, held or not.
mod clock {
    use std::sync::Mutex;
    #[allow(dead_code)]
    #[derive(Clone, Copy)]
    pub enum ClockSource {
        Rtc,
        Manual,
        Sntp { stratum: u8 },
    }
    pub static ANCHOR: Mutex<Option<(u64, u32, ClockSource)>> = Mutex::new(None);
    pub fn unix_fine_within(tries: u32) -> Option<Option<(u64, u32, ClockSource)>> {
        (0..tries).find_map(|_| ANCHOR.try_lock().ok()).map(|g| *g)
    }
}
#[allow(unexpected_cfgs)]
#[path = "../../../../crates/kernel/src/fs/unafshook.rs"]
mod unafshook;

use clock::{ANCHOR, ClockSource as Src};
use unafs::UnaFS;
use unafs::clock::Stamp;
use unafs::storage::MemDevice;

const T: u64 = 1_790_000_000;
fn m(fs: &mut UnaFS<MemDevice>, id: u64) -> Stamp {
    let s = fs.stat(id).unwrap();
    Stamp { secs: s.mtime, ns: s.mtime_ns }
}

#[test]
fn a08_a_held_clock_brings_no_corrected_date_back() {
    unafs::clock::set_fine_clock_hook(unafshook::kernel_now);
    let set = |t: u64, s: Src| *ANCHOR.lock().unwrap() = Some((t, 0, s));
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let r = fs.superblock().root_inode;
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    assert!(m(&mut fs, src).secs > 0 && m(&mut fs, src) < m(&mut fs, out), "no clock: a day, and in order");
    set(T + 3 * 365 * 86_400, Src::Manual); // three years ahead
    fs.write_data(src, 0, b"1").unwrap();
    set(T, Src::Sntp { stratum: 2 }); // corrected
    fs.write_data(src, 0, b"2").unwrap();
    assert_eq!(m(&mut fs, src).secs, T);
    let held = ANCHOR.lock().unwrap(); // another core has the lock
    fs.write_data(out, 0, b"built").unwrap();
    drop(held);
    assert_eq!(m(&mut fs, out), Stamp { secs: T, ns: 1 });
    set(T + 5, Src::Rtc); // a battery's clock is read, and never takes a volume back
    fs.write_data(src, 0, b"edit").unwrap();
    assert!(m(&mut fs, out) < m(&mut fs, src));
    set(T - 3 * 86_400, Src::Rtc);
    fs.write_data(src, 0, b"edit").unwrap();
    assert_eq!(m(&mut fs, src).secs, T + 5);
}
