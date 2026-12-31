// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! PATHAUTH3 R2.5 / R2.6 (LEDGER SR10269) — the open-object table. A Linux descriptor (and, later in this series, a
//! mapping, the loader and the process image) holds a PIN on the object it opened, not a path: the object was
//! authorized once, at open, for the program's captured principal, and every later read, stat, write and truncate
//! reaches THAT object by its identity — a rename, or a new file under the old name, never changes what it reaches.
//!
//! Identity (R2.6): `MountKey { vol, inst }` + `ObjKey`. Native: the volume id and instance 0, the inode id. Any other
//! volume, until its own key lands (FAT, commit 12): the path, authorized at open.
//!
//! The table `OPEN` counts the distinct pins on each native object (`Entry.count`). A pin is inserted while the
//! UnaFS MOUNT hold is held (lock order MOUNT -> OPEN) and dropped without I/O. OPEN is never held across disk I/O.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::fs::vfs::{FatPinOp, FatPut, VfsError};

/// Which mount instance an object lives on.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct MountKey {
    pub vol: u64,
    pub inst: u32,
}

/// The object's identity on its mount.
#[derive(Clone, PartialEq, Eq)]
pub enum ObjKey {
    /// A native UnaFS inode id.
    Native(u64),
    /// A FAT directory entry (commit 12): its table serial, its block source, its slot, and what the entry was at
    /// pin time (`pathauth_core::fat_obj_live` compares the slot's raw bytes with it on every use).
    Fat { serial: u64, source: crate::fs::fat::BlockSource, lba: u64, off: usize, rec: pathauth_core::FatPinRec },
    /// A volume with no object key of its own yet: the path the object was authorized at.
    Path(String),
}

/// The life of an open native object.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Live,
    /// An unlink of it is between its decision and its landing (commit 11).
    Unlinking,
    /// Unlinked while open: kept under `/var/orphans` until its last pin goes (commit 11).
    Orphan,
    /// Removed while pinned (a directory): every holder now answers -ENOENT.
    Gone,
}

struct Entry {
    count: u32,
    state: State,
    /// A FAT object's slot and chain (the chain and size are what an orphan keeps).
    fat: Option<FatEnt>,
}

#[derive(Clone, Copy)]
struct FatEnt {
    source: crate::fs::fat::BlockSource,
    lba: u64,
    off: usize,
    cluster: u32,
    size: u32,
    /// The entry at (`lba`, `off`) as it was located, or as the last rename left it: a rename moves all three (NATIVEFILE).
    rec: pathauth_core::FatPinRec,
    dir: bool,
    /// The medium the pin was taken on: `FatFs::volume_fingerprint` (BS_VolID, cluster count) at bind time. Every use
    /// and the reap compare it with the medium in the slot now (B1: a swapped card is another medium).
    fp: (u32, u32),
}

/// A queued orphan whose last pin went.
enum Reap {
    Native(u64),
    /// source, first cluster, the pin's instance, the medium's fingerprint at bind time.
    Fat(crate::fs::fat::BlockSource, u32, u32, (u32, u32)),
}

static OPEN: crate::sync::Mutex<BTreeMap<(MountKey, u64), Entry>> = crate::sync::Mutex::new(BTreeMap::new());

fn open_table<R>(f: impl FnOnce(&mut BTreeMap<(MountKey, u64), Entry>) -> R) -> R {
    crate::arch::without_interrupts(|| f(&mut OPEN.lock()))
}

/// One holder of one open object (each `Arc` clone of it is the same holder: `Entry.count` counts pins, not clones).
pub struct Pin {
    pub mk: MountKey,
    pub key: ObjKey,
    /// The path the object was opened at (what `/proc`-style answers and a path re-check start from).
    pub path: String,
    /// Opened for writing.
    pub write: bool,
    /// The principal the opener acted as (writes through this pin are asked again as it while the object is named).
    pub who: String,
    /// UNLINKRING-SAVE (SR10262, review N3): this open has kept its one version (`crate::fs::vfs::Keep::Program`). The pin is what
    /// the descriptor's duplicates, a forked child and the mappings made through it share.
    pub saved: core::sync::atomic::AtomicBool,
}

pub type ObjRef = Arc<Pin>;

impl Drop for Pin {
    fn drop(&mut self) {
        if let ObjKey::Fat { serial, .. } = self.key {
            let k = (self.mk, serial);
            let reap = open_table(|t| {
                let last = match t.get_mut(&k) {
                    Some(e) => {
                        e.count = e.count.saturating_sub(1);
                        (e.count == 0).then_some((e.state, e.fat))
                    }
                    None => None,
                };
                if last.is_some() {
                    t.remove(&k);
                }
                match last {
                    Some((State::Orphan, Some(f))) => Some((f.source, f.cluster, f.fp)),
                    _ => None,
                }
            });
            if let Some((src, cl, fp)) = reap {
                let inst = self.mk.inst;
                crate::arch::without_interrupts(|| REAP.lock().push(Reap::Fat(src, cl, inst, fp)));
                REAP_PENDING.store(true, core::sync::atomic::Ordering::Release);
            }
        }
        if let ObjKey::Native(id) = self.key {
            let k = (self.mk, id);
            let reap = open_table(|t| {
                let last = match t.get_mut(&k) {
                    Some(e) => {
                        e.count = e.count.saturating_sub(1);
                        (e.count == 0).then_some(e.state)
                    }
                    None => None,
                };
                if last.is_some() {
                    t.remove(&k);
                }
                last == Some(State::Orphan)
            });
            if reap {
                // No I/O here: the last holder of an orphan queues it; `reap` frees it at the next quiet point.
                crate::arch::without_interrupts(|| REAP.lock().push(Reap::Native(id)));
                REAP_PENDING.store(true, core::sync::atomic::Ordering::Release);
            }
        }
    }
}

