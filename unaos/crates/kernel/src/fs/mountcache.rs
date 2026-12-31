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
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::drivers::block::{MAX_USB_DISKS, USB_DISKS};
use crate::fs::bootdisk::{Found, Home, Survey};
use crate::fs::fat::{self, BlockSource, FatError};
use crate::fs::vfs::MountTable;
use crate::sync::Mutex;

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

/// The one order that is right: the state first, then the declaration.
pub fn declare(store: impl FnOnce()) {
    store();
    changed();
}

/// A word the table depends on (the keyed root's lock, a root grant). It has no other store, so none goes undeclared.
pub struct Fact(AtomicU32);

impl Fact {
    pub const fn new(v: u32) -> Self {
        Fact(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
    pub fn is(&self) -> bool {
        self.get() != 0
    }
    pub fn set(&self, v: u32) {
        declare(|| self.0.store(v, Ordering::Release));
    }
}

pub(crate) fn generation() -> Gen {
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
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    drop_replaced();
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

/// Serials that name no volume: unset, the `fatfs` crate's default, and the constants our formatters wrote before each
/// format drew its own ("UNAS", the builder's "LC4C" card).
pub fn serial_counts(serial: u32) -> bool {
    !matches!(serial, 0 | 0x1234_5678 | 0x554E_4153 | 0x4C43_3443)
}

/// What is compared when a disk stands where the root's was. `commit` is a native root's commit generation: a copy of the
/// stick is older than the running system once that has written, and its mount must not carry on over the copy.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Medium {
    blocks: u64,
    clusters: u32,
    serial: u32,
    commit: Option<u64>,
}

fn same_medium(was: Medium, is: Medium, kernel: bool) -> bool {
    kernel && serial_counts(was.serial) && was == is
}

/// The last disk judged in the root's place.
#[derive(Clone, Copy)]
struct Swap {
    now: DiskId,
    /// The native root's commit generation when its disk left; `None` for a FAT root.
    commit: Option<u64>,
    since: u64,
    /// `None` = not settled: a disk that did not answer, or a no younger than [`SWAP_SETTLE_MS`].
    same: Option<bool>,
}

static SWAP: Mutex<Option<Swap>> = Mutex::new(None);
/// The disk the root was found on. This and [`SWAP`] are taken masked: a bind reads them inside its masked mount hold.
static ROOT: Mutex<Option<DiskId>> = Mutex::new(None);

fn swap() -> Option<Swap> {
    crate::arch::without_interrupts(|| *SWAP.lock())
}

fn set_swap(s: Swap) {
    crate::arch::without_interrupts(|| *SWAP.lock() = Some(s));
}

/// A read that fails looks like a no, so a no is read again for this long.
const SWAP_SETTLE_MS: u64 = 2000;

/// The disk now in place of the root's, read: does it match what the root was? `None` = it did not answer.
fn judge(f: &Found, was: DiskId, now: DiskId, commit: Option<u64>) -> Option<bool> {
    let fs = match fat::mount_source(f.source) {
        Ok(fs) => fs,
        Err(FatError::NotFat | FatError::Unsupported) => return Some(false),
        Err(_) => return None,
    };
    let kernel = crate::fs::bootdisk::carries_kernel(&fs, &f.path).ok()?;
    let (serial, clusters) = fs.volume_fingerprint();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    let on_disk = match commit {
        Some(_) => crate::fs::unafs::disk_generation(fat::handle_of(f.source)).ok()?,
        None => None,
    };
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let on_disk = None;
    let root = Medium { blocks: was.num_blocks, clusters: f.clusters, serial: f.vol_id, commit };
    let is = Medium { blocks: now.num_blocks, clusters, serial, commit: on_disk };
    now.here().then(|| same_medium(root, is, kernel))
}

/// The words for a root disk that is refused. The kernel's text console shows the printed line wherever there is one; a
/// desktop with a login service also raises them as an alert, once per verdict ([`refused_untold`]).
pub const REFUSED_TITLE: &str = "Wrong system disk";
pub const REFUSED_TEXT: [&str; 2] = ["UnaOS started from a different disk.", "Put that disk back, or restart."];
static REFUSED_UNTOLD: AtomicBool = AtomicBool::new(false);

/// A root was refused and no alert has said so. The desktop's notice pass asks, and answers with [`refused_told`].
pub fn refused_untold() -> bool {
    REFUSED_UNTOLD.load(Ordering::Acquire)
}

pub fn refused_told() {
    REFUSED_UNTOLD.store(false, Ordering::Release);
}

/// Is the disk the root was found on still there? Another disk in its place is the root only when it is the same medium,
/// enumerated again: size, cluster count, serial, this kernel in the same file and, for a native root, the commit the
/// running mount had reached. Else no root is bound on it and every path under it answers an error. The mount that was
/// live over the old disk is dropped here, at the first ask after the swap; until then its device refuses every write,
/// because the disk is not the one it was opened on. An empty place keeps the root's mounts, whose reads answer for
/// themselves.
pub fn root_here(f: &Found) -> bool {
    let Some(was) = f.disk else { return true };
    crate::arch::without_interrupts(|| *ROOT.lock() = Some(was));
    let Some(now) = usb_id(was.ix) else { return true };
    let seen = swap();
    if now == was && seen.is_none() {
        return true;
    }
    if let Some(Swap { now: n, same: Some(same), .. }) = seen {
        if n == now {
            return same;
        }
    }
    let ms = crate::arch::ms() as u64;
    let mut s = match seen {
        Some(s) if s.now == now => s,
        // An unsettled or refused disk had no mount of ours, so what the root was is what it was before.
        Some(s) if s.same != Some(true) => Swap { now, since: ms, same: None, ..s },
        _ => Swap { now, commit: None, since: ms, same: None },
    };
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let handle = fat::handle_of(f.source);
        let Some(live) = crate::fs::unafs::live_generation() else {
            changed(); // contended: asked again
            return false;
        };
        if let Some((_, commit)) = live.filter(|(h, _)| *h == handle) {
            if s.commit.is_none() {
                s.commit = Some(commit);
            }
            set_swap(s); // from here no bind takes this disk (`root_refused`)
            crate::fs::unafs::force_remount();
            if crate::fs::unafs::mount_bound_handle() == Some(handle) {
                changed(); // contended: the next ask drops it
                return false;
            }
        }
    }
    s.same = match judge(f, was, now, s.commit) {
        Some(false) if ms.saturating_sub(s.since) < SWAP_SETTLE_MS => None,
        v => v,
    };
    set_swap(s);
    match s.same {
        None => changed(), // not held: the next ask reads again
        Some(same) => {
            serial_println!("[vfs] root disk replaced source={} native={} same_medium={} ::", f.source.name(), s.commit.is_some(), same);
            if !same {
                serial_println!("{}: {} {}", REFUSED_TITLE, REFUSED_TEXT[0], REFUSED_TEXT[1]);
            }
            REFUSED_UNTOLD.store(!same, Ordering::Release);
        }
    }
    s.same == Some(true)
}

/// [`root_here`] said no: is that not the verdict yet (the disk is settling, or the live mount was held)?
pub fn root_unjudged(f: &Found) -> bool {
    let now = f.disk.and_then(|d| usb_id(d.ix));
    !swap().is_some_and(|s| Some(s.now) == now && s.same == Some(false))
}

/// Another disk stands where the root's was, and is not taken for it (or nobody has judged it yet).
fn root_replaced() -> bool {
    let own = match swap() {
        Some(Swap { now, same: Some(true), .. }) => Some(now),
        _ => crate::arch::without_interrupts(|| *ROOT.lock()),
    };
    own.is_some_and(replaced)
}

/// [`root_replaced`], and the UnaFS volume was on that disk: the bind probes no other card, whose volume would be written
/// under the root's paths. A volume that rides another card than the root's disk is bound as before.
pub fn native_root_refused() -> bool {
    root_replaced() && swap().is_some_and(|s| s.commit.is_some())
}

/// Another disk stands in this one's registry entry. An empty entry is no replacement.
fn replaced(d: DiskId) -> bool {
    usb_id(d.ix).is_some_and(|now| now != d)
}

/// The USB disk behind a block handle now; `None` when it is no USB disk.
pub fn disk_of(handle: crate::drivers::block::BlockHandle) -> Option<DiskId> {
    use crate::drivers::block::BlockHandle;
    let source = match handle {
        BlockHandle::Global => BlockSource::Default,
        BlockHandle::Usb => BlockSource::Usb,
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    usb_id(fat::source_unit(source)? as usize)
}

/// `unafs::mount_on` binds no volume on a disk that stands in the root's place and is not taken for it. (USB only.)
pub fn root_refused(handle: crate::drivers::block::BlockHandle) -> bool {
    let root = crate::arch::without_interrupts(|| *ROOT.lock());
    root_replaced() && root.is_some_and(|r| disk_of(handle).is_some_and(|d| d.ix == r.ix))
}

/// A live UnaFS mount whose disk was replaced is dropped, so the next use reads the disk that is there. The root's own is
/// left to [`root_here`], which needs the commit it had reached.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn drop_replaced() {
    let Some(live) = crate::fs::unafs::live_disk() else {
        changed(); // contended: asked again
        return;
    };
    let Some((handle, _)) = live.filter(|(_, d)| d.is_some_and(replaced)) else { return };
    if let crate::fs::bootdisk::Verdict::Bound(f) = crate::fs::bootdisk::locate() {
        if fat::handle_of(f.source) == handle {
            return;
        }
    }
    crate::fs::unafs::force_remount();
    changed();
}

/// Does the live UnaFS mount ride another disk than `src` (an SSD's volume under a boot stick)?
pub fn native_elsewhere(src: BlockSource) -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    return crate::fs::unafs::mount_bound_handle().is_some_and(|h| h != fat::handle_of(src));
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        let _ = src;
        false
    }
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

