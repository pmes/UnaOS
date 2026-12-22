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
//! One built table is held here with the generation it was built under; an ask at the same generation gets a clone (its
//! rows; the backends are shared). The rule that keeps it honest is the order at both ends:
//! * whoever changes a fact the table is built from changes it FIRST and calls [`changed`] after;
//! * [`table`] reads the generation BEFORE it builds and holds the result only if it has not moved since.
//!
//! So a table built from a half-changed world is used once, by the ask that built it, as before, and never held. A probe
//! that could not get a certain answer (a busy or failed read, a bind that did not land) calls [`changed`] too: "no UnaFS
//! here" from a failed read must not become the root until the next hot-plug. Never held: a table with no root (the disks
//! are still arriving; such a build reads no medium) and any table while the keyed root is locked.
//!
//! The block registries need no call: the devices behind the sources are read on every ask and are part of the
//! generation, with `block::usb_publish_gen`. The removable mounts need none either: their list is a [`Tracked`]. A
//! camera's volume (`uvc`) is compared by the names its providers answer now.
//!
//! WHICH DISK. A source names a place (`usb1`), a [`DiskId`] the very disk that was there: every publish into the USB
//! registry takes a new number, so another stick of the same size on the same recycled slot is another disk. A volume is
//! mounted with the identity its label was read from and is dropped when the disk there now is another.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::drivers::block::{MAX_USB_DISKS, USB_DISKS};
use crate::fs::bootdisk::{Found, Home, Survey};
use crate::fs::fat::{self, BlockSource, FatError};
use crate::fs::vfs::MountTable;
use crate::sync::{Mutex, MutexGuard};

/// Moves on every change to a fact the table is built from (USB geometry aside, which has its own).
static GEN: AtomicU64 = AtomicU64::new(0);
/// Tables built / asks answered from the held one / sectors the root's UnaFS probe read, this boot.
static BUILDS: AtomicU64 = AtomicU64::new(0);
static HITS: AtomicU64 = AtomicU64::new(0);
static PROBED: AtomicU64 = AtomicU64::new(0);

/// ([`GEN`], the USB publish generation, the devices behind the sources).
type Gen = (u64, u64, u64);

struct Held {
    at: Gen,
    hot: Vec<String>,
    mt: Arc<MountTable>,
    root: &'static str,
}

/// Taken masked for a reference or a swap; never across a build, a read or a drop of a table.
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

/// A list the table is built from, behind a lock that declares a change when a holder that wrote to it lets go.
pub struct Tracked<T>(Mutex<T>);

pub struct TrackedGuard<'a, T> {
    g: Option<MutexGuard<'a, T>>,
    wrote: bool,
}

impl<T> Tracked<T> {
    pub const fn new(v: T) -> Self {
        Tracked(Mutex::new(v))
    }

    #[track_caller]
    pub fn lock(&self) -> TrackedGuard<'_, T> {
        TrackedGuard { g: Some(self.0.lock()), wrote: false }
    }
}

impl<T> core::ops::Deref for TrackedGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.g.as_deref().expect("held until drop")
    }
}

impl<T> core::ops::DerefMut for TrackedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.wrote = true;
        self.g.as_deref_mut().expect("held until drop")
    }
}

impl<T> Drop for TrackedGuard<'_, T> {
    fn drop(&mut self) {
        drop(self.g.take());
        if self.wrote {
            changed();
        }
    }
}

