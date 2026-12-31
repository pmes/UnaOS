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

//! The reader's a08 held a copy of the kernel's clock hook, and stayed green when the kernel's went wrong. Now the hook is
//! `clock::of_look` over one look at the kernel's clock: this test runs `of_look` under a clock it holds, and reads in the kernel's
//! source that the hook is that and nothing else (the size gate forbids a test to include a kernel file).

use std::sync::Mutex;
use unafs::UnaFS;
use unafs::clock::Stamp;
use unafs::storage::MemDevice;

const T: u64 = 1_790_000_000;
type Src = bool;
const SET: Src = true;
const BATTERY: Src = false;
static ANCHOR: Mutex<Option<(u64, u32, Src)>> = Mutex::new(None);
fn hook() -> unafs::clock::Now {
    unafs::clock::of_look((0..200).find_map(|_| ANCHOR.try_lock().ok()).map(|g| *g))
}

#[test]
fn the_kernels_hook_is_of_look_over_one_look() {
    let at = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/kernel/src/fs/unafstime.rs");
    let text = std::fs::read_to_string(at).unwrap();
    let body = text.split("fn kernel_now()").nth(1).unwrap().split("\n}\n").next().unwrap();
    let flat: String = body.split_whitespace().collect();
    let want = "letset=|s|matches!(s,ClockSource::Manual|ClockSource::Sntp{..});\
        ::unafs::clock::of_look(crate::clock::unix_fine_within(LOOKS).map(|r|r.map(|(secs,ns,source)|(secs,ns,set(source)))))";
    assert!(flat.ends_with(want), "the kernel's hook is no longer this: {body}");
    assert_eq!((flat.matches("return").count(), flat.matches("static").count()), (1, 0), "but for the test switch: {body}");
    assert!(text.contains("set_fine_clock_hook(kernel_now)"));
}
fn m(fs: &mut UnaFS<MemDevice>, id: u64) -> Stamp {
    let s = fs.stat(id).unwrap();
    Stamp { secs: s.mtime, ns: s.mtime_ns }
}

#[test]
fn a08_a_held_clock_brings_no_corrected_date_back() {
    unafs::clock::set_fine_clock_hook(hook);
    let set = |t: u64, s: Src| *ANCHOR.lock().unwrap() = Some((t, 0, s));
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let r = fs.superblock().root_inode;
    let src = fs.create_file(r, "src".into()).unwrap();
    let out = fs.create_file(r, "out".into()).unwrap();
    assert!(m(&mut fs, src).secs > 0 && m(&mut fs, src) < m(&mut fs, out), "no clock: a day, and in order");
    set(T + 3 * 365 * 86_400, SET); // three years ahead
    fs.write_data(src, 0, b"1").unwrap();
    set(T, SET); // corrected
    fs.write_data(src, 0, b"2").unwrap();
    assert_eq!(m(&mut fs, src).secs, T);
    let held = ANCHOR.lock().unwrap(); // another core has the lock
    fs.write_data(out, 0, b"built").unwrap();
    drop(held);
    assert_eq!(m(&mut fs, out), Stamp { secs: T, ns: 1 });
    set(T + 5, BATTERY); // a battery's clock is read, and never takes a volume back
    fs.write_data(src, 0, b"edit").unwrap();
    assert!(m(&mut fs, out) < m(&mut fs, src));
    set(T - 3 * 86_400, BATTERY);
    fs.write_data(src, 0, b"edit").unwrap();
    assert_eq!(m(&mut fs, src).secs, T + 5);
}