/// Every mount as the volume it names: prefix, volume, root inside it, FAT source, and the identity read from the medium.
#[cfg(feature = "witness")]
fn describe(mt: &MountTable) -> Vec<String> {
    mt.prefixes()
        .iter()
        .map(|p| match mt.resolve(p) {
            Ok((b, _)) => alloc::format!(
                "{}={}:{}:{}:{:?}",
                p,
                b.volume_name(),
                b.mount_root(),
                b.fat_source().map_or("-", |s| s.name()),
                b.volume_id()
            ),
            Err(e) => alloc::format!("{}={:?}", p, e),
        })
        .collect()
}

/// Did `f` move the generation?
#[cfg(feature = "witness")]
fn moves(f: impl FnOnce()) -> bool {
    let g = generation();
    f();
    generation() != g
}

/// A volume recorded from another disk at the same index, slot and size is dropped and the right one kept. The root's own
/// disk, read again, is the same medium unless its serial names nothing, and any one difference (size, clusters, serial,
/// commit, no kernel) makes it another. `None` when the root is not on USB.
#[cfg(feature = "witness")]
fn swap_leg(root: &Found) -> Option<bool> {
    let disk = UsbNow::read().of(root.source)?;
    let other = DiskId { attach: disk.attach.wrapping_add(1 << 32), ..disk };
    let home = |disk| Home {
        source: root.source,
        point: String::new(),
        name: String::new(),
        label_raw: [0; 11],
        altered: false,
        unafs: false,
        vol_id: root.vol_id,
        disk: Some(disk),
    };
    let (keep, gone) = split_here(alloc::vec![home(disk), home(other)]);
    let m = Medium { blocks: 9, clusters: 8, serial: 7, commit: Some(6) };
    let differs = [Medium { blocks: 1, ..m }, Medium { clusters: 1, ..m }, Medium { serial: 1, ..m }, Medium { commit: Some(5), ..m }, Medium { commit: None, ..m }];
    let rule = same_medium(m, m, true)
        && !same_medium(m, m, false)
        && !differs.iter().any(|d| same_medium(m, *d, true))
        && ![0, 0x1234_5678, 0x554E_4153].iter().any(|s| same_medium(Medium { serial: *s, ..m }, Medium { serial: *s, ..m }, true));
    // `other` as what the root was found on, the same medium under a new number: read, and judged by its serial's worth.
    let read = judge(root, other, disk, None) == Some(serial_counts(root.vol_id));
    let wrong = judge(&Found { clusters: root.clusters ^ 1, ..root.clone() }, other, disk, None) == Some(false);
    Some(keep.len() == 1 && keep[0].disk == Some(disk) && gone.len() == 1 && rule && read && wrong)
}