/// PATHAUTH3 R2.5 (SR10269): native orphans whose last pin went, waiting for `reap`.
static REAP: crate::sync::Mutex<Vec<Reap>> = crate::sync::Mutex::new(Vec::new());
pub static REAP_PENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The orphan directory was made (and emptied) by this boot's stamp step: a pinned unlink may move a file there.
pub static ORPHANS_READY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Where a native object unlinked while open waits for its last close. Kernel-owned; nobody else reads or lists it.
pub const ORPHANS: &str = "/var/orphans";

/// The orphan leaf of native id `id`: 16 hex digits (two orphans never collide).
pub fn orphan_leaf(id: u64) -> alloc::string::String {
    alloc::format!("{:016x}", id)
}

/// Step 2 of a native unlink: the object `id` is pinned → `Unlinking` (true); not pinned → false (a plain unlink).
pub fn native_begin_unlink(id: u64) -> bool {
    open_table(|t| match t.get_mut(&(native_mount(), id)) {
        Some(e) if e.count > 0 => {
            e.state = State::Unlinking;
            true
        }
        _ => false,
    })
}

/// Step 4: the object now lives in the orphan directory. `true` = still pinned (`Orphan`); `false` = its last pin went
/// meanwhile and the caller frees it now.
pub fn native_mark_orphan(id: u64) -> bool {
    open_table(|t| match t.get_mut(&(native_mount(), id)) {
        Some(e) if e.count > 0 => {
            e.state = State::Orphan;
            true
        }
        _ => false,
    })
}

/// Free every queued orphan (the boot step empties the directory whole). Called at the end of a Linux syscall, the end
/// of a `linux` session and logout. Never called with OPEN held.
pub fn reap() {
    if !REAP_PENDING.swap(false, core::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let all: Vec<Reap> = crate::arch::without_interrupts(|| core::mem::take(&mut *REAP.lock()));
    let mut ids: Vec<u64> = Vec::new();
    for r in all {
        match r {
            Reap::Native(id) => ids.push(id),
            Reap::Fat(src, cl, inst, fp) => fat_reap(src, cl, inst, fp),
        }
    }
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let n = ids.len();
        match crate::fs::diskwait::run(|| crate::fs::vfs::native_orphans_free(&ids)) {
            Ok(freed) => serial_println!("[openobj] reap orphans={} freed={}", n, freed),
            Err(e) if crate::fs::vfs::is_busy(&e) => {
                // The disk was busy all the while, or this task is being ended: they stay queued for the next `reap`.
                crate::arch::without_interrupts(|| REAP.lock().extend(ids.into_iter().map(Reap::Native)));
                REAP_PENDING.store(true, core::sync::atomic::Ordering::Release);
                serial_println!("[openobj] reap orphans={} disk busy: queued again", n);
            }
            Err(e) => serial_println!("[openobj] reap orphans={} not freed err={:?} (the next boot empties the folder)", n, e),
        }
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let _ = ids;
}

/// The native mount key.
pub fn native_mount() -> MountKey {
    MountKey { vol: crate::fs::vfs::NATIVE_VOL, inst: 0 }
}

/// How many pins hold the native object `id` (0 = none), and its state.
pub fn native_pins(id: u64) -> (u32, State) {
    open_table(|t| t.get(&(native_mount(), id)).map_or((0, State::Live), |e| (e.count, e.state)))
}

/// Set the state of the pinned native object `id` (no entry: nothing to set).
pub fn native_set_state(id: u64, s: State) {
    open_table(|t| {
        if let Some(e) = t.get_mut(&(native_mount(), id)) {
            e.state = s;
        }
    });
}

/// Open the object at `path` for `who` (reading when `read`, writing when `write`; neither = a pin to stat, which
/// still needs read): authorized now, pinned for life.
pub fn open_obj(path: &str, read: bool, write: bool, who: &str) -> Result<ObjRef, VfsError> {
    let read = read || !write;
    let mt = crate::fs::bootdisk::live_table();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if mt.volume_id(path).ok().flatten() == Some(crate::fs::vfs::NATIVE_VOL) {
        if who != crate::fs::vfs::KERNEL_PRINCIPAL && (path == ORPHANS || path.strip_prefix(ORPHANS).is_some_and(|r| r.starts_with('/'))) {
            return Err(VfsError::Denied); // a pin never binds to an orphan by name (R2.5)
        }
        return native_bind(path, &crate::fs::vfs::native_volume_abs(&mt, path)?, None, read, write, who);
    }
    if read {
        mt.open_read(path, who)?;
    } else {
        mt.stat(path)?;
    }
    if write {
        mt.authorize_write(path, who, pathauth_core::Want::Modify)?;
    }
    let vol = mt.volume_id(path).ok().flatten().unwrap_or(0);
    if let Some(slot) = mt.fat_slot(path) {
        let (source, lba, off, raw) = slot?;
        return fat_bind(vol, source, lba, off, raw, path, write, who);
    }
    Ok(Arc::new(Pin { mk: MountKey { vol, inst: 0 }, key: ObjKey::Path(String::from(path)), path: String::from(path), write, who: String::from(who), saved: core::sync::atomic::AtomicBool::new(false) }))
}

/// The native object at `name`, from the root or from the held folder `from` (its id; does the machine store's wall stand), pinned.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_bind(path: &str, abs: &str, from: Option<(u64, bool)>, read: bool, write: bool, who: &str) -> Result<ObjRef, VfsError> {
    let mk = native_mount();
    let mut tries = 0u32;
    loop {
        let mut bound = 0u64;
        let r = crate::fs::vfs::native_obj_open(from.map(|(folder, wall)| crate::fs::vfs::folderat::From { folder, wall }), abs, who, read, write, &mut |id| {
            bound = id;
            open_table(|t| t.entry((mk, id)).or_insert(Entry { count: 0, state: State::Live, fat: None }).count += 1);
        });
        match r {
            Ok((id, _, _)) => {
                let pin = Arc::new(Pin { mk, key: ObjKey::Native(id), path: String::from(path), write, who: String::from(who), saved: core::sync::atomic::AtomicBool::new(false) });
                if native_pins(id).1 == State::Gone {
                    return Err(VfsError::NoSuchPath); // R2.14: an id still held Gone by an old holder is not bound anew
                }
                return Ok(pin);
            }
            Err(VfsError::Backend("staged")) if tries < 5000 => {
                tries += 1;
                crate::arch::sched::yield_now();
            }
            Err(VfsError::Backend("staged")) => {
                serial_println!("[openobj] bind refused reason=staged path={}", path);
                return Err(VfsError::Backend("io"));
            }
            Err(e) => return Err(e),
        }
        let _ = bound;
    }
}

