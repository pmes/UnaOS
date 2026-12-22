// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! CHARTER: Kernel — fs-core
//!
//! PATHREADCOST (LEDGER SR10302) — the mount table is built when the set of volumes changes, and shared otherwise.
//!
//! Every path syscall and every verb asks for the namespace. Each ask used to run `bootdisk::bind`, and on a build with
//! UnaFS that asks the MEDIUM again whether the root disk carries a UnaFS volume (`unafs::locate_on`: LBA 0, the GPT, the
//! superblock of each partition): 9-18 ms of card reads in front of every 32 KiB read by path.
//!
//! One built table is held here with the generation it was built under; an ask at the same generation gets a clone (one
//! reference count). The rule that keeps it honest is the order at both ends:
//! * whoever changes a fact the table is built from changes it FIRST and calls [`changed`] after;
//! * [`table`] reads the generation BEFORE it builds and holds the result only if it has not moved since.
//!
//! So a table built from a half-changed world is used once, by the ask that built it, as before, and never held. A probe
//! that could not get a certain answer (a busy or failed read, a bind that did not land) calls [`changed`] too: "no UnaFS
//! here" from a failed read must not become the root until the next hot-plug. Never held: a table with no root (the disks
//! are still arriving; such a build reads no medium) and any table while the keyed root is locked.
//!
//! USB arrivals and departures need no call: `block::usb_publish_gen` is half of the generation. A camera's volume (`uvc`)
//! is compared by the names its providers answer now.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::fs::vfs::MountTable;
use crate::sync::Mutex;

/// Moves on every change to a fact the table is built from (USB geometry aside, which has its own).
static GEN: AtomicU64 = AtomicU64::new(0);
/// Tables built / asks answered from the held one / sectors the root's UnaFS probe read, this boot.
static BUILDS: AtomicU64 = AtomicU64::new(0);
static HITS: AtomicU64 = AtomicU64::new(0);
static PROBED: AtomicU64 = AtomicU64::new(0);

type Gen = (u64, u64);

struct Held {
    at: Gen,
    hot: Vec<String>,
    mt: MountTable,
    root: &'static str,
}

/// Taken masked for a clone or a swap; never across a build, a read or a drop of a table.
static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// What an ask gets.
pub struct Table {
    pub mt: MountTable,
    /// The block source of the root disk, `None` when no root is bound.
    pub root: Option<&'static str>,
    /// This ask built it.
    pub built: bool,
}

/// A fact the table is built from has changed, or could not be read with certainty. Call it AFTER the change is visible.
pub fn changed() {
    GEN.fetch_add(1, Ordering::AcqRel);
}

/// `n` sectors read to decide what the table holds.
pub fn probed(n: u64) {
    PROBED.fetch_add(n, Ordering::Relaxed);
}

/// Lives inside a bound mount: its drop is a change, whoever drops it. The bind is declared where it is installed.
pub struct Edge(());

impl Edge {
    pub const fn new() -> Self {
        Edge(())
    }
}

impl Drop for Edge {
    fn drop(&mut self) {
        changed();
    }
}

fn generation() -> Gen {
    (GEN.load(Ordering::Acquire), crate::drivers::block::usb_publish_gen())
}

fn hot_names() -> Vec<String> {
    #[cfg(feature = "uvc")]
    {
        crate::fs::vfs::hotplug_names()
    }
    #[cfg(not(feature = "uvc"))]
    {
        Vec::new()
    }
}

/// The keyed root is locked: what a build finds now is not what the unlock will leave.
fn locked() -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        crate::fs::unafs::root_locked()
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        false
    }
}