/// Two disks of one slot and size, one after the other, through the registry's own publish and retract: each moves the
/// generation and the second is not the first. `None` when entry 0 is empty (a publish there would claim the global slot).
#[cfg(feature = "witness")]
fn usb_leg() -> Option<bool> {
    use crate::drivers::block::{publish_usb_geometry_lun, unpublish_usb_geometry, usb_publish_gen, BlockDeviceInfo};
    const SLOT: u8 = 0xFD;
    usb_id(0)?;
    let dev = BlockDeviceInfo { slot_id: SLOT, block_size: 512, num_blocks: 64, vendor: *b"UNAOS-FX", product: *b"MOUNTCACHE SWAP " };
    let mut ids = [None; 2];
    let mut ok = true;
    for id in ids.iter_mut() {
        let mut ix = MAX_USB_DISKS;
        ok &= moves(|| ix = publish_usb_geometry_lun(dev, 0));
        *id = usb_id(ix);
        ok &= id.is_some_and(|d| d.here());
        ok &= moves(|| {
            unpublish_usb_geometry(SLOT, usb_publish_gen());
        });
        ok &= id.is_some_and(|d| !d.here());
    }
    Some(ok && ids[0] != ids[1])
}

/// The live UnaFS mount dropped, then bound again: each is declared. `None` on a FAT root.
#[cfg(feature = "witness")]
fn remount_leg(mt: &MountTable) -> Option<bool> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if mt.volume_name("/").is_ok_and(|n| n == "native") {
        let dropped = moves(crate::fs::unafs::force_remount);
        let bound = moves(|| {
            let _ = crate::fs::unafs::bind_now();
        });
        return Some(dropped && bound);
    }
    let _ = mt;
    None
}