/// NATIVEFILE: [`open_obj`] of `name` from the folder `dir` that somebody holds; an empty name is that folder itself, a second pin.
pub fn open_at(dir: &Pin, name: &str, read: bool, write: bool, who: &str) -> Result<ObjRef, VfsError> {
    let read = read || !write;
    let mt = crate::fs::bootdisk::live_table();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if let ObjKey::Native(id) = dir.key {
        if write && who != crate::fs::vfs::KERNEL_PRINCIPAL && crate::fs::pathauth::unstamped_refuses(&mt) {
            return Err(VfsError::Denied);
        }
        let path = if name.is_empty() { dir.path.clone() } else { alloc::format!("{}/{}", dir.path.trim_end_matches('/'), name) };
        let wall = mt.volume_id("/").ok().flatten() == Some(crate::fs::vfs::NATIVE_VOL);
        return native_bind(&path, name, Some((id, wall)), read, write, who);
    }
    let mut got = None;
    mt.in_folder(dir, None, who, false, &mut |b| {
        if read {
            b.open_read(name, who)?;
        } else {
            b.stat(name)?;
        }
        if write {
            b.authorize_write(name, who, pathauth_core::Want::Modify)?;
        }
        let path = mt.path_beside(&dir.path, &b.on_volume(name)).ok_or(VfsError::NoSuchPath)?; // the one it has now
        let (source, lba, off, raw) = match (name.is_empty(), &dir.key) {
            (false, _) => b.fat_slot(name).ok_or(VfsError::Unsupported)??,
            (true, ObjKey::Fat { source, .. }) => {
                let (lba, off) = fat_slot_now(dir)?;
                (*source, lba, off, crate::fs::fat::mount_source(*source).and_then(|fs| fs.entry_raw_at(lba, off)).map_err(fat_io)?)
            }
            (true, _) => {
                // The mount's own top has no entry.
                got = Some(Arc::new(Pin { mk: dir.mk, key: dir.key.clone(), path, write, who: String::from(who), saved: core::sync::atomic::AtomicBool::new(false) }));
                return Ok(());
            }
        };
        got = Some(fat_bind(dir.mk.vol, source, lba, off, raw, &path, write, who)?);
        Ok(())
    })?;
    got.ok_or(VfsError::Unsupported)
}

/// NATIVEFILE: the first cluster of the pinned FAT folder on `source`, whose volume lock is held. `None`: the top of its mount.
pub fn fat_folder_now(pin: &Pin, source: crate::fs::fat::BlockSource) -> Result<Option<u32>, VfsError> {
    match &pin.key {
        ObjKey::Fat { source: s, .. } if *s == source => match fat_now(pin)? {
            (State::Live, cluster, _, true) if cluster != 0 => Ok(Some(cluster)),
            (State::Live, _, _, true) => Err(VfsError::Backend("io")),
            (State::Live, _, _, false) => Err(VfsError::NotADirectory),
            _ => Err(VfsError::NoSuchPath),
        },
        ObjKey::Path(_) => Ok(None),
        _ => Err(VfsError::Unsupported),
    }
}

/// Up to `len` bytes of the pinned object from `off`.
pub fn read_obj(pin: &Pin, off: u64, len: usize) -> Result<Vec<u8>, VfsError> {
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            gone_check(*id)?;
            crate::fs::vfs::native_obj_read(*id, off, len)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Fat { .. } => fat_read(pin, off, len),
        ObjKey::Path(p) => crate::fs::bootdisk::live_table().read(p, off, len),
    }
}