/// The namespace as it is now: the held table while nothing has changed, else a new one.
pub fn table() -> Table {
    let at = generation();
    let hot = hot_names();
    let was_locked = locked();
    if !was_locked {
        let hit = crate::arch::without_interrupts(|| {
            HELD.lock().as_ref().filter(|h| h.at == at && h.hot == hot).map(|h| (h.mt.clone(), h.root))
        });
        if let Some((mt, root)) = hit {
            HITS.fetch_add(1, Ordering::Relaxed);
            return Table { mt, root: Some(root), built: false };
        }
    }
    BUILDS.fetch_add(1, Ordering::Relaxed);
    let mut mt = MountTable::new();
    crate::fs::bootdisk::bind(&mut mt);
    let root = match crate::fs::bootdisk::locate() {
        crate::fs::bootdisk::Verdict::Bound(f) => Some(f.source.name()),
        crate::fs::bootdisk::Verdict::None_(_) => None,
    };
    if let Some(root) = root {
        // Locked at EITHER end: the build may have answered for the locked root.
        if !was_locked && !locked() && hot_names() == hot && generation() == at {
            let new = Held { at, hot, mt: mt.clone(), root };
            let old = crate::arch::without_interrupts(|| HELD.lock().replace(new));
            drop(old);
        }
    }
    Table { mt, root, built: true }
}

/// `tests mountcache`: 64 reads by path, each asking for the table as a syscall does. RED when a table was built for any
/// reason but a change of generation, when a declared change does not build one, or when the held table and a built one
/// name different mounts. `before` is the same ask with the held table refused each time (the cost every call had).
#[cfg(feature = "witness")]
pub fn selftest() {
    const ASKS: u64 = 64;
    const FORCED: u64 = 8;
    const BLOCK: usize = 32 * 1024;
    let us = crate::hidstall::now_us;
    let survey = crate::fs::bootdisk::survey();
    let Some(root) = survey.root else {
        serial_println!(":: MOUNTCACHE: no root bound -> SKIP ::");
        return;
    };
    if locked() {
        serial_println!(":: MOUNTCACHE: the keyed root is locked -> SKIP ::");
        return;
    }
    // The kernel's own image: the one file every bound root has.
    let path = alloc::format!("/boot{}", root.path);

    let mut ask_us = 0;
    let (b0, p0) = (BUILDS.load(Ordering::Relaxed), PROBED.load(Ordering::Relaxed));
    for _ in 0..FORCED {
        changed();
        let t = us();
        let _ = table();
        ask_us += us().saturating_sub(t);
    }
    let forced = BUILDS.load(Ordering::Relaxed) - b0;
    let (before_us, before_sectors) = (ask_us / FORCED, (PROBED.load(Ordering::Relaxed) - p0) / FORCED);

    let _ = table();
    let fresh = {
        let mut mt = MountTable::new();
        crate::fs::bootdisk::bind(&mut mt);
        mt
    };
    let same = table().mt.prefixes() == fresh.prefixes();

    let (g1, b1, p1) = (generation(), BUILDS.load(Ordering::Relaxed), PROBED.load(Ordering::Relaxed));
    let (mut read, mut bytes, mut read_us) = (0u64, 0u64, 0u64);
    ask_us = 0;
    for i in 0..ASKS {
        let t = us();
        let mt = table().mt;
        let t1 = us();
        ask_us += t1.saturating_sub(t);
        let off = i * BLOCK as u64;
        if let Ok(b) = mt.stat(&path).and_then(|s| mt.read(&path, off.min(s.size.saturating_sub(1)), BLOCK)) {
            read += 1;
            bytes += b.len() as u64;
        }
        read_us += us().saturating_sub(t1);
    }
    let builds = BUILDS.load(Ordering::Relaxed) - b1;
    let g2 = generation();
    let moves = (g2.0 - g1.0) + (g2.1 - g1.1);
    let after_sectors = PROBED.load(Ordering::Relaxed) - p1;
    serial_println!(
        "[mountcache] table per ask: before={}us sectors={} after={}us sectors={} (read+stat {}us per 32 KiB block, {} bytes) boot: builds={} hits={}",
        before_us, before_sectors, ask_us / ASKS, after_sectors / ASKS, read_us / ASKS, bytes,
        BUILDS.load(Ordering::Relaxed), HITS.load(Ordering::Relaxed)
    );
    let pass = read == ASKS && builds <= moves && forced >= FORCED && same;
    serial_println!(
        ":: MOUNTCACHE: reads={}/{} builds={} changes={} forced={}/{} same={} -> {} ::",
        read, ASKS, builds, moves, forced, FORCED, same, if pass { "PASS" } else { "FAIL" }
    );
}