/// A staged commit is refused by another disk than its mount's (`unafs::splitwrite::foreign_leg`). `None` on a FAT root.
#[cfg(feature = "witness")]
fn stage_leg(mt: &MountTable) -> Option<bool> {
    #[cfg(all(target_arch = "x86_64", feature = "wc", feature = "unafs"))]
    if mt.volume_name("/").is_ok_and(|n| n == "native") {
        // On a task of its own: the boot's caller has no task identity, and a commit is split only for a task.
        static WORD: AtomicU32 = AtomicU32::new(0);
        fn run(_: usize) {
            let word = match crate::fs::unafs::splitwrite::foreign_leg() {
                Ok(true) => 1,
                Ok(false) => 2,
                Err(why) => {
                    serial_println!("[mountcache] stage skipped: {}", why);
                    3
                }
            };
            WORD.store(word, Ordering::Release);
        }
        WORD.store(0, Ordering::Release);
        let cpu = crate::arch::smp::worker_cpu(0)?;
        crate::arch::sched::spawn("stage-fx", run, 0, cpu, crate::arch::sched::PRIO_NORMAL);
        let start = crate::arch::ms();
        while WORD.load(Ordering::Acquire) == 0 && crate::arch::ms().saturating_sub(start) < 10_000 {
            crate::arch::sched::yield_now();
            core::hint::spin_loop();
        }
        return match WORD.load(Ordering::Acquire) {
            1 => Some(true),
            3 => None,
            _ => Some(false),
        };
    }
    let _ = mt;
    None
}