/// `(is_dir, size, mtime, atime)` of the pinned object; `atime` 0: not kept, or a FAT's, which [`fat_times`] has.
pub fn stat_times_obj(pin: &Pin) -> Result<(bool, u64, Option<u64>, u64), VfsError> {
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            gone_check(*id)?;
            crate::fs::vfs::native_obj_times(*id)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Fat { .. } => fat_stat(pin).map(|(d, s, m)| (d, s, m, 0)),
        ObjKey::Path(p) => crate::fs::bootdisk::live_table().stat(p).map(|s| (s.kind == crate::fs::vfs::NodeKind::Dir, s.size, s.mtime, 0)),
    }
}

/// NATIVEFILE: the pinned object's owner. `None`: none is known; only the native volume keeps one.
pub fn owner_obj(pin: &Pin) -> Result<Option<String>, VfsError> {
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            gone_check(*id)?;
            crate::fs::vfs::native_obj_owner(*id)
        }
        _ => Ok(None),
    }
}

/// `(is_dir, size, mtime)` of the pinned object.
pub fn stat_obj(pin: &Pin) -> Result<(bool, u64, Option<u64>), VfsError> {
    stat_times_obj(pin).map(|(d, s, m, _)| (d, s, m))
}

/// NATIVEFILE: set the times that are given (Unix seconds), as the opener's principal. `false`: it has no entry to keep them.
pub fn set_times_obj(pin: &Pin, modified: Option<u64>, accessed: Option<u64>) -> Result<bool, VfsError> {
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            let st = gone_check(*id)?;
            let abs = crate::fs::vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), &pin.path).ok();
            crate::fs::vfs::native_obj_set_times(*id, modified, accessed, &pin.who, st != State::Orphan, abs.as_deref()).map(|()| true)
        }
        ObjKey::Fat { .. } if fat_now(pin)?.0 == State::Orphan => Ok(false),
        ObjKey::Fat { .. } => fat_put(pin, FatPinOp::Times(modified, accessed)).map(|_| true),
        _ => Err(VfsError::Unsupported),
    }
}

/// Write `data` at `off` into the pinned object, as the opener's principal.
pub fn write_obj(pin: &Pin, off: u64, data: &[u8]) -> Result<usize, VfsError> {
    if !pin.write {
        return Err(VfsError::Denied);
    }
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            native_put(pin, *id, Some(off), data).map(|(_, n)| n)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Fat { .. } => fat_put(pin, FatPinOp::At(off.try_into().map_err(|_| VfsError::Unsupported)?, data)).map(|p| p.n),
        ObjKey::Path(p) => crate::fs::bootdisk::live_table().write_by_program(p, off, data, &pin.who, &pin.saved),
    }
}

/// NATIVEFILE: `data` at the end the object has when the volume is held for this write, so two appends never overlay each other.
/// Where the bytes went, and how many. A volume without object identity cannot say where the end is: `Unsupported`.
pub fn append_obj(pin: &Pin, data: &[u8]) -> Result<(u64, usize), VfsError> {
    if !pin.write {
        return Err(VfsError::Denied);
    }
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => native_put(pin, *id, None, data),
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Fat { .. } => fat_put(pin, FatPinOp::End(data)).map(|p| (p.at as u64, p.n)),
        ObjKey::Path(_) => Err(VfsError::Unsupported),
    }
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_put(pin: &Pin, id: u64, off: Option<u64>, data: &[u8]) -> Result<(u64, usize), VfsError> {
    let st = gone_check(id)?;
    let abs = crate::fs::vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), &pin.path).ok();
    crate::fs::vfs::native_obj_write(id, off, data, &pin.who, st != State::Orphan, abs.as_deref(), &pin.saved)
}

/// Set the pinned object's length, as the opener's principal.
pub fn truncate_obj(pin: &Pin, len: u64) -> Result<(), VfsError> {
    if !pin.write {
        return Err(VfsError::Denied);
    }
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            let st = gone_check(*id)?;
            crate::fs::vfs::native_obj_truncate(*id, len, &pin.who, st != State::Orphan, crate::fs::vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), &pin.path).ok().as_deref(), &pin.saved)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Fat { .. } => fat_truncate(pin, len),
        ObjKey::Path(p) => crate::fs::bootdisk::live_table().truncate_by_program(p, len, &pin.who, &pin.saved),
    }
}

/// A pinned native object that went `Gone` answers "no such path".
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn gone_check(id: u64) -> Result<State, VfsError> {
    match native_pins(id).1 {
        State::Gone => Err(VfsError::NoSuchPath),
        s => Ok(s),
    }
}

// =====================================================================================================================
// PATHAUTH3 R2.5 / R2.6 / C7 (SR10269) — FAT open objects. A pin holds the directory entry's slot and what the entry
// was; every use reads the slot's raw 32 bytes (`FatFs::entry_raw_at`) and asks `pathauth_core::fat_obj_live`. An
// unlink of a pinned entry marks the name deleted only (U11-M2's precedent): the chain stays allocated, recorded in the
// table, until the last pin goes; `reap` frees it. `fat.rs` calls `fat_slot_gone` / `fat_chain_gone` at the top of
// `mark_dir_deleted` / `free_chain`, so any other delete of a pinned entry turns its pins `Gone` (-ENOENT).
// Lock order: the volume-bind table (INST) before OPEN; OPEN is never held across disk I/O.
// =====================================================================================================================

/// A FAT step that failed: a busy device is [`BUSY`](crate::fs::vfs::BUSY) (ask again, SR10299), everything else `io`.
fn fat_io(e: crate::fs::fat::FatError) -> VfsError {
    VfsError::Backend(if matches!(e, crate::fs::fat::FatError::Busy) { crate::fs::vfs::BUSY } else { "io" })
}