fn generation() -> Gen {
    // FNV-1a over (which source, its slot, its size): a registration, a replacement and a retraction all move it.
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for (i, src) in fat::live_sources().into_iter().enumerate() {
        if let Some(d) = fat::source_device(src) {
            for v in [i as u64 + 1, d.slot_id as u64, d.num_blocks] {
                h = (h ^ v).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    (GEN.load(Ordering::Acquire), crate::drivers::block::usb_publish_gen(), h)
}

/// The volumes the hot-plug providers answer now: with `uvc` a new table is born with them.
fn hot_names() -> Vec<String> {
    #[cfg(feature = "uvc")]
    {
        MountTable::new().prefixes().iter().map(|p| String::from(*p)).collect()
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
    table_with(|| ())
}

/// [`table`], with `mid` run between a build and the decision to hold it (the fixture's change in the middle of one).
fn table_with(mid: impl FnOnce()) -> Table {
    let at = generation();
    let hot = hot_names();
    let was_locked = locked();
    if !was_locked {
        let hit = crate::arch::without_interrupts(|| {
            HELD.lock().as_ref().filter(|h| h.at == at && h.hot == hot).map(|h| (h.mt.clone(), h.root))
        });
        if let Some((mt, root)) = hit {
            HITS.fetch_add(1, Ordering::Relaxed);
            return Table { mt: (*mt).clone(), root: Some(root), built: false };
        }
    }
    BUILDS.fetch_add(1, Ordering::Relaxed);
    let mut mt = MountTable::new();
    crate::fs::bootdisk::bind(&mut mt);
    let root = match crate::fs::bootdisk::locate() {
        crate::fs::bootdisk::Verdict::Bound(f) if mt.volume_name("/").is_ok() => Some(f.source.name()),
        _ => None,
    };
    mid();
    if let Some(root) = root {
        // Locked at EITHER end: the build may have answered for the locked root.
        if !was_locked && !locked() && hot_names() == hot && generation() == at {
            let new = Held { at, hot, mt: Arc::new(mt.clone()), root };
            let old = crate::arch::without_interrupts(|| {
                let mut held = HELD.lock();
                // A slower builder never puts an older table over a newer one.
                if held.as_ref().is_some_and(|h| h.at.0 > at.0) { Some(new) } else { held.replace(new) }
            });
            drop(old);
        }
    }
    Table { mt, root, built: true }
}

/// The number of the disk in each USB registry entry, taken from [`ATTACHES`] when it was published.
static ATTACH: [AtomicU64; MAX_USB_DISKS] = [const { AtomicU64::new(0) }; MAX_USB_DISKS];
static ATTACHES: AtomicU64 = AtomicU64::new(0);

/// One USB disk, from its publish to its departure.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DiskId {
    pub ix: usize,
    pub slot_id: u8,
    pub num_blocks: u64,
    pub attach: u64,
}

impl DiskId {
    /// This disk is still the one in its registry entry.
    pub fn here(&self) -> bool {
        usb_id(self.ix) == Some(*self)
    }
}

/// `block::registry_place`, under the registry's lock, before it writes entry `ix`.
pub fn attached(ix: usize) {
    ATTACH[ix].store(ATTACHES.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
}

/// The disk in USB registry entry `ix` now.
pub fn usb_id(ix: usize) -> Option<DiskId> {
    let reg = USB_DISKS.lock();
    let d = reg.get(ix).copied().flatten()?.info;
    Some(DiskId { ix, slot_id: d.slot_id, num_blocks: d.num_blocks, attach: ATTACH[ix].load(Ordering::Relaxed) })
}

/// The USB registry's disks at one moment: read before the sectors they are asked about.
pub struct UsbNow([Option<DiskId>; MAX_USB_DISKS]);

impl UsbNow {
    pub fn read() -> Self {
        UsbNow(core::array::from_fn(usb_id))
    }

    /// The USB disk `src` reads through; `None` when it is not a USB source.
    pub fn of(&self, src: BlockSource) -> Option<DiskId> {
        self.0.get(fat::source_unit(src)? as usize).copied().flatten()
    }
}

/// Is the disk the root was found on still there? Another disk in its place is the root only when it carries the root's
/// own volume serial (the same card, enumerated again); else no root is bound and every path under it answers an error.
/// An empty place keeps the root's mounts, whose reads answer for themselves.
pub fn root_here(f: &Found) -> bool {
    let Some(was) = f.disk else { return true };
    let Some(now) = usb_id(was.ix) else { return true };
    now == was || matches!(fat::mount_source(f.source), Ok(fs) if fs.volume_fingerprint().0 == f.vol_id)
}

/// The non-root volumes as they were last matched to the disks, with the USB generation of that match.
static OTHERS: Mutex<Option<(u64, Vec<Home>)>> = Mutex::new(None);
/// Names whose disk left, with its volume serial: the same volume takes its name back, another never gets it.
static LEFT: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());
/// Matches of the current generation that could not read a disk.
static UNREAD: AtomicU64 = AtomicU64::new(0);

/// Split `homes` into those whose disk is still there and those whose disk left or was replaced.
fn split_here(homes: Vec<Home>) -> (Vec<Home>, Vec<Home>) {
    homes.into_iter().partition(|h| h.disk.map_or(true, |d| d.here()))
}

/// The survey's non-root volumes, matched to the disks there now. The survey is made once, so a stick pulled after it
/// kept its name, and the next stick at that index was served under it. Here a volume whose disk is not the one its label
/// was read from is dropped, and a USB disk no volume accounts for is read and named. x86's USB volumes belong to
/// `fs::removable`, which reconciles them itself.
pub fn others(s: &Survey) -> Vec<Home> {
    if cfg!(target_arch = "x86_64") {
        return s.others.clone();
    }
    if s.root.is_none() {
        return split_here(s.others.clone()).0; // a survey without a root is made again when a disk comes or goes
    }
    let usb_gen = crate::drivers::block::usb_publish_gen();
    let base = match OTHERS.lock().as_ref() {
        Some((g, v)) if *g == usb_gen => return v.clone(),
        Some((_, v)) => v.clone(),
        None => s.others.clone(),
    };
    let (mut keep, gone) = split_here(base);
    let mut left = LEFT.lock().clone();
    for h in &gone {
        serial_println!("[vfs] volume gone /volumes/{} source={} (its disk left or was replaced) ::", h.name, h.source.name());
        left.push((h.name.clone(), h.vol_id));
    }
    let root_dev = s.root.as_ref().and_then(|f| fat::source_device(f.source));
    let now = UsbNow::read();
    let mut sure = true;
    let mut news = !gone.is_empty();
    for src in fat::live_sources() {
        // `Default` over a USB disk is the same registry entry as `Usb`.
        let (false, Some(disk), Some(dev)) = (matches!(src, BlockSource::Default), now.of(src), fat::source_device(src)) else { continue };
        if root_dev.is_some_and(|r| fat::same_device(&r, &dev)) || keep.iter().any(|h| h.disk.is_some_and(|d| d.ix == disk.ix)) {
            continue;
        }
        match fat::mount_source(src) {
            Ok(fs) if disk.here() => {
                let (vol_id, label_raw) = (fs.volume_fingerprint().0, fs.label_raw());
                let (label, altered) = crate::fs::bootdisk::sanitize_label(&label_raw);
                let mut used: Vec<String> = ["UnaOS", "boot", "data"].map(String::from).into();
                used.extend(keep.iter().map(|h| h.name.clone()));
                let back = left.iter().position(|(n, v)| *v == vol_id && !used.contains(n));
                let name = match back {
                    Some(i) => left.remove(i).0,
                    None => {
                        used.extend(left.iter().map(|(n, _)| n.clone()));
                        crate::fs::bootdisk::next_volume_point(&mut used, &label).0
                    }
                };
                serial_println!("[vfs] volume mounted late /volumes/{} source={} ::", name, src.name());
                let point = alloc::format!("{}/{}", crate::fs::bootdisk::VOLUMES, name);
                keep.push(Home { source: src, point, name, label_raw, altered, unafs: false, vol_id, disk: Some(disk) });
                news = true;
            }
            Err(FatError::NotFat | FatError::Unsupported) => {}
            _ => sure = false,
        }
    }
    let over = left.len().saturating_sub(16);
    left.drain(..over);
    *LEFT.lock() = left;
    // A disk that did not answer is asked again by the next build, three times for one generation.
    let again = !sure && UNREAD.fetch_add(1, Ordering::Relaxed) < 3;
    if !again {
        UNREAD.store(0, Ordering::Relaxed);
    }
    *OTHERS.lock() = Some((if again { u64::MAX } else { usb_gen }, keep.clone()));
    if again {
        changed();
    }
    if news {
        crate::fs::NS_GEN.fetch_add(1, Ordering::Release); // the listings re-read
    }
    keep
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