/// `tests mountcache`: 64 reads by path, each asking for the table as a syscall does, counted by what THIS task's asks
/// were given. RED when no ask is answered from a held table, when an ask builds without a change of generation, when a
/// change does not build, when the held table names other volumes than a new one, or when a leg fails:
/// * `mid` — a change in the middle of a build: that table is not held;
/// * `fact` — a [`Fact`] is stored first and declared after (the unlock of a keyed root, the root grants);
/// * `clone` — an edit to a caller's table is not seen by the next caller;
/// * `list` — a write to a [`Tracked`] list is a change, a read is not;
/// * `usb`, `swap`, `remount`, `stage` — see [`usb_leg`], [`swap_leg`], [`remount_leg`], [`stage_leg`].
/// `before` is the same ask with the held table refused each time: the cost every call had.
#[cfg(feature = "witness")]
pub fn selftest() {
    const ASKS: u64 = 64;
    const FORCED: u64 = 8;
    const BLOCK: usize = 32 * 1024;
    let us = crate::hidstall::now_us;
    // The fixture before this one keeps the stick busy; a walk that met that is made again after half a second.
    let start = crate::arch::ms();
    let survey = loop {
        let s = crate::fs::bootdisk::survey();
        if s.root.is_some() || !s.unread || crate::arch::ms().saturating_sub(start) > 5000 {
            break s;
        }
        crate::arch::sched::yield_now();
    };
    let Some(root) = &survey.root else {
        serial_println!(":: MOUNTCACHE: no root bound -> SKIP ::");
        return;
    };
    if locked() {
        serial_println!(":: MOUNTCACHE: the keyed root is locked -> SKIP ::");
        return;
    }
    // The kernel's own image: the one file every bound root has.
    let path = alloc::format!("/boot{}", root.path);

    let (mut ask_us, mut forced) = (0, 0);
    let p0 = PROBED.load(Ordering::Relaxed);
    for _ in 0..FORCED {
        changed();
        let t = us();
        forced += table().built as u64;
        ask_us += us().saturating_sub(t);
    }
    let (before_us, before_sectors) = (ask_us / FORCED, (PROBED.load(Ordering::Relaxed) - p0) / FORCED);

    // Another task's change may fall between the two asks; eight in a row are a table that is never held.
    let held = (0..8).any(|_| {
        let _ = table();
        !table().built
    });
    let fresh = {
        let mut mt = MountTable::new();
        crate::fs::bootdisk::bind(&mut mt);
        mt
    };
    let mt = table().mt;
    let (was, now) = (describe(&mt), describe(&fresh));
    let same = was == now;
    if !same {
        serial_println!("[mountcache] held={:?} new={:?}", was, now);
    }

    let (g1, p1) = (generation(), PROBED.load(Ordering::Relaxed));
    let (mut read, mut bytes, mut read_us, mut builds) = (0u64, 0u64, 0u64, 0u64);
    ask_us = 0;
    for i in 0..ASKS {
        let t = us();
        let a = table();
        let t1 = us();
        ask_us += t1.saturating_sub(t);
        builds += a.built as u64;
        let off = i * BLOCK as u64;
        if let Ok(b) = a.mt.stat(&path).and_then(|s| a.mt.read(&path, off.min(s.size.saturating_sub(1)), BLOCK)) {
            read += 1;
            bytes += b.len() as u64;
        }
        read_us += us().saturating_sub(t1);
    }
    let g2 = generation();
    let changes = (g2.0 - g1.0) + (g2.1 - g1.1) + (g2.2 != g1.2) as u64;
    let after_sectors = PROBED.load(Ordering::Relaxed) - p1;
    serial_println!(
        "[mountcache] table per ask: before={}us sectors={} after={}us sectors={} (read+stat {}us per 32 KiB block, {} bytes) boot: builds={} hits={}",
        before_us, before_sectors, ask_us / ASKS, after_sectors / ASKS, read_us / ASKS, bytes,
        BUILDS.load(Ordering::Relaxed), HITS.load(Ordering::Relaxed)
    );

    // The generation that build started from: without the re-check at its end the table would be held under it.
    let mid = (0..3).any(|_| {
        let mut start = GEN.load(Ordering::Acquire);
        changed();
        start += 1;
        let _ = table_with(changed);
        crate::arch::without_interrupts(|| HELD.lock().as_ref().map_or(true, |h| h.at.0 != start))
    });
    let fact = (0..3).any(|_| {
        let f = Fact::new(0);
        let (before, mut inside) = (generation(), generation());
        declare(|| inside = generation());
        inside == before && generation() != before && moves(|| f.set(1)) && f.is()
    });
    // A volume that comes or goes between the two asks changes the table itself; eight in a row are the clone's doing.
    let clone = (0..8).any(|_| {
        let mut mine = table().mt;
        let was = describe(&mine);
        mine.unmount("/boot") && !mine.prefixes().contains(&"/boot") && describe(&table().mt) == was
    });
    let list = {
        let l = crate::sync::Tracked::new(0u32, changed);
        moves(|| *l.lock() += 1) && (0..3).any(|_| !moves(|| assert!(*l.lock() == 1)))
    };
    let legs = [("mid", Some(mid)), ("fact", Some(fact)), ("clone", Some(clone)), ("list", Some(list)), ("usb", usb_leg()), ("swap", swap_leg(root)), ("remount", remount_leg(&mt)), ("stage", stage_leg(&mt))];
    let mut said = String::new();
    for (n, v) in legs {
        said.push_str(&alloc::format!(" {}={}", n, match v { Some(true) => "ok", Some(false) => "BAD", None => "skip" }));
    }
    let pass = read == ASKS && held && builds <= changes && builds < ASKS && forced > 0 && same && !legs.iter().any(|(_, v)| *v == Some(false));
    serial_println!(
        ":: MOUNTCACHE: reads={}/{} held={} builds={} changes={} forced={}/{} same={}{} root={} -> {} ::",
        read, ASKS, held, builds, changes, forced, FORCED, same, said, mt.volume_name("/").unwrap_or_default(), if pass { "PASS" } else { "FAIL" }
    );
}
