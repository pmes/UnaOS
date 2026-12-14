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

use crate::fs::vfs::VfsError;

/// Which mount instance an object lives on.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct MountKey {
    pub vol: u64,
    pub inst: u32,
}

/// The object's identity on its mount.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObjKey {
    /// A native UnaFS inode id.
    Native(u64),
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
}

pub type ObjRef = Arc<Pin>;

impl Drop for Pin {
    fn drop(&mut self) {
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
                crate::arch::without_interrupts(|| REAP.lock().push(id));
                REAP_PENDING.store(true, core::sync::atomic::Ordering::Release);
            }
        }
    }
}

/// PATHAUTH3 R2.5 (SR10269): native orphans whose last pin went, waiting for `reap`.
static REAP: crate::sync::Mutex<Vec<u64>> = crate::sync::Mutex::new(Vec::new());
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
    let ids: Vec<u64> = crate::arch::without_interrupts(|| core::mem::take(&mut *REAP.lock()));
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let n = ids.len();
        let freed = crate::fs::vfs::native_orphans_free(&ids);
        serial_println!("[openobj] reap orphans={} freed={}", n, freed);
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
    let mt = crate::shell::vfs_mount_table();
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    if mt.volume_id(path).ok().flatten() == Some(crate::fs::vfs::NATIVE_VOL) {
        if who != crate::fs::vfs::KERNEL_PRINCIPAL && (path == ORPHANS || path.strip_prefix(ORPHANS).is_some_and(|r| r.starts_with('/'))) {
            return Err(VfsError::Denied); // a pin never binds to an orphan by name (R2.5)
        }
        let abs = crate::fs::vfs::native_volume_abs(&mt, path)?;
        let mk = native_mount();
        let mut tries = 0u32;
        loop {
            let mut bound = 0u64;
            let r = crate::fs::vfs::native_obj_open(&abs, who, read, write, &mut |id| {
                bound = id;
                open_table(|t| t.entry((mk, id)).or_insert(Entry { count: 0, state: State::Live }).count += 1);
            });
            match r {
                Ok((id, _, _)) => {
                    return Ok(Arc::new(Pin { mk, key: ObjKey::Native(id), path: String::from(path), write, who: String::from(who) }));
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
    if read {
        mt.open_read(path, who)?;
    } else {
        mt.stat(path)?;
    }
    if write {
        mt.authorize_write(path, who, pathauth_core::Want::Modify)?;
    }
    let vol = mt.volume_id(path).ok().flatten().unwrap_or(0);
    Ok(Arc::new(Pin { mk: MountKey { vol, inst: 0 }, key: ObjKey::Path(String::from(path)), path: String::from(path), write, who: String::from(who) }))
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
        ObjKey::Path(p) => crate::shell::vfs_mount_table().read(p, off, len),
    }
}

/// `(is_dir, size, mtime)` of the pinned object.
pub fn stat_obj(pin: &Pin) -> Result<(bool, u64, Option<u64>), VfsError> {
    match &pin.key {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        ObjKey::Native(id) => {
            gone_check(*id)?;
            crate::fs::vfs::native_obj_stat(*id)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Path(p) => crate::shell::vfs_mount_table().stat(p).map(|s| (s.kind == crate::fs::vfs::NodeKind::Dir, s.size, s.mtime)),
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
            let st = gone_check(*id)?;
            crate::fs::vfs::native_obj_write(*id, off, data, &pin.who, st != State::Orphan)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Path(p) => crate::shell::vfs_mount_table().write(p, off, data, &pin.who),
    }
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
            crate::fs::vfs::native_obj_truncate(*id, len, &pin.who, st != State::Orphan)
        }
        #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
        ObjKey::Native(_) => Err(VfsError::Unsupported),
        ObjKey::Path(p) => crate::shell::vfs_mount_table().truncate(p, len, &pin.who),
    }
}

/// A pinned native object that went `Gone` answers "no such path".
fn gone_check(id: u64) -> Result<State, VfsError> {
    match native_pins(id).1 {
        State::Gone => Err(VfsError::NoSuchPath),
        s => Ok(s),
    }
}