static FAT_SERIAL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

fn fat_inst(source: crate::fs::fat::BlockSource) -> u32 {
    crate::fs::volbind::instance_of(crate::fs::volbind::Key::Src(source)).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn fat_bind(vol: u64, source: crate::fs::fat::BlockSource, lba: u64, off: usize, raw: [u8; 32], path: &str, write: bool, who: &str) -> Result<ObjRef, VfsError> {
    let mk = MountKey { vol, inst: fat_inst(source) };
    let fp = crate::fs::fat::mount_source(source).map_err(fat_io)?.volume_fingerprint();
    let rec = pathauth_core::FatPinRec::of(&raw);
    let size = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
    let serial = open_table(|t| {
        let at = |e: &Entry| e.fat.is_some_and(|f| f.source == source && f.lba == lba && f.off == off);
        if t.iter().any(|(k, e)| k.0 == mk && e.state == State::Unlinking && at(e)) {
            return Err(VfsError::Backend("busy"));
        }
        let found = t.iter_mut().find(|(k, e)| k.0 == mk && e.state == State::Live && at(e)).map(|(k, e)| {
            e.count += 1;
            if let Some(f) = e.fat.as_mut().filter(|f| f.cluster == 0) {
                f.cluster = rec.cluster; // it had none when the first pin was taken
            }
            k.1
        });
        Ok(found.unwrap_or_else(|| {
            let s = FAT_SERIAL.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            t.insert((mk, s), Entry { count: 1, state: State::Live, fat: Some(FatEnt { source, lba, off, cluster: rec.cluster, size, rec, dir: raw[11] & 0x10 != 0, fp }) });
            s
        }))
    })?;
    Ok(Arc::new(Pin { mk, key: ObjKey::Fat { serial, source, lba, off, rec }, path: String::from(path), write, who: String::from(who), saved: core::sync::atomic::AtomicBool::new(false) }))
}

/// The pinned FAT object now: `(state, first cluster, size, is_dir)`, after the instance and liveness checks.
fn fat_now(pin: &Pin) -> Result<(State, u32, u32, bool), VfsError> {
    let ObjKey::Fat { serial, source, .. } = pin.key else { return Err(VfsError::Unsupported) };
    if crate::fs::diskwait::over(source) {
        return Err(VfsError::Backend(crate::fs::vfs::BUSY)); // SR10528
    }
    if pin.mk.inst != 0 && crate::fs::volbind::instance_of(crate::fs::volbind::Key::Src(source)) != Some(pin.mk.inst) {
        serial_println!("[openobj] io refused reason=instance-gone path={}", pin.path);
        return Err(VfsError::Backend("gone"));
    }
    let ent = open_table(|t| t.get(&(pin.mk, serial)).map(|e| (e.state, e.fat)));
    let Some((state, Some(f))) = ent else { return Err(VfsError::NoSuchPath) };
    // B1 (SR10269): the medium in the slot now is the one the pin was taken on (an instance-0 mount — the boot FAT, the
    // store — has no instance to compare, so the fingerprint is the only check there; asked in every state).
    if !same_medium(source, f.fp)? {
        serial_println!("[openobj] io refused reason=medium-changed path={}", pin.path);
        return Err(VfsError::Backend("gone"));
    }
    match state {
        State::Gone => Err(VfsError::NoSuchPath),
        // On the way from its name to none or another: the volume lock's holder knows, and the contents are where they were.
        State::Orphan | State::Unlinking => Ok((state, f.cluster, f.size, f.dir)),
        s => {
            let fs = crate::fs::fat::mount_source(source).map_err(fat_io)?;
            let raw = fs.entry_raw_at(f.lba, f.off).map_err(fat_io)?;
            // The first cluster the table holds, not the one of the open: a cut to nothing and the next write change it (NATIVEFILE).
            if !pathauth_core::fat_obj_live(&raw, &pathauth_core::FatPinRec { cluster: f.cluster, ..f.rec }) {
                open_table(|t| {
                    if let Some(e) = t.get_mut(&(pin.mk, serial)) {
                        if e.state == State::Live {
                            e.state = State::Gone;
                        }
                    }
                });
                return Err(VfsError::NoSuchPath);
            }
            let size = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
            Ok((s, pathauth_core::fat_raw_cluster(&raw), size, raw[11] & 0x10 != 0))
        }
    }
}

fn fat_source_of(pin: &Pin) -> crate::fs::fat::BlockSource {
    match pin.key {
        ObjKey::Fat { source, .. } => source,
        _ => crate::fs::fat::BlockSource::Default,
    }
}

/// The resolve and the read are one step of the reader fence, as `FatBackend::read`: a replace that frees the chain
/// meanwhile makes both run again.
fn fat_read(pin: &Pin, off: u64, len: usize) -> Result<Vec<u8>, VfsError> {
    crate::fs::fat::replace::seq_read(|| {
        let (_, cluster, size, dir) = fat_now(pin)?;
        if dir {
            return Err(VfsError::IsADirectory);
        }
        if off >= size as u64 || len == 0 {
            return Ok(Vec::new());
        }
        crate::fs::fat::replace::wrhook::race(); // witness: the pin-race leg's replacer runs here
        let fs = crate::fs::fat::mount_source(fat_source_of(pin)).map_err(fat_io)?;
        let mut out = Vec::new();
        fs.read_at(cluster, size, off as u32, &mut out, len).map_err(fat_io)?;
        if crate::fs::diskwait::over(fat_source_of(pin)) {
            return Err(VfsError::Backend(crate::fs::vfs::BUSY)); // SR10528: bytes read over a Log Out go nowhere
        }
        Ok(out)
    })
}

fn fat_stat(pin: &Pin) -> Result<(bool, u64, Option<u64>), VfsError> {
    let (_, _, size, dir) = fat_now(pin)?;
    Ok((dir, size as u64, None))
}

/// Every write through a pinned FAT object. `fat_now` is asked twice: here, for the kind and the authority question, and
/// again by the backend under the volume lock, whose answer is the one written by.
fn fat_put(pin: &Pin, op: FatPinOp<'_>) -> Result<FatPut, VfsError> {
    let ObjKey::Fat { serial, .. } = pin.key else { return Err(VfsError::Unsupported) };
    let (state, _, _, dir) = fat_now(pin)?;
    if dir && !matches!(op, FatPinOp::Times(..)) {
        return Err(VfsError::IsADirectory);
    }
    // The slot of this moment, asked under the volume lock.
    let now = || {
        let (s, cluster, size, _) = fat_now(pin)?;
        Ok((s != State::Orphan, cluster, size, fat_slot_now(pin)?))
    };
    let w = crate::fs::vfs::FatPinWrite { now: &now, op, who: &pin.who, named: state != State::Orphan };
    let put = crate::fs::bootdisk::live_table().fat_pin_write(&pin.path, w)?;
    if let FatPinOp::Cut(len) = op {
        open_table(|t| {
            if let Some(Entry { fat: Some(f), state: State::Orphan, .. }) = t.get_mut(&(pin.mk, serial)) {
                f.size = f.size.min(len); // no entry on the disk says its length; the chain goes whole at the last close
            }
        });
    }
    Ok(put)
}

/// NATIVEFILE: the live open file at `slot` starts at cluster `first` now (0 = it holds nothing). The volume lock is held.
pub fn fat_first_is(source: crate::fs::fat::BlockSource, slot: (u64, usize), first: u32) {
    open_table(|t| {
        for f in t.values_mut().filter(|e| e.state == State::Live).filter_map(|e| e.fat.as_mut()) {
            if f.source == source && f.lba == slot.0 && f.off == slot.1 {
                f.cluster = first;
            }
        }
    });
}

fn fat_truncate(pin: &Pin, len: u64) -> Result<(), VfsError> {
    let (_, _, size, dir) = fat_now(pin)?;
    if dir {
        return Err(VfsError::IsADirectory);
    }
    if len == size as u64 {
        return Ok(());
    }
    let len: u32 = len.try_into().map_err(|_| VfsError::Backend("nospace"))?; // a FAT holds a length in 32 bits
    let said = |step: &str, e: VfsError| {
        serial_println!("[openobj] fat length {} -> {} step={} err={:?}", size, len, step, e);
        e
    };
    if len < size {
        return fat_put(pin, FatPinOp::Cut(len)).map(|_| ()).map_err(|e| said("cut", e));
    }
    // In pieces: the zeros of one step are in memory. A step that fails takes the others back.
    const STEP: u32 = 1 << 20;
    let mut to = size;
    while to < len {
        to = to.saturating_add(STEP).min(len);
        if let Err(e) = fat_put(pin, FatPinOp::Grow(to)) {
            if to - size > STEP {
                let _ = fat_put(pin, FatPinOp::Cut(size));
            }
            return Err(said("grow", e));
        }
    }
    Ok(())
}

/// NATIVEFILE: the times the pinned FAT entry carries, `(modified, created)` in Unix seconds (0 = none, or no entry any more).
pub fn fat_times(pin: &Pin) -> Result<(u64, u64, u64), VfsError> {
    let ObjKey::Fat { source, .. } = pin.key else { return Ok((0, 0, 0)) };
    if fat_now(pin)?.0 == State::Orphan {
        return Ok((0, 0, 0));
    }
    let (lba, off) = fat_slot_now(pin)?;
    let raw = crate::fs::fat::mount_source(source).map_err(fat_io)?.entry_raw_at(lba, off).map_err(fat_io)?;
    let at = |t: usize, d: usize| {
        let (t, d) = (if t == 0 { 0 } else { u16::from_le_bytes([raw[t], raw[t + 1]]) }, u16::from_le_bytes([raw[d], raw[d + 1]]));
        let v = crate::fs::vfs::VfsTime { year: 1980 + (d >> 9), month: ((d >> 5) & 15) as u8, day: (d & 31) as u8, hour: (t >> 11) as u8, min: ((t >> 5) & 63) as u8, sec: ((t & 31) * 2) as u8 };
        if d == 0 { 0 } else { v.unix_secs() }
    };
    Ok((at(22, 24), at(14, 16), at(0, 18))) // the last access is a day alone
}

/// `fat.rs` hook (top of `mark_dir_deleted`): a live pinned entry at this slot is gone (an `Unlinking` one is this
/// table's own deferred unlink and is left alone).
pub fn fat_slot_gone(source: crate::fs::fat::BlockSource, lba: u64, off: usize) {
    open_table(|t| {
        for e in t.values_mut() {
            if e.state == State::Live && e.fat.is_some_and(|f| f.source == source && f.lba == lba && f.off == off) {
                e.state = State::Gone;
            }
        }
    });
}

/// `fat.rs` hook (top of `free_chain`): a live pinned entry on this chain is gone.
pub fn fat_chain_gone(source: crate::fs::fat::BlockSource, cluster: u32) {
    if cluster < 2 {
        return;
    }
    open_table(|t| {
        for e in t.values_mut() {
            if e.state == State::Live && e.fat.is_some_and(|f| f.source == source && f.cluster == cluster) {
                e.state = State::Gone;
            }
        }
    });
}

/// `FatBackend::unlink` step 2: the entry at this slot is pinned → `Unlinking` (true; the caller marks the name
/// deleted only); not pinned → false (today's delete).
pub fn fat_begin_unlink(source: crate::fs::fat::BlockSource, lba: u64, off: usize, cluster: u32, size: u32) -> bool {
    open_table(|t| {
        let mut any = false;
        for e in t.values_mut() {
            if e.state == State::Live && e.count > 0 && e.fat.is_some_and(|f| f.source == source && f.lba == lba && f.off == off) {
                e.state = State::Unlinking;
                if let Some(f) = e.fat.as_mut() {
                    (f.cluster, f.size) = (cluster, size);
                }
                any = true;
            }
        }
        any
    })
}

/// After the name is marked deleted: `Orphan` (chain kept). `true` when a pin still holds it; `false` = the last pin
/// went meanwhile and the caller frees the chain now. `ok = false` (the mark failed): back to `Live`.
pub fn fat_end_unlink(source: crate::fs::fat::BlockSource, lba: u64, off: usize, ok: bool) -> bool {
    open_table(|t| {
        let mut held = false;
        for e in t.values_mut() {
            if e.state == State::Unlinking && e.fat.is_some_and(|f| f.source == source && f.lba == lba && f.off == off) {
                e.state = if ok { State::Orphan } else { State::Live };
                held |= e.count > 0;
            }
        }
        held
    })
}

/// Is the medium mounted at `source` now the one whose fingerprint is `fp`? A medium that could not be asked is an error
/// (LNXZEROPAGE SR10336: a busy stick is not another stick).
fn same_medium(source: crate::fs::fat::BlockSource, fp: (u32, u32)) -> Result<bool, VfsError> {
    crate::fs::fat::mount_source(source).map(|fs| fs.volume_fingerprint() == fp).map_err(fat_io)
}

/// Free a FAT orphan's chain (its last pin went) — only on the medium it was pinned on: the same instance (a removable
/// slot) and the same volume fingerprint. Anything else drops the record; the chain is lost on the medium that left
/// (benign: lost clusters, never another file's).
fn fat_reap(source: crate::fs::fat::BlockSource, cluster: u32, inst: u32, fp: (u32, u32)) {
    if inst != 0 && crate::fs::volbind::instance_of(crate::fs::volbind::Key::Src(source)) != Some(inst) {
        serial_println!("[openobj] fat orphan dropped reason=instance-gone");
        return;
    }
    // Busy (the volume lock, the mount or the free itself): the record goes back and is asked again at the next quiet point,
    // never dropped with its clusters (join review 3 and 4). ONE try at the lock: this runs at the end of a Linux syscall,
    // interrupts masked, and must not wait for the lock's holder.
    let again = || {
        crate::arch::without_interrupts(|| REAP.lock().push(Reap::Fat(source, cluster, inst, fp)));
        REAP_PENDING.store(true, core::sync::atomic::Ordering::Release);
    };
    let Some(_vl) = crate::fs::fat::replace::vol_try_lock(source) else { return again() };
    match crate::fs::fat::mount_source(source) {
        Ok(fs) if fs.volume_fingerprint() != fp => serial_println!("[openobj] fat orphan dropped reason=medium-changed"),
        // Asked again only while nothing was freed: past the walk part of the chain may be free already, and another file's by
        // the next try (LNXZEROPAGE SR10336). What a busy disk leaves of it then is lost clusters, never a shared one.
        Ok(fs) => match fs.chain_clusters(cluster).map(|_| fs.free_chain(cluster)) {
            Err(crate::fs::fat::FatError::Busy) => again(),
            Ok(Ok(c)) => serial_println!("[openobj] fat orphan freed clusters={}", c.len()),
            Ok(Err(e)) | Err(e) => serial_println!("[openobj] fat orphan dropped reason=chain err={:?}", e),
        },
        Err(crate::fs::fat::FatError::Busy) => again(),
        Err(_) => serial_println!("[openobj] fat orphan dropped reason=volume-gone"),
    }
}

// =====================================================================================================================
// PATHAUTH3 R2.14 (SR10269) — directory pins, inode numbers, the path a pin names now.
// =====================================================================================================================

/// A pin that only remembers a path the caller already authorized (a synthetic directory: a mount point's ancestor).
pub fn path_pin(path: &str, who: &str) -> ObjRef {
    Arc::new(Pin { mk: MountKey { vol: 0, inst: 0 }, key: ObjKey::Path(String::from(path)), path: String::from(path), write: false, who: String::from(who), saved: core::sync::atomic::AtomicBool::new(false) })
}

fn ino_hash(parts: &[u64]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for p in parts {
        for b in p.to_le_bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    (h >> 1) | 1
}

fn ino_path(path: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in path.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    (h >> 1) | 1
}

/// The inode number of a pinned object: a hash of its mount and object identity (the same number `ino_at` gives for
/// the name while it names this object).
pub fn ino(pin: &Pin) -> u64 {
    match &pin.key {
        ObjKey::Native(id) => ino_hash(&[pin.mk.vol, 0, *id]),
        ObjKey::Fat { serial, lba, off, .. } => match open_table(|t| t.get(&(pin.mk, *serial)).map(|e| (e.state, e.fat))) {
            Some((State::Live | State::Unlinking, Some(f))) => ino_hash(&[pin.mk.vol, 1, f.lba, f.off as u64]),
            Some(_) => ino_hash(&[pin.mk.vol, 2, *serial, 0]), // no name: its slot is, or will be, another file's
            None => ino_hash(&[pin.mk.vol, 1, *lba, *off as u64]),
        },
        ObjKey::Path(p) => ino_path(p),
    }
}

/// The inode number of whatever `path` names now (no pin taken; a name with no object identity hashes its path).
pub fn ino_at(path: &str) -> u64 {
    let mt = crate::fs::bootdisk::live_table();
    let vol = mt.volume_id(path).ok().flatten().unwrap_or(0);
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if vol == crate::fs::vfs::NATIVE_VOL {
        if let Some(id) = crate::fs::vfs::native_volume_abs(&mt, path).ok().and_then(|abs| crate::fs::vfs::native_obj_id(&abs).ok().flatten()) {
            return ino_hash(&[vol, 0, id]);
        }
    }
    if let Some(Ok((_, lba, off, _))) = mt.fat_slot(path) {
        return ino_hash(&[vol, 1, lba, off as u64]);
    }
    ino_path(path)
}

/// The path the pinned object has now: its opening path while that still names it; else (native) the path walked up
/// from the object by its parent links (at most 64 steps). A FAT entry that moved, a gone object, or a walk that
/// fails answers "no such path".
pub fn current_path(pin: &Pin) -> Result<String, VfsError> {
    let mt = crate::fs::bootdisk::live_table();
    match &pin.key {
        ObjKey::Path(p) => Ok(p.clone()),
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            gone_check(*id)?;
            let abs = crate::fs::vfs::native_volume_abs(&mt, &pin.path)?;
            if crate::fs::vfs::native_obj_id(&abs)? == Some(*id) {
                return Ok(pin.path.clone());
            }
            let now = crate::fs::vfs::native_obj_path(*id)?.ok_or(VfsError::NoSuchPath)?;
            // The mount prefix of the opening path, then the object's volume path.
            let prefix = pin.path.strip_suffix(abs.as_str()).unwrap_or("");
            Ok(if prefix.is_empty() { now } else if now == "/" { String::from(prefix) } else { alloc::format!("{}{}", prefix, now) })
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::NoSuchPath),
        ObjKey::Fat { .. } => {
            fat_now(pin)?;
            let at = fat_slot_now(pin)?;
            match mt.fat_slot(&pin.path) {
                Some(Ok((_, l, o, _))) if (l, o) == at => Ok(pin.path.clone()),
                _ => Err(VfsError::NoSuchPath),
            }
        }
    }
}

/// B1 witness (SR10269): make the table remember `pin`'s FAT object as taken on ANOTHER medium (its fingerprint
/// flipped), which is what a card swap leaves behind; returns the first cluster the entry holds. Test images only.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
pub fn pathwit_pretend_other_medium(pin: &Pin) -> Option<u32> {
    let ObjKey::Fat { serial, .. } = pin.key else { return None };
    open_table(|t| {
        let f = t.get_mut(&(pin.mk, serial))?.fat.as_mut()?;
        f.fp.0 ^= 0x5a5a_5a5a;
        Some(f.cluster)
    })
}

/// HELDHOME (LEDGER SR10305): the open FAT objects on `source`, as (sector of the directory entry, first cluster) — "is a
/// file inside this folder open?", asked before the folder moves.
pub fn fat_pinned(source: crate::fs::fat::BlockSource) -> alloc::vec::Vec<(u64, u32)> {
    let mut out = alloc::vec::Vec::with_capacity(64);
    open_table(|t| {
        for f in t.values().filter(|e| e.count > 0 && e.state != State::Gone).filter_map(|e| e.fat) {
            if f.source == source {
                out.push((f.lba, f.cluster));
            }
        }
    });
    out
}

/// NATIVEFILE: where the entry of the pinned FAT file is now.
fn fat_slot_now(pin: &Pin) -> Result<(u64, usize), VfsError> {
    let ObjKey::Fat { serial, .. } = pin.key else { return Err(VfsError::Unsupported) };
    open_table(|t| t.get(&(pin.mk, serial)).and_then(|e| e.fat).map(|f| (f.lba, f.off))).ok_or(VfsError::NoSuchPath)
}

/// NATIVEFILE: a rename that began with [`fat_begin_unlink`] at `from` landed at `to`, whose entry is `raw`: who has the file open
/// stays on it. An entry that could not be read: they are told that it is gone.
pub fn fat_moved(source: crate::fs::fat::BlockSource, from: (u64, usize), to: (u64, usize), raw: Option<[u8; 32]>) {
    open_table(|t| {
        for e in t.values_mut().filter(|e| e.state == State::Unlinking) {
            let Some(f) = e.fat.as_mut().filter(|f| f.source == source && (f.lba, f.off) == from) else { continue };
            e.state = match raw {
                Some(raw) => {
                    (f.lba, f.off, f.rec) = (to.0, to.1, pathauth_core::FatPinRec::of(&raw));
                    State::Live
                }
                None => State::Gone,
            };
        }
    });
}
