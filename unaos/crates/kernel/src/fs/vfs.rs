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

//! VFS-1 — the unifying virtual-filesystem layer (spine).
//!
//! Design of record: [`docs/dev/OS/09_FILESYSTEM/vfs.md`]. This module is the
//! spine that document specifies — the mount table, the path resolver, the
//! backend trait, and thin adapters over the two backends that already exist
//! (native UnaFS and FAT). It is deliberately **unconsumed** this arc: no shell
//! command, syscall, or user path routes through it yet. The spine + doc land
//! alone so the design can be reviewed before consumers move onto it.
//!
//! ## Why this exists
//!
//! Three filesystems now coexist on the same machine: the native UnaFS volume,
//! the on-SD FAT volume, and a hot-plugged USB FAT stick. Each was reached
//! today by an ad-hoc `fat::mount()` / `unafs::with_unafs()` call at the call
//! site, with the namespace mapping (`/` vs `/usb`) hand-rolled in the shell.
//! The VFS replaces that with ONE namespace: a mount table maps a volume prefix
//! to a backend, a resolver splits a path into `(backend, volume-relative
//! path)`, and every backend answers the same small read-side trait.
//!
//! ## Shape (not POSIX)
//!
//! We do not ape the POSIX inode/dentry VFS. UnaOS owns the whole stack, so the
//! trait is exactly the surface `SYS_OPEN`-for-read needs today —
//! [`read_dir`](VfsBackend::read_dir) / [`stat`](VfsBackend::stat) /
//! [`read`](VfsBackend::read) / [`open_read`](VfsBackend::open_read) — plus the
//! one thing that makes a capability OS different from a Unix: the ACL check is
//! part of the open contract, not a bolt-on. Write verbs are shaped (the
//! `&self` receiver leaves room) but deferred: no backend exposes a mutation
//! through the trait this arc.
//!
//! ## Foreign-volume ACL posture (the load-bearing ruling)
//!
//! The native volume carries a per-object owner/grants ACL (U6); FAT carries no
//! owners at all. Rather than invent fake per-file owners for FAT, the VFS
//! authorizes a **foreign** volume at MOUNT time: the mount carries a single
//! *volume principal* (and an optional world-readable posture), and every
//! object on that volume inherits it. Revocation granularity for a foreign
//! volume is therefore the **unmount**, not a per-file grant. See the doc §5.

use core::sync::atomic::{AtomicBool, Ordering};
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The kernel authority principal — mirrors [`crate::fs::unafs::KERNEL_PRINCIPAL`]
/// but is defined here so the neutral spine (and its x86 build, which has no
/// unafs module) does not depend on the aarch64-only native backend.
pub const KERNEL_PRINCIPAL: &str = "kernel";

/// A VFS-level failure. Backends map their own error types into these; the
/// variants are the ones a resolver/consumer actually distinguishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VfsError {
    /// No mount's prefix claims this path.
    NoSuchVolume,
    /// The path resolves to a volume but names nothing within it.
    NoSuchPath,
    /// A path component that must be a directory was a file.
    NotADirectory,
    /// A read/stat targeted a directory where a file was required.
    IsADirectory,
    /// The ACL refused this principal (native per-object, or the foreign
    /// volume's mount capability). On a write op this is the *write*-side ACL
    /// refusal (VFS-2): the principal lacks the write right on this object.
    Denied,
    /// The requested mutation is not expressible through this backend's write
    /// surface (VFS-2). Examples: an in-place *shrink* truncate (neither the FAT
    /// nor the UnaFS backend carries a shrink primitive this arc), a name that
    /// is not a representable FAT 8.3 short name (LFN write is out of scope this
    /// arc), or a write op on a backend that exposes no mutating surface at all
    /// (the default trait bodies). Distinct from [`VfsError::Denied`] — the
    /// caller is authorized, the operation itself has no sound implementation.
    Unsupported,
    /// The backend failed for a reason the VFS does not model finely; the
    /// static string is the backend's own reason, for tracing only.
    Backend(&'static str),
}

/// What a resolved node is. Deliberately two-valued: the VFS does not surface
/// FAT volume-label pseudo-entries or unafs symlinks yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    File,
    Dir,
}

/// The metadata `stat`/`open_read` return. Kept to what a descriptor needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub kind: NodeKind,
    pub size: u64,
    /// ATTRSURF (B294): the object's stable identity where the medium has one — the unafs inode id
    /// (stable since K8a's CoW inode map). `None` on FAT, whose only "identity" is a directory
    /// position that a rename moves. Paths stay the addressing contract; this is the handle a caller
    /// keeps across a rename (trash, recents, query results).
    pub id: Option<u64>,
    /// ATTRSURF: last write, unix seconds, when the medium records one (FAT's last-write stamp).
    /// On native UnaFS the v6 inode stamp (UNAFSTIME, B308); `None` when it is 0 (unknown) — never fabricated.
    pub mtime: Option<u64>,
}

/// A wall-clock stamp as the VFS presents it — the fields a listing renders, and
/// nothing else. VFS-owned on purpose: the FAT backend decodes its on-disk
/// `DirEntry::mtime()` into this, so no FAT type crosses the trait boundary, and a
/// backend whose medium carries no timestamp (native UnaFS) answers `None` rather
/// than fabricating one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
}

/// One directory entry as the VFS presents it — a display name, a kind, and the
/// two listing facts a caller would otherwise have to go BEHIND the VFS to get.
/// Backend-specific identity (FAT first-cluster, unafs inode id) is NOT exposed;
/// the VFS is name-addressed, and re-resolution from the name is the contract
/// (the same discipline the shell's FAT path cache already follows).
///
/// VFS-1 (adoption): `size`/`mtime` were added because the shell's `ls` could not
/// be routed through the mount table without them — it would have had to keep its
/// per-volume `pi_usb_ls_collect` / `pi_ls_collect` collectors purely to recover a
/// size column, which is exactly the per-verb dispatch this layer exists to
/// delete. `mtime` is `None` where the medium carries no stamp (native UnaFS),
/// which the renderer shows as a dash rather than a fabricated date.
///
/// The `.`/`..` pseudo-entries are NOT presented: the mount table resolves paths
/// lexically (`normalize_path` collapses `.` and pops `..` before a backend is
/// ever consulted), so a dot entry in a listing is a FAT on-disk artifact with no
/// meaning in this namespace. Both real backends filter them, and both of the
/// shell collectors this arc deleted filtered them too — the behaviour is
/// preserved, just moved to the one place that owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEnt {
    pub name: String,
    pub kind: NodeKind,
    pub size: u64,
    pub mtime: Option<VfsTime>,
}

/// UNLINKRING-SAVE (SR10262, review N3): who makes history. A PERSON'S save keeps what it replaces. A PROGRAM's write adds at
/// most one version per open (or rename), and only to a file that already has versions: a build's outputs never grow a
/// history, and a program that rewrites a document in 4 KiB pieces cannot push the person's versions out. `Never`: the
/// system's own stores and generated output. The ring a file already has is carried in every case; its cap is the bound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keep {
    Person,
    Program,
    Never,
}

/// The read-side surface every backend answers. `rel` is always a
/// **volume-relative** path (the resolver has already stripped the mount
/// prefix): `""` or `"/"` is the volume root, `"/a/b"` a nested name.
///
/// Path-resolution posture (case/LFN) is the **backend's**, not the VFS's — the
/// doc §3 fixes this per backend: FAT is case-insensitive with VFAT long names,
/// native UnaFS is case-sensitive exact-byte. The VFS does not normalize case;
/// it forwards `rel` verbatim so each backend applies its own on-disk rule.
pub trait VfsBackend: Send + Sync {
    /// The volume's own name (`"native"`, `"usb"`, …) — for tracing/listing.
    fn volume_name(&self) -> &str; fn fat_slot(&self, _rel: &str) -> Option<Result<FatSlot, VfsError>> { None } fn fat_pin_write(&self, _rel: &str, _w: FatPinWrite<'_>) -> Result<FatPut, VfsError> { Err(VfsError::Unsupported) } // PATHAUTH3 R2.6 (SR10269): FAT open objects (vfs.rs tail)

    /// NATIVEFILE: `f` with this volume as seen from the folder `h` holds: a relative name starts at that folder's object, not at a
    /// path. `change`: `f` changes something. `Unsupported`: a volume whose folders have no identity of their own.
    fn in_folder(&self, _h: &HeldFolders<'_>, _change: bool, _f: &mut dyn FnMut(&dyn VfsBackend) -> Result<(), VfsError>) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// NATIVEFILE: a FAT mount as seen from the folder `pin`, under the volume lock of the caller. `None`: not a FAT.
    fn fat_folder(&self, _pin: &crate::fs::openobj::Pin, _wall: bool) -> Option<Result<FatBackend, VfsError>> {
        None
    }

    /// NATIVEFILE: how much room there is. `Unsupported`: this volume cannot say.
    fn room(&self) -> Result<folderat::Room, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// NATIVEFILE: [`rename`](Self::rename) that refuses with `exists` whatever has the new name, the object itself too.
    fn rename_new(&self, _from_rel: &str, _to_rel: &str, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// LAYOUT (orin 18): the VOLUME-relative directory this mount is rooted at, or `""` when the
    /// mount IS the volume root.
    ///
    /// **This is the fact that makes a `rel` MOUNT-relative rather than volume-relative, and it is
    /// on the trait because the one caller that holds two mounts at once — [`MountTable::rename`] —
    /// cannot be correct without it.** Before LAYOUT every mount was rooted at the volume root, so
    /// the two spaces coincided and a remainder produced by one mount was a valid address on any
    /// other mount of the same volume. A rooted mount breaks exactly that: `/boot` and `/apps` can
    /// be ONE VOLUME and still be TWO ADDRESS SPACES.
    ///
    /// The default is `""` — a backend with no notion of a sub-root (native UnaFS, the witness
    /// mock) is addressed in its volume's own space and overrides nothing, so this places no
    /// obligation on any implementor.
    fn mount_root(&self) -> &str {
        ""
    }

    /// LAYOUT: the VOLUME-relative path that the mount-relative `rel` names on the medium —
    /// [`mount_root`](VfsBackend::mount_root) followed by `rel`'s components.
    ///
    /// The SINGLE definition of mount-space → volume-space: the FAT walk and
    /// [`MountTable::rename`]'s cross-mount translation both go through it, so the two cannot
    /// drift apart. The volume root is `""` and prefixes nothing, which makes every pre-LAYOUT
    /// mount byte-for-byte the old walk.
    fn on_volume(&self, rel: &str) -> String {
        let root = self.mount_root();
        let mut s = String::with_capacity(root.len() + rel.len() + 1);
        s.push_str(root);
        for c in components(rel) {
            s.push('/');
            s.push_str(c);
        }
        s
    }

    /// List the directory at `rel`. Errors: [`VfsError::NoSuchPath`] (absent),
    /// [`VfsError::NotADirectory`] (a file).
    fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError>;

    /// JOBSCAN (B497): names and kinds only — no size, no mtime. Default = [`read_dir`](Self::read_dir); the UnaFS
    /// arm answers from the directory blob alone (one transaction, no inode read per row).
    fn read_dir_kinds(&self, rel: &str) -> Result<Vec<(String, NodeKind)>, VfsError> {
        Ok(self.read_dir(rel)?.into_iter().map(|e| (e.name, e.kind)).collect())
    }

    /// MEMROOM (SBRKCEIL D1, CONDITIONS-R3 8): the `PATH_R_LIST` wire window of the directory `rel` from byte `off`,
    /// at most `cap` bytes, into `out` (reserved once, fallibly). The default body (every backend today) charges
    /// the heap pool `3 x` the directory's own size (`What::List`; refused = `-ENOMEM`, said) BEFORE reading, then
    /// streams [`read_dir_kinds`](Self::read_dir_kinds) through [`ListWindow`] — no whole-listing byte copy. A
    /// backend that can visit its entries one at a time overrides it and feeds [`ListWindow`] directly.
    fn list_window(&self, rel: &str, off: u64, cap: usize, out: &mut Vec<u8>) -> Result<(), VfsError> {
        let size = self.stat(rel).map(|s| s.size).unwrap_or(0);
        let g = crate::usermem::ask(crate::usermem::Ask { slot: crate::usermem::caller_slot(), pool: crate::usermem::Pool::Heap, bytes: size.saturating_mul(3), kernel_extra: 0, limit: u64::MAX, what: crate::usermem::What::List })
            .map_err(|r| { let _ = crate::usermem::refuse(r); VfsError::Backend("nomem") })?;
        let r = self.read_dir_kinds(rel).and_then(|ents| {
            let mut w = ListWindow::new(off, cap, out)?;
            for (name, kind) in ents.iter() {
                if w.push(name, *kind) {
                    break;
                }
            }
            Ok(())
        });
        crate::usermem::cancel(g);
        r
    }

    /// Metadata for the node at `rel`.
    fn stat(&self, rel: &str) -> Result<Stat, VfsError>;

    /// Read up to `len` bytes from the file at `rel` starting at `offset`.
    /// [`VfsError::IsADirectory`] if `rel` is a directory.
    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError>;

    /// The ACL check that composes into `SYS_OPEN`. Permit → `Ok(())`; refuse →
    /// [`VfsError::Denied`]. Native volumes consult the per-object owner/grants
    /// ACL; foreign volumes apply the volume-level mount capability uniformly
    /// (see the module note and doc §5).
    fn authorize_read(&self, rel: &str, principal: &str) -> Result<(), VfsError>;

    /// open-for-read = authorize, then hand back the stat the caller turns into
    /// a file descriptor. The default composition is the whole open contract:
    /// **authorize first**, then stat — so a denied principal never learns a
    /// file's size or even its existence-as-file. Backends should not override
    /// this ordering.
    fn open_read(&self, rel: &str, principal: &str) -> Result<Stat, VfsError> {
        self.authorize_read(rel, principal)?;
        self.stat(rel)
    }

    /// PATHAUTH3 (SR10257): open-for-read AND read, on ONE resolved object — authorize, stat, then up to `len` bytes
    /// from `off` (none when the object is a directory or larger than `max_size`). A backend that can resolve once
    /// (native: one inode id under one hold) overrides this so no rename between the check and the read can hand the
    /// caller another object. The default composes the path verbs (a backend whose objects a ring-3 rename cannot swap).
    fn read_as(&self, rel: &str, principal: &str, off: u64, len: usize, max_size: u64) -> Result<(Stat, Vec<u8>), VfsError> {
        let st = self.open_read(rel, principal)?;
        if st.kind == NodeKind::Dir || st.size > max_size || off >= st.size || len == 0 {
            return Ok((st, Vec::new()));
        }
        let b = self.read(rel, off, ((st.size - off) as usize).min(len))?;
        Ok((st, b))
    }

    // --- Write surface (VFS-2) -------------------------------------------------
    //
    // The mutating half of the open contract the design doc (§2) shaped and
    // deferred. It mirrors the read side's discipline: a `authorize_write` ACL
    // check that the mutating verbs compose FIRST, then act — so a principal
    // without the write right never mutates (and, for `create`, never learns
    // whether the name was free). The default bodies make the surface *opt-in*:
    // a backend that exposes no mutation (the witness mock, a future read-only
    // adapter) inherits [`VfsError::Unsupported`] for every verb and needs no
    // change. The doc's op naming is honored — `create` / `write` / `unlink`,
    // plus `truncate` (VFS-2's brief) — and no new shape is invented.

    /// The WRITE-side ACL check, the mutating twin of [`authorize_read`]. Permit
    /// → `Ok(())`; the principal lacks the write right → [`VfsError::Denied`].
    ///
    /// Native volumes consult the per-object owner/grants ACL for the WRITE
    /// right (`CAP_WRITE`); foreign (FAT) volumes apply the volume-level mount
    /// capability — but write is **never** granted by the world-**readable**
    /// posture (a stick mounted for reading is not thereby writable): only the
    /// volume principal and kernel authority may write a foreign volume.
    ///
    /// [`authorize_read`]: VfsBackend::authorize_read
    fn authorize_write(&self, _rel: &str, _principal: &str, _want: pathauth_core::Want) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// QUARRYPRINCIPAL C10 (SR10298): asked only by a person's `pathauth::Actor`, never for a program: may this person change
    /// (or make) `rel` on a volume whose mount writes as the kernel only (`pathauth_core::desk_fat_write`)? `false`:
    /// [`authorize_write`](Self::authorize_write) alone answers.
    fn desk_write(&self, _rel: &str, _principal: &str) -> bool {
        false
    }

    /// Create a new node (`NodeKind::File` or `NodeKind::Dir`) at `rel`. The
    /// parent directory must exist; the leaf must not (a backend may reject an
    /// existing name with [`VfsError::Backend`]). Returns the new node's stat.
    /// Implementors authorize the write FIRST (via [`authorize_write`]).
    ///
    /// [`authorize_write`]: VfsBackend::authorize_write
    fn create(&self, _rel: &str, _kind: NodeKind, _principal: &str) -> Result<Stat, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Write `data` to the file at `rel` starting at `offset`, growing the file
    /// (allocating storage) as needed. `offset` may not exceed the current size
    /// (no sparse holes). Returns the number of bytes written. Implementors
    /// authorize the write FIRST.
    fn write(&self, _rel: &str, _offset: u64, _data: &[u8], _principal: &str) -> Result<usize, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Set the file at `rel` to exactly `size` bytes. Growing zero-extends;
    /// `size == current` is a no-op; truncation to `0` is supported. An in-place
    /// *shrink* to a non-zero size is [`VfsError::Unsupported`] this arc (neither
    /// backend carries a shrink primitive). Implementors authorize FIRST.
    fn truncate(&self, _rel: &str, _size: u64, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Remove the file at `rel`. A directory is refused with
    /// [`VfsError::IsADirectory`] (directory removal is a separate verb).
    /// Implementors authorize the write FIRST.
    fn unlink(&self, _rel: &str, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    } fn replace(&self, _rel: &str, _data: &[u8], _principal: &str, _opts: ReplaceOpts) -> ReplaceAnswer { ReplaceAnswer::kept(VfsError::Unsupported, Order::IssueOrderOnly) } fn fat_source(&self) -> Option<crate::fs::fat::BlockSource> { None } // FATREPLACE (SR10253): the whole-file replace (default: Kept(Unsupported), nothing touched) and the FAT source key of the composite hold — EVERY wrapper of a FAT backend must forward `fat_source` (RemFat does). LINE-NEUTRAL fold

    // --- VFSROUTE (orin 17) ----------------------------------------------------
    //
    // The six operations a SHELL FILE VERB needs that VFS-2 did not shape, added
    // because the verbs that needed them were reaching around the trait to get
    // them: `mv` called `fat::rename_entry`/`move_entry` and `unafs::rename`
    // directly, `rmdir`/`rm -r` called `fat::remove_dir`, `setfattr` called
    // `unafs::remove_attribute`, and every write verb re-derived the read-only
    // question from `fat::BlockSource::write_veto` at the call site. Each is a
    // question about A VOLUME, so each belongs to the volume's backend.
    //
    // All six default to a refusal, so a backend that cannot do one says so in
    // the type system and the verb PRINTS that refusal — the rule this arc is
    // built on: a backend that cannot perform an operation returns a typed error,
    // never a silent fall-through to some other filesystem.

    /// Why this volume refuses ordinary file mutation, or `None` if it accepts it.
    ///
    /// The trait-level twin of [`crate::fs::fat::BlockSource::write_veto`], hoisted so a caller can
    /// ask BEFORE it starts a multi-step verb (`write`'s delete-then-recreate, `mv`'s relink) and
    /// get a whole answer instead of a half-finished mutation and an opaque I/O error several
    /// sectors in. The default is a refusal: a backend exposes a write surface by opting in.
    fn write_veto(&self) -> Option<&'static str> {
        Some("this volume exposes no write surface")
    }

    /// Rename or move the node at `from_rel` to `to_rel` WITHIN this volume (both
    /// paths are already volume-relative, so a cross-volume move never reaches a
    /// backend — the mount table refuses it). An existing `to_rel` is refused with
    /// [`VfsError::Backend`]`("exists")`, the spelling [`create`](VfsBackend::create)
    /// already uses. Implementors authorize the write FIRST.
    fn rename(&self, _from_rel: &str, _to_rel: &str, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// UNAFSPERMIT (SR10262, L4): make `data` the whole contents of the EXISTING file at `rel`, keeping the object: its id, its
    /// attributes and its kept versions, the replaced contents becoming the newest one. All or nothing: any error leaves the old
    /// contents. Default `Unsupported` (FAT keeps none of these).
    fn replace_contents(&self, _rel: &str, _data: &[u8], _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// UNLINKRING-SAVE (SR10262): [`rename`](VfsBackend::rename) that may land on an existing FILE, which it replaces in one step:
    /// the moved file inherits the replaced one's kept versions, and its contents as the newest when `keep` says so ([`Keep`]). `who` is the person
    /// asking: they must be able to READ the replaced file, whose history they would otherwise come by. An error leaves both
    /// files. FAT keeps no versions, so `who` and `keep` say nothing there. Default `Unsupported`.
    fn rename_over(&self, _from_rel: &str, _to_rel: &str, _principal: &str, _who: &str, _keep: Keep) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// UNLINKRING-SAVE (SR10262, review N3): [`write`](VfsBackend::write) by a PROGRAM ([`Keep::Program`]). `spent` is the open's
    /// own flag: a version is kept only while it is false, and keeping one sets it. Default: this volume keeps none.
    fn write_by_program(&self, rel: &str, offset: u64, data: &[u8], principal: &str, _spent: &AtomicBool) -> Result<usize, VfsError> {
        self.write(rel, offset, data, principal)
    }

    /// [`truncate`](VfsBackend::truncate), as [`write_by_program`](VfsBackend::write_by_program).
    fn truncate_by_program(&self, rel: &str, size: u64, principal: &str, _spent: &AtomicBool) -> Result<(), VfsError> {
        self.truncate(rel, size, principal)
    }

    /// How many earlier versions of the file at `rel` are kept (0 on a volume that keeps none).
    fn version_count(&self, _rel: &str) -> usize {
        0
    }

    /// Remove the EMPTY directory at `rel`. A file is [`VfsError::NotADirectory`];
    /// a non-empty directory is [`VfsError::Backend`]`("not-empty")`; the volume
    /// root is never removable ([`VfsError::IsADirectory`]). Implementors
    /// authorize the write FIRST.
    ///
    /// The native UnaFS backend deliberately does NOT implement this: the crate
    /// has no directory removal at all (`unlink` returns `IsADirectory`
    /// unconditionally), so it inherits the default and `rmdir /SOMEDIR` on the
    /// native volume prints an honest `-ENOTSUP` instead of silently deleting
    /// something on the FAT volume — which is exactly what the pre-VFSROUTE verb
    /// did.
    fn remove_dir(&self, _rel: &str, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Drop one typed attribute (`key`) from the object at `rel`. FAT carries no
    /// typed attributes, so the FAT backend inherits the default refusal and
    /// `setfattr -x k /boot/F` says so rather than pretending to succeed.
    fn remove_attr(&self, _rel: &str, _key: &str, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    // --- ATTRSURF (B299) — the typed-attribute surface ---------------------------------------
    //
    // Four verbs over [`AttrValue`], each a refusal by default so FAT (and any backend with no
    // typed attributes) answers `Unsupported` -> `-ENOTSUP` in the type system, as `remove_attr`
    // already does. Implementors authorize FIRST: read for get/list/query, write for set.

    /// Set (create or replace) the typed attribute `key` on the object at `rel`.
    fn set_attr(&self, _rel: &str, _key: &str, _value: AttrValue, _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// ATTRCOLUMNS (rmbp-ledger B402): set several typed attributes (`None` = remove that key) on the object at
    /// `rel` in ONE transaction where the volume has one — a sniffer's facts with `una:type`, an inline edit with
    /// its change time. Default `Unsupported` (FAT carries no typed attributes).
    fn set_attrs(&self, _rel: &str, _kv: &[(String, Option<AttrValue>)], _principal: &str) -> Result<(), VfsError> {
        Err(VfsError::Unsupported)
    }

    /// BOOT80 (rmbp B350): create `files` — each a name plus its typed attributes, no data — under the
    /// directory at `rel` in ONE transaction where the volume has one (UnaFS's `create_files_batch`:
    /// one root flip instead of a flip per create and per attribute). Returns how many were created.
    /// Default `Unsupported`: the caller falls back to per-object `create` + `set_attr`.
    fn create_files_batch(&self, _rel: &str, _files: Vec<(String, Vec<(String, AttrValue)>)>, _principal: &str) -> Result<usize, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Read one typed attribute. An absent key is [`VfsError::Backend`]`("no-attr")` (`-ENODATA`).
    fn get_attr(&self, _rel: &str, _key: &str, _principal: &str) -> Result<AttrValue, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Every typed attribute on the object at `rel`, sorted by key.
    fn list_attrs(&self, _rel: &str, _principal: &str) -> Result<Vec<(String, AttrValue)>, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// Run an attribute query (the crate's grammar: `k == v`, `!=`, `>`, `<`,
    /// `similarity(k, [..]) > t`, ` AND k == "s"` filters) over THIS volume. Returns
    /// `(object id, volume-relative path)`; a hit `principal` may not read is dropped, not shown.
    fn query(&self, _expr: &str, _principal: &str) -> Result<Vec<(u64, String)>, VfsError> {
        Err(VfsError::Unsupported)
    }

    /// MEMROOM (SBRKCEIL D3, CONDITIONS-R3 1): [`query`](Self::query) stopping at `limit` readable hits; `(hits,
    /// more)`, `more` = a further hit exists. The default asks `query` and cuts (a backend whose query can grow with
    /// stored data overrides it, as UnaFS does).
    fn query_limited(&self, expr: &str, principal: &str, limit: usize) -> Result<(Vec<(u64, String)>, bool), VfsError> {
        let mut v = self.query(expr, principal)?;
        let more = v.len() > limit;
        v.truncate(limit);
        Ok((v, more))
    }

    /// The volume's total capacity in bytes, when the medium publishes one.
    /// `None` is an honest "this backend does not know", which `df` renders as a
    /// dash — never a fabricated figure.
    fn volume_bytes(&self) -> Option<u64> {
        None
    }

    /// One line of the volume's own geometry/identity, for the `mount` listing —
    /// the backend describing ITSELF, which is the only layer that can. `None`
    /// means the backend publishes no description and the listing prints the
    /// prefix + name + access it already knows.
    fn describe(&self) -> Option<String> {
        None
    }

    // --- VOLID (orin 18) -------------------------------------------------------

    /// This volume's IDENTITY — the answer to "are these two mounts the same storage?",
    /// which is the only question [`MountTable::same_volume`] and [`MountTable::rename`]
    /// ever wanted.
    ///
    /// **Deliberately NOT the volume name.** A name is an argument the mount site typed;
    /// identity is a fact about the medium. One machine binds ONE volume at SEVERAL
    /// prefixes — BOOTROOT's `shell::vfs_mount_table` binds the disk the kernel was found
    /// on at `/`, `/boot` and `/apps` — and the retired ROOTFS bind that first exposed this
    /// typed the same card `"card"` at `/` and `"fat"` at `/boot`. A name comparison calls
    /// one medium two volumes (and, worse, two media one volume),
    /// refusing `mv /A.TXT /boot/B.TXT` as "cross-volume" when it is a plain in-volume
    /// relink (rmbp 15, condition C1). That is the inverse of the pointer comparison the
    /// name replaced, arriving through the other door: a pointer is too FINE (two adapters
    /// over one medium split), and a name is wrong in BOTH directions (one medium may be
    /// typed two names; two media may be typed one). The pointer test survives as a FLOOR
    /// inside [`same_storage`] — never as the answer — because it is at least never wrong
    /// when it says YES.
    ///
    /// A backend answers with something ALIASING CANNOT BREAK: whatever it actually reads
    /// through, and WHICH FILESYSTEM it reads it as.
    ///
    /// # IDENTITY IS OVER (DEVICE, FILESYSTEM) — NEVER THE DEVICE ALONE
    ///
    /// The device alone is not identity, and the case that proves it is the Pi: it mounts
    /// the native UnaFS volume at `/` and the FAT program volume at `/boot`, and BOTH live on
    /// the one physical card — `drivers/emmc2.rs` sizes the UnaFS volume from the same card
    /// that [`crate::fs::fat::BlockSource::Default`] reads. An id derived from the block
    /// source alone would call those two mounts one volume and admit `mv /X.TXT /boot/X.TXT`,
    /// relinking an UnaFS inode into a FAT directory — the C1 failure reproduced one layer
    /// further down. So every implementor mixes a DOMAIN TAG naming its filesystem BEFORE it
    /// mixes anything about the medium, and two different filesystems are unequal by
    /// construction whatever they sit on. [`volid_mix`] and [`VOLID_SEED`] are the shared
    /// derivation.
    ///
    /// # WHY IT IS REQUIRED, AND WHY IT RETURNS `Option`
    ///
    /// **No default body.** For a MUTATING method a default of `Err(Unsupported)` is the
    /// safe direction, and this trait takes it six times above. For an IDENTITY the
    /// instinct inverts: a constant default would make every backend that did not override
    /// it the SAME volume as every other — the corrupting direction, and the one answer a
    /// rename must never get wrong. A default derived from the name is no better, since
    /// that comparison IS C1. So the compiler asks each implementor the question instead.
    ///
    /// `None` is the honest "I cannot establish this volume's identity", and it means
    /// **NEVER EQUAL TO ANYTHING, INCLUDING ANOTHER `None`** — see [`same_storage`]. It is
    /// therefore always safe to answer: refusing a legal move is an inconvenience,
    /// performing an illegal one relinks a directory entry to a name that means nothing on
    /// its volume. `Some(id)` is a CLAIM, and equal ids must mean the same bytes.
    ///
    /// A backend still compares equal to ITSELF when it answers `None`: [`same_storage`]
    /// settles object identity first, so `mv /A.TXT /B.TXT` inside one mount never turns
    /// into a spurious cross-volume refusal because the medium was unreadable that instant.
    fn volume_id(&self) -> Option<u64>;
}

/// VOLID (orin 18): are these two mounts THE SAME STORAGE? The one place the identity
/// contract is interpreted — [`MountTable::same_volume`] (what `mv` prints) and
/// [`MountTable::rename`] (what `mv` enforces) both call it, so the two cannot drift.
///
/// Two rules, in order:
///
/// 1. **The same backend object is the same storage**, unconditionally. This is the old
///    pointer comparison kept as a FLOOR rather than as the rule: a pointer test is too
///    fine to BE the answer (two adapters over one medium are one volume and compare
///    unequal), but it is never wrong in the TRUE direction — one object reads one medium.
///    It makes the relation reflexive, and it is what keeps a backend that answers `None`
///    usable within its own mount.
/// 2. Otherwise `Some(a) == Some(b)`. `None` on either side is NOT equal — including
///    `None` vs `None`, which is two backends that each said "I cannot tell", the weakest
///    possible ground on which to relink a directory entry.
pub fn same_storage(a: &dyn VfsBackend, b: &dyn VfsBackend) -> bool {
    if core::ptr::addr_eq(a as *const dyn VfsBackend, b as *const dyn VfsBackend) {
        return true;
    }
    match (a.volume_id(), b.volume_id()) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// VOLID (orin 18): FNV-1a (64-bit) — the whole of the id derivation. No allocation, no
/// state, `const`-evaluable, and total over any byte string, so a backend can mix its
/// domain tag and its own identity bytes without pulling in a hasher.
pub const fn volid_mix(mut h: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// VOLID: the FNV-1a offset basis — the seed every domain tag starts from.
pub const VOLID_SEED: u64 = 0xcbf2_9ce4_8422_2325;

/// One mount: a namespace prefix bound to a backend. The prefix is canonical —
/// it starts with `/`, and (except the root `/`) carries no trailing slash.
#[derive(Clone)] struct Mount { // PATHREADCOST (SR10302): a held table is cloned per ask; the backends are shared
    prefix: String,
    backend: alloc::sync::Arc<dyn VfsBackend>,
}

/// The process-wide namespace: an ordered set of mounts, longest-prefix wins.
///
/// Lifecycle (doc §6): [`mount`](Self::mount) binds a prefix at hot-plug time
/// (the USB stick tonight proves the need), [`unmount`](Self::unmount) removes
/// it on eject. A foreign volume's whole authority is its mount entry, so an
/// unmount is also the revocation of every capability that volume conferred.
#[derive(Clone)] pub struct MountTable {
    mounts: Vec<Mount>, root_busy: bool, // MASKEDBIND (SR10299): no `/` in this table because its volume could not be bound for now
}

impl Default for MountTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MountTable {
    #[cfg(not(feature = "uvc"))] pub const fn new() -> Self {
        Self { mounts: Vec::new(), root_busy: false }
    } #[cfg(feature = "uvc")] pub fn new() -> Self { let mut t = Self { mounts: Vec::new(), root_busy: false }; hotplug_attach(&mut t); t } // PTPCAM (rmbp-ledger B687): with the camera knob every table is built WITH the hot-plug volumes registered at `register_hotplug` (file tail) — a PTP camera's `/volumes/<model>`; knob-off this is the old `const fn`. LINE-NEUTRAL fold: this file's panic Locations are line-pinned.

    /// Bind `backend` at namespace `prefix`. A prefix already present is
    /// replaced (a re-mount). `prefix` is canonicalized: a missing leading `/`
    /// is added and a trailing `/` (other than the bare root) is dropped.
    pub fn mount(&mut self, prefix: &str, backend: Box<dyn VfsBackend>) {
        let prefix = canonical_prefix(prefix);
        self.mounts.retain(|m| m.prefix != prefix);
        self.mounts.push(Mount { prefix, backend: backend.into() });
    }

    /// Remove the mount at `prefix` (hot-unmount / eject). Returns whether one
    /// was present.
    pub fn unmount(&mut self, prefix: &str) -> bool {
        let prefix = canonical_prefix(prefix);
        let before = self.mounts.len();
        self.mounts.retain(|m| m.prefix != prefix);
        self.mounts.len() != before
    }

    /// The names of the mounted volumes' prefixes, for `mount`-style listing.
    pub fn prefixes(&self) -> Vec<&str> {
        self.mounts.iter().map(|m| m.prefix.as_str()).collect()
    }

    /// Resolve an absolute `path` to `(backend, volume-relative path)` by
    /// **longest matching prefix**. A prefix matches only at a path boundary:
    /// `/usb` claims `/usb` and `/usb/...` but never `/usbfoo`. The bare root
    /// `/` claims everything (with the full path as the relative remainder), so
    /// as long as a root mount exists this never returns
    /// [`VfsError::NoSuchVolume`].
    pub fn resolve<'a>(&'a self, path: &'a str) -> Result<(&'a dyn VfsBackend, &'a str), VfsError> {
        let path = if path.is_empty() { "/" } else { path }; if let Some(r) = crate::fs::rootdisk::redirect(self, path) { return r; } // ROOTDISK (B390, R94): `/volumes/UnaOS/…` IS `/…` through the whole table; (ROOTDISK2: the one-image `/apps/LIB` compat is deleted). UNPLUG (B703): a path on a removable volume that LEFT (pull or Eject) is NoSuchVolume (-ENODEV) until the same stick is back, never the root's -ENOENT; idle cost one atomic load — asked AFTER the walk (crawl B 23: only when no mount at `/volumes/<name>` or below claims the path, so a live PTP camera or fixed volume at a departed name still answers). Folded: this file's panic Locations are line-pinned.
        let mut best: Option<&Mount> = None;
        for m in &self.mounts {
            if prefix_claims(&m.prefix, path) {
                match best {
                    Some(b) if b.prefix.len() >= m.prefix.len() => {}
                    _ => best = Some(m),
                }
            }
        }
        if crate::fs::removable::departed(path) && !best.is_some_and(|b| b.prefix.len() > crate::fs::bootdisk::VOLUMES.len() && b.prefix.starts_with(crate::fs::bootdisk::VOLUMES)) { return Err(VfsError::NoSuchVolume); } let m = best.ok_or(if self.root_busy { VfsError::Backend(BUSY) } else { VfsError::NoSuchVolume })?; // crawl B 23: UNPLUG's departed answer, after the walk (LINE-NEUTRAL fold, code first)
        // The volume-relative remainder: strip the prefix. Root ("/") keeps the
        // whole path; a named prefix strips it, leaving "" for the mount point
        // itself or "/rest" below it.
        let rel = if m.prefix == "/" {
            path
        } else {
            &path[m.prefix.len()..]
        };
        Ok((m.backend.as_ref(), rel))
    }

    // --- resolve-then-dispatch conveniences (a consumer's one-call surface) ---

    pub fn read_dir(&self, path: &str) -> Result<Vec<DirEnt>, VfsError> {
        let (b, rel) = self.resolve(path)?;
        crate::fs::perf_op("list", path, || vfs_busy("list", path, || b.read_dir(rel))) // FATFIX M2: measured, not guessed. BUSYKERNEL (SR10235): a storage-busy answer is retried here on aarch64 only (PARK-ARM; x86 asks once, file tail)
    }

    /// JOBSCAN (B497): [`VfsBackend::read_dir_kinds`] at `path` — the count-only listing.
    pub fn read_dir_kinds(&self, path: &str) -> Result<Vec<(String, NodeKind)>, VfsError> {
        let (b, rel) = self.resolve(path)?;
        vfs_busy("list", path, || b.read_dir_kinds(rel))
    }

    pub fn stat(&self, path: &str) -> Result<Stat, VfsError> {
        let (b, rel) = self.resolve(path)?;
        vfs_busy("stat", path, || b.stat(rel))
    }

    pub fn read(&self, path: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        let (b, rel) = self.resolve(path)?;
        crate::fs::perf_op("read", path, || vfs_busy("read", path, || b.read(rel, offset, len))) // FATFIX M2: the launch delay. BUSYKERNEL (SR10235): busy retried here on aarch64 only (file tail)
    }

    /// The unified open-for-read: resolve the namespace, then run the resolved
    /// backend's ACL-composing open. This is the single entry `SYS_OPEN` will
    /// call in a follow-up arc.
    pub fn open_read(&self, path: &str, principal: &str) -> Result<Stat, VfsError> {
        let (b, rel) = self.resolve(path)?;
        vfs_busy("open", path, || b.open_read(rel, principal))
    }

    /// PATHAUTH3 (SR10257): [`VfsBackend::read_as`] — the authorized object's stat and bytes, from one resolution.
    pub fn read_as(&self, path: &str, principal: &str, off: u64, len: usize, max_size: u64) -> Result<(Stat, Vec<u8>), VfsError> {
        let (b, rel) = self.resolve(path)?;
        b.read_as(rel, principal, off, len, max_size)
    }

    // --- write-side resolve-then-dispatch conveniences (VFS-2) ---

    pub fn create(&self, path: &str, kind: NodeKind, principal: &str) -> Result<Stat, VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        crate::fs::ns_bump(b.create(rel, kind, principal)) // NSGEN (SR3) — a new name IS a listing change; bump on success only. ⚠ FOLDED onto the dispatch line that was already here rather than added below it: this file is lexed into the knob-off `kernel8.img` and panic `Location`s embed line numbers (`fs/mod.rs::perf_op`'s rule).
    }

    pub fn write(&self, path: &str, offset: u64, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        crate::fs::ns_bump(b.write(rel, offset, data, principal)) // NSGEN (SR3) — a write that grows a file changes the SIZE a listing prints (`DirEnt::size`), so it is a listing change; same line-neutral fold.
    }

    pub fn truncate(&self, path: &str, size: u64, principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        crate::fs::ns_bump(b.truncate(rel, size, principal)) // NSGEN (SR3) — same fact as `write`, stated by the verb that only ever changes the size; same line-neutral fold.
    }

    /// UNLINKRING-SAVE (SR10262, review N3): a program's write; `spent` belongs to its open ([`VfsBackend::write_by_program`]).
    pub fn write_by_program(&self, path: &str, offset: u64, data: &[u8], principal: &str, spent: &AtomicBool) -> Result<usize, VfsError> {
        let (b, rel) = self.resolve(path)?;
        self.machine_store_wall(b, rel, principal)?;
        crate::fs::ns_bump(b.write_by_program(rel, offset, data, principal, spent))
    }

    /// A program's truncate, as [`write_by_program`](Self::write_by_program).
    pub fn truncate_by_program(&self, path: &str, size: u64, principal: &str, spent: &AtomicBool) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?;
        self.machine_store_wall(b, rel, principal)?;
        crate::fs::ns_bump(b.truncate_by_program(rel, size, principal, spent))
    }

    /// The earlier versions kept of the file at `path`; an unlink releases them with it.
    pub fn version_count(&self, path: &str) -> usize {
        self.resolve(path).map_or(0, |(b, rel)| b.version_count(rel))
    }

    pub fn unlink(&self, path: &str, principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        crate::fs::ns_bump(b.unlink(rel, principal)) // NSGEN (SR3) — a name that vanished is the case a stale cache reports as PRESENT, which is the worse direction; same line-neutral fold.
    }

    // --- VFSROUTE (orin 17): the resolve-then-dispatch surface the shell verbs ask ---

    /// The name of the volume that claims `path` (`"native"`, `"fat"`, `"usb"`, …).
    /// A verb uses it to say WHICH volume answered without knowing what kind of
    /// filesystem that volume is.
    pub fn volume_name(&self, path: &str) -> Result<String, VfsError> {
        // Owned, not borrowed: `resolve` ties the returned reference's lifetime to the PATH's (they
        // share one lifetime parameter so the volume-relative remainder can borrow from it), so a
        // `&str` here would outlive nothing useful. One small allocation per call, at a call site
        // that is about to format a line anyway.
        Ok(self.resolve(path)?.0.volume_name().to_string())
    }

    /// Why the volume claiming `path` refuses mutation, or `None` if it accepts it.
    pub fn write_veto(&self, path: &str) -> Result<Option<&'static str>, VfsError> {
        Ok(self.resolve(path)?.0.write_veto())
    }

    /// Rename or move `from` to `to`. **A cross-volume move is refused here**, in
    /// the ONE place that can see both ends: a backend is handed volume-relative
    /// paths and could not tell that the other end lives on a different volume, so
    /// letting the call through would relink an entry on one volume to a name that
    /// means nothing there. The refusal is [`VfsError::Unsupported`] — the caller
    /// is authorized; the operation has no sound implementation across volumes
    /// (copy-then-delete is a different operation and the operator asks for it by
    /// typing `cp` then `rm`).
    pub fn rename(&self, from: &str, to: &str, principal: &str) -> Result<(), VfsError> {
        self.rename_by(from, to, principal, |b, f, t| b.rename(f, t, principal))
    }

    /// UNLINKRING-SAVE (SR10262): [`rename`](Self::rename) onto a name that may hold a file: [`VfsBackend::rename_over`], behind
    /// the same walls and refusals. `Unsupported` = this volume has no such step, nothing changed.
    pub fn rename_over(&self, from: &str, to: &str, principal: &str, who: &str, keep: Keep) -> Result<(), VfsError> {
        self.rename_by(from, to, principal, |b, f, t| b.rename_over(f, t, principal, who, keep))
    }

    fn rename_by(&self, from: &str, to: &str, principal: &str, op: impl FnOnce(&dyn VfsBackend, &str, &str) -> Result<(), VfsError>) -> Result<(), VfsError> {
        let (bf, relf) = self.resolve(from)?; self.machine_store_wall(bf, relf, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        let (bt, relt) = self.resolve(to)?; self.machine_store_wall(bt, relt, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        if !same_storage(bf, bt) {
            return Err(VfsError::Unsupported);
        }
        if principal != KERNEL_PRINCIPAL && pathauth_core::kernel_only(&bt.on_volume(relt)) {
            foreign_store_refused(bt.volume_name(), &bt.on_volume(relt), principal, "rename"); // F56 (SR10507): on any volume; the receiving folder alone is asked below
            return Err(VfsError::Denied);
        }
        // ONE VOLUME IS NOT ONE ADDRESS SPACE (LAYOUT, orin 18 — rmbp 15's finding B66).
        //
        // This block used to rest on the sentence "both remainders are VOLUME-ROOT-relative by
        // construction (each mount strips its own prefix)" and hand `relt` straight to `bf`. LAYOUT
        // falsified that sentence: [`VfsBackend::mount_root`] lets a mount be rooted at a
        // DIRECTORY, so a remainder is mount-relative, and `/boot` (root `""`) and `/apps`
        // (root `/APPS`) are one volume addressed two ways. Passing the destination's remainder to
        // the source's backend then produced a SILENT WRONG LOCATION that reported success:
        // `mv /boot/A.TXT /apps/B.TXT` wrote `B.TXT` to the volume root (never inside `APPS/`) and
        // `mv /apps/X.ELF /boot/Y.ELF` renamed `APPS/X.ELF` to `APPS/Y.ELF` (the program never left
        // `/apps`). Both ends exist afterwards, so a presence-only check passes on the bug — which
        // is why `layout.mv` asserts ABSENCE from the source as well.
        //
        // The fix is to put both ends in ONE space before the backend is called. Each remainder is
        // lifted to the volume through its OWN mount (`on_volume`), and the pair is then expressed
        // inside whichever of the two mounts can address both: the source's if it can reach the
        // destination (`/boot` → `/apps`), otherwise the destination's if it can reach the source
        // (`/apps` → `/boot`). Both mounts name one volume, so either is a sound executor, and which
        // one executes says NOTHING about who may write: both postures are asked either way, below.
        //
        // Neither can address both (two sibling rooted mounts, `/apps` and a future `/lib`) → the
        // move is genuinely cross-space and is REFUSED BY NAME. Refusing is never corrupting;
        // silently relinking into the wrong directory is.
        //
        // Two shapes were rejected. Refusing whenever the two roots differ is a capability
        // regression — `mv /boot/X /apps/Y` is a legitimate same-volume move that worked before
        // LAYOUT. Making the two-argument backend ops take volume-absolute paths is the structural
        // answer, and it changes the `VfsBackend` contract for every implementor; that is not a
        // change to make under a boot deadline.
        let src_abs = bf.on_volume(relf);
        let dst_abs = bt.on_volume(relt);
        let (b, rf, rt) = if let (Some(rf), Some(rt)) = (
            under_mount_root(bf.mount_root(), &src_abs),
            under_mount_root(bf.mount_root(), &dst_abs),
        ) {
            (bf, rf, rt)
        } else if let (Some(rf), Some(rt)) = (
            under_mount_root(bt.mount_root(), &src_abs),
            under_mount_root(bt.mount_root(), &dst_abs),
        ) {
            (bt, rf, rt)
        } else {
            return Err(VfsError::Backend("cross-mount-root"));
        };
        // TWO MOUNTS, TWO DIFFERENT QUESTIONS — not one question asked twice (rmbp 15's B67, and
        // their withdrawal of the shape that preceded it; orin 19 holds the falsifier).
        //
        // A mount is a POSTURE as much as an address space, so a move that crosses two mounts of one
        // volume must satisfy both. The symmetric-LOOKING form — `bt.authorize_write(relt)` — was
        // implemented and MEASURED RED (`exec-orin18-aclsym`, `MBENCH FAIL 118/119`,
        // `mv: /RELIC3.TXT: -ENOENT`): a rename's DESTINATION DOES NOT EXIST YET, so authorizing the
        // destination PATH asks a backend about an object that is not there. It is backend-specific
        // besides — `FatBackend::authorize_write` ignores its `rel` (posture only), so the call was a
        // no-op on FAT, while `NativeBackend::authorize_write` resolves the path and maps the miss to
        // `NoSuchPath`. That red is kept as the falsifier this shape had to survive.
        //
        // The two questions, stated apart:
        //   - the SOURCE mount is asked about the object that LEAVES it — which exists;
        //   - the DESTINATION mount is asked about the directory that RECEIVES the leaf — because the
        //     leaf does not exist yet. That is already this file's own convention: `NativeBackend::
        //     create` authorizes against the PARENT with the reason written there verbatim.
        //
        // Asked UNCONDITIONALLY, in both directions. Gating them on which mount executes is what let
        // the hole open in the first place, and the executor is an implementation detail of where the
        // pair can be addressed — never a statement about who may write.
        //
        // ⚠ WHAT THE SECOND CALL DOES *TODAY*, stated so a reader does not credit it with more
        // (rmbp 15's B68, measured, and it corrects this commit's own first claim). This function has
        // exactly ONE caller — `shell.rs`'s `mv` — and it passes `SHELL_PRINCIPAL`, which IS
        // `KERNEL_PRINCIPAL`: the shell is the console of the machine, not a tenant. Both authorizers
        // short-circuit on that principal, so for every invocation REACHABLE TODAY the destination
        // call reduces to the existence check `NativeBackend::authorize_write` runs before its ACL.
        // It is a destination-parent EXISTENCE check now and an ACL check the day a non-kernel
        // principal reaches this surface. Both halves are worth having; only one of them can fire,
        // and no fixture driven through the shell verb can exercise the other — a green run through
        // `mv` would prove nothing about the ACL. A witness has to call this seam directly with a
        // non-kernel principal.
        //
        // ⚠ AND IT CAN REFUSE FOR A REASON THAT IS NOT AN ACL (pi 8): `native_write_authz` reads the
        // inode BEFORE it short-circuits on the kernel principal, and a read miss returns `Denied` —
        // so a destination parent that resolves to an id that will not read is INDISTINGUISHABLE
        // from an ACL refusal, kernel principal or not. The root case is the one that would bite
        // (`receiving_dir` yields `""` for a leaf at the mount root, which `native_abs` renders `/`),
        // and it is MEASURED GREEN rather than argued: on the Pi `kernel8-test` leg `/` IS the native
        // UnaFS volume (`:: ls1: /: K3HELLO.TXT K3PAT.BIN apps/ boot/ ::`), `shell.relics.mv` moves a
        // file whose DESTINATION is at that root, and it passes — while `c8eb4038`, which asked about
        // the destination LEAF instead of its parent, is exactly where that same path returned
        // `-ENOENT`. The resolution half is live and proven on the leg that convicted the other shape.
        //
        // ⚠ FAT's new refusal point (rmbp 15): `FatBackend::authorize_write` ignores its `rel` but
        // consults `read_only()` FIRST, so this call refuses a move INTO a read-only mount whose
        // SOURCE is writable. Correct, and unreachable today only because `/boot` and `/apps` are one
        // volume with one posture — which is the same unstated "both mounts share a posture"
        // invariant that produced this defect, now load-bearing in one more place.
        bf.authorize_write(relf, principal, pathauth_core::Want::Modify)?; bf.authorize_write(relf, principal, pathauth_core::Want::Leave(None))?; // PATHAUTH2 (SR10257): and the LEAVING directory (PATHAUTH3 R2.1: Leave, the entry's own row asked of its parent)
        bt.authorize_write(&receiving_dir(relt), principal, pathauth_core::Want::Enter)?;
        crate::fs::ns_bump(op(b, rf, rt)) // NSGEN (SR3) — one bump for a mutation that changes TWO listings (both ends are on one volume by the refusal above, and a consumer only cares that the generation moved); same line-neutral fold.
    }

    /// Do `from` and `to` land on the SAME volume? The question `mv` asks before it decides between
    /// a rename and an honest cross-volume refusal.
    ///
    /// **Compared by [`VfsBackend::volume_id`] — the volume's STORAGE identity — and the difference
    /// is load-bearing (VOLID, orin 18, rmbp 15 condition C1).** A machine may bind ONE volume at
    /// several prefixes, and may name them differently: BOOTROOT binds the found boot disk at `/`,
    /// `/boot` and `/apps`, and the retired ROOTFS bind that exposed this defect typed one Orin card
    /// `"card"` at `/` and `"fat"` at `/boot`. This compared the two NAMES until VOLID and answered
    /// `false` for one physical card, refusing `mv /A.TXT /boot/B.TXT` on exactly the configuration
    /// the render9 boot disk flies. A pointer comparison (the shape before that) fails the same way;
    /// the name merely moved the failure one door over. Identity is a fact about the medium, so the
    /// backend answers it off what it reads through, not off what its mount was called.
    ///
    /// It still errs CONSERVATIVELY: a backend that cannot establish its storage identity answers
    /// `None`, the two mounts read as different volumes, and the rename is refused (`cp` then `rm`
    /// still works). Refusing is never corrupting; the reverse is. [`same_storage`] holds the whole
    /// rule, and [`MountTable::rename`] enforces the same predicate this one reports.
    pub fn same_volume(&self, from: &str, to: &str) -> Result<bool, VfsError> {
        let (bf, _) = self.resolve(from)?;
        let (bt, _) = self.resolve(to)?;
        Ok(same_storage(bf, bt))
    }

    /// VOLID: the storage identity of the volume claiming `path` — the value [`same_storage`]
    /// compares. Exposed so a transcript can PRINT the two ids it is asserting over instead of only
    /// their equality; `None` is the backend's honest "I cannot establish it", never a zero.
    pub fn volume_id(&self, path: &str) -> Result<Option<u64>, VfsError> {
        Ok(self.resolve(path)?.0.volume_id())
    }

    pub fn remove_dir(&self, path: &str, principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        crate::fs::ns_bump(b.remove_dir(rel, principal)) // NSGEN (SR3) — RMDIR (SO18) is the capability that made this seam reachable at all, and SR3's row names it as the mutation Quarry could not see; same line-neutral fold.
    }

    pub fn remove_attr(&self, path: &str, key: &str, principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        b.remove_attr(rel, key, principal)
    }

    /// ATTRSURF: resolve-then-dispatch for the attribute surface.
    pub fn set_attr(&self, path: &str, key: &str, value: AttrValue, principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        b.set_attr(rel, key, value, principal)
    }

    pub fn get_attr(&self, path: &str, key: &str, principal: &str) -> Result<AttrValue, VfsError> {
        let (b, rel) = self.resolve(path)?;
        vfs_busy("attr", path, || b.get_attr(rel, key, principal)) // BUSYACCOUNTS (SR10241): an idempotent read of one row — busy retried here on aarch64 only (file tail)
    }

    /// ATTRCOLUMNS (B402): [`VfsBackend::set_attrs`] on the volume that holds `path` — one transaction.
    pub fn set_attrs(&self, path: &str, kv: &[(String, Option<AttrValue>)], principal: &str) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        b.set_attrs(rel, kv, principal)
    }

    /// BOOT80 (B350): [`VfsBackend::create_files_batch`] on the volume that holds directory `path`.
    pub fn create_files_batch(&self, path: &str, files: Vec<(String, Vec<(String, AttrValue)>)>, principal: &str) -> Result<usize, VfsError> {
        let (b, rel) = self.resolve(path)?; self.machine_store_wall(b, rel, principal)?; // MACHINESTOREKERNELONLY (rmbp-ledger B1174): the machine store's path wall, before any I/O (file tail). LINE-NEUTRAL append, code first
        b.create_files_batch(rel, files, principal)
    }

    pub fn list_attrs(&self, path: &str, principal: &str) -> Result<Vec<(String, AttrValue)>, VfsError> {
        let (b, rel) = self.resolve(path)?;
        vfs_busy("attrs", path, || b.list_attrs(rel, principal)) // BUSYACCOUNTS (SR10241): an idempotent read of one inode's rows — busy retried here on aarch64 only
    }

    /// ATTRSURF: a query over the WHOLE namespace — every mounted volume that answers queries, each
    /// asked ONCE however many prefixes bind it (deduped by [`same_storage`]), its hits re-rooted
    /// under the prefix that reaches them. Hits outside a rooted mount's sub-root are not reachable
    /// at that prefix and are dropped there. `Unsupported` only when NO volume answers.
    pub fn query(&self, expr: &str, principal: &str) -> Result<Vec<(u64, String)>, VfsError> {
        self.query_limited(expr, principal, usize::MAX).map(|(v, _)| v)
    }

    /// MEMROOM (SBRKCEIL D3, CONDITIONS-R3 1): [`query`](Self::query) collecting at most `limit` hits over the whole
    /// namespace; `(hits, more)`. Each volume is asked through `query_limited` for what is still left.
    pub fn query_limited(&self, expr: &str, principal: &str, limit: usize) -> Result<(Vec<(u64, String)>, bool), VfsError> {
        let mut more_any = false;
        let mut out: Vec<(u64, String)> = Vec::new();
        let mut answered = false;
        let mut asked: Vec<&dyn VfsBackend> = Vec::new();
        // Shortest prefix first so a volume bound at `/` and `/x` is reported under `/`.
        let mut order: Vec<&Mount> = self.mounts.iter().collect();
        order.sort_by_key(|m| m.prefix.len());
        for m in order {
            let b = m.backend.as_ref();
            if asked.iter().any(|a| same_storage(*a, b)) {
                continue;
            }
            asked.push(b);
            let left = limit.saturating_sub(out.len());
            let hits = match b.query_limited(expr, principal, left) {
                Ok((h, more)) => { more_any |= more; h }
                Err(VfsError::Unsupported) => continue,
                Err(e) => return Err(e),
            };
            answered = true;
            let root = b.mount_root();
            for (id, vpath) in hits {
                let rest = if root.is_empty() {
                    vpath.as_str()
                } else {
                    match vpath.strip_prefix(root) {
                        Some(r) if r.is_empty() || r.starts_with('/') => r,
                        _ => continue,
                    }
                };
                let mut p = String::new();
                if m.prefix != "/" {
                    p.push_str(&m.prefix);
                }
                if rest.is_empty() {
                    if p.is_empty() { p.push('/'); }
                } else {
                    if !rest.starts_with('/') { p.push('/'); }
                    p.push_str(rest);
                }
                if limit != usize::MAX && out.try_reserve(1).is_err() {
                    return Err(VfsError::Backend("nomem"));
                }
                out.push((id, p));
            }
        }
        if answered { Ok((out, more_any)) } else { Err(VfsError::Unsupported) }
    }

    /// One row per mount, for the `mount`/`df` listing: `(prefix, volume name,
    /// write veto, capacity, description)`. The verb renders these five facts and
    /// knows nothing else about any volume — which is the whole point.
    #[allow(clippy::type_complexity)]
    pub fn rows(&self) -> Vec<(&str, &str, Option<&'static str>, Option<u64>, Option<String>)> {
        self.mounts
            .iter()
            .map(|m| {
                (
                    m.prefix.as_str(),
                    m.backend.volume_name(),
                    m.backend.write_veto(),
                    m.backend.volume_bytes(),
                    m.backend.describe(),
                )
            })
            .collect()
    }
}

/// Canonicalize a mount prefix: ensure a leading `/`, drop a trailing `/`
/// (keeping the bare root `/`).
fn canonical_prefix(prefix: &str) -> String {
    let mut p = if prefix.starts_with('/') {
        prefix.to_string()
    } else {
        let mut s = String::from("/");
        s.push_str(prefix);
        s
    };
    while p.len() > 1 && p.ends_with('/') {
        p.pop();
    }
    p
}

/// Does `prefix` claim `path`, matching only at a component boundary? The root
/// `/` claims everything; a named prefix claims itself and its descendants.
fn prefix_claims(prefix: &str, path: &str) -> bool {
    if prefix == "/" {
        return true;
    }
    if !path.starts_with(prefix) {
        return false;
    }
    // Boundary: the char after the prefix must be a separator or end-of-path,
    // so "/usb" does not claim "/usbfoo".
    match path.as_bytes().get(prefix.len()) {
        None => true,
        Some(b'/') => true,
        _ => false,
    }
}

/// Split a volume-relative path into its non-empty components. `""`/`"/"` give
/// an empty iterator (the volume root). Shared by the backend adapters so their
/// walk logic is identical.
fn components(rel: &str) -> impl Iterator<Item = &str> {
    rel.split('/').filter(|c| !c.is_empty())
}

/// LAYOUT (orin 18): express the VOLUME-relative `abs` as a remainder inside a mount rooted at
/// `root`, or `None` when `abs` lies OUTSIDE that mount's address space. The inverse of
/// [`VfsBackend::on_volume`], and the second half of [`MountTable::rename`]'s translation.
///
/// The root is matched case-insensitively, like every other FAT lookup here (`/APPS` and `/apps`
/// name one directory), and at a PATH BOUNDARY — a mount rooted at `/APPS` claims `/APPS` and
/// `/APPS/…` but never `/APPSTORE/…`, the same boundary rule [`prefix_claims`] applies to namespace
/// prefixes. `abs` equal to the root is the mount point itself and yields `""`, which every write
/// verb already refuses as [`VfsError::IsADirectory`].
fn under_mount_root<'a>(root: &str, abs: &'a str) -> Option<&'a str> {
    if root.is_empty() {
        return Some(abs); // the volume root addresses the whole volume
    }
    if abs.len() < root.len()
        || !abs.is_char_boundary(root.len())
        || !abs[..root.len()].eq_ignore_ascii_case(root)
    {
        return None;
    }
    match abs.as_bytes().get(root.len()) {
        None => Some(""),                       // `abs` IS the mount point
        Some(b'/') => Some(&abs[root.len()..]), // a name beneath it
        Some(_) => None,                        // `/APPSTORE` merely starts with `/APPS`
    }
}

/// The mount-relative DIRECTORY that will RECEIVE the leaf named by `rel`: `rel` minus its last
/// component, and `""` — the mount point itself — when the leaf sits directly under the mount root.
///
/// **The destination side of [`MountTable::rename`]'s ACL question, and it is a DIFFERENT question
/// from the source side's.** The source names an object that exists and can be authorized directly;
/// the destination names one that does not exist yet, so the mount is asked about the directory it
/// will be planted in. This is not a new convention: `NativeBackend::create` authorizes against the
/// parent for exactly this reason, written there verbatim — the leaf does not exist yet. (Plain
/// backticks, not an intra-doc link: that type is `cfg(target_arch = "aarch64")` and the link would
/// dangle on the x86 build of this same file.)
///
/// The output form is [`VfsBackend::on_volume`]'s (`/`-led components, empty for the root), which
/// `native_abs` renders as `/` and the FAT adapter ignores entirely.
///
/// ACLSYM (orin 19): `pub(crate)` so the witness can assert this mapping as a VALUE. `crate::shell`'s
/// `vfs.aclsym.dir` leg pins all four shapes — `/APPS/X.ELF` → `/APPS`, `/X.TXT` → `""`, `""` → `""`,
/// `/A/B/C` → `/A/B` — which is what stops the "the leaf does not exist yet" decision above from
/// rotting into a silent identity function. It is pure and touches no medium, so that leg has no
/// skip branch on any board the TSTE battery reaches (the Pi bare-metal gate and the x86 gate —
/// measured; `./arroyo test-arm` reaches the battery on neither arc's watch).
pub(crate) fn receiving_dir(rel: &str) -> String {
    let mut comps: Vec<&str> = components(rel).collect();
    comps.pop();
    let mut s = String::new();
    for c in comps {
        s.push('/');
        s.push_str(c);
    }
    s
}

// =========================================================================================
// Adapters — thin glue over the EXISTING backends. Neither FS is rewritten; each adapter
// wraps that backend's public mount API and translates its DirEntry/Inode/error into the
// VFS trait's neutral types.
// =========================================================================================

/// FAT backend adapter (arch-neutral: FAT runs on both x86 and aarch64).
///
/// FAT carries no owners, so this adapter holds the volume's ACL posture: the
/// `principal` a mount conferred and whether the volume is world-readable. It
/// re-mounts through [`crate::fs::fat::mount_source`] per call (the same
/// stateless posture the shell's FAT commands already use — a swapped card is
/// picked up on the next access).
///
/// VFS-3: the adapter is parametrized by the block [`crate::fs::fat::BlockSource`]
/// it mounts through, so ONE `MountTable` can carry BOTH FAT volumes the Pi
/// exposes at once — the SD boot partition ([`Default`](crate::fs::fat::BlockSource::Default),
/// at `/boot`) and the hot-plugged USB stick ([`Usb`](crate::fs::fat::BlockSource::Usb),
/// at `/usb`) — each reaching its own device.
///
/// USBFALL F3 (was PIUSB-27): a `Usb`-sourced mount is **no longer read-only by
/// construction**. USB-WRITE routed `fat::write_sector`'s `Usb` arm to the verified
/// BOT WRITE(10) path, and [`FatBackend::read_only`] reports `false` for the `Usb`
/// source on aarch64 (and for `Default` whenever the block layer will accept its
/// writes — see USBFALL F1 there) — so FAT/dir/data writes DO reach the stick and the
/// adapter passes write verbs through rather than refusing them. The residual cost
/// is documented on `fat::with_fat_lock` (a `Usb` sector RMW is held under masked
/// IRQs for the BOT deadline, not for a polled transfer).
pub struct FatBackend {
    /// NATIVEFILE: this is the volume as seen from a folder somebody holds; `root` is the path that has now.
    held: Option<Box<folderat::HeldFat>>,
    volume: String,
    /// The volume principal every object on this foreign volume inherits.
    principal: String,
    /// When true, any principal may read (a world-readable mount, e.g. the boot
    /// USB stick); else only the volume principal and kernel authority.
    world_readable: bool,
    /// VFS-3: which block device this volume mounts through. `Default` = the
    /// globally-registered device (SD on the Pi); `Usb` = the USB stick read
    /// directly through xHCI (read-only, PIUSB-27).
    source: crate::fs::fat::BlockSource,
    /// LAYOUT (orin 18): the volume-relative DIRECTORY this mount exposes as its root — `""` for
    /// the volume root (every mount before this arc), `"/APPS"` for the `/apps` program mount,
    /// which is the ESP's `APPS/` directory bound at its own prefix. Every `rel` the trait hands
    /// this backend is prefixed with it before the FAT walk (see [`VfsBackend::on_volume`], which
    /// reads it through [`VfsBackend::mount_root`]), so a consumer of `/apps/VUG.ELF` reaches
    /// `APPS/VUG.ELF` on the medium and can never reach above the directory. Set only by
    /// [`FatBackend::rooted`].
    root: String,
    /// PATHAUTH (LEDGER SR10251): this mount IS the boot FAT (the volume the kernel was found on), so a read by any
    /// principal but the kernel's follows the boot FAT's posture (`pathauth_core::boot_fat_read`: the kernel-only set,
    /// the descriptor owner rows, the public trees, a home is its user's) instead of the world-readable mount
    /// capability. Set only by [`FatBackend::boot_volume`], at the boot mounts.
    boot: bool,
}

impl FatBackend {
    /// PATHAUTH (LEDGER SR10251): mark this mount as the boot FAT (see the `boot` field).
    pub fn boot_volume(mut self) -> Self {
        self.boot = true;
        self
    }

    /// PATHAUTH (LEDGER SR10251): a read of `rel` on the boot FAT by `principal` (never the kernel's). The volume path
    /// (every alias of the volume reaches the same one), whether it names a directory, and the descriptor surface's own
    /// owner-row answer for that principal, into the one pure posture. A refusal says why, once per reason per boot.
    fn boot_read(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        let vol = self.on_volume(rel);
        let vol = if vol.is_empty() { String::from("/") } else { vol };
        let is_dir = if !pathauth_core::needs_kind(&vol) {
            false // the verdict does not depend on it: no extra walk on the common reads
        } else {
            match self.stat(rel) {
                Ok(st) => st.kind == NodeKind::Dir,
                Err(VfsError::NoSuchPath) => false,
                Err(e) => return Err(e),
            }
        };
        let row = crate::fs::pathauth::owner_row(self.source, &vol, principal);
        let v = crate::fs::pathauth::home_gate(pathauth_core::boot_fat_read(&vol, is_dir, principal, row), principal); // review B2 (SR10269): an unverified home is not granted by name
        if v.permitted() {
            return Ok(());
        }
        crate::fs::pathauth::say_refused(&vol, principal, v.reason());
        Err(VfsError::Denied)
    }

    /// Mount a FAT volume into the VFS with an explicit ACL posture, reading
    /// through the globally-registered block device
    /// ([`Default`](crate::fs::fat::BlockSource::Default) — the SD boot partition
    /// on the Pi). Writable (the boot FAT).
    pub fn new(volume: &str, principal: &str, world_readable: bool) -> Self {
        Self {
            volume: volume.to_string(),
            principal: principal.to_string(),
            world_readable,
            source: crate::fs::fat::BlockSource::Default,
            root: String::new(),
            boot: false,
            held: None,
        }
    }

    /// VFS-3: mount the hot-plugged USB FAT stick into the VFS, read through the
    /// xHCI [`Usb`](crate::fs::fat::BlockSource::Usb) source — the mount `ls /usb`
    /// and the `/fs/usb` HTTP route used. World-readable (its
    /// contents are meant to be read) and **writable** since USB-WRITE: the
    /// write verbs route to the verified BOT WRITE(10) path (`write_block_usb`,
    /// MISSION RMW+restore witnessed), which superseded the PIUSB-27 guard.
    ///
    /// ⚠ **HOMESOIL (orin 22): `vfs_mount_table` no longer calls this.** `/usb` is now one instance
    /// of the general home-soil rule — every enumerated non-root disk gets an indexed, bus-named
    /// point with its SOURCE's own posture — so `fs::bootdisk::bind` builds it through
    /// [`FatBackend::new_source`], which is this constructor with the source spelled out instead of
    /// baked in. The posture is identical (`Usb`'s `write_veto` is `None` either way), which is
    /// what made the fold safe on the Pi. Kept, not deleted: it is the honest one-argument spelling
    /// for a caller that means the stick and nothing else.
    pub fn new_usb(volume: &str, principal: &str) -> Self {
        Self {
            volume: volume.to_string(),
            principal: principal.to_string(),
            world_readable: true,
            source: crate::fs::fat::BlockSource::Usb,
            root: String::new(),
            boot: false,
            held: None,
        }
    }

    /// VFS-3/USB-WRITE: is this a read-only mount? Both current sources have a
    /// verified write path (`Default` = SD, `Usb` = BOT WRITE(10) with the
    /// MISSION RMW+restore witness), so neither is read-only *by construction*;
    /// a future source without a verified write path returns true here.
    ///
    /// USBFALL F1: a `Default` mount is additionally read-only *by condition* when
    /// the block layer would refuse its writes — i.e. on Pi bare-metal with no SD
    /// registered, where `write_block` fails closed rather than substituting the
    /// USB stick. Without this the boot LOOKED writable and every write failed
    /// late with an opaque `Io`; now the mount answers honestly up front and the
    /// VFS write verbs return `Unsupported` ("read-only volume") before touching
    /// the block path. Byte-inert on a healthy SD boot (`default_writable()` is
    /// true before the first mount) and on every non-`baremetal` target, where
    /// `default_writable()` is a constant `true`. `Usb` is unaffected: it reaches
    /// the stick through its own `write_block_usb` handle, which the F1 guard
    /// deliberately does not gate.
    ///
    /// FATVERB: this is now a FORWARD, not a second copy. It used to carry its own `match` over
    /// the source, and the shell's write gate carried another — two predicates for one question,
    /// free to drift, on a target where the `Default` arm is the difference between a write that
    /// lands and a write that fails closed several sectors in. `BlockSource::write_veto` is the
    /// single definition; the VFS reports its presence as a boolean and the shell prints its text.
    pub(crate) fn read_only(&self) -> bool { // HOMESOIL (orin 22): `pub(crate)` on the SAME LINE (no line moves) so `fs::bootdisk` can print `rw=` from the SAME sample that built the mount, instead of re-deriving the posture at a second site — which is the drift `write_veto` was made the one definition to end.
        self.source.write_veto().is_some() || crate::fs::bootfat::unchosen_veto(self.source).is_some()
    }

    /// LAYOUT (orin 18): bind this mount's root at `dir` — a volume-relative directory such as
    /// `/APPS` — instead of the volume root. The directory need not exist at mount time (the
    /// path is walked per operation and a missing directory answers `NoSuchPath` on first use, which
    /// is the honest answer for a card staged before this layout). Case-insensitive on the walk,
    /// like every other FAT lookup here, so `/APPS` and `/apps` name the same directory.
    pub fn rooted(mut self, dir: &str) -> Self {
        let mut root = String::new();
        for c in components(dir) {
            root.push('/');
            root.push_str(c);
        }
        self.root = root;
        self
    }

    /// LAYOUT: [`resolve_entry`](Self::resolve_entry) from this mount's root.
    fn entry(&self, fs: &crate::fs::fat::FatFs, rel: &str)
        -> Result<Option<crate::fs::fat::DirEntry>, VfsError> {
        match &self.held {
            Some(_) => Self::resolve_entry_from(fs, self.start(), rel),
            None => Self::resolve_entry(fs, &self.on_volume(rel)),
        }
    }

    /// LAYOUT: [`resolve_parent`](Self::resolve_parent) from this mount's root. The mount point
    /// itself has no leaf from the consumer's point of view whatever the root is, so an empty
    /// `rel` is refused as [`VfsError::IsADirectory`] BEFORE the root is prepended — otherwise a
    /// `create("")` on `/apps` would resolve to "create `APPS` in the volume root".
    fn parent(&self, fs: &crate::fs::fat::FatFs, rel: &str) -> Result<(u32, String), VfsError> {
        if components(rel).next().is_none() {
            return Err(VfsError::IsADirectory);
        }
        match &self.held {
            Some(_) => Self::resolve_parent_from(fs, self.start(), rel),
            None => Self::resolve_parent_from(fs, 0, &self.on_volume(rel)),
        }
    }

    /// Resolve a volume-relative path to its FAT directory entry by walking the
    /// directory tree from the root through the public `FatFs` surface. Returns
    /// the entry, or `None` for the volume root (which has no entry of its own).
    fn resolve_entry(
        fs: &crate::fs::fat::FatFs,
        rel: &str,
    ) -> Result<Option<crate::fs::fat::DirEntry>, VfsError> {
        Self::resolve_entry_from(fs, 0, rel)
    }

    /// [`resolve_entry`](Self::resolve_entry) from the folder at cluster `start` (0: the root). `None`: that folder itself.
    fn resolve_entry_from(fs: &crate::fs::fat::FatFs, start: u32, rel: &str) -> Result<Option<crate::fs::fat::DirEntry>, VfsError> {
        let mut dir = fs.read_dir(start).map_err(fat_err)?;
        let mut found: Option<crate::fs::fat::DirEntry> = None;
        let mut prev_was_file = false;
        for comp in components(rel) {
            // A file consumed on a previous component cannot be descended into:
            // a further component makes it a "directory" that is a file.
            if prev_was_file {
                return Err(VfsError::NotADirectory);
            }
            let entry = dir
                .into_iter()
                .find(|e| e.name().eq_ignore_ascii_case(comp))
                .ok_or(VfsError::NoSuchPath)?;
            if entry.is_dir {
                dir = fs.read_dir(entry.first_cluster()).map_err(fat_err)?;
            } else {
                dir = Vec::new();
                prev_was_file = true;
            }
            found = Some(entry);
        }
        Ok(found)
    }

    /// VFS-2: resolve `rel` to `(parent_first_cluster, leaf_name)` — the shape
    /// the dir-aware fat.rs write twins (`create_in_dir`/`locate_in_dir`) take.
    /// The parent directory is walked read-only; `first_cluster == 0` is the
    /// volume root. `rel` must name a leaf under a directory: the bare root
    /// (`""`/`"/"`) has no leaf and is refused [`VfsError::IsADirectory`]; a
    /// parent that is a file is [`VfsError::NotADirectory`]; an absent parent is
    /// [`VfsError::NoSuchPath`]. The leaf itself need NOT exist (it is what the
    /// caller creates/locates).
    fn resolve_parent_from(
        fs: &crate::fs::fat::FatFs,
        start: u32,
        rel: &str,
    ) -> Result<(u32, String), VfsError> {
        let comps: Vec<&str> = components(rel).collect();
        let (leaf, parents) = comps.split_last().ok_or(VfsError::IsADirectory)?;
        let leaf = leaf.to_string();
        if parents.is_empty() {
            return Ok((start, leaf)); // the folder the walk starts at: the volume root, or the held one
        }
        // Walk to the parent directory and take its first cluster.
        let parent_rel = {
            let mut s = String::new();
            for c in parents {
                s.push('/');
                s.push_str(c);
            }
            s
        };
        match Self::resolve_entry_from(fs, start, &parent_rel)? {
            None => Ok((start, leaf)), // parent resolved to the start
            Some(e) if e.is_dir => Ok((e.first_cluster(), leaf)),
            Some(_) => Err(VfsError::NotADirectory),
        }
    }
}

/// Map a FAT error into the VFS error space.
pub(crate) fn fat_err(e: crate::fs::fat::FatError) -> VfsError {
    use crate::fs::fat::FatError;
    match e {
        FatError::NotFound => VfsError::NoSuchPath,
        FatError::IsDirectory => VfsError::IsADirectory,
        FatError::NoSpace => VfsError::Backend("nospace"), // review R9 (SR10298): a full FAT says so (-ENOSPC), as a full UnaFS does
        FatError::Busy => VfsError::Backend(BUSY),
        FatError::HalfMoved => VfsError::Backend(HALF_MOVED),
        _ => VfsError::Backend(crate::fs::fat::fat_reason(e)),
    }
}

/// SR10299: the owner row of a FAT file could not be read or written: the errno the row store answered.
pub(crate) fn row_err(rc: i64) -> VfsError {
    match rc {
        una_abi::EAGAIN => VfsError::Backend(BUSY),
        una_abi::EBUSY => VfsError::Backend(IN_USE),
        _ => VfsError::Backend("owner-row"),
    }
}

/// VFS-2: map a FAT *create*-path error. `Unsupported` here means the name is
/// not a representable 8.3 short name — VFAT LFN write is out of scope this arc
/// (documented bound), so it surfaces as [`VfsError::Unsupported`] rather than
/// an opaque backend string. Everything else maps as [`fat_err`].
fn fat_create_err(e: crate::fs::fat::FatError) -> VfsError {
    match e {
        crate::fs::fat::FatError::Unsupported => VfsError::Unsupported,
        other => fat_err(other),
    }
}

/// VFSX86 (2026-08-21): this impl was `#[cfg(target_arch = "aarch64")]` from VFS-1/VFS-2. The gate
/// recorded WHERE THE WORK WAS DONE (the Pi came first), not a hardware constraint — there is no
/// arch-specific line in the body. Every primitive it calls is compiled unconditionally on x86_64
/// today and always was: `fat::mount_source` (fat.rs — arch-neutral, and its `match` even carries an
/// x86-only `Sdhc` arm), `read_root`/`read_dir`/`read_at`, and the whole write half —
/// `locate_in_dir`, `create_in_dir`, `create_dir`, `write_grow`, `delete_located`. The one genuinely
/// gated dependency was `fat::fat_reason`, itself gated only by its first caller; it is now
/// arch-neutral too (see its note). aarch64 behaviour is unchanged by construction: no arm of this
/// impl, and no callee, was edited — the gate was deleted, nothing else.
///
/// ⚠ WHAT THIS DOES **NOT** DO. Widening the seam does not enroll anyone in the x86 write
/// discipline. x86 has no in-`fat.rs` FAT/directory mutation lock — `fat::with_fat_lock` and
/// `with_dir_lock` are `#[inline(always)]` passthroughs there, and consistency is held CALLER-SIDE
/// by the "X86 FAT-MUTATOR ROSTER" documented on `fat::with_fat_lock`. This impl is a seam, not a
/// caller: on x86 it has ZERO callers as landed, so it mutates nothing and joins no row. The roster
/// rule binds whoever calls it — an x86 consumer migrating onto these verbs must either submit
/// through the storage-service task or run in program order on the BSP main loop ahead of the
/// launchers, and must add itself to that roster. Migrating the three existing direct callers
/// (`shell.rs`, `fs/flight_recorder.rs`, the Holocron bond store) is deliberately NOT part of this
/// change.
///
/// The write verbs' ACL is unchanged and is what the direct callers today do NOT have: each verb
/// calls `authorize_write` FIRST, which refuses a read-only volume (`Unsupported`, via
/// `FatBackend::read_only` -> `BlockSource::write_veto`) and then enforces the volume-principal ACL
/// (`principal == self.principal || principal == KERNEL_PRINCIPAL`; the `world_readable` posture is
/// deliberately not consulted for writes). The direct callers reproduce the first check and not the
/// second.
impl VfsBackend for FatBackend {
    fn desk_write(&self, rel: &str, principal: &str) -> bool {
        self.desk_admits(rel, principal) // QUARRYPRINCIPAL C10 (SR10298)
    }

    fn fat_slot(&self, rel: &str) -> Option<Result<FatSlot, VfsError>> { Some(self.fat_slot_of(rel)) } fn fat_pin_write(&self, rel: &str, w: FatPinWrite<'_>) -> Result<FatPut, VfsError> { self.fat_pin_write_of(rel, w) } fn volume_name(&self) -> &str { // PATHAUTH3 R2.6 (SR10269)
        &self.volume
    } fn replace(&self, rel: &str, data: &[u8], principal: &str, opts: ReplaceOpts) -> ReplaceAnswer { self.replace_whole(rel, data, principal, opts) } fn fat_source(&self) -> Option<crate::fs::fat::BlockSource> { Some(self.source) } // FATREPLACE (SR10253): the chain swap (file tail). LINE-NEUTRAL fold

    /// VOLID (orin 18): identity = `(vfs:fat:, BLOCK SOURCE, VOLUME FINGERPRINT)` — the
    /// FILESYSTEM tag, the device this adapter reads through, and **the mounted volume's own**
    /// [`fingerprint`](crate::fs::fat::FatFs::volume_fingerprint), `(BS_VolID,
    /// count_of_clusters)`.
    ///
    /// All three terms carry weight:
    ///
    /// * The **tag** is the FILESYSTEM half of `(device, filesystem)`. Without it the Pi's
    ///   `/boot` (FAT on the card) and `/` (UnaFS on the same card) would collide.
    /// * The **source** is what `FatBackend` actually reads through: it carries no volume
    ///   selector at all (`volume`/`principal`/`world_readable` are a label and a posture),
    ///   and every method reaches the medium through `fat::mount_source(self.source)`. Two
    ///   adapters with equal `source` therefore address the same bytes whatever their mounts
    ///   were NAMED — which is exactly the C1 aliasing: BOOTROOT binds the found boot disk at
    ///   `/`, `/boot` and `/apps` over one source, and the retired ROOTFS bind typed one `SdMmc`
    ///   `"card"` at `/` and `"fat"` at `/boot`. `BlockSource::name()` is the
    ///   spelling `SourceCensus` publishes, so no second vocabulary is invented here.
    /// * The **fingerprint** is the volume's own identity, and it is what makes this an
    ///   identity rather than a device address: the serial is fixed at format time and the
    ///   cluster count by the geometry, so a REFORMAT or a swapped card under an unchanged
    ///   handle answers differently. It is the same primitive the aarch64 `UNAFS.ATR` ACL
    ///   store already binds to (`fs/fat.rs`, K1 M2.2), so the VFS and the ACL store agree on
    ///   what "this volume" means.
    ///
    /// **Why NOT `fat::volume_serials(source)`** (the shape reviewed and declined). That
    /// function is a DEVICE-WIDE CENSUS — superfloppy plus up to 128 GPT entries plus 4 MBR
    /// entries — and it is deliberately a SUPERSET, because its consumer is the boot-device
    /// guard, which must recognise a disk by ANY volume on it. Two different partitions on one
    /// device would hand back the same id set and read as one volume: C1 again, one layer
    /// down. `mount_source` is the right call precisely because it returns THE volume this
    /// adapter mounts, by the same first-match-wins rule every other method here uses.
    ///
    /// **`None` when the volume will not mount**, which is honest rather than conservative
    /// theatre: an unreadable medium has no established identity, and [`same_storage`] treats
    /// `None` as equal to nothing. The one case that would otherwise regress —
    /// `mv /A.TXT /B.TXT` inside a single mount whose card blipped — is answered by
    /// `same_storage`'s object-identity floor before this method is consulted, so the operator
    /// gets the real I/O error from the rename instead of a false cross-volume refusal.
    fn volume_id(&self) -> Option<u64> {
        let fs = crate::fs::fat::mount_source(self.source).ok()?;
        let (serial, clusters) = fs.volume_fingerprint();
        let h = volid_mix(VOLID_SEED, b"vfs:fat:");
        let h = volid_mix(h, self.source.name().as_bytes());
        let h = volid_mix(h, &serial.to_le_bytes());
        Some(volid_mix(h, &clusters.to_le_bytes()))
    }

    /// LAYOUT (orin 18) composed with VOLID: the ONE backend that can be rooted below the volume
    /// root — `""` for every mount before LAYOUT, `/APPS` for the program mount. The trait's
    /// default `on_volume` is what the walk below (`entry`/`parent`) and `MountTable::rename`
    /// both read it through.
    ///
    /// **The root is deliberately NOT part of [`volume_id`](FatBackend::volume_id) above, and the
    /// two answers must stay orthogonal.** Identity is a fact about the STORAGE; the root is a
    /// fact about this MOUNT's address space. `/boot` (root `""`) and `/apps` (root `/APPS`) are
    /// ONE volume over one `BlockSource` and must compare EQUAL, or `mv /boot/X /apps/Y` is
    /// refused as cross-volume — C1 all over again, which is the bug VOLID fixed. What makes that
    /// equality safe is the other half of the pair: `MountTable::rename` translates between the
    /// two roots before it calls a backend, so "same volume" no longer implies "same address
    /// space" anywhere that matters (B66). Mixing the root into the id would buy the translation's
    /// safety by reintroducing VOLID's defect, which is the wrong trade in both directions.
    fn mount_root(&self) -> &str {
        &self.root
    }

    /// MEMROOM (SBRKCEIL D1): the window straight off the sector walk ([`FatFs::visit_dir`]); nothing sized by the
    /// directory is built, so nothing is charged beyond the trait's reserved `cap`.
    fn list_window(&self, rel: &str, off: u64, cap: usize, out: &mut Vec<u8>) -> Result<(), VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let first = match self.entry(&fs, rel)? {
            None => self.start(),
            Some(e) if e.is_dir => e.first_cluster(),
            Some(_) => return Err(VfsError::NotADirectory),
        };
        let mut w = ListWindow::new(off, cap, out)?;
        fs.visit_dir(first, |e| w.push(e.name(), if e.is_dir { NodeKind::Dir } else { NodeKind::File })).map_err(fat_err)
    }

    fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let entries = match self.entry(&fs, rel)? {
            None => fs.read_dir(self.start()).map_err(fat_err)?, // volume root, or the held folder
            Some(e) if e.is_dir => fs.read_dir(e.first_cluster()).map_err(fat_err)?,
            Some(_) => return Err(VfsError::NotADirectory),
        };
        Ok(entries
            .into_iter()
            .filter(|e| {
                // The `.`/`..` on-disk artifacts are not names in this namespace (see `DirEnt`).
                let n = e.name();
                n != "." && n != ".."
            })
            .map(|e| {
                let ts = e.mtime();
                DirEnt {
                    name: e.name().to_string(),
                    kind: if e.is_dir { NodeKind::Dir } else { NodeKind::File },
                    size: e.size as u64,
                    // An all-zero on-disk stamp is FAT's "unset", not the year 1980 —
                    // report absence honestly so the renderer dashes it.
                    mtime: if ts.is_zero() {
                        None
                    } else {
                        Some(VfsTime {
                            year: ts.year,
                            month: ts.month,
                            day: ts.day,
                            hour: ts.hour,
                            min: ts.min,
                            sec: ts.sec,
                        })
                    },
                }
            })
            .collect())
    }

    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        match self.entry(&fs, rel)? {
            None => Ok(Stat {
                kind: NodeKind::Dir,
                size: 0,
                id: None,
                mtime: None,
            }), // the volume root is a directory
            Some(e) => Ok(Stat {
                kind: if e.is_dir { NodeKind::Dir } else { NodeKind::File },
                size: e.size as u64,
                id: None,
                mtime: { let t = e.mtime(); if t.is_zero() { None } else { Some(VfsTime { year: t.year, month: t.month, day: t.day, hour: t.hour, min: t.min, sec: t.sec }.unix_secs()) } },
            }),
        }
    }

    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        crate::fs::fat::replace::seq_read(|| { let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?; // FATREPLACE (SR10253): resolve + read re-run if a replace published under it (the reader fence)
        let entry = self.entry(&fs, rel)?.ok_or(VfsError::IsADirectory)?;
        if entry.is_dir {
            return Err(VfsError::IsADirectory);
        }
        let mut out = Vec::new();
        fs.read_at(
            entry.first_cluster(),
            entry.size,
            offset as u32,
            &mut out,
            len,
        )
        .map_err(fat_err)?;
        Ok(out) })
    }

    fn authorize_read(&self, _rel: &str, principal: &str) -> Result<(), VfsError> {
        if self.boot && principal != KERNEL_PRINCIPAL {
            return self.boot_read(_rel, principal); // PATHAUTH (SR10251): the boot FAT's posture, not the mount capability
        }
        if let Some(v) = crate::fs::volbind::nobody_reads(crate::fs::volbind::Key::Src(self.source), principal, &self.on_volume(_rel)) {
            return v; // F30 (SR10474)
        }
        if let Some(r) = self.bind_check(principal) { r?; } if principal != KERNEL_PRINCIPAL && pathauth_core::kernel_only(&self.on_volume(_rel)) { // PATHAUTH3 R2.2 (SR10269): the bind first (C2)
            // PATHAUTH2 (SR10257): the kernel-only set (the accounts file, the ACL store, the HCRON tree) on EVERY FAT
            // mount, not only the six boot mounts: the users store may live on another FAT volume (the QEMU FAT-root
            // lane pins it to the SD card, mounted world-readable at `/volumes/<name>`), and on doubt the name refuses.
            foreign_store_refused(&self.volume, &self.on_volume(_rel), principal, "read");
            return Err(VfsError::Denied);
        }
        if let Some(v) = self.foreign_home_read(_rel, principal) { return v; } // PATHAUTH3 R1c (SR10269): HOME on a foreign FAT reads only for the session's user; the store volume's for its owner. FOREIGN-VOLUME POSTURE (doc §5): no per-file owners. The whole volume
        // shares one mount capability — permit the volume principal, kernel
        // authority always, and everyone iff the mount is world-readable.
        if self.world_readable
            || principal == self.principal
            || principal == KERNEL_PRINCIPAL
        {
            Ok(())
        } else {
            Err(VfsError::Denied)
        }
    }

    fn authorize_write(&self, _rel: &str, principal: &str, _want: pathauth_core::Want) -> Result<(), VfsError> {
        if crate::fs::diskwait::over(self.source) {
            return Err(VfsError::Backend(BUSY)); // SR10528
        }
        if principal != KERNEL_PRINCIPAL && self.walled(_rel) {
            return Err(VfsError::Denied); // from a held folder: the wall that a path meets in `MountTable`
        }
        // VFS-3: a non-Default source (the USB stick) is read-only BY
        // CONSTRUCTION — PIUSB-27's `write_sector` refuses it, so no write could
        // ever reach the medium. Refuse here so the caller gets a clean
        // "read-only volume" (`Unsupported`) rather than a block I/O error
        // surfacing from deep in `write_grow`. This is not an ACL refusal
        // (`Denied`): the principal may be perfectly authorized; the VOLUME has
        // no writable surface. A future world-writable USB flag would relax this.
        if let Some(r) = self.bind_check(principal) { r?; } if crate::fs::bootfat::refuse(&self.volume, &self.root, _rel, principal) || self.read_only() { // PATHAUTH3 R2.2: the bind first. ROOTDISK2 (B401, R99): the boot FAT is sacred — refused for every principal, root included, unless `fat_unlock` is held
            return Err(VfsError::Unsupported);
        }
        // FOREIGN-VOLUME WRITE POSTURE (doc §5, extended by VFS-2): the volume's
        // one mount capability governs writes too — permit the volume principal
        // and kernel authority. The `world_readable` posture is deliberately NOT
        // consulted: a stick mounted for reading is not thereby writable. A
        // future world-WRITABLE posture would be a separate mount flag; until
        // then a foreign write is authorized exactly to the mounting principal.
        if principal != KERNEL_PRINCIPAL && pathauth_core::kernel_only(&self.on_volume(_rel)) {
            // PATHAUTH2 (SR10257): the kernel-only set is the kernel's on every FAT mount, the mount principal's too.
            foreign_store_refused(&self.volume, &self.on_volume(_rel), principal, "write");
            return Err(VfsError::Denied);
        }
        // SR10502 (seat decision, 2026-12-23): and the signed-in person whose removable disk it is, from their programs too.
        if principal == self.principal || principal == KERNEL_PRINCIPAL || self.own_stick(_rel, principal) {
            Ok(())
        } else {
            Err(VfsError::Denied)
        }
    }

    fn create(&self, rel: &str, kind: NodeKind, principal: &str) -> Result<Stat, VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Enter)?; let _vl = crate::fs::fat::replace::vol_lock("create", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let _ns = crate::fs::fat::replace::ns_hold(self.source); // R16: NAMESPACE (aarch64 EL0 volume) from the locate to the directory write, after mount; a directory create also claims and zeroes its one cluster inside it
        let (parent, leaf) = self.parent(&fs, rel)?;
        // Reject an existing name (create is not idempotent-overwrite).
        match fs.locate_in_dir(parent, &leaf) {
            Ok(_) => return Err(VfsError::Backend("exists")),
            Err(crate::fs::fat::FatError::NotFound) => {}
            Err(e) => return Err(fat_err(e)),
        }
        match kind {
            // 0x20 = plain file; create_in_dir yields a 0-length entry.
            NodeKind::File => {
                fs.create_in_dir(parent, &leaf, 0x20).map_err(fat_create_err)?;
                Ok(Stat { kind: NodeKind::File, size: 0, id: None, mtime: None })
            }
            // create_dir allocates the child cluster + `.`/`..` and publishes it.
            NodeKind::Dir => {
                fs.create_dir(parent, &leaf).map_err(fat_create_err)?;
                Ok(Stat { kind: NodeKind::Dir, size: 0, id: None, mtime: None })
            }
        }
    }

    fn write(&self, rel: &str, offset: u64, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?; let _vl = crate::fs::fat::replace::vol_lock("write", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let mut fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        fs.ns_pub = true; // R16: NAMESPACE (aarch64 EL0 volume) only around write_grow's publish, which compares the slot
        let (parent, leaf) = self.parent(&fs, rel)?;
        let off32: u32 = offset.try_into().map_err(|_| VfsError::Unsupported)?;
        let (de, dir_lba, dir_off) = fs.locate_in_dir(parent, &leaf).map_err(fat_err)?;
        if de.is_dir {
            return Err(VfsError::IsADirectory);
        }
        // write_grow handles the whole span the brief scopes: overwrite-in-place
        // (offset < size), append at EOF (offset == size), and free-cluster
        // allocation when the write runs past the last cluster — publishing the
        // grown `size` / new first_cluster to the directory entry LAST (data +
        // FAT already durable). offset > size (a sparse hole) is rejected by
        // write_grow with BadChain, which we surface as Unsupported.
        match fs.write_grow(de.first_cluster(), de.size, dir_lba, dir_off, off32, data) {
            Ok((written, _new_size, _new_first)) => Ok(written),
            Err(crate::fs::fat::FatError::BadChain) if off32 > de.size => Err(VfsError::Unsupported),
            Err(e) => Err(fat_err(e)),
        }
    }

    fn truncate(&self, rel: &str, size: u64, principal: &str) -> Result<(), VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?; let _vl = crate::fs::fat::replace::vol_lock("truncate", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let mut fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        fs.ns_pub = true; // R16: a zero-extend's publish takes NAMESPACE (aarch64 EL0 volume) only around itself
        let (parent, leaf) = self.parent(&fs, rel)?;
        let (de, dir_lba, dir_off) = fs.locate_in_dir(parent, &leaf).map_err(fat_err)?;
        if de.is_dir {
            return Err(VfsError::IsADirectory);
        }
        let cur = de.size as u64;
        if size == cur {
            return Ok(()); // no-op
        }
        if size == 0 {
            // In place (SR10299): the name, the owned mark and the slot its owner row is keyed by all stay. The row stops
            // naming the old first cluster BEFORE the file does; refused, nothing changed.
            let first = de.first_cluster(); fs.chain_clusters(first).map_err(fat_err)?;
            // R16: NAMESPACE only over the row's step and the compared entry write. R17 (1a): an EL0 descriptor still open on
            // the file keeps the old chain to its last close (the replace's defer), never written after a free.
            let held = {
                let ns = crate::fs::fat::replace::ns_hold(self.source);
                let mut adm = crate::fs::fat::replace::admit_old(&ns, dir_lba, dir_off).map_err(|_| VfsError::Backend(BUSY))?;
                crate::fs::fat::replace::acl_emptied(&fs, self.source, dir_lba, dir_off).map_err(row_err)?;
                fs.empty_located(dir_lba, dir_off, first).map_err(fat_err)?;
                crate::fs::fat::replace::defer_old(&ns, &mut adm, self.source, dir_lba, dir_off, first, false)
            };
            if first != 0 && !held { fs.free_chain(first).map_err(fat_err)?; } // R16: freed after NAMESPACE drops (never across a chain-free)
            return Ok(());
        }
        if size > cur {
            // Zero-extend: grow with a run of zero bytes from the old EOF.
            let add = (size - cur) as usize;
            let zeros = alloc::vec![0u8; add];
            let start: u32 = cur.try_into().map_err(|_| VfsError::Unsupported)?;
            fs.write_grow(de.first_cluster(), de.size, dir_lba, dir_off, start, &zeros)
                .map_err(fat_err)?;
            return Ok(());
        }
        // 0 < size < cur: an in-place shrink to a non-zero size. No primitive.
        Err(VfsError::Unsupported)
    }

    fn unlink(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?; let _vl = crate::fs::fat::replace::vol_lock("unlink", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (parent, leaf) = self.parent(&fs, rel)?;
        let (de, dir_lba, dir_off) = fs.locate_in_dir(parent, &leaf).map_err(fat_err)?;
        if de.is_dir {
            return Err(VfsError::IsADirectory); // directory removal is a separate verb
        }
        let name = match crate::fs::fat::replace::slot_read(&fs, dir_lba, dir_off) { Ok(Some((n, _))) => n, Ok(None) => return Err(VfsError::NoSuchPath), Err(e) => return Err(fat_err(e)) }; // R14: the located 11 bytes, compared under DIR by the delete
        let own = crate::fs::fat::replace::acl_token(&fs, self.source, dir_lba, dir_off); let first = de.first_cluster(); fs.chain_clusters(first).map_err(fat_err)?;
        // PATHAUTH3 R2.5 (SR10269): an entry a Linux descriptor has open keeps its chain until that last close, unless an EL0 descriptor
        // (aarch64) already holds the same chain: one holder frees it, so the open objects are then gone (-ENOENT) instead.
        let pinned = crate::fs::openobj::fat_begin_unlink(self.source, dir_lba, dir_off, first, de.size);
        let gone = (|| -> Result<bool, VfsError> { let ns = crate::fs::fat::replace::ns_hold(self.source); let mut adm = crate::fs::fat::replace::admit_old(&ns, dir_lba, dir_off).map_err(|_| VfsError::Backend("busy"))?; fs.mark_dir_deleted_if(dir_lba, dir_off, Some(&name), first).map_err(fat_err)?; crate::fs::fat::replace::acl_gone(self.source, dir_lba, dir_off); Ok(crate::fs::fat::replace::defer_old(&ns, &mut adm, self.source, dir_lba, dir_off, first, true)) })(); /* R18: no `first != 0` short-circuit: an EL0 opener of an EMPTY file has its row marked (name gone) */ // R16: NAMESPACE (aarch64 EL0 volume) only over the compared 0xE5 write; the locate's facts are re-checked there (name, first). R17 (1a): an EL0 descriptor still open on the file keeps the chain to its last close
        let orphan = pinned && crate::fs::openobj::fat_end_unlink(self.source, dir_lba, dir_off, matches!(gone, Ok(false)));
        let held = gone?;
        crate::fs::fat::replace::acl_drop(self.source, dir_lba, dir_off, own); // the durable owner row, only once the delete landed
        if held && pinned { crate::fs::openobj::fat_slot_gone(self.source, dir_lba, dir_off); }
        if pinned { serial_println!("[openobj] fat orphan held={} cluster={}", orphan, first); }
        if first != 0 && !held && !orphan { fs.free_chain(first).map_err(fat_err)?; } // R16: freed after NAMESPACE drops (never across a chain-free)
        Ok(())
    }

    // --- VFSROUTE (orin 17) ---------------------------------------------------------------

    /// FORWARD, not a second copy: [`FatBackend::read_only`] already forwards to
    /// [`crate::fs::fat::BlockSource::write_veto`], which is the single definition of "may an
    /// ordinary file mutation reach this handle". The trait method hands the shell's write verbs
    /// the same answer the block layer gives, with the REASON attached, so the operator line names
    /// the mechanism that said no instead of a bare `-ENOTSUP`.
    fn write_veto(&self) -> Option<&'static str> {
        crate::fs::bootfat::veto(&self.volume).or_else(|| self.source.write_veto()).or_else(|| crate::fs::bootfat::unchosen_veto(self.source)) // SMALLFIX3 (B416): R99 asked BEFORE the write, so a fixture's skip guard (XVOL's `write_veto`) sees the sacred FAT
    }

    /// NATIVEFILE: `fat/nameover.rs`. A name that is free, or the same entry under another spelling, is a plain rename.
    fn rename_over(&self, from_rel: &str, to_rel: &str, principal: &str, _who: &str, _keep: Keep) -> Result<(), VfsError> {
        self.dest().authorize_write(to_rel, principal, pathauth_core::Want::Enter)?;
        self.authorize_write(from_rel, principal, pathauth_core::Want::Modify)?;
        let _vl = crate::fs::fat::replace::vol_lock("rename-over", self.source).ok_or(VfsError::Backend(BUSY))?;
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (from, to) = (self.parent(&fs, from_rel)?, self.dest().parent(&fs, to_rel)?);
        self.not_into_itself(from_rel, to_rel)?;
        let (_, sl, so) = fs.locate_in_dir(from.0, &from.1).map_err(fat_err)?;
        match fs.locate_in_dir(to.0, &to.1) {
            Ok((_, l, o)) if (l, o) != (sl, so) => {
                self.dest().authorize_write(to_rel, principal, pathauth_core::Want::Modify)?;
                crate::fs::fat::nameover::over(&fs, (from.0, &from.1), (to.0, &to.1))
            }
            Ok(_) if self.held.is_some() && from == to => Ok(()), // the same name twice
            Ok(_) | Err(crate::fs::fat::FatError::NotFound) => self.rename(from_rel, to_rel, principal),
            Err(e) => Err(fat_err(e)),
        }
    }

    fn in_folder(&self, h: &HeldFolders<'_>, _change: bool, f: &mut dyn FnMut(&dyn VfsBackend) -> Result<(), VfsError>) -> Result<(), VfsError> {
        let _vl = crate::fs::fat::replace::vol_lock("folder", self.source).ok_or(VfsError::Backend(BUSY))?;
        f(&self.from_folders(h)?)
    }

    fn fat_folder(&self, pin: &crate::fs::openobj::Pin, wall: bool) -> Option<Result<FatBackend, VfsError>> {
        Some(self.folder_of(pin, wall))
    }

    fn room(&self) -> Result<folderat::Room, VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (all, free, block) = fs.clusters_free().map_err(fat_err)?;
        Ok(folderat::Room { total: all as u64 * block as u64, free: free as u64 * block as u64, block, read_only: fs.write_veto().is_some() })
    }

    fn rename_new(&self, from_rel: &str, to_rel: &str, principal: &str) -> Result<(), VfsError> {
        self.dest().authorize_write(to_rel, principal, pathauth_core::Want::Enter)?;
        self.authorize_write(from_rel, principal, pathauth_core::Want::Modify)?;
        let _vl = crate::fs::fat::replace::vol_lock("rename-new", self.source).ok_or(VfsError::Backend(BUSY))?;
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (from, to) = (self.parent(&fs, from_rel)?, self.dest().parent(&fs, to_rel)?);
        fs.locate_in_dir(from.0, &from.1).map_err(fat_err)?;
        match fs.locate_in_dir(to.0, &to.1) {
            Ok(_) => Err(VfsError::Backend("exists")),
            Err(crate::fs::fat::FatError::NotFound) => self.rename(from_rel, to_rel, principal),
            Err(e) => Err(fat_err(e)),
        }
    }

    fn rename(&self, from_rel: &str, to_rel: &str, principal: &str) -> Result<(), VfsError> {
        self.dest().authorize_write(to_rel, principal, pathauth_core::Want::Enter)?; // F56 (SR10507): the new name too
        self.authorize_write(from_rel, principal, pathauth_core::Want::Modify)?; let _vl = crate::fs::fat::replace::vol_lock("rename", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (sparent, sleaf) = self.parent(&fs, from_rel)?;
        let (dparent, dleaf) = self.dest().parent(&fs, to_rel)?;
        self.not_into_itself(from_rel, to_rel)?;
        // Locate-first destination check, the create discipline: an existing name is refused with
        // the SAME spelling `create` uses, so a caller has one string to test for.
        let same_slot = sparent == dparent && dleaf.eq_ignore_ascii_case(&sleaf);
        if !same_slot {
            match fs.locate_in_dir(dparent, &dleaf) {
                Ok(_) => return Err(VfsError::Backend("exists")),
                Err(crate::fs::fat::FatError::NotFound) => {}
                Err(e) => return Err(fat_err(e)),
            }
        }
        // Same parent -> rename in place (files AND dirs); across parents -> move (the seam refuses
        // a DIRECTORY source with IsDirectory, because its `..` would need rewriting).
        // MOVEWIN R2 (SR10271), aarch64 EL0 volume only: the owner row FOLLOWS a relocated entry. It is copied to the new
        // slot between W1 and W2 (`move_entry_at`), or before a relocating long-name rename's R1 (`rename_entry_at`), under
        // the same NAMESPACE hold; the old slot's row is cleared only after the old name is retired. A refused copy
        // withdraws the stub and answers `acl` with nothing named. After an error the live names decide (M9): the source
        // not live -> the destination's row is cleared (whatever the source reads); the destination alone -> the source's
        // (the move landed); both -> both rows stay (stricter; the next resolve keeps one name). An in-place rename refreshes the row's name.
        let acl = if crate::fs::fat::replace::acl_on(self.source) { fs.locate_in_dir(sparent, &sleaf).ok().map(|(d, l, o)| (l, o, d.first_cluster(), d.is_dir)) } else { None };
        let to_vol = self.dest().on_volume(to_rel);
        let mut name: Option<&str> = if dparent == 0 { Some(&dleaf) } else { None }; // the owner rebuild resolves root names only (LEDGER SO35)
        let (mut moved, mut refused): (Option<(u64, usize, u64, usize)>, bool) = (None, false);
        let _ns = crate::fs::fat::replace::ns_hold(self.source); // R16: NAMESPACE (aarch64 EL0 volume) over the rename's locate and directory writes. MOVEWIN R2 (M10) EXCEPTION to K5B (unafs.rs): the hold also spans the owner store's steps (the row's read, one journaled `native_acl_write`, the clear of the row left behind), so that no file made in a freed slot meets a row in between
        // SR10299: a marked file's row is brought into RAM first and goes with the file wherever that is (its slot finds it, so
        // the name is the whole path); a row that cannot be read refuses, and so does a file a program has open.
        let mut own = None;
        if let Some((l, o, first, false)) = acl {
            own = crate::fs::fat::replace::acl_load(&fs, self.source, l, o, first).map_err(row_err)?;
            if own.is_some() && crate::fs::fat::replace::slot_open(self.source, l, o) {
                return Err(VfsError::Backend(IN_USE));
            }
            if own == Some(true) {
                name = Some(to_vol.trim_start_matches('/'));
            }
        }
        let r = {
            let mut step = |sl: u64, so: usize, dl: u64, dof: usize| -> bool {
                let (Some((_, _, first, _)), Some(marked)) = (acl, own) else { return true };
                if crate::fs::fat::replace::acl_move(self.source, sl, so, dl, dof, name, first, marked) { moved = Some((sl, so, dl, dof)); true } else { refused = true; false }
            };
            // NATIVEFILE: who has it open stays on it, wherever its entry goes.
            let at = fs.locate_in_dir(sparent, &sleaf).ok().filter(|(d, l, o)| crate::fs::openobj::fat_begin_unlink(self.source, *l, *o, d.first_cluster(), d.size)).map(|(_, l, o)| (l, o));
            let r = if sparent == dparent { fs.rename_entry_at(sparent, &sleaf, &dleaf, &mut step) } else { fs.move_entry_at(sparent, &sleaf, dparent, &dleaf, &mut step) };
            match (at, &r) {
                (Some(at), Ok((_, l, o))) => crate::fs::openobj::fat_moved(self.source, at, (*l, *o), fs.entry_raw_at(*l, *o).ok()),
                (Some((l, o)), Err(_)) => { crate::fs::openobj::fat_end_unlink(self.source, l, o, false); }
                _ => {}
            }
            r
        };
        if refused {
            return Err(VfsError::Backend("acl"));
        }
        if let (Some((sl, so, dl, dof)), Some((_, _, first, _))) = (moved, acl) {
            let dst = crate::fs::fat::replace::slot_names(&fs, dl, dof, first).unwrap_or(true);
            let src = crate::fs::fat::replace::slot_names(&fs, sl, so, first).unwrap_or(true);
            if !dst {
                // M9 (REVIEW-R1 condition 1): the destination does not name the chain (the stub was withdrawn, or the
                // source was swapped by a replace so neither slot names it): its copied row goes, whatever the source reads.
                let _ = crate::fs::fat::replace::acl_clear(self.source, dl, dof);
            } else if !src {
                if !crate::fs::fat::replace::acl_clear(self.source, sl, so) { serial_println!("[fat] move: old owner row not cleared {}:{} (the cut-table state: a row on the free source slot)", sl, so); }
            }
        } else if r.is_ok() && sparent == dparent { if let (Some((l, o, ..)), Some(_)) = (acl, own) { crate::fs::fat::replace::acl_rename(self.source, l, o, name.unwrap_or(&dleaf)); } }
        r.map(|_| ()).map_err(fat_create_err)
    }

    fn volume_bytes(&self) -> Option<u64> {
        crate::fs::fat::mount_source(self.source).ok().map(|fs| fs.volume_bytes())
    }

    /// The FAT geometry line the retired `fatinfo` verb printed. It prints under `mount` because
    /// geometry is a property of a MOUNT — and it prints THROUGH THE BACKEND because the `mount`
    /// verb must not know that this volume happens to be FAT.
    fn describe(&self) -> Option<String> {
        crate::fs::fat::mount_source(self.source).ok().map(|fs| fs.describe())
    }

    fn remove_dir(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?; let _vl = crate::fs::fat::replace::vol_lock("remove_dir", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): the FAT volume try-lock for the verb's whole body
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (parent, leaf) = self.parent(&fs, rel)?;
        let child = {
            let _ns = crate::fs::fat::replace::ns_hold(self.source); // R16: NAMESPACE (aarch64 EL0 volume) from the locate to the compared 0xE5 write; the chain is freed after it drops
            let (de, lba, off) = fs.locate_in_dir(parent, &leaf).map_err(fat_err)?;
            if !de.is_dir {
                return Err(VfsError::NotADirectory);
            }
            let child = de.first_cluster();
            if child == 0 {
                return Err(fat_err(crate::fs::fat::FatError::Unsupported)); // the root-like 0-cluster entry is never removed (fs.remove_dir's refusal)
            }
            if fs.read_dir(child).map_err(fat_err)?.iter().any(|e| { let n = e.name(); n != "." && n != ".." }) {
                return Err(VfsError::Backend("not-empty"));
            }
            fs.chain_clusters(child).map_err(fat_err)?;
            fs.mark_dir_deleted_if(lba, off, None, child).map_err(fat_err)?;
            child
        };
        match fs.free_chain(child) {
            Ok(_) => Ok(()),
            // The fat.rs seam spells a NON-EMPTY directory `IsDirectory`; the VFS spells it
            // `Backend("not-empty")` so a caller can tell it from "you aimed a file verb at a
            // directory", which is what `IsADirectory` means everywhere else in this trait.
            Err(crate::fs::fat::FatError::IsDirectory) => Err(VfsError::Backend("not-empty")),
            Err(e) => Err(fat_err(e)),
        }
    }
}

/// Native UnaFS backend adapter (aarch64 always; x86 under `unafs`/UNAOS_UNAFS=1 since UNAFSX86 —
/// the gate the kernel `unafs` module carries). Wraps the one coherent [`crate::fs::unafs::with_unafs`] mount
/// and defers the ACL to [`crate::fs::unafs::read_authz`] — the SAME per-object
/// owner/grants evaluator the syscall layer's live-read check uses, so the VFS
/// open and the existing SYS_OPEN authorize identically.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub struct NativeBackend {
    volume: String,
    /// NATIVEFILE: this is the volume as seen from folders somebody holds.
    at: Option<folderat::HeldNative>,
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
impl NativeBackend {
    pub fn new(volume: &str) -> Self {
        Self {
            volume: volume.to_string(),
            at: None,
        }
    }
}

/// Map a unafs mount error into the VFS error space.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub(super) fn unafs_err(e: crate::fs::unafs::MountError) -> VfsError {
    match e {
        crate::fs::unafs::MountError::Busy => STORAGE_BUSY, // BUSYKERNEL (SR10235): UnaFS's own restart budget spent — retryable (-EAGAIN), never -EIO
        _ => VfsError::Backend("unafs-mount"),
    }
}

/// VFS-2: the native WRITE-side ACL evaluator for a resolved live inode `id` —
/// the write twin of [`crate::fs::unafs::read_authz`], consulting the SAME
/// per-object `owner`/`grants:<principal>` attributes but testing the WRITE
/// right. It reuses the ONE grant-rights decoder
/// ([`crate::fs::unafs::rights_from_native`]) and the `CAP_WRITE`-equal
/// [`crate::fs::unafs::RIGHT_WRITE`] bit, so a VFS write and the syscall layer's
/// grant machinery agree on what a `w`/`rw` grant admits.
///
/// Semantics mirror the read evaluator's ordering: a GONE inode fails closed for
/// everyone (deletion is total revocation); then kernel authority permits; a
/// public object (no `owner`) permits (unchanged public semantics — a public
/// native object is writable, as it is readable); the owner permits; a
/// `grants:<principal>` row permits IFF it carries the write right; else denied.
///
/// This write evaluator lives in the VFS adapter (not beside `read_authz` in
/// `unafs.rs`) to keep VFS-2 within the VFS lane; a follow-up may hoist it into
/// `unafs.rs` as a `write_authz` sibling the way the read side already defers.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_write_authz(
    fs: &mut crate::fs::unafs::KernelUnaFS,
    id: u64,
    principal: &str, want: pathauth_core::Want, path: Option<&str>, // PATHAUTH3 R2.1 (SR10269): what the write does to `id`; review C2: its volume path when the caller has it (a pre-v6 object walks by it)
) -> Result<(), VfsError> {
    #[allow(unused_imports)] use ::unafs::inode::AttributeValue;
    let ino = match fs.read_inode(id) {
        Ok(i) => i,
        // FAIL CLOSED, BUT NOT IN AN ACL'S CLOTHES (rmbp 15 — the N1 class this round kept finding
        // in corners: `mv` reporting cross-volume where the truth was a write veto, quarry's stamp
        // claiming an invalidation it never performs, and this).
        //
        // The POSTURE is right and unchanged: an object whose inode will not read authorizes
        // nothing, for everyone. Note it fails closed BEFORE the kernel short-circuit below, which
        // is what makes it reachable at kernel authority — the reason `MountTable::rename`'s
        // destination-parent call is NOT inert on today's only caller, which passes
        // `KERNEL_PRINCIPAL`.
        //
        // The SPELLING was wrong. `Denied` renders as "permission denied (-EACCES)" in BOTH
        // renderers (`shell.rs`'s `vfs_err` and `video/quarry/live.rs`), so a STORAGE failure was
        // reported as a PERMISSIONS failure — sending an operator to look for an owner row that was
        // never the problem, and making a consistency fault indistinguishable from an ACL refusal
        // at exactly the seam where the two now meet. `Backend("inode-gone")` renders "backend
        // error: inode-gone" and names the mechanism instead.
        Err(_) => return Err(VfsError::Backend("inode-gone")),
    };
    if principal == KERNEL_PRINCIPAL {
        return Ok(());
    }
    if let Some(v) = crate::fs::rootacl::write_verdict(fs, &ino, principal, path) { return v; } // ROOTACL (B456): a system-owned object (nearest owner row `system`) is the kernel's and the administrator's
    let eff = crate::fs::unafs::effective_row(fs, &ino, path); if let crate::fs::unafs::EffRow::Doubt = eff { serial_println!("[pathauth] write refused id={} principal={} reason=doubt", id, principal); return Err(VfsError::Denied); } // PATHAUTH3 R1b (SR10269): Doubt refuses
    let owner = eff.owner(); // the row that governs `id`: its own, else its nearest ancestor's (None: no row anywhere -> public)
    // PATHAUTH3 R2.1 (SR10269): the owner-row half is the core's (`owner_write`: public, owner, the scratch arm)
    if pathauth_core::owner_write(owner.as_deref(), principal, want).permitted() {
        return Ok(());
    }
    // A `grants:<p>` row counts only where `grants_count` says so: a grantee of a scratch entry is not its owner.
    if !pathauth_core::grants_count(owner.as_deref()) { return Err(VfsError::Denied); }
    if eff.rights(principal) & crate::fs::unafs::RIGHT_WRITE != 0 {
        return Ok(()); // R1b: the grant is read from the inode that holds the row (owner and grants never mixed)
    }
    //
    //
    //
    //
    //
    Err(VfsError::Denied)
}

/// VFS-2: resolve a volume-relative `rel` to `(parent_inode_id, leaf_name)` for
/// the native create/unlink path. `rel` must name a leaf under a directory: the
/// bare root has no leaf ([`VfsError::IsADirectory`]); a missing parent is
/// [`VfsError::NoSuchPath`].
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_parent(fs: &mut crate::fs::unafs::KernelUnaFS, rel: &str) -> Result<(u64, String), VfsError> {
    native_parent_from(fs, None, rel)
}

/// [`native_parent`] from the folder `from` (`None`: the root).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_parent_from(
    fs: &mut crate::fs::unafs::KernelUnaFS,
    from: Option<u64>,
    rel: &str,
) -> Result<(u64, String), VfsError> {
    let comps: Vec<&str> = components(rel).collect();
    let (leaf, parents) = comps.split_last().ok_or(VfsError::IsADirectory)?;
    let leaf = leaf.to_string();
    let mut parent_path = String::from("/");
    for (i, c) in parents.iter().enumerate() {
        if i > 0 {
            parent_path.push('/');
        }
        parent_path.push_str(c);
    }
    let parent_id = match from {
        Some(id) => fs.resolve_from(id, &parent_path),
        None => fs.resolve_path(&parent_path),
    }
    .map_err(native_miss)?;
    Ok((parent_id, leaf))
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
impl NativeBackend {
    /// `write` / `write_by_program`: `spent` = the program's open, `None` = everybody else.
    fn write_kept(&self, rel: &str, offset: u64, data: &[u8], principal: &str, spent: Option<&AtomicBool>) -> Result<usize, VfsError> {
        let path = native_abs(rel);
        let mut kept = false;
        let r = crate::fs::unafs::with_unafs_write(|fs| {
            kept = false; // a rerun of this closure starts over
            let id = fs.resolve_path(&path).map_err(native_miss)?; // SR10449: a read fault is not absence
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::IsADirectory);
            }
            kept_by(fs, id, offset < ino.size, spent, &mut kept, |fs| crate::fs::unafs::diskfull::write_root(fs, self.volume_name(), id, offset, data)) // DISKFULL (B699): a full volume -> `Backend("nospace")` (-ENOSPC); any failure discards the failed write's residue
                ?; // DISKFULL (B699): LINE-NEUTRAL — the old `.map_err(.. "unafs-write")` is `write_root`'s own spelling now
            Ok(data.len())
        })
        .map_err(unafs_err).and_then(|r| { crate::fs::unafs::diskfull::after_hold(); r }); // DISKFULL (B699): the toast, after the hold, at most once a minute
        landed(r, spent, kept)
    }

    /// `truncate` / `truncate_by_program`, as [`write_kept`](Self::write_kept).
    fn truncate_kept(&self, rel: &str, size: u64, principal: &str, spent: Option<&AtomicBool>) -> Result<(), VfsError> {
        let path = native_abs(rel);
        let mut kept = false;
        let r = crate::fs::unafs::with_unafs_write(|fs| {
            kept = false; // as `write_kept`
            let id = fs.resolve_path(&path).map_err(native_miss)?; // SR10449: a read fault is not absence
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::IsADirectory);
            }
            if size == ino.size {
                return Ok(()); // no-op
            }
            if size > ino.size {
                // Zero-extend from the old EOF.
                let add = (size - ino.size) as usize;
                let zeros = alloc::vec![0u8; add];
                crate::fs::unafs::diskfull::write_root(fs, self.volume_name(), id, ino.size, &zeros) // crawl B 9: the zero-extend is a VFS write too (BP-storage-21): `-ENOSPC` on a full volume, the failed write's residue discarded
                    ?; // crawl B 9: LINE-NEUTRAL — `write_root` carries the old `unafs-write` spelling for every other failure
                return Ok(());
            }
            // A shrink (including to 0) would DROP the per-object ACL if done by
            // unlink+recreate — the one thing the native volume must never lose.
            // SMALLFIX (B380): the shared UnaFS core now carries the in-place
            // shrink (`truncate_data`: same inode, blocks past the end released,
            // the tail block CoW'd zeroed) — flight 23's SYSKAT2 check 19 was a
            // native shrink refused here and EIO'd by the Linux shim's fallback.
            kept_by(fs, id, true, spent, &mut kept, |fs| fs.truncate_data(id, size)).map_err(truncate_err)?; // UNAFSPERMIT (SR10262) K2: a shrink on a full volume (it needs the CoW tail) is NoSpace -> -ENOSPC, the unwound instance kept. crawl B 10: a failed shrink's in-RAM version references and allocations are discarded inside the hold, as `write_root` does
            Ok(())
        })
        .map_err(unafs_err).and_then(|r| { crate::fs::unafs::diskfull::after_hold(); r }); // crawl B 9: the full-disk toast, after the hold, as `write`
        landed(r, spent, kept)
    }
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
/// UNLINKRING-SAVE (SR10262, review N3): run the crate's write `op` on file `id` under THE HISTORY RULE. A program (`spent` =
/// its open's flag) keeps a version only when the write replaces contents (`replaces`), the file already has versions, and
/// this open kept none yet. The mount's own versioning is put back before the hold ends, whatever `op` answered. `kept` says
/// that THIS run kept one: nothing has landed yet, and the hold's closure may run again, so `spent` is not touched here ([`landed`]).
fn kept_by<T, E>(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64, replaces: bool, spent: Option<&AtomicBool>, kept: &mut bool, op: impl FnOnce(&mut crate::fs::unafs::KernelUnaFS) -> Result<T, E>) -> Result<T, E> {
    let (Some(spent), was) = (spent, fs.versioning()) else { return op(fs) };
    let keep = was && replaces && !spent.load(Ordering::Acquire) && fs.versions(id).is_ok_and(|v| !v.is_empty());
    fs.set_versioning(keep);
    let r = op(fs);
    fs.set_versioning(was);
    *kept = keep && r.is_ok();
    r
}

/// A shrink that failed: a full volume by name (the crate unwound the instance), anything else discards the mount.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn truncate_err(e: ::unafs::fs::FileSystemError) -> VfsError {
    match e {
        ::unafs::fs::FileSystemError::NoSpace => VfsError::Backend(crate::fs::unafs::diskfull::NOSPACE),
        _ => {
            crate::fs::unafs::request_mount_discard();
            VfsError::Backend("unafs-truncate")
        }
    }
}

/// The write's last answer, after the commit: only a version that landed spends the open's one.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn landed<T>(r: Result<T, VfsError>, spent: Option<&AtomicBool>, kept: bool) -> Result<T, VfsError> {
    if let (Ok(_), Some(spent), true) = (&r, spent, kept) {
        spent.store(true, Ordering::Release);
    }
    r
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
impl NativeBackend {
    /// The body of `rename` and `rename_new`. `new`: whatever has the new name is in the way, the object itself too.
    fn rename_as(&self, from_rel: &str, to_rel: &str, principal: &str, new: bool) -> Result<(), VfsError> {
        crate::fs::unafs::with_unafs_write(|fs| {
            let (from, _) = (self.place(fs, End::From, from_rel, principal)?, self.place(fs, End::To, to_rel, principal)?);
            let id = self.find(fs, End::From, from_rel).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, self.hint(&from))?;
            let (sparent, sleaf) = self.parent(fs, End::From, from_rel)?;
            let (dparent, dleaf) = self.parent(fs, End::To, to_rel)?;
            self.may_move(fs, id, sparent, dparent, principal)?;
            // An existing destination is refused by the crate (`FileExists`) and never silently
            // overwritten. It is tested HERE, by name, rather than by matching the crate's error
            // variant: the caller needs to tell "the name was taken" from every other failure, and
            // a locate-first check is the same discipline the FAT twin above uses.
            if new || sparent != dparent || sleaf != dleaf {
                if self.find(fs, End::To, to_rel).is_ok() {
                    return Err(VfsError::Backend("exists"));
                }
            }
            // Both directory rewrites land in ONE CoW transaction, so there is no "in neither
            // directory" window to crash into.
            fs.rename(sparent, &sleaf, dparent, &dleaf)
                .map_err(|e| native_make_miss(e, "unafs-rename"))
        })
        .map_err(unafs_err)?
    }
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
impl VfsBackend for NativeBackend {
    fn volume_name(&self) -> &str {
        &self.volume
    }

    /// VOLID (orin 18): the DOMAIN TAG alone, and the name is not part of it — a constant that
    /// is EXACT here rather than a degradation, because there is exactly one native volume on
    /// this machine and it is not this struct.
    ///
    /// **This is the implementor `volume_fingerprint` cannot serve, and it is why identity is
    /// a `(device, filesystem)` pair rather than a device.** A fingerprint is a method on
    /// `FatFs`; the native UnaFS volume is not a `FatFs` and has none. Degrading it to the
    /// block source would be catastrophic on the Pi, which mounts UnaFS at `/` and the FAT
    /// program volume at `/boot` off THE SAME PHYSICAL CARD (`drivers/emmc2.rs` registers the
    /// card as `BlockSource::Default` and sizes the UnaFS volume from the same geometry): the
    /// two would collide and `mv /X.TXT /boot/X.TXT` would relink an inode across filesystems.
    /// The `vfs:unafs:` tag is what keeps them apart, and it does so BY CONSTRUCTION — no FAT
    /// id can equal it whatever the medium, because the tag is mixed before anything else.
    ///
    /// The device half is degenerate, and that is a fact about the subsystem, not an omission:
    /// `NativeBackend` holds nothing but a label and every method goes through
    /// `crate::fs::unafs::with_unafs`, the ONE coherent global mount. Two `NativeBackend`s are
    /// therefore the same storage no matter what their mounts were called — the same aliasing
    /// class as C1's FAT pair, found while fixing it and closed by the same rule. When UnaFS
    /// grows a second mountable volume this method is where its volume identity is mixed in,
    /// and the trait's `Option` is already the right shape for a volume that cannot supply one.
    fn volume_id(&self) -> Option<u64> {
        Some(volid_mix(VOLID_SEED, b"vfs:unafs:"))
    }

    fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError> {
        let path = native_abs(rel); let mut tx = TxCost::default();
        let (made, entries) = crate::fs::unafs::with_unafs_read(|fs| {
            tx.start(); let id = self.find(fs, End::From, rel); tx.resolved(fs.root_generation()); let id = id.map_err(native_miss)?;
            Ok((fs.root_generation(), fs.ls(id).map_err(native_ls_miss)?))
        })
        .map_err(unafs_err).and_then(|r| { tx.report("list", &path); r })?; // VFSTXCOST (B522): `[vfs] tx` over 20 ms, after the hold
        // `.`/`..` are not names in this namespace (see `DirEnt`); `System` objects are unafs's internal bookkeeping.
        let entries: Vec<_> = entries.into_iter().filter(|e| e.name != "." && e.name != ".." && e.kind != ::unafs::FileKind::System).collect();
        // The size and the time are in each object's own record: a hold for every few of them, so that what is read stays read.
        const RECORDS: usize = 64;
        let mut list = Vec::with_capacity(entries.len());
        for part in entries.chunks(RECORDS) {
            let rows = crate::fs::unafs::with_unafs_read(|fs| {
                let same = fs.root_generation() == made;
                let mut rows = Vec::with_capacity(part.len());
                for e in part {
                    // Something was saved since the names were read: the name says which object it is now, or that it is gone.
                    let id = if same { Ok(e.inode_id) } else { self.find(fs, End::From, &alloc::format!("{}/{}", path.trim_end_matches('/'), e.name)) };
                    let ino = match id.and_then(|id| fs.read_inode(id)) {
                        Ok(i) => Some(i),
                        Err(_) if crate::fs::unafs::runs_again(fs) => return Err(VfsError::Backend("busy")),
                        Err(::unafs::fs::FileSystemError::NotFound | ::unafs::fs::FileSystemError::RootMissing) if !same => continue,
                        Err(_) => {
                            serial_println!("[vfs] list {}: the record of {} could not be read; its size shows as 0", path, e.name);
                            None
                        }
                    };
                    rows.push(DirEnt {
                        name: e.name.clone(),
                        kind: native_kind(ino.as_ref().map_or(e.kind, |i| i.kind)),
                        size: ino.as_ref().map_or(0, |i| i.size),
                        // UNAFSTIME (B308): the inode's mtime; 0 = unknown renders `None`, never fabricated.
                        mtime: ino.as_ref().and_then(|i| crate::fs::unafstime::vfs_time(i.mtime)),
                    });
                }
                Ok(rows)
            })
            .map_err(unafs_err)??;
            list.extend(rows);
        }
        Ok(list)
    }

    fn read_dir_kinds(&self, rel: &str) -> Result<Vec<(String, NodeKind)>, VfsError> {
        let path = native_abs(rel); let mut tx = TxCost::default(); // JOBSCAN (B497): the directory blob alone — one bounded transaction, no inode read per row
        crate::fs::unafs::with_unafs_read(|fs| {
            tx.start(); let id = fs.resolve_path(&path); tx.resolved(fs.root_generation()); let id = id.map_err(native_miss)?;
            let entries = fs.ls(id).map_err(native_ls_miss)?;
            Ok(entries.into_iter().filter(|e| e.name != "." && e.name != ".." && e.kind != ::unafs::FileKind::System).map(|e| (e.name, native_kind(e.kind))).collect())
        })
        .map_err(unafs_err).and_then(|r| { tx.report("list", &path); r }) // VFSTXCOST (B522): `[vfs] tx` over 20 ms, after the hold
    }

    /// MEMROOM (SBRKCEIL D1): the window off `UnaFS::ls_visit` (64 KiB pieces, one entry decoded at a time): no
    /// `Vec<DirEntry>`, no inode read per row, nothing sized by the directory, so no `What::List` charge.
    fn list_window(&self, rel: &str, off: u64, cap: usize, out: &mut Vec<u8>) -> Result<(), VfsError> {
        let path = native_abs(rel); let mut tx = TxCost::default();
        let mut w = ListWindow::new(off, cap, out)?;
        crate::fs::unafs::with_unafs_read(|fs| {
            tx.start(); let id = fs.resolve_path(&path); tx.resolved(fs.root_generation()); let id = id.map_err(|_| VfsError::NoSuchPath)?;
            w.clear();
            fs.ls_visit(id, |name, kind| name != "." && name != ".." && kind != ::unafs::FileKind::System && w.push(name, native_kind(kind))).map_err(|e| match e {
                ::unafs::fs::FileSystemError::NotADirectory => VfsError::NotADirectory,
                _ => VfsError::Backend("list"),
            })
        })
        .map_err(unafs_err).and_then(|r| { tx.report("list", &path); r })
    }


    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        let path = native_abs(rel); let mut tx = TxCost::default();
        crate::fs::unafs::with_unafs_read(|fs| {
            tx.start(); let id = self.find(fs, End::From, rel); tx.resolved(fs.root_generation()); let id = id.map_err(native_miss)?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            Ok(Stat {
                kind: native_kind(ino.kind),
                size: ino.size,
                id: Some(id), // ATTRSURF (B294): the inode id is the object's identity
                mtime: if ino.mtime == 0 { None } else { Some(ino.mtime) }, // UNAFSTIME (B308): the inode's stamp
            })
        })
        .map_err(unafs_err).and_then(|r| { tx.report("resolve", &path); r }) // VFSTXCOST (B522): `[vfs] tx` over 20 ms, after the hold
    }

    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        let path = native_abs(rel); let mut tx = TxCost::default(); #[cfg(all(target_arch = "x86_64", feature = "wc"))] { let _ = &mut tx; return crate::fs::unafs::splitread::read(&path, offset, len as u64).map_err(|m| match m { crate::fs::unafs::splitread::ReadMiss::NoSuchPath => VfsError::NoSuchPath, crate::fs::unafs::splitread::ReadMiss::IsADirectory => VfsError::IsADirectory, crate::fs::unafs::splitread::ReadMiss::Failed => VfsError::Backend("unafs-read"), crate::fs::unafs::splitread::ReadMiss::Mount(e) => unafs_err(e) }); } // HIDSTALL2 (B670): the data read leaves MOUNT (LINE-NEUTRAL append)
        crate::fs::unafs::with_unafs_read(|fs| {
            tx.start(); let id = fs.resolve_path(&path); tx.resolved(fs.root_generation()); let id = id.map_err(native_miss)?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::IsADirectory);
            }
            fs.read_data(id, offset, len as u64)
                .map_err(|_| VfsError::Backend("unafs-read"))
        })
        .map_err(unafs_err).and_then(|r| { tx.report("read", &path); r }) // VFSTXCOST (B522): `[vfs] tx` over 20 ms, after the hold
    }

    fn read_as(&self, rel: &str, principal: &str, off: u64, len: usize, max_size: u64) -> Result<(Stat, Vec<u8>), VfsError> {
        // PATHAUTH3 (SR10257): one hold, one inode id — the id the ACL was asked about is the id whose bytes are read.
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            if !matches!(crate::fs::unafs::read_authz_at(fs, id, principal, Some(&path)), crate::fs::unafs::ReadAuthz::Permit) {
                native_say_doubt(fs, id, principal, Some(&path)); return Err(VfsError::Denied);
            }
            let ino = fs.read_inode(id).map_err(native_miss)?;
            let st = Stat { kind: native_kind(ino.kind), size: ino.size, id: Some(id), mtime: if ino.mtime == 0 { None } else { Some(ino.mtime) } };
            if st.kind == NodeKind::Dir || st.size > max_size || off >= st.size || len == 0 {
                return Ok((st, Vec::new()));
            }
            let b = fs.read_data(id, off, ((st.size - off) as usize).min(len) as u64).map_err(|_| VfsError::Backend("unafs-read"))?;
            Ok((st, b))
        })
        .map_err(unafs_err)?
    }

    fn authorize_read(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        // NATIVE POSTURE (doc §5): per-object owner/grants ACL. Defer to the one
        // read_authz evaluator (owner/grant-with-CAP_READ/public, fail-closed on
        // a deleted object) — identical semantics to the live SYS_OPEN check.
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = self.find(fs, End::From, rel).map_err(native_miss)?;
            match crate::fs::unafs::read_authz_at(fs, id, principal, self.hint(&path)) {
                crate::fs::unafs::ReadAuthz::Permit => Ok(()),
                crate::fs::unafs::ReadAuthz::DenyNoLiveObject => Err(VfsError::Backend("unafs-read")), // BUSYKERNEL (SR10235): a resolved inode that could not be read is a read error (still refused), never -EACCES
                _ => Err(VfsError::Denied),
            }
        })
        .map_err(unafs_err)?
    }

    fn authorize_write(&self, rel: &str, principal: &str, want: pathauth_core::Want) -> Result<(), VfsError> {
        // NATIVE WRITE POSTURE (VFS-2): per-object owner/grants ACL, WRITE right.
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?; if let pathauth_core::Want::Leave(_) = want { let eo = native_own_row(fs, id); let (pid, _) = native_parent(fs, rel)?; return native_write_authz(fs, pid, principal, pathauth_core::Want::Leave(eo.as_deref()), Some(&native_parent_abs(rel))); } // PATHAUTH3 C6: Leave asks the PARENT with the entry's own row
            native_write_authz(fs, id, principal, want, Some(&path))
        })
        .map_err(unafs_err)?
    }

    fn create(&self, rel: &str, kind: NodeKind, principal: &str) -> Result<Stat, VfsError> {
        crate::fs::unafs::with_unafs_write(|fs| {
            // Create authorizes against the PARENT directory's write ACL (the
            // leaf does not exist yet), then plants the node under it.
            let (abs, (parent_id, leaf)) = (self.place(fs, End::From, rel, principal)?, self.parent(fs, End::From, rel)?);
            native_write_or_say(fs, parent_id, principal, pathauth_core::Want::Enter, self.hint(&native_parent_abs(rel)))?;
            // VFSROUTE: locate-first, the same create discipline the FAT twin uses, so an existing
            // name is refused with the ONE spelling every caller tests for (`Backend("exists")`)
            // instead of the crate's own `FileExists` arriving as an opaque backend string. The verb
            // renders it `-EEXIST` for every volume.
            if self.find(fs, End::From, rel).is_ok() {
                return Err(VfsError::Backend("exists"));
            }
            let id = match kind {
                NodeKind::File => fs
                    .create_file(parent_id, leaf)
                    .map_err(|e| native_make_miss(e, "unafs-create"))?,
                NodeKind::Dir => fs
                    .mkdir(parent_id, leaf)
                    .map_err(|e| native_make_miss(e, "unafs-mkdir"))?,
            };
            // The new object ACQUIRES A REAL OWNER — the creating principal — so
            // it is not left world-writable (do-it-right: a native object carries
            // its own per-object ACL, unlike the foreign volume it may be copied
            // from). Kernel-created objects stay public (no owner row).
            if principal != KERNEL_PRINCIPAL && !crate::fs::rootacl::under_system(fs, parent_id) { // ROOTACL (B456): under a system tree the new object inherits `system`
                fs.set_attribute(
                    id,
                    alloc::string::String::from("owner"),
                    ::unafs::inode::AttributeValue::String(principal.to_string()),
                )
                .map_err(|_| VfsError::Backend("unafs-owner"))?;
            } else if principal == KERNEL_PRINCIPAL { if let Some(r) = pathauth_core::create_row(&abs, native_own_row(fs, parent_id).as_deref()).map(String::from) { fs.set_attribute(id, String::from("owner"), ::unafs::inode::AttributeValue::String(r)).map_err(|_| VfsError::Backend("unafs-owner"))?; } } // PATHAUTH2 (SR10257): a kernel-made object takes its parent's own row (`machine` under the kernel's directories, the home owner's in a home; none under a system tree or for /var/tmp)
            Ok(Stat {
                kind,
                size: 0,
                id: Some(id), // ATTRSURF (B294)
                mtime: None,
            })
        })
        .map_err(unafs_err)?
    }

    fn write(&self, rel: &str, offset: u64, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        self.write_kept(rel, offset, data, principal, None)
    }

    fn write_by_program(&self, rel: &str, offset: u64, data: &[u8], principal: &str, spent: &AtomicBool) -> Result<usize, VfsError> {
        self.write_kept(rel, offset, data, principal, Some(spent))
    }

    fn truncate_by_program(&self, rel: &str, size: u64, principal: &str, spent: &AtomicBool) -> Result<(), VfsError> {
        self.truncate_kept(rel, size, principal, Some(spent))
    }

    fn version_count(&self, rel: &str) -> usize {
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| fs.resolve_path(&path).and_then(|id| fs.versions(id)).map_or(0, |v| v.len())).unwrap_or(0)
    }

    fn truncate(&self, rel: &str, size: u64, principal: &str) -> Result<(), VfsError> {
        self.truncate_kept(rel, size, principal, None)
    }

    /// UNAFSPERMIT (SR10262, L4): the crate's `replace_data`, one transaction on the same inode.
    fn replace_contents(&self, rel: &str, data: &[u8], principal: &str) -> Result<(), VfsError> {
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_write(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::IsADirectory);
            }
            crate::fs::unafs::diskfull::replace_root(fs, self.volume_name(), id, data)
        })
        .map_err(unafs_err).and_then(|r| { crate::fs::unafs::diskfull::after_hold(); r })
    }

    fn unlink(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        crate::fs::unafs::with_unafs_write(|fs| {
            let path = self.place(fs, End::From, rel, principal)?; let id = self.find(fs, End::From, rel).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, self.hint(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::IsADirectory); // directory removal is a separate verb
            }
            let (parent_id, leaf) = self.parent(fs, End::From, rel)?; let eo = native_own_row(fs, id); native_write_or_say(fs, parent_id, principal, pathauth_core::Want::Leave(eo.as_deref()), self.hint(&native_parent_abs(rel)))?; // PATHAUTH2 (SR10257): the leaving directory too — an entry of the kernel's (or another's) directory is removed by nobody else
            if crate::fs::openobj::native_begin_unlink(id) { return native_unlink_pinned(fs, id, parent_id, &leaf); } fs.unlink(parent_id, &leaf) // PATHAUTH3 R2.5 (SR10269): a pinned file is orphaned, not freed
                .map_err(|_| VfsError::Backend("unafs-unlink"))?;
            Ok(())
        })
        .map_err(unafs_err)?
    }

    // --- VFSROUTE (orin 17) ---------------------------------------------------------------

    /// The native volume is journaled and read-write since K4 — but WHETHER A WRITE REACHES THE MEDIUM
    /// is the block layer’s answer, not this backend’s, so SDWRITE (A60) forwards it instead of asserting.
    fn write_veto(&self) -> Option<&'static str> {
        #[cfg(feature = "sdwrite")] { crate::drivers::block::native_mount_write_veto() } #[cfg(not(feature = "sdwrite"))] { None }
    }

    fn rename(&self, from_rel: &str, to_rel: &str, principal: &str) -> Result<(), VfsError> {
        self.rename_as(from_rel, to_rel, principal, false)
    }

    fn rename_new(&self, from_rel: &str, to_rel: &str, principal: &str) -> Result<(), VfsError> {
        self.rename_as(from_rel, to_rel, principal, true)
    }

    fn in_folder(&self, h: &HeldFolders<'_>, _change: bool, f: &mut dyn FnMut(&dyn VfsBackend) -> Result<(), VfsError>) -> Result<(), VfsError> {
        f(&NativeBackend { volume: self.volume.clone(), at: Some(folderat::HeldNative::of(h)?) })
    }

    fn room(&self) -> Result<folderat::Room, VfsError> {
        crate::fs::unafs::with_unafs_read(|fs| {
            let block = ::unafs::BLOCK_SIZE;
            folderat::Room { total: fs.superblock().block_count * block, free: fs.free_blocks() * block, block: block as u32, read_only: fs.read_only() }
        })
        .map_err(unafs_err)
    }

    /// UNLINKRING-SAVE (SR10262, review N4): the crate's `rename_over`. The name keeps the replaced file's access: when that file
    /// has an owner (its own row or its folder's), the moved file's `owner` and `grants:` rows become exactly its rows, whoever owned the moved file, in the
    /// swap's own transaction. Else replacing Alice's document with Bob's would make Bob the owner of her history and let his
    /// grantees read it. `who` must be able to read the replaced file. A replaced file that NO owner row governs was public, its
    /// history with it: the moved file then keeps its own rows, so a private file moved over a public name stays private.
    /// (A name the `system` owns has an owner row and reads for everyone: a private file an administrator moves over it does too.)
    /// `who` must also be able to WRITE both files, and when the moved file's owner would change, be that owner (or the kernel):
    /// else Bob, moving Alice's file over his own, would have it for good, a write grant on it being enough.
    fn rename_over(&self, from_rel: &str, to_rel: &str, principal: &str, who: &str, keep: Keep) -> Result<(), VfsError> {
        use ::unafs::inode::AttributeValue;
        let mut held = None;
        crate::fs::unafs::with_unafs_write(|fs| {
            let (from, to) = (self.place(fs, End::From, from_rel, who)?, self.place(fs, End::To, to_rel, who)?);
            let id = self.find(fs, End::From, from_rel).map_err(native_miss)?;
            let asked = if who == principal { &[principal][..] } else { &[principal, who][..] };
            for &p in asked {
                native_write_or_say(fs, id, p, pathauth_core::Want::Modify, self.hint(&from))?;
            }
            let (sparent, sleaf) = self.parent(fs, End::From, from_rel)?;
            let (dparent, dleaf) = self.parent(fs, End::To, to_rel)?;
            self.may_move(fs, id, sparent, dparent, who)?;
            if !matches!(native_kind(fs.read_inode(dparent).map_err(native_miss)?.kind), NodeKind::Dir) {
                return Err(VfsError::NotADirectory); // a new name below a file
            }
            let mut rows: Vec<(String, Option<AttributeValue>)> = Vec::new();
            let mut keeps = keep == Keep::Person;
            let old = match self.find(fs, End::To, to_rel).map_err(native_miss) {
                Ok(o) if o == id && self.at.is_some() => return Ok(()), // the same name twice
                Ok(o) => (o != id).then_some(o),
                Err(VfsError::NoSuchPath) => None,
                Err(e) => return Err(e), // READSIDE (SR10244): unreadable is not absent
            };
            if let Some(old) = old {
                let row = native_own_row(fs, old);
                for &p in asked {
                    native_write_or_say(fs, old, p, pathauth_core::Want::Modify, self.hint(&to))?;
                    native_write_or_say(fs, dparent, p, pathauth_core::Want::Leave(row.as_deref()), self.hint(&native_parent_abs(to_rel)))?; // the replaced entry leaves its folder, as in `unlink`
                }
                native_read_gate(fs, old, who, self.hint(&to))?;
                // RENAMEOPEN (SR10883, SR10927): a program's rename lets the open file live on without a name, and its versions stay with the
                // name. A person's save over an open file is refused, as before.
                held = (crate::fs::openobj::native_pins(old).0 != 0).then_some(old);
                if held.is_some() && keep != Keep::Program {
                    // PATHAUTH3 R2.5 (SR10269): an open object lives until its last close, and this step frees the one it replaces.
                    serial_println!("[openobj] rename-over refused id={} path={} reason=open", old, to);
                    return Err(VfsError::Backend(IN_USE));
                }
                let (src, dst) = (fs.read_inode(id).map_err(native_miss)?, fs.read_inode(old).map_err(native_miss)?);
                let folder = matches!(native_kind(src.kind), NodeKind::Dir);
                if matches!(native_kind(dst.kind), NodeKind::Dir) {
                    return if folder && keep == Keep::Program { native_replace_dir(fs, old, (sparent, &sleaf), (dparent, &dleaf)) } else { Err(VfsError::IsADirectory) };
                }
                if folder {
                    return Err(VfsError::NotADirectory);
                }
                if keep == Keep::Program {
                    keeps = !fs.versions(old).map_err(|_| VfsError::Backend("unafs-read"))?.is_empty(); // unreadable is not "none": the rename would lose them
                }
                // PATHAUTH3 R1b (SR10269): the row that governs, the object's own or its folder's.
                use crate::fs::unafs::{effective_row, EffRow};
                let (name_row, moved_row) = (effective_row(fs, &dst, self.hint(&to)), effective_row(fs, &src, self.hint(&from)));
                if matches!(name_row, EffRow::Doubt) || matches!(moved_row, EffRow::Doubt) {
                    return Err(VfsError::Denied);
                }
                if let Some(name_owner) = name_row.owner() {
                    if moved_row.owner().is_some_and(|o| o != name_owner && o != who) && who != KERNEL_PRINCIPAL {
                        return Err(VfsError::Denied); // the move would take the file from its owner
                    }
                    let access = |k: &str| k == "owner" || k.starts_with("grants:");
                    rows.extend(src.attributes.keys().chain(src.large_attributes.keys()).filter(|k| access(k) && !dst.attributes.contains_key(*k)).map(|k| (k.clone(), None)));
                    rows.extend(dst.attributes.iter().filter(|(k, _)| access(k)).map(|(k, v)| (k.clone(), Some(v.clone()))));
                }
            }
            if let Some(old) = held.filter(|&old| crate::fs::openobj::native_begin_unlink(old)) {
                return native_replace_open(fs, old, id, (sparent, &sleaf), (dparent, &dleaf), &rows, keeps);
            }
            held = None;
            crate::fs::unafs::diskfull::rename_root(fs, self.volume_name(), (sparent, &sleaf), (dparent, &dleaf), &rows, keeps)
        })
        .map_err(unafs_err).and_then(|r| { crate::fs::unafs::diskfull::after_hold(); r })
        .inspect_err(|_| if let Some(old) = held { crate::fs::openobj::native_set_state(old, crate::fs::openobj::State::Live) }) // nothing landed: it has its name still
    }

    /// RMDIR (SO18): the native volume can remove a directory. **This method is the whole of the
    /// SO18 fix at this layer, and what it replaces is a COMMENT saying it could not exist.**
    ///
    /// VFSROUTE gave `remove_dir` a refusing default and `NativeBackend` inherited it, because the
    /// UnaFS crate carried no directory removal at all — so on every board whose root is UnaFS
    /// (Pi, Orin) `rmdir /D` and `rm -r /D` printed an honest `-ENOTSUP` and the capability was
    /// simply absent. `UnaFS::rmdir` is that primitive; this is the trait method over it.
    ///
    /// It is `unlink`'s body with ONE question added and one swapped:
    /// * authorize FIRST, through the same `native_write_authz` — the same U6 `owner` /
    ///   `grants:<principal>` rows, the same `RIGHT_WRITE` bit. A directory is an object with an
    ///   ACL like any other; removing one is a write to it.
    /// * a FILE is [`VfsError::NotADirectory`] (where `unlink` answers `IsADirectory` for the
    ///   mirror case) — the trait's contract, and what makes the shell able to say "use `rm`".
    /// * the VOLUME ROOT is [`VfsError::IsADirectory`]: `native_parent` finds no leaf to unhook in
    ///   a bare `""`/`"/"`, which is the trait's stated spelling for "the root is never removable".
    /// * a NON-EMPTY directory is [`VfsError::Backend`]`("not-empty")` — the ONE spelling
    ///   `fs_rmdir` tests for to print `-ENOTEMPTY`. It is mapped from the crate's own
    ///   `DirectoryNotEmpty` rather than guessed at from a locate-first re-scan, because the
    ///   emptiness test and the removal must be inside the crate's single CoW transaction; a
    ///   check made out here would be a TOCTOU window between two mount calls.
    fn remove_dir(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        crate::fs::unafs::with_unafs_write(|fs| {
            let path = self.place(fs, End::From, rel, principal)?; let id = self.find(fs, End::From, rel).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, self.hint(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            if !matches!(native_kind(ino.kind), NodeKind::Dir) {
                return Err(VfsError::NotADirectory); // a file is `unlink`'s business
            }
            let (parent_id, leaf) = self.parent(fs, End::From, rel)?; let eo = native_own_row(fs, id); native_write_or_say(fs, parent_id, principal, pathauth_core::Want::Leave(eo.as_deref()), self.hint(&native_parent_abs(rel)))?; // bare root -> IsADirectory. PATHAUTH2 (SR10257): the leaving directory too
            fs.rmdir(parent_id, &leaf).map(|_| crate::fs::openobj::native_set_state(id, crate::fs::openobj::State::Gone)).map_err(|e| match e { // PATHAUTH3 R2.5: a removed directory's holders get -ENOENT
                ::unafs::fs::FileSystemError::DirectoryNotEmpty => VfsError::Backend("not-empty"),
                ::unafs::fs::FileSystemError::NotADirectory => VfsError::NotADirectory,
                ::unafs::fs::FileSystemError::IsADirectory => VfsError::IsADirectory,
                ::unafs::fs::FileSystemError::NotFound => VfsError::NoSuchPath,
                _ => VfsError::Backend("unafs-rmdir"),
            })
        })
        .map_err(unafs_err)?
    }

    fn remove_attr(&self, rel: &str, key: &str, principal: &str) -> Result<(), VfsError> {
        attr_key_guard(key, principal)?; // ATTRSURF: dropping `owner` would make the object public — ACL rows are not attributes to a non-kernel caller
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_write(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            fs.remove_attribute(id, key)
                .map_err(|_| VfsError::Backend("unafs-rmattr"))
        })
        .map_err(unafs_err)?
    }

    // --- ATTRSURF (B299): the attribute surface over the one coherent mount -------------------

    fn set_attr(&self, rel: &str, key: &str, value: AttrValue, principal: &str) -> Result<(), VfsError> {
        attr_key_guard(key, principal)?;
        value.check()?;
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_write(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            fs.set_attribute(id, key.to_string(), value.clone().into_native()) // `with_unafs` takes FnMut
                .map_err(|_| VfsError::Backend("unafs-setattr"))
        })
        .map_err(unafs_err)?
    }

    /// ATTRCOLUMNS (B402): every key guarded and checked like `set_attr`, the write authorized once, then the keys
    /// staged with autocommit OFF and ONE commit (the K9 batch shape: `native_acl_write_on`). No early return
    /// between the two `set_autocommit` calls; a failed stage commits nothing and discards the cached mount.
    fn set_attrs(&self, rel: &str, kv: &[(String, Option<AttrValue>)], principal: &str) -> Result<(), VfsError> {
        for (k, v) in kv.iter() {
            attr_key_guard(k, principal)?;
            if let Some(v) = v {
                v.check()?;
            }
        }
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_write(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, Some(&path))?;
            fs.set_autocommit(false);
            let mut staged = true;
            for (k, v) in kv.iter() {
                let r = match v {
                    Some(v) => fs.set_attribute(id, k.clone(), v.clone().into_native()).is_ok(),
                    None => matches!(fs.get_attribute(id, k), Ok(None)) || fs.remove_attribute(id, k).is_ok(),
                };
                if !r {
                    staged = false;
                    break;
                }
            }
            let ok = staged && { #[cfg(all(target_arch = "x86_64", feature = "wc"))] let c = true; #[cfg(not(all(target_arch = "x86_64", feature = "wc")))] let c = fs.commit().is_ok(); c }; // UNAFSWRITE (B825): under `wc` the commit is `with_unafs_write`'s, split around the card writes (LINE-NEUTRAL)
            if !ok {
                crate::fs::unafs::request_mount_discard();
            }
            fs.set_autocommit(true);
            if ok { Ok(()) } else { Err(VfsError::Backend("unafs-setattrs")) }
        })
        .map_err(unafs_err)?
    }

    /// BOOT80 (B350): the batch create over the one coherent mount — authorized against the directory's
    /// write ACL like `create`, every key and value checked like `set_attr`, a non-kernel creator
    /// recorded as `owner` like `create`; then ONE `create_files_batch` (one root flip). An existing
    /// name refuses the whole batch (`Backend("exists")`) and nothing lands.
    fn create_files_batch(&self, rel: &str, files: Vec<(String, Vec<(String, AttrValue)>)>, principal: &str) -> Result<usize, VfsError> {
        for (_, attrs) in files.iter() {
            for (k, v) in attrs.iter() {
                attr_key_guard(k, principal)?;
                v.check()?;
            }
        }
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_write(|fs| {
            let dir = fs.resolve_path(&path).map_err(native_miss)?;
            native_write_or_say(fs, dir, principal, pathauth_core::Want::Enter, Some(&path))?;
            let mut batch = Vec::with_capacity(files.len());
            for (name, attrs) in files.iter() {
                let mut attributes = alloc::collections::BTreeMap::new();
                for (k, v) in attrs.iter() {
                    attributes.insert(k.clone(), v.clone().into_native());
                }
                if principal != KERNEL_PRINCIPAL && !crate::fs::rootacl::under_system(fs, dir) { // ROOTACL (B456): inherits `system`
                    attributes.insert(String::from("owner"), ::unafs::inode::AttributeValue::String(principal.to_string()));
                } else if principal == KERNEL_PRINCIPAL { if let Some(r) = pathauth_core::create_row(&alloc::format!("{}/{}", path.trim_end_matches('/'), name), native_own_row(fs, dir).as_deref()).map(String::from) { attributes.entry(String::from("owner")).or_insert(::unafs::inode::AttributeValue::String(r)); } } // PATHAUTH2 (SR10257): create_row, as `create` (a row the kernel names itself is kept)
                batch.push(::unafs::BatchFile { name: name.clone(), data: Vec::new(), attributes });
            }
            match fs.create_files_batch(dir, batch) {
                Ok(ids) => Ok(ids.len()),
                Err(::unafs::fs::FileSystemError::FileExists) => Err(VfsError::Backend("exists")),
                Err(_) => Err(VfsError::Backend("unafs-batch")),
            }
        })
        .map_err(unafs_err)?
    }

    fn get_attr(&self, rel: &str, key: &str, principal: &str) -> Result<AttrValue, VfsError> {
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_read_gate(fs, id, principal, Some(&path))?;
            match fs.get_attribute(id, key) {
                Ok(Some(v)) => Ok(AttrValue::from_native(v)),
                Ok(None) => Err(VfsError::Backend("no-attr")),
                Err(_) => Err(VfsError::Backend("unafs-getattr")),
            }
        })
        .map_err(unafs_err)?
    }

    fn list_attrs(&self, rel: &str, principal: &str) -> Result<Vec<(String, AttrValue)>, VfsError> {
        let path = native_abs(rel);
        crate::fs::unafs::with_unafs_read(|fs| {
            let id = fs.resolve_path(&path).map_err(native_miss)?;
            native_read_gate(fs, id, principal, Some(&path))?;
            let ino = fs.read_inode(id).map_err(native_miss)?;
            let mut out: Vec<(String, AttrValue)> = ino
                .attributes
                .iter()
                .map(|(k, v)| (k.clone(), AttrValue::from_native(v.clone())))
                .collect();
            // Spilled (> 256 B) values live in their own extents; read each through the crate.
            for k in ino.large_attributes.keys() {
                if let Ok(Some(v)) = fs.get_attribute(id, k) {
                    out.push((k.clone(), AttrValue::from_native(v)));
                }
            }
            out.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(out)
        })
        .map_err(unafs_err)?
    }

    /// MEMROOM (CONDITIONS-R3 1): the crate's `query_limited` — never a hit set sized by stored data. Hits the
    /// principal may not read are dropped AFTER the cut, so `more` stays true and the caller refuses: conservative.
    fn query_limited(&self, expr: &str, principal: &str, limit: usize) -> Result<(Vec<(u64, String)>, bool), VfsError> {
        crate::fs::unafs::with_unafs_read(|fs| {
            let (hits, more) = fs.query_limited(expr, limit).map_err(|e| match e {
                ::unafs::fs::FileSystemError::Query(_) => VfsError::Backend("bad-query"),
                ::unafs::fs::FileSystemError::OutOfMemory => VfsError::Backend("nomem"),
                _ => VfsError::Backend("unafs-query"),
            })?;
            let mut out = Vec::new(); let _quiet = crate::fs::pathauth::QuietDoubts::hold(); // PATHAUTH3: a search raises no notice
            if out.try_reserve_exact(hits.len()).is_err() {
                return Err(VfsError::Backend("nomem"));
            }
            let _quiet = crate::fs::pathauth::QuietDoubts::hold();
            for h in hits {
                if native_read_gate(fs, h.inode_id, principal, Some(&h.path)).is_ok() {
                    out.push((h.inode_id, h.path));
                }
            }
            Ok((out, more))
        })
        .map_err(unafs_err)?
    }

    fn query(&self, expr: &str, principal: &str) -> Result<Vec<(u64, String)>, VfsError> {
        crate::fs::unafs::with_unafs_read(|fs| {
            let hits = fs.query(expr).map_err(|e| match e {
                ::unafs::fs::FileSystemError::Query(_) => VfsError::Backend("bad-query"),
                _ => VfsError::Backend("unafs-query"),
            })?;
            // F3F4: the crate returns `QueryHit { inode_id, path, score }` — the path comes from its
            // parent pointers, so the v1 kernel reverse walk (`native_query_paths`) is gone (merge9 fold).
            let mut out = Vec::new(); let _quiet = crate::fs::pathauth::QuietDoubts::hold();
            for h in hits {
                // ACL on results: a hit the principal may not read is DROPPED, never shown.
                if native_read_gate(fs, h.inode_id, principal, Some(&h.path)).is_ok() {
                    out.push((h.inode_id, h.path));
                }
            }
            Ok(out)
        })
        .map_err(unafs_err)?
    }
}

/// A volume-relative path → the absolute path the unafs `resolve_path` expects
/// (it is rooted at `/`). `""` → `"/"`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_abs(rel: &str) -> String {
    if rel.is_empty() || rel == "/" {
        "/".to_string()
    } else if rel.starts_with('/') {
        rel.to_string()
    } else {
        let mut s = String::from("/");
        s.push_str(rel);
        s
    }
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_kind(k: ::unafs::inode::FileKind) -> NodeKind {
    match k {
        ::unafs::inode::FileKind::Directory => NodeKind::Dir,
        _ => NodeKind::File,
    }
}

// =========================================================================================
// VFS-1 witness — unit-shaped proof that resolution composes across TWO backends.
//
// Arch-neutral (no disk, no unafs/fat mount): two in-RAM mock backends stand in for the
// native and FAT volumes, mounted at "/" and "/usb". The witness asserts that (a) longest-
// prefix resolution routes each path to the right backend with the right volume-relative
// remainder, (b) the boundary rule keeps "/usbfoo" on the root volume, (c) read composes
// across both, and (d) the two ACL postures (per-object native vs volume-level foreign)
// each deny and permit as designed. It compiles on BOTH arches (proving the spine is
// arch-neutral) and is a pure function a follow-up may wire behind the `witness` feature.
// =========================================================================================

/// A minimal in-RAM backend for the witness: a flat name→bytes map plus a fixed
/// ACL posture. Not a production adapter — it exists only to exercise the
/// resolver and the trait's open contract without a mounted volume.
#[doc(hidden)]
pub struct MockBackend {
    name: String,
    files: Vec<(String, Vec<u8>)>,
    /// `None` = per-object native-style (owner == "alice", public otherwise);
    /// `Some((principal, world))` = foreign volume-level posture.
    foreign: Option<(String, bool)>,
}

#[doc(hidden)]
impl MockBackend {
    fn native(name: &str) -> Self {
        Self {
            name: name.to_string(),
            files: alloc::vec![("/a.txt".to_string(), alloc::vec![1u8, 2, 3])],
            foreign: None,
        }
    }
    fn foreign(name: &str, principal: &str, world: bool) -> Self {
        Self {
            name: name.to_string(),
            files: alloc::vec![("/b.txt".to_string(), alloc::vec![9u8, 8])],
            foreign: Some((principal.to_string(), world)),
        }
    }
}

#[doc(hidden)]
impl VfsBackend for MockBackend {
    fn volume_name(&self) -> &str {
        &self.name
    }

    /// VOLID (orin 18): `None`, and this is the implementor that shows why the trait returns
    /// an `Option` instead of merely being required.
    ///
    /// A mock's storage is its own `files` map, in this object's RAM. Nothing else in the
    /// system can address it, so the only mount that IS this storage is this very object —
    /// which [`same_storage`] settles on object identity before it ever calls this method. A
    /// name-derived id would be strictly WORSE than nothing: two `MockBackend::native("native")`
    /// values are two different `Vec`s, and an id off the name would call them one volume and
    /// admit a rename between them. That is the corrupting direction, from the exact instinct
    /// (fall back to the name) that produced C1.
    ///
    /// So the honest answer is "I have no identity anything else could share", which is what
    /// `None` means. The witness legs are unaffected: none of them asks `same_volume`, and a
    /// rename within one mock would still be admitted by the object-identity floor.
    fn volume_id(&self) -> Option<u64> {
        None
    }

    fn read_dir(&self, _rel: &str) -> Result<Vec<DirEnt>, VfsError> {
        Ok(self
            .files
            .iter()
            .map(|(n, d)| DirEnt {
                name: n.trim_start_matches('/').to_string(),
                kind: NodeKind::File,
                size: d.len() as u64,
                mtime: None,
            })
            .collect())
    }
    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        if rel.is_empty() || rel == "/" {
            return Ok(Stat {
                kind: NodeKind::Dir,
                size: 0,
                id: None,
                mtime: None,
            });
        }
        self.files
            .iter()
            .find(|(n, _)| n == rel)
            .map(|(_, d)| Stat {
                kind: NodeKind::File,
                size: d.len() as u64,
                id: None,
                mtime: None,
            })
            .ok_or(VfsError::NoSuchPath)
    }
    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        let (_, d) = self
            .files
            .iter()
            .find(|(n, _)| n == rel)
            .ok_or(VfsError::NoSuchPath)?;
        let start = (offset as usize).min(d.len());
        let end = (start + len).min(d.len());
        Ok(d[start..end].to_vec())
    }
    fn authorize_read(&self, _rel: &str, principal: &str) -> Result<(), VfsError> {
        match &self.foreign {
            // Foreign: volume-level capability.
            Some((p, world)) => {
                if *world || principal == p || principal == KERNEL_PRINCIPAL {
                    Ok(())
                } else {
                    Err(VfsError::Denied)
                }
            }
            // Native-style: owner "alice", public to none else (kernel always).
            None => {
                if principal == "alice" || principal == KERNEL_PRINCIPAL {
                    Ok(())
                } else {
                    Err(VfsError::Denied)
                }
            }
        }
    }
}

/// The VFS-1 resolution witness. Returns `Ok(())` when every assertion holds;
/// `Err(reason)` names the first that failed. Pure and arch-neutral.
pub fn vfs1_resolution_witness() -> Result<(), &'static str> {
    let mut mt = MountTable::new();
    mt.mount("/", Box::new(MockBackend::native("native")));
    mt.mount("/usb", Box::new(MockBackend::foreign("usb", "installer", false)));

    // (a) longest-prefix routing + relative remainder.
    let (b, rel) = mt.resolve("/usb/b.txt").map_err(|_| "resolve /usb/b.txt")?;
    if b.volume_name() != "usb" || rel != "/b.txt" {
        return Err("routing: /usb/b.txt -> wrong backend/rel");
    }
    let (b, rel) = mt.resolve("/a.txt").map_err(|_| "resolve /a.txt")?;
    if b.volume_name() != "native" || rel != "/a.txt" {
        return Err("routing: /a.txt -> wrong backend/rel");
    }
    // The mount point itself resolves to its backend with an empty remainder.
    let (b, rel) = mt.resolve("/usb").map_err(|_| "resolve /usb")?;
    if b.volume_name() != "usb" || !rel.is_empty() {
        return Err("routing: /usb (mount point) -> wrong backend/rel");
    }

    // (b) boundary rule: "/usbfoo" belongs to the root volume, not "/usb".
    let (b, rel) = mt.resolve("/usbfoo").map_err(|_| "resolve /usbfoo")?;
    if b.volume_name() != "native" || rel != "/usbfoo" {
        return Err("boundary: /usbfoo leaked into /usb");
    }

    // (c) read composes across both backends.
    if mt.read("/a.txt", 0, 8) != Ok(alloc::vec![1u8, 2, 3]) {
        return Err("read: native /a.txt");
    }
    if mt.read("/usb/b.txt", 0, 8) != Ok(alloc::vec![9u8, 8]) {
        return Err("read: foreign /usb/b.txt");
    }

    // (d) the two ACL postures.
    //   Native per-object: owner permitted, stranger denied, kernel permitted.
    if mt.open_read("/a.txt", "alice").is_err() {
        return Err("acl native: owner denied");
    }
    if mt.open_read("/a.txt", "mallory") != Err(VfsError::Denied) {
        return Err("acl native: stranger not denied");
    }
    if mt.open_read("/a.txt", KERNEL_PRINCIPAL).is_err() {
        return Err("acl native: kernel denied");
    }
    //   Foreign volume-level: mount principal permitted, others denied (not
    //   world-readable), kernel permitted.
    if mt.open_read("/usb/b.txt", "installer").is_err() {
        return Err("acl foreign: volume principal denied");
    }
    if mt.open_read("/usb/b.txt", "alice") != Err(VfsError::Denied) {
        return Err("acl foreign: non-volume principal not denied");
    }
    if mt.open_read("/usb/b.txt", KERNEL_PRINCIPAL).is_err() {
        return Err("acl foreign: kernel denied");
    }

    // (e) unmount is the foreign volume's revocation: after eject, /usb/... no
    // longer resolves to the usb backend (falls through to root -> NoSuchPath).
    mt.unmount("/usb");
    match mt.resolve("/usb/b.txt") {
        Ok((b, _)) if b.volume_name() == "native" => {}
        _ => return Err("unmount: /usb still bound after eject"),
    }

    Ok(())
}

// =========================================================================================
// VFS-2 write witnesses — self-verifying, self-cleaning proofs that a CREATE + WRITE + READ
// BACK round-trips through the mount table to each real backend on the live QEMU card. Unlike
// the arch-neutral `vfs1_resolution_witness` (in-RAM mocks), these mount the actual FAT /
// UnaFS adapter and exercise the disk write path, so they are aarch64-only and honest-skip on
// media that lacks the volume. Each runs once, cleans up its scratch file, and prints its own
// uncounted witness line. Wired into the storage battery in `syscall.rs` (VFS-2 adoption).
// =========================================================================================

/// VFS-2 FAT write witness: create → write → read-back → checksum on the FAT volume, routed
/// entirely through the `MountTable`/`FatBackend` write surface. Self-cleaning.
#[cfg(target_arch = "aarch64")]
pub fn vfs2_fat_write_witness() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // FATGROW (2026-08-22): the FAT directory-chain growth witness rides this pass.
    //
    // WHY HERE. It needs exactly what this function already has — a live writable FAT volume on the
    // boot block device, reached once, from a task with a real stack — and this is the only pass in
    // the `fs/` layer that has it: `fat::probe_once` is NOT reached on the Pi bare-metal boot
    // (verified against `target/serial-pi.log`: no `FS: FAT mounted` line), and every other FAT
    // write fixture lives in `arch/aarch64/syscall.rs`'s u7 launcher chain. Hanging it here keeps
    // the whole arc inside `fs/`.
    //
    // It runs BEFORE this witness's own scratch file rather than after, because the two are strictly
    // sequential and each is self-cleaning, and a leading call cannot be skipped by one of the early
    // `return`s below. `fatgrow_witness_once` does its own mount, its own storage-ready check and its
    // own honest SKIPPED line, so it costs this witness nothing but the call.
    //
    // ⚠ `#[cfg]` FOLDED ONTO THE STATEMENT (PARITY §5.3): this function is compiled into every
    // aarch64 build while `fatgrow_witness_once` is `witness`-gated, so the gate has to sit on the
    // call, not around the function. Knob-off, the statement does not exist before MIR.
    #[cfg(feature = "witness")]
    crate::fs::fat::fatgrow_witness_once();
    if crate::fs::fat::mount().is_err() {
        serial_println!(":: VFS2-fat: no FAT filesystem — skipped ::");
        return;
    }
    // FIXTURESAFE (SR10275): it works in the boot battery's folder only. A volume that came up after the battery looked for
    // one has no such folder, and its root is a person's.
    if !crate::fs::battery::is_open() {
        serial_println!(":: VFS2-fat: -> SKIP reason=no-battery-folder (no volume when the battery began) ::");
        return;
    }
    // Foreign volume mounted to the kernel principal (world_readable is a READ posture and does
    // not confer write — the witness writes as the volume principal `kernel`).
    let mut mt = MountTable::new();
    mt.mount("/", Box::new(FatBackend::new("fat", KERNEL_PRINCIPAL, true).rooted(crate::fs::battery::DIR)));

    let path = "/VFS2TST.TXT";
    let payload: &[u8] = b"VFS-2 FAT write-path witness bytes\n";
    if crate::fs::fixture::taken(&mt, path) {
        serial_println!(":: VFS2-fat: -> SKIP reason={} ::", crate::fs::fixture::taken_why(&mt, path));
        return;
    }

    if let Err(e) = mt.create(path, NodeKind::File, KERNEL_PRINCIPAL) {
        serial_println!(":: VFS2-fat: create {} failed {:?} :: FAIL ::", path, e);
        return;
    }
    let wrote = match mt.write(path, 0, payload, KERNEL_PRINCIPAL) {
        Ok(n) => n,
        Err(e) => {
            serial_println!(":: VFS2-fat: write {} failed {:?} :: FAIL ::", path, e);
            let _ = mt.unlink(path, KERNEL_PRINCIPAL);
            return;
        }
    };
    let back = match mt.read(path, 0, payload.len()) {
        Ok(b) => b,
        Err(e) => {
            serial_println!(":: VFS2-fat: readback {} failed {:?} :: FAIL ::", path, e);
            let _ = mt.unlink(path, KERNEL_PRINCIPAL);
            return;
        }
    };
    let ok = wrote == payload.len() && back == payload;
    let got = checksum(&back);
    let want = checksum(payload);
    let _ = mt.unlink(path, KERNEL_PRINCIPAL); // self-clean, whatever the verdict

    if ok && got == want {
        serial_println!(
            ":: VFS2: write test — created {}, wrote {}, readback OK :: PASS ::",
            path, wrote
        );
    } else {
        serial_println!(
            ":: VFS2-fat: readback mismatch on {} (wrote {}, sum {:#x} want {:#x}) :: FAIL ::",
            path, wrote, got, want
        );
    }
}

/// VFS-2 native write witness: create → write → read-back → checksum on the native UnaFS
/// volume, routed through the `MountTable`/`NativeBackend` write surface. Self-cleaning; honest
/// skip on media without a unafs partition.
#[cfg(target_arch = "aarch64")]
pub fn vfs2_native_write_witness() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if crate::fs::unafs::locate().is_err() {
        serial_println!(":: VFS2-native: no unafs volume — skipped ::");
        return;
    }
    let mut mt = MountTable::new();
    mt.mount("/", Box::new(NativeBackend::new("native")));

    let path = "/vfs2ntv.txt";
    let payload: &[u8] = b"VFS-2 native write-path witness bytes\n";
    if crate::fs::fixture::taken(&mt, path) {
        serial_println!(":: VFS2-native: -> SKIP reason={} ::", crate::fs::fixture::taken_why(&mt, path));
        return;
    }

    if let Err(e) = mt.create(path, NodeKind::File, KERNEL_PRINCIPAL) {
        serial_println!(":: VFS2-native: create {} failed {:?} :: FAIL ::", path, e);
        return;
    }
    let wrote = match mt.write(path, 0, payload, KERNEL_PRINCIPAL) {
        Ok(n) => n,
        Err(e) => {
            serial_println!(":: VFS2-native: write {} failed {:?} :: FAIL ::", path, e);
            let _ = mt.unlink(path, KERNEL_PRINCIPAL);
            return;
        }
    };
    let back = match mt.read(path, 0, payload.len()) {
        Ok(b) => b,
        Err(e) => {
            serial_println!(":: VFS2-native: readback {} failed {:?} :: FAIL ::", path, e);
            let _ = mt.unlink(path, KERNEL_PRINCIPAL);
            return;
        }
    };
    let ok = wrote == payload.len() && back == payload;
    let got = checksum(&back);
    let want = checksum(payload);
    let _ = mt.unlink(path, KERNEL_PRINCIPAL); // self-clean

    if ok && got == want {
        serial_println!(
            ":: VFS2: write test — created {}, wrote {}, readback OK :: PASS ::",
            path, wrote
        );
    } else {
        serial_println!(
            ":: VFS2-native: readback mismatch on {} (wrote {}, sum {:#x} want {:#x}) :: FAIL ::",
            path, wrote, got, want
        );
    }
}

/// A trivial additive byte checksum for the witnesses' read-back verification.
#[cfg(target_arch = "aarch64")]
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |a, &b| a.wrapping_add(b as u32))
}

// =========================================================================================
// VFS-3 USB-mount witness — proves the hot-plugged USB FAT stick lives in the VFS namespace
// (at `/usb`) ALONGSIDE the SD boot FAT (at `/boot`), each routing to its own block device, and
// that the USB volume is WRITABLE through the table (USB-WRITE cleared the old read-only guard:
// a `create` at `/usb/...` now lands a real entry rather than being refused).
//
// This is a METAL proof, honest-skip under QEMU: the USB stick is reached through the xHCI
// `Usb` source (PIUSB-27), which needs the BCM2711 PCIe RC + VL805 xHCI. QEMU raspi4b models no
// PCIe RC and attaches no usb-storage, so `mount_source(Usb)` finds no device and the witness
// prints the skip line there. The positive PASS line is the attended-metal evidence, the same
// posture the whole piusb line already carries ("attended-metal for positive verify").
// =========================================================================================

/// VFS-3 USB-mount witness: build a `MountTable` carrying the SD boot FAT at `/boot` and the USB
/// FAT stick at `/usb` (each on its own block source), then prove through the table that (a) the
/// USB volume is reachable — its root lists and a file reads back — and (b) the USB volume is
/// now WRITABLE: a `create` at `/usb/...` succeeds through the table (USB-WRITE made
/// `FatBackend::read_only()` false — the `Usb` source carries a verified BOT WRITE(10) path), so
/// the mount no longer refuses writes with `Unsupported`. Honest-skip when no USB volume is
/// present (always, under QEMU raspi4b).
#[cfg(target_arch = "aarch64")]
pub fn vfs3_usb_mount_witness() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    // Presence check at MountTable build time (doc §6 hot-mount): only bind /usb when the stick
    // is actually enumerated. Absent -> honest skip, no panic.
    if crate::fs::fat::mount_source(crate::fs::fat::BlockSource::Usb).is_err() {
        serial_println!(":: VFS3: usb-mount — no USB volume — skipped ::");
        return;
    }
    let mut mt = MountTable::new();
    // Both FAT volumes in ONE namespace, each on its own device — the SHELL-WRITE flag's core
    // concern (before VFS-3 the FatBackend could only ever reach the Default/boot device).
    mt.mount("/boot", Box::new(FatBackend::new("fat", KERNEL_PRINCIPAL, true)));
    mt.mount("/usb", Box::new(FatBackend::new_usb("usb", KERNEL_PRINCIPAL)));

    // (a) the USB root lists through the table.
    let entries = match mt.read_dir("/usb") {
        Ok(e) => e,
        Err(e) => {
            serial_println!(":: VFS3: usb-mount — read_dir /usb failed {:?} :: FAIL ::", e);
            return;
        }
    };
    // (b) read a real file back through the table (the first regular file in the root, if any).
    let mut read_bytes = 0usize;
    if let Some(f) = entries.iter().find(|e| matches!(e.kind, NodeKind::File)) {
        let path = alloc::format!("/usb/{}", f.name);
        match mt.read(&path, 0, 64) {
            Ok(b) => read_bytes = b.len(),
            Err(e) => {
                serial_println!(":: VFS3: usb-mount — read {} failed {:?} :: FAIL ::", path, e);
                return;
            }
        }
    }
    // (c) the USB volume is now WRITABLE through the table: a `create` at `/usb/...` SUCCEEDS
    // (USB-WRITE cleared the by-construction read-only guard — the `Usb` source has a verified
    // BOT WRITE(10) path), landing a real directory entry rather than being refused with
    // `Unsupported`. A failure here means the write path regressed, not that a guard held.
    let create_ok = match mt.create("/usb/VFS3W.TXT", NodeKind::File, KERNEL_PRINCIPAL) {
        Ok(_) => true,
        Err(e) => {
            serial_println!(
                ":: VFS3: usb-mount — writable-mount check failed (create /usb returned {:?}) :: FAIL ::",
                e
            );
            return;
        }
    };
    // (d) the two mounts are independent: /boot still resolves to the Default-source backend and
    // its root lists (coexistence — /usb did not displace the boot FAT).
    let fat_ok = mt.read_dir("/boot").is_ok();

    serial_println!(
        ":: VFS3: usb-mount test — /usb root {} entries, read {} bytes, create-ok={}, /boot coexists={} :: PASS ::",
        entries.len(),
        read_bytes,
        create_ok,
        fat_ok
    );
}

// =========================================================================================
// VFS-1 (adoption) routing witness — the seam's own battery.
//
// VFS-1's original witness proved the mount table resolves correctly in isolation, against two
// in-RAM mocks. What it could not prove is the thing this adoption arc is actually about: that the
// LIVE table the shell builds routes a real path to the real backend that owns it, and refuses the
// paths it must refuse. These four legs are exactly the claims the routing seam makes, each
// asserted against `MountTable::resolve` — the one resolver `ls`, `cat`, `run`, `bg` and `vfs` now
// share.
//
// Uncounted `:: VFS-1: … ::` lines, in the idiom of the VFS-2/VFS-3 witnesses beside it. Every leg
// degrades to an honest skip rather than a failure when its volume is absent, so a board with no SD
// or no stick reports what it could not test instead of reporting a regression.
// =========================================================================================

/// VFS-1 (adoption): prove the LIVE mount table routes each namespace to the backend that owns it.
///
/// Legs:
/// * **fat** — `/boot/…` resolves to the FAT backend with the mount prefix stripped.
/// * **native** — a bare `/…` resolves to the native UnaFS backend, whole path intact.
/// * **boundary** — `/fatty.bin` and `/usbfoo` are NATIVE names, not volume names: a prefix claims a
///   path only at a component boundary (§3.1). This is the negative the seam most needs, because a
///   naive `starts_with` — which is precisely what the shell's deleted `/usb` special-case used —
///   gets it wrong and silently sends a native file to a FAT volume.
/// * **ro** — a read-only backend refuses every mutating verb THROUGH THE TABLE with `Unsupported`.
///   Asserted against a backend that implements no write methods, i.e. one that inherits the trait's
///   default bodies: this is the guarantee the RO seams rest on (a backend does not have to
///   remember to refuse — refusing is what it does unless it opts in), so it is proven at the seam
///   rather than per read-only volume.
#[cfg(target_arch = "aarch64")]
pub fn vfs1_routing_witness() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    // The table the shell's `vfs_mount_table()` builds, rebuilt here so the witness asserts the
    // real namespace rather than a fixture of its own.
    let mut mt = MountTable::new();
    mt.mount("/", Box::new(NativeBackend::new("native")));
    mt.mount("/boot", Box::new(FatBackend::new("fat", KERNEL_PRINCIPAL, true)));
    let usb_present = crate::fs::fat::mount_source(crate::fs::fat::BlockSource::Usb).is_ok();
    if usb_present {
        mt.mount("/usb", Box::new(FatBackend::new_usb("usb", KERNEL_PRINCIPAL)));
    }

    // --- leg 1: a /boot path reaches the FAT backend, prefix stripped. -------------------------
    match mt.resolve("/boot/VUG.ELF") {
        Ok((b, rel)) if b.volume_name() == "fat" && rel == "/VUG.ELF" => {
            serial_println!(":: VFS-1: route /boot/VUG.ELF -> vol=fat rel=/VUG.ELF :: PASS ::");
        }
        Ok((b, rel)) => {
            serial_println!(
                ":: VFS-1: route /boot/VUG.ELF -> vol={} rel={} (want fat,/VUG.ELF) :: FAIL ::",
                b.volume_name(), rel);
            return;
        }
        Err(e) => {
            serial_println!(":: VFS-1: route /boot/VUG.ELF -> {:?} :: FAIL ::", e);
            return;
        }
    }

    // --- leg 2: a bare path reaches the native UnaFS backend, whole path intact. ---------------
    match mt.resolve("/K3HELLO.TXT") {
        Ok((b, rel)) if b.volume_name() == "native" && rel == "/K3HELLO.TXT" => {
            serial_println!(":: VFS-1: route /K3HELLO.TXT -> vol=native rel=/K3HELLO.TXT :: PASS ::");
        }
        Ok((b, rel)) => {
            serial_println!(
                ":: VFS-1: route /K3HELLO.TXT -> vol={} rel={} (want native,/K3HELLO.TXT) :: FAIL ::",
                b.volume_name(), rel);
            return;
        }
        Err(e) => {
            serial_println!(":: VFS-1: route /K3HELLO.TXT -> {:?} :: FAIL ::", e);
            return;
        }
    }

    // --- leg 3: the boundary negatives — a prefix is not a substring. --------------------------
    // `/usbfoo` is only meaningful to assert when /usb is actually bound; when the stick is absent
    // the name trivially lands on native and proves nothing, so say which case was tested.
    let mut boundary_ok = true;
    for name in ["/fatty.bin", "/usbfoo"] {
        match mt.resolve(name) {
            Ok((b, rel)) if b.volume_name() == "native" && rel == name => {}
            Ok((b, rel)) => {
                serial_println!(
                    ":: VFS-1: boundary {} -> vol={} rel={} (want native, verbatim) :: FAIL ::",
                    name, b.volume_name(), rel);
                boundary_ok = false;
            }
            Err(e) => {
                serial_println!(":: VFS-1: boundary {} -> {:?} :: FAIL ::", name, e);
                boundary_ok = false;
            }
        }
    }
    if !boundary_ok {
        return;
    }
    serial_println!(
        ":: VFS-1: boundary /fatty.bin,/usbfoo -> vol=native verbatim (usb bound={}) :: PASS ::",
        usb_present);

    // --- leg 4: the read-only seam refuses every mutating verb, through the table. -------------
    // MockBackend implements the read side only, so it inherits the trait's default write bodies.
    // That is the property under test: read-only is the DEFAULT posture, not something a backend
    // has to remember to assert.
    let mut ro = MountTable::new();
    ro.mount("/ro", Box::new(MockBackend::foreign("ro", KERNEL_PRINCIPAL, true)));
    let refusals = [
        ("create", ro.create("/ro/NEW.TXT", NodeKind::File, KERNEL_PRINCIPAL).err()),
        ("write", ro.write("/ro/a.txt", 0, b"x", KERNEL_PRINCIPAL).err()),
        ("truncate", ro.truncate("/ro/a.txt", 0, KERNEL_PRINCIPAL).err()),
        ("unlink", ro.unlink("/ro/a.txt", KERNEL_PRINCIPAL).err()),
    ];
    for (verb, err) in &refusals {
        if !matches!(err, Some(VfsError::Unsupported)) {
            serial_println!(
                ":: VFS-1: ro-seam {} -> {:?} (want Unsupported) :: FAIL ::", verb, err);
            return;
        }
    }
    // The same backend still READS — a read-only volume is refused for writes, not disabled.
    let read_ok = ro.read_dir("/ro").is_ok();
    serial_println!(
        ":: VFS-1: ro-seam create/write/truncate/unlink -> Unsupported, read still ok={} :: PASS ::",
        read_ok);
}

// =========================================================================================
// VFSROUTE (orin 17) — the source-parametrized constructor, appended at the FILE TAIL.
//
// A SECOND `impl FatBackend` block, appended at the file tail rather than inserted as a method in
// the first: this file is compiled into the knob-off `kernel8.img` and `panic::Location` embeds
// source line numbers, so a method inserted mid-file moves every panic site below it. A tail append
// moves nothing. (It was the THIRD such block until BOOTROOT (orin 22) deleted the ROOTFS one that
// stood above it: a constructor that hard-coded ONE source (the Orin card) and whose only caller
// was the retired per-board root knob. A caller that has resolved a source names it here instead,
// whatever the source is.)
// =========================================================================================

impl FatBackend {
    /// VFSROUTE: mount a FAT volume through an EXPLICIT block source.
    ///
    /// Its callers are the shell's `vfs_mount_table()` on BOTH arms. On x86 it must bind THE
    /// PROGRAM SOURCE —
    /// the handle `crate::drivers::block::program_source` names — and not the global slot. On a
    /// machine booted from the internal SD reader those are different devices, and FATVERB's whole
    /// argument is that a shell where `ls` and `run` disagree about which volume is the volume is
    /// not a shell. On aarch64 it binds the source `fs::bootdisk::locate` matched — the disk this
    /// kernel's own image was found on — which is `Default` on the Pi's card and `SdMmc` or `Usb`
    /// on an Orin, decided by content and never by a board cfg. [`FatBackend::new`] hard-codes
    /// `Default`, so a caller that has already resolved the handle needs this constructor to say so.
    ///
    /// Read-only posture is not decided here: [`FatBackend::read_only`] and the trait's
    /// `write_veto` both forward to [`crate::fs::fat::BlockSource::write_veto`], which answers for
    /// whatever source is passed in.
    pub fn new_source(
        volume: &str,
        principal: &str,
        world_readable: bool,
        source: crate::fs::fat::BlockSource,
    ) -> Self {
        Self {
            volume: volume.to_string(),
            principal: principal.to_string(),
            world_readable,
            source,
            root: String::new(),
            boot: false,
            held: None,
        }
    }
}

// =========================================================================================
// RMDIR-UNAFS (SO18) — the native directory-removal wire fixture.
//
// APPENDED AT THE FILE TAIL, like the `impl FatBackend` block above it and for the same reason:
// `panic::Location` embeds source line numbers, so a function inserted mid-file moves every panic
// site below it in the knob-off image. A tail append moves nothing above it.
//
// WHY A WIRE FIXTURE AND NOT ONLY A HOST TEST. `unafs`'s own `cargo test` proves `UnaFS::rmdir` over
// a `MemDevice`: the emptiness refusal, the block round-trip, the root guard. What it cannot reach is
// the half SO18 is actually about — the VFS route (`Vfs::remove_dir` -> `NativeBackend::remove_dir`),
// the U6 ACL evaluator that only exists in the kernel, and DURABILITY: that the removal survived a
// genuine remount of the card rather than living in one mount's in-RAM tree. So this drives the real
// volume through the real `MountTable`, then drops the shared mount and re-reads.
//
// It is `witness`-gated and self-cleaning. Self-cleaning is not politeness here: `k3_mount_selftest`
// bit5 requires the native root to hold the staged K3 fixtures and the `acl-*` rows AND NOTHING ELSE,
// and until this arc a directory could not be cleaned up at all — which is exactly why the VFSROUTE
// transcript beside it has no positive `mkdir` leg. This fixture's own subject is the verb that makes
// the cleanup possible, so a leak here would red bit5 and say so.
// =========================================================================================

/// RMDIR-UNAFS: prove `remove_dir` on the NATIVE (UnaFS) volume end to end — the capability SO18
/// records as absent on every board whose root is UnaFS.
///
/// Seven legs, each a claim `NativeBackend::remove_dir` makes:
/// 1. **create** — `mkdir /var/tmp/RMDIRW` through the table, owned by a non-kernel principal (so the U6
///    `owner` row exists and leg 5 has something to refuse against), and a file planted inside it.
/// 2. **not-empty** — removing it is refused `Backend("not-empty")`, and the child is still there.
/// 3. **not-a-dir** — aiming the verb at the FILE is refused `NotADirectory` (that is `rm`'s job).
/// 4. **root** — the volume root is refused `IsADirectory`; it is never removable.
/// 5. **acl** — with the directory now empty, a STRANGER is refused `Denied` by the same
///    `native_write_authz` that guards `unlink`, and the directory is still there afterwards.
/// 6. **remove** — the OWNER removes it, and it is gone from the live listing.
/// 7. **durable** — drop the shared mount (`force_remount`) and re-read from the card: still gone.
///
/// One uncounted `:: RMDIR-UNAFS: … -> PASS ::` line; honest skip on media with no unafs volume.
/// Go-red is by mutation: delete the emptiness test in `UnaFS::rmdir` and leg 2 succeeds -> FAIL.
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
pub fn rmdir_unafs_witness() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if crate::fs::unafs::locate().is_err() {
        serial_println!(":: RMDIR-UNAFS: no unafs volume — skipped ::");
        return;
    }

    // In the public scratch folder: only the kernel makes an entry in `/` (PATHAUTH SR10257, `pathauth_core::KERNEL_TREES`).
    const D: &str = "/var/tmp/RMDIRW";
    const F: &str = "/var/tmp/RMDIRW/INSIDE.TXT";
    const OWNER: &str = "rmdir-owner";
    const STRANGER: &str = "rmdir-stranger";

    let mt = {
        let mut t = MountTable::new();
        t.mount("/", Box::new(NativeBackend::new("native")));
        t
    };

    // FIXTURESAFE (SR10275): the folder is this run's own, or the witness SKIPs: a RMDIRW already there (the person's, or
    // an interrupted run's) is left as it is. Before, it was emptied and removed first.
    if crate::fs::fixture::taken(&mt, D) {
        serial_println!(":: RMDIR-UNAFS: native directory removal -> SKIP reason={} ::", crate::fs::fixture::taken_why_dir(&mt, D));
        return;
    }

    // --- leg 1: create, owned.
    let (dir, file) = (mt.create(D, NodeKind::Dir, OWNER).map(|_| ()), mt.create(F, NodeKind::File, OWNER).map(|_| ()));
    let (made_dir, made_file) = (dir.is_ok(), file.is_ok());

    // --- leg 2: a NON-EMPTY directory is refused, and the refusal changes nothing.
    let notempty = mt.remove_dir(D, OWNER);
    let notempty_ok = notempty == Err(VfsError::Backend("not-empty"));
    let child_survived = mt.stat(F).is_ok();

    // --- leg 3: the verb aimed at a FILE.
    let notdir_ok = mt.remove_dir(F, OWNER) == Err(VfsError::NotADirectory);

    // --- leg 4: the volume root, asked as the kernel: anyone else is refused for not owning it.
    let root_ok = mt.remove_dir("/", KERNEL_PRINCIPAL) == Err(VfsError::IsADirectory);

    // --- leg 5: empty it, then the WRONG PRINCIPAL.
    let emptied = mt.unlink(F, OWNER).is_ok();
    let denied = mt.remove_dir(D, STRANGER);
    let denied_ok = denied == Err(VfsError::Denied);
    let survived_denial = mt.stat(D).is_ok();

    // --- leg 6: the owner removes it.
    let removed = mt.remove_dir(D, OWNER);
    let removed_ok = removed == Ok(());
    let gone_live = mt.stat(D).is_err();

    // --- leg 7: DURABLE. Drop the shared mount so the next call re-reads the committed root off
    // the card — an in-RAM-only removal cannot survive this.
    crate::fs::unafs::force_remount();
    let gone_remount = mt.stat(D).is_err()
        && match mt.read_dir(pathauth_core::PUBLIC_SCRATCH) {
            Ok(rows) => !rows.iter().any(|e| e.name == "RMDIRW"),
            Err(_) => false,
        };

    let ok = made_dir
        && made_file
        && notempty_ok
        && child_survived
        && notdir_ok
        && root_ok
        && emptied
        && denied_ok
        && survived_denial
        && removed_ok
        && gone_live
        && gone_remount;

    if ok {
        serial_println!(
            ":: RMDIR-UNAFS: native directory removal — mkdir {} owned by {}, non-empty refused, file refused -ENOTDIR, root refused, stranger refused -EACCES, owner removed, gone across a remount -> PASS ::",
            D, OWNER
        );
    } else {
        // Self-clean even on a red leg, so one failure cannot red `k3_mount_selftest` bit5 too (only what this run made).
        if made_file {
            let _ = mt.unlink(F, KERNEL_PRINCIPAL);
        }
        if made_dir {
            let _ = mt.remove_dir(D, KERNEL_PRINCIPAL);
        }
        serial_println!(
            ":: RMDIR-UNAFS: native directory removal -> FAIL (mkdir={:?} file={:?} notempty={:?} child={} notdir={} root={} emptied={} denied={:?} survived={} removed={:?} gone={} durable={}) ::",
            dir, file, notempty, child_survived, notdir_ok, root_ok,
            emptied, denied, survived_denial, removed, gone_live, gone_remount
        );
    }
}

// ===================== NSGEN (LEDGER SR3) — the namespace-generation fixture's volume ==============
//
// WHY A MOCK VOLUME AND NOT THE BOOT DISK, stated here because it is the one judgement call in the
// SR3 fix and a later reader will ask.
//
// What SR3's fixture has to prove is a property of THE SEAM: that `MountTable`'s write half advances
// `fs::NS_GEN` once per successful listing-changing mutation and never for a refusal, and that
// Quarry's `volume_gen()` reads that counter. The backend underneath is not part of the claim — the
// bump is in `MountTable`, above the dispatch, so every backend inherits it identically.
//
// Driving the LIVE FAT volume on the x86 gate instead would add a new row to `fs/fat.rs`'s
// "X86 FAT-MUTATOR ROSTER": x86 has no in-`fat.rs` mutation lock (`with_fat_lock` is an
// `#[inline(always)]` passthrough there) and consistency is held caller-side by that roster, which
// `FatBackend`'s own VFSX86 note makes an explicit precondition for any new x86 consumer of this
// write surface — "must either submit through the storage-service task or run in program order on
// the BSP main loop ahead of the launchers, and must add itself to that roster". The x86 witness
// site this fixture is chained from (`crystal::selftest`'s tail, off `winx_launcher`) is on the
// launcher task beside roster rows 4/5, so the row would be writable — but writing it is an edit to
// `fs/fat.rs`, which SR3's brief does not name, and a battery-time mutation of the very FAT image
// the same run reads `STAT.ELF` / `VUG.ELF` / `PULSE.ELF` off of is not a free experiment.
//
// So the fixture drives the seam over an in-RAM volume: zero I/O, zero roster exposure, identical on
// both arches, and the go-red (delete one `ns_bump` in `MountTable`) reds it exactly.
//
// `witness`-gated, and appended at the FILE TAIL so nothing below it can move a `panic::Location`.

/// NSGEN: a tiny MUTABLE in-RAM volume — the read-only [`MockBackend`] above with a write surface.
/// Names and kinds only; `write` moves a recorded size so the `DirEnt::size` half of a listing
/// change has a witness too.
#[cfg(feature = "witness")]
#[doc(hidden)]
pub struct NsMockBackend {
    name: String,
    /// `(volume-relative path, kind, size)`. The root is implicit and is never an entry.
    nodes: crate::sync::Mutex<Vec<(String, NodeKind, u64)>>,
}

#[cfg(feature = "witness")]
#[doc(hidden)]
impl NsMockBackend {
    fn new(name: &str) -> Self {
        Self { name: name.to_string(), nodes: crate::sync::Mutex::new(Vec::new()) }
    }
    /// The parent directory of `rel`, volume-relative; `""` for a name directly under the root.
    fn parent_of(rel: &str) -> String {
        match rel.rfind('/') {
            Some(0) | None => String::new(),
            Some(i) => rel[..i].to_string(),
        }
    }
    fn is_root(rel: &str) -> bool {
        rel.is_empty() || rel == "/"
    }
}

#[cfg(feature = "witness")]
#[doc(hidden)]
impl VfsBackend for NsMockBackend {
    fn volume_name(&self) -> &str {
        &self.name
    }
    fn volume_id(&self) -> Option<u64> {
        None // Same answer, and the same reason, as `MockBackend::volume_id`: this volume is this object.
    }
    fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError> {
        let want = if Self::is_root(rel) { String::new() } else { rel.to_string() };
        let n = self.nodes.lock();
        if !want.is_empty() && !n.iter().any(|(p, k, _)| *p == want && *k == NodeKind::Dir) {
            return Err(if n.iter().any(|(p, _, _)| *p == want) {
                VfsError::NotADirectory
            } else {
                VfsError::NoSuchPath
            });
        }
        Ok(n
            .iter()
            .filter(|(p, _, _)| Self::parent_of(p) == want)
            .map(|(p, k, s)| DirEnt {
                name: p.rsplit('/').next().unwrap_or(p).to_string(),
                kind: *k,
                size: *s,
                mtime: None,
            })
            .collect())
    }
    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        if Self::is_root(rel) {
            return Ok(Stat { kind: NodeKind::Dir, size: 0, id: None, mtime: None });
        }
        self.nodes
            .lock()
            .iter()
            .find(|(p, _, _)| p == rel)
            .map(|(_, k, s)| Stat { kind: *k, size: *s, id: None, mtime: None })
            .ok_or(VfsError::NoSuchPath)
    }
    fn read(&self, rel: &str, _offset: u64, _len: usize) -> Result<Vec<u8>, VfsError> {
        match self.stat(rel)?.kind {
            NodeKind::Dir => Err(VfsError::IsADirectory),
            NodeKind::File => Ok(Vec::new()),
        }
    }
    fn authorize_read(&self, _rel: &str, _principal: &str) -> Result<(), VfsError> {
        Ok(())
    }
    /// Volume-level, kernel-only — the FAT posture, so the fixture's DENIED leg is the same refusal
    /// a real foreign volume makes rather than one invented here.
    fn authorize_write(&self, _rel: &str, principal: &str, _want: pathauth_core::Want) -> Result<(), VfsError> {
        if principal == KERNEL_PRINCIPAL { Ok(()) } else { Err(VfsError::Denied) }
    }
    fn write_veto(&self) -> Option<&'static str> {
        None
    }
    fn create(&self, rel: &str, kind: NodeKind, principal: &str) -> Result<Stat, VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?;
        if Self::is_root(rel) {
            return Err(VfsError::Backend("exists"));
        }
        let parent = Self::parent_of(rel);
        let mut n = self.nodes.lock();
        if n.iter().any(|(p, _, _)| p == rel) {
            return Err(VfsError::Backend("exists"));
        }
        if !parent.is_empty() && !n.iter().any(|(p, k, _)| *p == parent && *k == NodeKind::Dir) {
            return Err(VfsError::NoSuchPath);
        }
        n.push((rel.to_string(), kind, 0));
        Ok(Stat { kind, size: 0, id: None, mtime: None })
    }
    fn write(&self, rel: &str, offset: u64, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?;
        let mut n = self.nodes.lock();
        let e = n.iter_mut().find(|(p, _, _)| p == rel).ok_or(VfsError::NoSuchPath)?;
        if e.1 == NodeKind::Dir {
            return Err(VfsError::IsADirectory);
        }
        e.2 = e.2.max(offset + data.len() as u64);
        Ok(data.len())
    }
    fn unlink(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?;
        let mut n = self.nodes.lock();
        let i = n.iter().position(|(p, _, _)| p == rel).ok_or(VfsError::NoSuchPath)?;
        if n[i].1 == NodeKind::Dir {
            return Err(VfsError::IsADirectory);
        }
        n.remove(i);
        Ok(())
    }
    fn remove_dir(&self, rel: &str, principal: &str) -> Result<(), VfsError> {
        self.authorize_write(rel, principal, pathauth_core::Want::Modify)?;
        if Self::is_root(rel) {
            return Err(VfsError::IsADirectory);
        }
        let mut n = self.nodes.lock();
        let i = n.iter().position(|(p, _, _)| p == rel).ok_or(VfsError::NoSuchPath)?;
        if n[i].1 != NodeKind::Dir {
            return Err(VfsError::NotADirectory);
        }
        if n.iter().any(|(p, _, _)| Self::parent_of(p) == rel) {
            return Err(VfsError::Backend("not-empty"));
        }
        n.remove(i);
        Ok(())
    }
}

/// NSGEN: the fixture's mount table — one writable in-RAM volume at the bare root, so
/// `MountTable::create`/`write`/`unlink`/`remove_dir`/`rename` are reached through the SAME
/// functions `shell::fs_mkdir` / `fs_rmdir` / `fs_rm` / `fs_mv` call (`fs_mkdir` is literally
/// `mt.create(&path, NodeKind::Dir, SHELL_PRINCIPAL)` and `SHELL_PRINCIPAL` IS [`KERNEL_PRINCIPAL`]).
/// Built fresh per call; it owns nothing outside its own allocation.
#[cfg(feature = "witness")]
pub fn nsgen_mock_table() -> MountTable {
    let mut mt = MountTable::new();
    mt.mount("/", Box::new(NsMockBackend::new("nsgen")));
    mt
}

// =====================================================================================================
// DIRNS (LEDGER SO20) — THE EL0 DIRECTORY NAMESPACE. File tail: nothing above this line moves.
// =====================================================================================================
//
// SO20 said `SYS_OPEN` has no directory namespace: every EL0 file was pinned to the volume root
// because the syscall took an 8.3 LEAF (`MAX_NAME` 12, `find_located`) on aarch64 and a STATIC name
// table on x86. LOGIN M2 (e16e04aa) took the first step behind the `login` knob, on aarch64 only.
// DIRNS makes it the DEFAULT and makes it SHARED: this is the ONE resolver both arches call, and the
// only place that decides what an EL0 path means.
//
// WHERE IT LIVES AND WHY. In `fs/`, not in either `arch/*/syscall.rs`: the two arches reach it from
// different CONTEXTS (aarch64 from `sys_open` itself, which may mount and walk; x86 from the storage
// SERVICE TASK, because its IF-masked syscall handler cannot — `drivers/xhci/irqstorage.rs`), so the
// shared thing cannot be a syscall helper. It is not in `fs/vfs.rs`'s `MountTable` either, and that
// is deliberate: `MountTable` is built fresh per call by `shell::vfs_mount_table()` (on aarch64 that
// call enumerates every disk and compares the running kernel's `.text` against candidate files), it
// allocates, and its FAT backend has NO per-file owners — `FatBackend::authorize_read` is the
// FOREIGN-VOLUME POSTURE, one world-readable mount capability for the whole volume. Routing
// `sys_open` through it would have DELETED the U6/LOGIN owner ACL rather than preserved it. The
// mount table is the shell's namespace; this is EL0's, and the ACL identity stays what U6 made it —
// the entry's `(dir_lba, dir_off)` slot, wherever in the tree it sits.
//
// WHAT A PATH MEANS. The literal FAT directory tree of the EL0 volume, walked from its root.
// `/a/b/c` and `a/b/c` are the same name (empty components are dropped), so a BARE LEAF walks
// exactly the old root-only path and every pre-DIRNS fixture is untouched by construction. `..` is
// REFUSED, never normalised (see `el0_locate`). EL0HOME (SR184): this walk is the VOLUME's; which volume
// a name lands on is `MountTable::resolve`'s (`el0_resolve`, file tail). Note the one asymmetry a reader must not trip over:
// `/apps/STAT.ELF` resolves because `APPS` is a REAL directory on that volume, while `/boot/X` does
// NOT — `/boot` is a shell MOUNT PREFIX for the volume root, not a directory in it. EL0's namespace
// is the tree; the mount table's prefixes are the shell's. See `vfs.md` §13.

/// DIRNS: the shared resolver's error space. Deliberately NOT [`VfsError`]: this resolver is called
/// from a syscall and from the storage service task, neither of which can afford `VfsError`'s
/// allocating `Backend(String)` arm, and both of which need `Busy` (the WEDGE-8 retryable driver
/// loan, which `VfsError` cannot say) kept distinct from `Io`. Each caller maps these to its own
/// errno vocabulary — one `match`, at the arch boundary, where the errno constants already live.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum El0LocateError {
    /// A component, or the leaf with no create requested, is absent (`-ENOENT`).
    NotFound,
    /// A non-final component resolved to a FILE, or a `mkdir` leaf exists as one (`-ENOTDIR`).
    NotADirectory,
    /// No leaf at all, a leaf not representable as 8.3, or a refused `..` (`-EINVAL`).
    Invalid,
    /// The directory (or the volume) is full (`-ENOSPC`).
    NoSpace, #[doc = "EL0HOME (SR184): no mount claims the name (`MountTable::resolve` -> NoSuchVolume) — `-ENODEV`."] NoVolume, #[doc = "EL0HOME (SR184): an ABSOLUTE name the mount table puts on a volume other than the EL0 FAT volume — SYS_OPEN holds FAT descriptors only (`-ENOTSUP`)."] OtherVolume,
    /// WEDGE-8: the driver loan is busy — retryable, nothing mutated (`-EAGAIN`).
    Busy,
    /// Any other FAT error (`-EIO`).
    Io, #[cfg(feature = "login")] #[doc = "LOGIN13 M4 (VFSOWNED's owed variant, B181/B189): the leaf is KERNEL-OWNED — the credential file (`fs::users::kernel_owned_leaf`: `USERS.DAT`, `USERS.NEW`) — and no EL0 open resolves it (`-EACCES` on both arches). Typed, so the refusal is not folded into `Invalid`'s malformed-path meaning. `login`-gated with the guard that returns it; ⚠ LINE-NEUTRAL fold."] KernelOwned,
}

/// DIRNS: how many EL0 opens have been refused for naming `..`. The escape guard's witness count —
/// read by the DIRNS fixtures on both arches, so "refused" is a NUMBER on the wire and not an
/// absence of evidence. A guard that fires on nothing is indistinguishable from a guard that is not
/// there (LAWS §5: a check that cannot fire is an absent one), so the fixtures drive it and assert
/// the count MOVED.
static EL0_ESCAPE_REFUSED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// DIRNS: the escape refusal is ANNOUNCED once per boot and COUNTED every time. Once, because a
/// hostile or buggy loop naming `..` must not be able to flood the wire the gates are counted from
/// (LAWS: the wire may not lose lines — so nothing else may drown them either); counted, because the
/// fixture needs a number.
static EL0_ESCAPE_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// DIRNS: the `..` refusal count for this boot. See [`EL0_ESCAPE_REFUSED`].
pub fn el0_escape_refusals() -> u32 {
    EL0_ESCAPE_REFUSED.load(core::sync::atomic::Ordering::Relaxed)
}

/// DIRNS: the LEAF of an EL0 path — the last non-empty component, or `""` for a path that has none
/// (`""`, `"/"`, `"///"`). Public because a caller may need to test the leaf BEFORE the walk: the
/// aarch64 `sys_open` refuses the kernel's own ACL store by leaf name (K1 M4) wherever in the tree
/// it is named, and it must do so before anything is claimed.
pub fn el0_path_leaf(path: &str) -> &str {
    path.split('/').filter(|c| !c.is_empty()).next_back().unwrap_or("")
}

/// DIRNS: `Some(leaf)` iff `path` names an entry directly in the VOLUME ROOT — exactly one non-empty
/// component, and not `..`. `"/X"`, `"X"` and `"//X/"` all give `Some("X")`; `"A/X"` gives `None`.
///
/// ⚠ **THIS IS A SECURITY SEAM ON x86, not a convenience.** That arch keys its EL0 owner ACL by an
/// index into the STATIC `U10_NAMES` table (`arch/x86_64/syscall.rs`'s `OWNED_FILES`), so the ACL is
/// looked up by comparing the requested name against constant strings. The moment `SYS_OPEN` began
/// accepting paths, `"/OWNED.BIN"` stopped being byte-equal to `"OWNED.BIN"` while still naming the
/// SAME on-disk file — it would have missed the owner check and then resolved on the live volume as
/// an arbitrary public file. A private file readable by spelling its name with a leading slash is a
/// confidentiality break, and it is exactly the shape of the case-variant hole the dynamic path's
/// uppercase canonicalisation already exists to close. So x86 collapses a single-component path to
/// its leaf BEFORE any table lookup, and `"/OWNED.BIN"` takes the owner-checked path it always did.
/// aarch64 has no such seam — its ACL is keyed by the entry's `(dir_lba, dir_off)` slot, which is the
/// same slot however the name was spelled — but the collapse is defined here, once, because the
/// property being relied on ("these two spellings are one name") is a property of the NAMESPACE.
pub fn el0_root_leaf(path: &str) -> Option<&str> {
    let mut it = path.split('/').filter(|c| !c.is_empty());
    let first = it.next()?;
    if it.next().is_some() || first == ".." {
        return None;
    }
    Some(first)
}

/// DIRNS: walk `path`'s DIRECTORY components from the volume root and return
/// `(parent_first_cluster, leaf)`. `0` is the volume root, so a bare leaf returns `(0, leaf)` — which
/// is exactly the pre-DIRNS root-only behaviour, reached through this function instead of around it.
///
/// `..` IS REFUSED, NOT NORMALISED, and that is a ruling not an implementation detail. Normalising
/// would make the resolver's answer depend on a path's SPELLING rather than on the tree (`A/../B`
/// and `B` would be the same name, and `A` would not have to exist), and it would hand the
/// confinement question to string arithmetic in a syscall. The EL0 namespace is walked DOWNWARD from
/// the root, only ever downward, so there is no upward step to get right. `.` is not special-cased:
/// it is looked up literally and misses, which is honest — FAT's own `.`/`..` slots exist in every
/// subdirectory and a resolver that consumed them would be walking a tree the ACL does not model.
fn el0_walk<'p>(
    fs: &crate::fs::fat::FatFs,
    path: &'p str,
) -> Result<(u32, &'p str), El0LocateError> {
    el0_walk_from(fs, path, 0) // EL0HOME (SR184): the VOLUME walk starts at the volume root; the session home is the namespace's question (`el0_resolve`, file tail), never a FAT-cluster guess
}

/// DIRNS M2: the first cluster of the directory `path` names, walked downward from the root
/// (`..` refused as everywhere in this namespace). `None` when any component is missing or a file.
pub fn el0_dir_cluster(fs: &crate::fs::fat::FatFs, path: &str) -> Option<u32> {
    let mut parent: u32 = 0;
    for c in path.split('/').filter(|c| !c.is_empty()) {
        if c == ".." {
            return None;
        }
        match fs.locate_in_dir(parent, c) {
            Ok((de, _, _)) if de.is_dir => parent = de.first_cluster(),
            _ => return None,
        }
    }
    Some(parent)
}

/// DIRNS M2: [`el0_locate`] with an explicit base directory for a NON-absolute `path` (an absolute
/// one ignores `base`). The witness's `relhome` leg drives this without needing a live session.
pub fn el0_locate_in(
    fs: &crate::fs::fat::FatFs,
    base: u32,
    path: &str,
    create: bool,
    created: &mut bool,
) -> Result<(crate::fs::fat::DirEntry, u64, usize), El0LocateError> {
    if (path.starts_with('/') && pathauth_core::kernel_only(path)) || pathauth_core::kernel_leaf(path.rsplit('/').next().unwrap_or("")) {
        return Err(el0_kernel_only()); // PATHAUTH (SR10251): the kernel-only set, before any walk or create
    }
    let (parent, leaf) = el0_walk_from(fs, path, base)?;
    el0_locate_leaf(fs, parent, leaf, create, created)
}

fn el0_walk_from<'p>(
    fs: &crate::fs::fat::FatFs,
    path: &'p str,
    base: u32,
) -> Result<(u32, &'p str), El0LocateError> {
    use crate::fs::fat::FatError;
    let mut parent: u32 = if path.starts_with('/') { 0 } else { base }; // the volume root, or the caller's explicit base for a relative path (`el0_locate_in`)
    let mut it = path.split('/').filter(|c| !c.is_empty()).peekable();
    let mut leaf: &str = "";
    while let Some(c) = it.next() {
        // The escape guard runs BEFORE the "is this the leaf" test, so `A/..` is refused too — the
        // leaf position is not a hole in it.
        if c == ".." {
            return Err(el0_escape()); // EL0HOME: the guard's body is one fn, shared with `el0_resolve`
        }
        if it.peek().is_none() {
            leaf = c;
            break;
        }
        match fs.locate_in_dir(parent, c) {
            Ok((de, _, _)) if de.is_dir => parent = de.first_cluster(),
            Ok(_) => return Err(El0LocateError::NotADirectory), // a component that is a file
            Err(FatError::NotFound) => return Err(El0LocateError::NotFound),
            Err(FatError::Busy) => return Err(El0LocateError::Busy),
            Err(_) => return Err(El0LocateError::Io),
        }
    }
    if leaf.is_empty() {
        return Err(El0LocateError::Invalid); // no leaf: the bare root is not a file
    }
    Ok((parent, leaf))
}

/// DIRNS: resolve an EL0 `path` to its FAT directory entry and the entry's ON-DISK LOCATION —
/// `(entry, dir_sector_lba, slot_offset)`, the triple `find_located` has always returned and the
/// triple the U6 ACL is keyed by. With `create`, a leaf absent from its parent is created there as a
/// plain 0-length file (`create_in_dir`, which for the root IS `create_in_root`) and `*created` is
/// set, so the caller knows to record ownership.
///
/// The directory walk is READ-ONLY and the create is the caller's LAST fallible step before it
/// claims anything, so this whole function sits inside `sys_open`'s "fallible lookups first, nothing
/// claimed yet" window exactly where `find_located` used to. It takes no lock of its own: the
/// aarch64 caller holds the NAMESPACE lock across it (as it did over `find_located`), and the x86
/// caller IS the single-writer storage service task.
pub fn el0_locate(
    fs: &crate::fs::fat::FatFs,
    path: &str,
    create: bool,
    created: &mut bool,
) -> Result<(crate::fs::fat::DirEntry, u64, usize), El0LocateError> {
    if pathauth_core::kernel_only(path) {
        return Err(el0_kernel_only()); // PATHAUTH (SR10251): the accounts file, the ACL store and the HCRON tree, rooted, before any walk or create
    }
    let (parent, leaf) = el0_walk(fs, path)?;
    el0_locate_leaf(fs, parent, leaf, create, created)
}

/// PATHAUTH (LEDGER SR10251): the refusal of a name in `pathauth_core::kernel_only` — typed `KernelOwned` where the
/// variant exists (`login`), else `Invalid` (`-EINVAL`), the spelling VFSOWNED's first cut used.
fn el0_kernel_only() -> El0LocateError {
    #[cfg(feature = "login")]
    return El0LocateError::KernelOwned;
    #[cfg(not(feature = "login"))]
    El0LocateError::Invalid
}

/// DIRNS M2: the leaf half of [`el0_locate`] (kernel-owned refusal, lookup, optional create), split
/// out so the base-explicit entry shares it.
fn el0_locate_leaf(
    fs: &crate::fs::fat::FatFs,
    parent: u32,
    leaf: &str,
    create: bool,
    created: &mut bool,
) -> Result<(crate::fs::fat::DirEntry, u64, usize), El0LocateError> {
    use crate::fs::fat::FatError;
    // SECLOGIN M4 (VFSOWNED) — the kernel's credential file is unreachable through ANY EL0 open, on
    // BOTH arches, at the one resolver they share (B169; multiuser.md §6; `login`-gated as `fs::users` is).
    #[cfg(feature = "login")]
    if crate::fs::users::kernel_owned_leaf(leaf) { return Err(El0LocateError::KernelOwned); } // LOGIN13 M4: typed (was `Invalid`, VFSOWNED's first cut)
    match fs.locate_in_dir(parent, leaf) {
        Ok(t) => Ok(t),
        Err(FatError::NotFound) => {
            if !create {
                return Err(El0LocateError::NotFound);
            }
            match fs.create_in_dir(parent, leaf, 0x20 /* ATTR_ARCHIVE — a plain file */) {
                Ok(t) => {
                    *created = true;
                    Ok(t)
                }
                Err(FatError::Unsupported) => Err(El0LocateError::Invalid), // not representable as 8.3
                Err(FatError::NoSpace) => Err(El0LocateError::NoSpace),
                Err(FatError::Busy) => Err(El0LocateError::Busy),
                Err(_) => Err(El0LocateError::Io),
            }
        }
        Err(FatError::Busy) => Err(El0LocateError::Busy),
        Err(_) => Err(El0LocateError::Io),
    }
}

/// DIRNS: create the DIRECTORY `path` names, through the same walk. IDEMPOTENT — a leaf that is
/// already a directory is success (`false` = "it was already there"), which is what makes it safe
/// for a fixture to run twice on a card that survives the first run; a leaf that exists as a FILE is
/// `NotADirectory`, never a silent overwrite. `true` = this call created it.
///
/// This is the one namespace verb EL0 gained no syscall for: the aarch64 fixture and the x86 storage
/// service task's `MkDir` op both call it, so the tree a path open walks is built by the same code
/// that walks it. A `SYS_MKDIR` number is a separate question and this arc adds no syscall number.
pub fn el0_mkdir(fs: &crate::fs::fat::FatFs, path: &str) -> Result<bool, El0LocateError> {
    use crate::fs::fat::FatError;
    let (parent, leaf) = el0_walk(fs, path)?;
    match fs.locate_in_dir(parent, leaf) {
        Ok((de, _, _)) if de.is_dir => Ok(false), // already a directory — idempotent
        Ok(_) => Err(El0LocateError::NotADirectory), // exists as a file
        Err(FatError::NotFound) => match fs.create_dir(parent, leaf) {
            Ok(_) => Ok(true),
            Err(FatError::Unsupported) => Err(El0LocateError::Invalid),
            Err(FatError::NoSpace) => Err(El0LocateError::NoSpace),
            Err(FatError::Busy) => Err(El0LocateError::Busy),
            Err(_) => Err(El0LocateError::Io),
        },
        Err(FatError::Busy) => Err(El0LocateError::Busy),
        Err(_) => Err(El0LocateError::Io),
    }
}

/// DIRNS: remove the DIRECTORY `path` names, through the same walk. `Ok(true)` removed, `Ok(false)`
/// it was not there (idempotent), `NotADirectory` it exists as a FILE, and the FAT layer's own
/// non-empty refusal surfaces as `Io` — `fat::remove_dir` scans for emptiness and refuses rather than
/// orphaning a chain, which is the behaviour SO18/RMDIR established for the native volume and this
/// keeps for FAT. Its callers are kernel-side, as [`el0_mkdir`]'s are: the namespace verbs EL0 gained
/// no syscall numbers for, used by the DIRNS fixtures to leave the volume as they found it.
pub fn el0_rmdir(fs: &crate::fs::fat::FatFs, path: &str) -> Result<bool, El0LocateError> {
    use crate::fs::fat::FatError;
    let (parent, leaf) = el0_walk(fs, path)?;
    match fs.locate_in_dir(parent, leaf) {
        Ok((de, _, _)) if !de.is_dir => Err(El0LocateError::NotADirectory),
        Ok(_) => match fs.remove_dir(parent, leaf) {
            Ok(_) => Ok(true),
            Err(FatError::Busy) => Err(El0LocateError::Busy),
            Err(_) => Err(El0LocateError::Io), // includes the non-empty refusal
        },
        Err(FatError::NotFound) => Ok(false), // already gone — idempotent
        Err(FatError::Busy) => Err(El0LocateError::Busy),
        Err(_) => Err(El0LocateError::Io),
    }
}

// =========================================================================================
// ATTRSURF (B299) — the backend-neutral attribute value, and the native helpers under it.
// =========================================================================================

/// A typed attribute value as the VFS presents it — the unafs crate's five variants, mirrored so no
/// crate type crosses the trait (the crate is aarch64-only in this kernel today; this enum is not).
#[derive(Debug, Clone, PartialEq)]
pub enum AttrValue {
    Int(i64),
    Float(f64),
    Str(String),
    Blob(Vec<u8>),
    Vector(Vec<f32>),
}

/// Largest value the surface accepts (bytes of payload) — one bus body with room for path and key.
pub const ATTR_VALUE_MAX: usize = una_abi::ATTR_VALUE_MAX;

impl AttrValue {
    /// The type word `getfattr` prints and the wire tag names.
    pub fn type_name(&self) -> &'static str {
        match self {
            AttrValue::Int(_) => "int",
            AttrValue::Float(_) => "float",
            AttrValue::Str(_) => "string",
            AttrValue::Blob(_) => "blob",
            AttrValue::Vector(_) => "vector",
        }
    }

    /// Payload size in bytes (the wire `len`).
    pub fn payload_len(&self) -> usize {
        match self {
            AttrValue::Int(_) | AttrValue::Float(_) => 8,
            AttrValue::Str(s) => s.len(),
            AttrValue::Blob(b) => b.len(),
            AttrValue::Vector(v) => v.len() * 4,
        }
    }

    /// The bound every writer checks before it reaches the medium.
    pub fn check(&self) -> Result<(), VfsError> {
        if self.payload_len() > ATTR_VALUE_MAX {
            return Err(VfsError::Backend("attr-too-big"));
        }
        Ok(())
    }

    /// Parse a value BY SHAPE (the `setfattr k=v` grammar): `"..."` string · `b64:...` blob ·
    /// `[f, f, ...]` vector · an integer · a float · anything else is a bare string.
    pub fn parse_shaped(s: &str) -> Result<AttrValue, &'static str> {
        let t = s.trim();
        if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
            return Ok(AttrValue::Str(t[1..t.len() - 1].to_string()));
        }
        if let Some(b) = t.strip_prefix("b64:") {
            return b64_decode(b).map(AttrValue::Blob).ok_or("bad base64");
        }
        if t.starts_with('[') && t.ends_with(']') {
            let inner = t[1..t.len() - 1].trim();
            let mut v = Vec::new();
            if !inner.is_empty() {
                for p in inner.split(',') {
                    v.push(p.trim().parse::<f32>().map_err(|_| "bad number in vector")?);
                }
            }
            return Ok(AttrValue::Vector(v));
        }
        if let Ok(i) = t.parse::<i64>() {
            return Ok(AttrValue::Int(i));
        }
        if let Ok(f) = t.parse::<f64>() {
            return Ok(AttrValue::Float(f));
        }
        Ok(AttrValue::Str(t.to_string()))
    }

    /// `type value` — one `getfattr` line's right half. Blobs render as `b64:` so the output
    /// round-trips through `setfattr`.
    pub fn render(&self) -> String {
        match self {
            AttrValue::Int(i) => alloc::format!("int {}", i),
            AttrValue::Float(f) => alloc::format!("float {}", f),
            AttrValue::Str(s) => alloc::format!("string \"{}\"", s),
            AttrValue::Blob(b) => alloc::format!("blob b64:{}", b64_encode(b)),
            AttrValue::Vector(v) => {
                let mut o = String::from("vector [");
                for (i, x) in v.iter().enumerate() {
                    if i > 0 { o.push_str(", "); }
                    o.push_str(&alloc::format!("{}", x));
                }
                o.push(']');
                o
            }
        }
    }

    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    fn into_native(self) -> ::unafs::inode::AttributeValue {
        use ::unafs::inode::AttributeValue as N;
        match self {
            AttrValue::Int(i) => N::Int(i),
            AttrValue::Float(f) => N::Float(f),
            AttrValue::Str(s) => N::String(s),
            AttrValue::Blob(b) => N::Blob(b),
            AttrValue::Vector(v) => N::Vector(v),
        }
    }

    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    fn from_native(v: ::unafs::inode::AttributeValue) -> AttrValue {
        use ::unafs::inode::AttributeValue as N;
        match v {
            N::Int(i) => AttrValue::Int(i),
            N::Float(f) => AttrValue::Float(f),
            N::String(s) => AttrValue::Str(s),
            N::Blob(b) => AttrValue::Blob(b),
            N::Vector(v) => AttrValue::Vector(v),
        }
    }
}

impl VfsTime {
    /// ATTRSURF: the stamp as unix seconds (civil-from-days, proleptic Gregorian, no zone — FAT
    /// stores none). Used for [`Stat::mtime`].
    pub fn unix_secs(&self) -> u64 {
        let (y, m, d) = (self.year as i64, self.month as i64, self.day as i64);
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        let secs = days * 86_400 + self.hour as i64 * 3600 + self.min as i64 * 60 + self.sec as i64;
        if secs < 0 { 0 } else { secs as u64 }
    }
}

/// The per-object ACL lives in attributes (`owner`, `grants:<principal>`). They are NOT ordinary
/// attributes to anyone but the kernel: a `w` grantee who could set or drop `owner` could take the
/// object or make it public. ACL edits stay with the grant machinery (`SYS_FGRANT`).
pub fn attr_key_reserved(key: &str) -> bool {
    key == "owner" || key.starts_with("grants:")
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn attr_key_guard(key: &str, principal: &str) -> Result<(), VfsError> {
    if key.is_empty() || key.len() > 255 {
        return Err(VfsError::Backend("bad-key"));
    }
    if attr_key_reserved(key) && principal != KERNEL_PRINCIPAL {
        return Err(VfsError::Denied);
    }
    Ok(())
}

/// The native READ gate for a resolved inode — `unafs::read_authz`, the SYS_OPEN evaluator.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub(super) fn native_read_gate(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64, principal: &str, path: Option<&str>) -> Result<(), VfsError> {
    match crate::fs::unafs::read_authz_at(fs, id, principal, path) { // review C2 (SR10269): with the path
        crate::fs::unafs::ReadAuthz::Permit => Ok(()),
        _ => Err(VfsError::Denied),
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 (padded) — the `b64:` blob spelling.
pub fn b64_encode(b: &[u8]) -> String {
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(B64[(n >> 18) as usize & 63] as char);
        o.push(B64[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    o
}

/// Decode standard base64; padding optional; `None` on any foreign byte.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s.trim_end_matches('=').as_bytes() {
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// VFSTXCOST (rmbp-ledger B522) — the `[vfs] tx` line: one UnaFS read transaction's cost, split.
//
// Printed for any native read transaction (`read_dir`, `read_dir_kinds`, `stat`, `read`) over
// `TX_LINE_MS`, AFTER the `with_unafs` hold is released (a serial line inside the IRQ-masked hold
// would lengthen the very span it reports). One line, the LOCKREG stamp shape:
//   `[vfs] tx what=<list|resolve|read> path=<p> resolve_ms=<n> list_ms=<n> blocks=<n> hits=<n> gen=<n>`
// `resolve_ms` is `resolve_path` (one `ls_via` per component from the root), `list_ms` the rest of
// the closure (the listing, the inode reads, the data read); `blocks` the medium fetches the device
// issued (a 32 KiB read-ahead window on the SD card, one block elsewhere) and `hits` the block reads a
// resident window served (`fs::unafs::tx_io`); `gen` the committed root generation the transaction read.
// The fields are counted from the last attempt's start, so an UNAFSTXN restart reports its final run.
// ═══════════════════════════════════════════════════════════════════════════════════════════════

/// VFSTXCOST: a transaction slower than this prints its `[vfs] tx` line.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
const TX_LINE_MS: u64 = 20;

/// VFSTXCOST: the marks one native read transaction takes inside its hold.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
#[derive(Default)]
struct TxCost {
    t0: u64,
    t1: u64,
    f0: u64,
    h0: u64,
    root_gen: u64,
}

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
impl TxCost {
    /// At the attempt's first step, inside the hold.
    fn start(&mut self) {
        let (f0, h0) = crate::fs::unafs::tx_io();
        *self = TxCost { t0: crate::hidstall::now_us(), t1: 0, f0, h0, root_gen: 0 };
    }

    /// `resolve_path` returned (found or not) at committed generation `root_gen`.
    fn resolved(&mut self, root_gen: u64) {
        self.t1 = crate::hidstall::now_us();
        self.root_gen = root_gen;
    }

    /// After the hold: print the line if the transaction took longer than [`TX_LINE_MS`].
    fn report(&self, what: &str, path: &str) {
        let t2 = crate::hidstall::now_us();
        if self.t0 == 0 || t2.saturating_sub(self.t0) <= TX_LINE_MS * 1000 || tx_boot_quiet(t2.saturating_sub(self.t0)) { // SMALLFIX10 (B539 item 7): the boot's lines are the running max only (file tail)
            return;
        }
        let (f, h) = crate::fs::unafs::tx_io();
        let t1 = if self.t1 == 0 { t2 } else { self.t1 };
        serial_println!(
            "[vfs] tx what={} path={} resolve_ms={} list_ms={} blocks={} hits={} gen={}",
            what,
            path,
            t1.saturating_sub(self.t0) / 1000,
            t2.saturating_sub(t1) / 1000,
            f.wrapping_sub(self.f0),
            h.wrapping_sub(self.h0),
            self.root_gen
        );
    }
}
// =================================================================================================
// RING3EXEC (rmbp-ledger B521) — the ring-3 directory listing under the ownership ACL. TAIL-APPENDED: this file's
// panic Locations are line-pinned, so nothing above moves. HOLOCRON2 (B355) confined `PATH_R_LIST` to the
// caller's home because the listing read the directory with NO principal at all (`read_dir` is kernel-mode);
// the home rule stood in for an ACL check that was never made. This is that check: the DIRECTORY is opened for
// read AS THE CALLER through the resolved backend's `open_read` — native UnaFS asks `unafs::read_authz` on the
// directory's own inode (`owner` / `grants:<principal>` with the read right; ROOTACL's `system` reads for
// everyone), a foreign volume its mount capability — and only a permitted directory is listed. Shared by
// `fs::pathauth::fulfil`'s `PATH_R_LIST` (the path door on both arches, PATHAUTH SR10251).
// =================================================================================================

impl MountTable {
    /// The entries of the directory `path` if `principal` may read it: `Denied` by the ACL's word,
    /// `NotADirectory` for a file, else the backend's listing.
    pub fn list_as(&self, path: &str, principal: &str) -> Result<Vec<DirEnt>, VfsError> {
        let st = self.open_read(path, principal)?;
        if st.kind != NodeKind::Dir {
            return Err(VfsError::NotADirectory);
        }
        self.list_filter(path, self.read_dir(path)?, principal) // PATHAUTH3 R2.7 (SR10269): per entry
    }

    /// MEMROOM (SBRKCEIL D1): [`list_as`](Self::list_as)'s ACL, then the backend's [`VfsBackend::list_window`] —
    /// the ring-3 listing never builds the whole directory's wire body. PATHAUTH3 R2.7 (SR10269) holds here too: for anyone
    /// but the kernel a name whose object the caller may not open is left out, and `off` counts the bytes of the listing
    /// the caller sees. The asks are made between two raw windows, never under a backend's read hold.
    pub fn list_window_as(&self, path: &str, principal: &str, off: u64, cap: usize) -> Result<Vec<u8>, VfsError> {
        let st = self.open_read(path, principal)?;
        if st.kind != NodeKind::Dir {
            return Err(VfsError::NotADirectory);
        }
        let (b, rel) = self.resolve(path)?;
        let cap = cap.min(una_abi::PATH_IO_MAX);
        let mut out = Vec::new();
        if principal == KERNEL_PRINCIPAL {
            vfs_busy("list", path, || b.list_window(rel, off, cap, &mut out))?;
            return Ok(out);
        }
        const RAW: usize = una_abi::PATH_IO_MAX;
        let _quiet = crate::fs::pathauth::QuietDoubts::hold();
        let base = path.trim_end_matches('/');
        let mut seen = ListWindow::new(off, cap, &mut out)?;
        let (mut raw, mut at, mut hidden, mut full) = (Vec::new(), 0u64, 0usize, false);
        while !full {
            vfs_busy("list", path, || b.list_window(rel, at, RAW, &mut raw))?;
            // Whole names only: a name the window cut is read again from its first byte.
            let whole = match raw.iter().rposition(|&c| c == b'\n') {
                Some(i) => i + 1,
                None if raw.is_empty() => break,
                None => return Err(VfsError::Backend("name longer than a listing window")),
            };
            for line in raw[..whole].split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
                let (name, kind) = match line.strip_suffix(b"/") {
                    Some(n) => (n, NodeKind::Dir),
                    None => (line, NodeKind::File),
                };
                let shown = core::str::from_utf8(name).ok().filter(|n| {
                    pathauth_core::list_entry_visible(Some(self.open_read(&alloc::format!("{}/{}", base, n), principal).is_ok()))
                });
                match shown {
                    Some(n) if seen.push(n, kind) => {
                        full = true;
                        break;
                    }
                    Some(_) => {}
                    None => hidden += 1,
                }
            }
            if raw.len() < RAW {
                break;
            }
            at += whole as u64;
        }
        if hidden != 0 {
            serial_println!("[pathauth] list filtered path={} hidden={} principal={}", path, hidden, principal);
        }
        Ok(out)
    }
}

/// MEMROOM (SBRKCEIL D1): the streaming `PATH_R_LIST` window — `listing_window`'s format (`name`, `/` for a
/// directory, `\n`; `.` and `..` skipped) with a running byte position; only the bytes of `[off, off + cap)` are
/// copied. `out` is reserved once (`try_reserve_exact(cap)`, refused = `nomem`).
pub struct ListWindow<'a> {
    pos: u64,
    off: u64,
    cap: usize,
    out: &'a mut Vec<u8>,
}

impl<'a> ListWindow<'a> {
    pub fn new(off: u64, cap: usize, out: &'a mut Vec<u8>) -> Result<Self, VfsError> {
        out.clear();
        out.try_reserve_exact(cap).map_err(|_| VfsError::Backend("nomem"))?;
        Ok(ListWindow { pos: 0, off, cap, out })
    }

    /// Start over (a backend whose read hold retries its closure).
    pub fn clear(&mut self) {
        self.pos = 0;
        self.out.clear();
    }

    /// One entry; `true` = the window is full (stop visiting).
    pub fn push(&mut self, name: &str, kind: NodeKind) -> bool {
        if name == "." || name == ".." {
            return false;
        }
        let slash: &[u8] = if kind == NodeKind::Dir { b"/" } else { b"" };
        for part in [name.as_bytes(), slash, b"\n"] {
            let (start, end) = (self.pos, self.pos + part.len() as u64);
            self.pos = end;
            if end <= self.off {
                continue;
            }
            let from = self.off.saturating_sub(start) as usize;
            let room = self.cap - self.out.len();
            let take = (part.len() - from).min(room);
            self.out.extend_from_slice(&part[from..from + take]);
            if self.out.len() == self.cap {
                return true;
            }
        }
        false
    }
}

/// The `PATH_R_LIST` wire body for `ents`: names `\n`-terminated, a directory's with a trailing `/`, `.` and
/// `..` left out; the window from byte `off`, at most `cap` bytes.
pub fn listing_window(ents: &[DirEnt], off: u64, cap: usize) -> Vec<u8> {
    let mut all = Vec::new();
    for e in ents {
        if e.name == "." || e.name == ".." {
            continue;
        }
        all.extend_from_slice(e.name.as_bytes());
        if e.kind == NodeKind::Dir {
            all.push(b'/');
        }
        all.push(b'\n');
    }
    let o = (off as usize).min(all.len());
    let n = (all.len() - o).min(cap);
    all[o..o + n].to_vec()
}

// =================================================================================================
// SMALLFIX10 (rmbp-ledger B539 item 7, QUIETBOOT) — TAIL-APPENDED (this file's panic Locations are line-pinned).
// Flight 31's `:: QUIETBOOT: top=[BPACE:59,igpu-dpy:35,[vfs]:30,…]`: 17 of the 30 `[vfs]` lines before `:: BOOT:`
// were VFSTXCOST's `[vfs] tx` (the font faces' reads, 21-197 ms each, every one over `TX_LINE_MS`). Until the BOOT
// line is said, a tx prints only when it is SLOWER than every earlier boot tx (the running max: f31 would print 23,
// 116, 197 — three lines that still name the worst); the rest are not printed. From the BOOT line on, every tx over
// `TX_LINE_MS` prints as before (JOBSCAN's and FILETYPES' reads, the ones VFSTXCOST is read for, are after it).
// =================================================================================================

/// SMALLFIX10: the boot's slowest tx so far (us).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static TX_BOOT_MAX_US: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// SMALLFIX10: `true` = hold this `[vfs] tx` line back (the boot is still running and `us` is no new maximum).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn tx_boot_quiet(us: u64) -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    if crate::bootpace::boot_lines().is_some() {
        return false;
    }
    if TX_BOOT_MAX_US.fetch_max(us, Relaxed) < us {
        return false;
    }
    true
}

// =================================================================================================
// RING3RENAME (rmbp-ledger B608) — TAIL-APPENDED (this file's panic Locations are line-pinned). The ring-3 face of
// [`MountTable::rename`]: `SYS_PATH_WRITE` with `una_abi::PATH_W_RENAME` (layout in una-abi's RING3RENAME block),
// called by `fs::pathauth::write_as` (the path door on both arches, PATHAUTH SR10251) — one body, so
// the arches cannot drift. The mount table already owns the primitive (the cross-volume and cross-mount-root
// refusals, the SOURCE OBJECT's write ACL, the RECEIVING directory's write ACL, the backend's one-transaction relink
// and the NSGEN bump); this adds only what a non-kernel caller needs on top:
//   * both paths the surface accepts (absolute, no empty / `.` / `..` component), `to` never inside `from`;
//   * both ends on the native UnaFS volume (`volume_id` = the `vfs:unafs:` domain tag) — FAT is refused BY NAME:
//     its cross-directory move refuses a directory and a long name, and SYS_RENAME is its root-name verb;
//   * the LEAVING directory's write ACL as well (`MountTable::rename` asks the object and the receiving directory;
//     a move takes a name out of a directory, so the caller must be able to write that directory too);
//   * the spellings ring 3 tests for: `exists` -> -EEXIST.
// The object id never changes (the native backend relinks the entry), so owner / grants / attribute rows travel.
// =================================================================================================

/// RING3RENAME: is `p` a path the ring-3 rename accepts — absolute, 2..=PATH_IO_PATH_MAX, no empty/`.`/`..` part?
fn ring3_rename_path_ok(p: &str) -> bool {
    p.len() >= 2 && p.len() <= una_abi::PATH_IO_PATH_MAX && p.starts_with('/') && p[1..].split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// RING3RENAME: the checks, in order; `Err((errno, why))` names the refusal.
fn ring3_rename_inner(mt: &MountTable, from: &str, to: &str, who: &str) -> Result<(), (i64, &'static str)> {
    if !ring3_rename_path_ok(from) || !ring3_rename_path_ok(to) {
        return Err((una_abi::EINVAL, "bad-path"));
    }
    if to.len() > from.len() && to.starts_with(from) && to.as_bytes()[from.len()] == b'/' {
        return Err((una_abi::EINVAL, "into-own-subtree"));
    }
    let native = Some(volid_mix(VOLID_SEED, b"vfs:unafs:"));
    let vf = mt.volume_id(from).map_err(|e| (crate::fs::attrsys::errno_of(&e), "no-volume"))?;
    let vt = mt.volume_id(to).map_err(|e| (crate::fs::attrsys::errno_of(&e), "no-volume"))?;
    if vf != native || vt != native {
        return Err((una_abi::ENOTSUP, "not-native-unafs (FAT/foreign: SYS_PATH_WRITE renames on the UnaFS root only)"));
    }
    mt.stat(from).map_err(|e| (crate::fs::attrsys::errno_of(&e), "source"))?;
    let (b, rel) = mt.resolve(from).map_err(|e| (crate::fs::attrsys::errno_of(&e), "resolve"))?;
    b.authorize_write(rel, who, pathauth_core::Want::Leave(None)).map_err(|e| (crate::fs::attrsys::errno_of(&e), "leaving-dir-acl"))?;
    match mt.rename(from, to, who) {
        Ok(()) => Ok(()),
        Err(VfsError::Backend("exists")) => Err((una_abi::EEXIST, "exists")),
        Err(VfsError::Unsupported) => Err((una_abi::ENOTSUP, "cross-volume")),
        Err(e @ VfsError::Denied) => Err((crate::fs::attrsys::errno_of(&e), "acl")),
        Err(e) => Err((crate::fs::attrsys::errno_of(&e), "rename")),
    }
}

/// RING3RENAME: `SYS_PATH_WRITE` + `PATH_W_RENAME` — `from` (the request's path) renamed to `to_raw` (its data, UTF-8)
/// as `who`; `off` must be 0. 0 or -errno, said on the wire either way.
pub fn ring3_rename(mt: &MountTable, from: &str, off: u64, to_raw: &[u8], who: &str) -> i64 {
    let to = core::str::from_utf8(to_raw).unwrap_or("");
    let r = if off != 0 || to.is_empty() { Err((una_abi::EINVAL, "bad-request")) } else { ring3_rename_inner(mt, from, to, who) };
    match r {
        Ok(()) => {
            serial_println!("[pathrename] from={} to={} principal={} -> ok", from, to, who);
            0
        }
        Err((e, why)) => {
            serial_println!("[pathrename] from={} to={} principal={} -> refused={} errno={}", from, to, who, why, e);
            e
        }
    }
}

// =================================================================================================
// QEMUSKIP (rmbp-ledger B613) — TAIL-APPENDED (this file's panic Locations are line-pinned). THE ONE "CAN A FIXTURE WRITE
// UNDER THE HOME" QUESTION. SCREENSHOTFAT (B556) made rung 0 the native root (`volume_name("/") == "native"`, prtscr's
// `native_root`); a non-native root is a FAT, and whether that FAT takes a write is `write_veto` — the one definition of
// "may an ordinary file mutation reach this volume" (`FatBackend::write_veto`: R99's sacred boot FAT, then the block
// source's own refusal). QEMUIMAGE26 (B558–B607) booted with `/` = the ESP on ide-hd (`root mount / = fat boot volume
// source=ahci5 rw=no`) and every home-writing fixture failed on `create … Unsupported` / `no-writable-path` / `why=Io`.
// A fixture asks this first and prints `-> SKIP reason=home-not-writable(<kind>)`; a writable FAT (the QEMU lanes whose
// specs REQUIRE those fixtures' PASS) answers `None` and the fixture runs exactly as before.

/// QEMUSKIP (B613): `None` = a fixture may write under `path` (the native UnaFS root, or a FAT whose `write_veto` is
/// clear, or a path no volume claims — the fixture's own refusal says that one); `Some("fat")` = the volume claiming
/// `path` is a non-native volume that refuses writes.
pub fn home_unwritable(mt: &MountTable, path: &str) -> Option<&'static str> {
    match mt.volume_name(path) {
        Ok(v) if v == "native" => None,
        Ok(_) => match mt.write_veto(path) {
            Ok(Some(_)) => Some("fat"),
            _ => None,
        },
        Err(_) => None,
    }
}

// ===================== PTPCAM (rmbp-ledger B687, R130 law 3) — THE HOT-PLUG BACKEND SEAM =====================
//
// A volume that exists only while a device is attached (a PTP camera's card) registers a PROVIDER here
// once; every `MountTable::new()` then asks each provider and binds what it answers, so the mount table
// stays the ONE name authority (BP-storage-1) with no second store of names: the provider holds no
// table, it answers "my prefix and a fresh backend" or `None` (device gone). A prefix a table already
// holds is never displaced. `#[cfg(feature = "uvc")]` (the camera knob), so the knob-off image is unchanged.
#[cfg(feature = "uvc")]
#[path = "ptpfs.rs"]
pub mod ptpfs;

/// A hot-plug provider: `Some((prefix, backend))` while its device is attached.
#[cfg(feature = "uvc")]
pub type HotplugProvider = fn() -> Option<(String, Box<dyn VfsBackend>)>;

#[cfg(feature = "uvc")]
static HOTPLUG: crate::sync::Mutex<Vec<HotplugProvider>> = crate::sync::Mutex::new(Vec::new());

/// Register `p` (idempotent: the same provider twice is one row).
#[cfg(feature = "uvc")]
pub fn register_hotplug(p: HotplugProvider) {
    let mut g = HOTPLUG.lock();
    if !g.iter().any(|q| core::ptr::fn_addr_eq(*q, p)) {
        g.push(p);
    }
}

/// Bind every attached hot-plug volume into a table being built. The providers are copied out first, so
/// no provider runs under this lock.
#[cfg(feature = "uvc")]
fn hotplug_attach(t: &mut MountTable) {
    let ps: Vec<HotplugProvider> = HOTPLUG.lock().clone();
    for p in ps {
        if let Some((prefix, backend)) = p() {
            let prefix = canonical_prefix(&prefix);
            if !t.mounts.iter().any(|m| m.prefix == prefix) {
                t.mounts.push(Mount { prefix, backend: backend.into() });
            }
        }
    }
}

// =========================================================================================
// EL0HOME (LEDGER SR184) — the ONE EL0 name resolver on aarch64. CHARTER: fs-core (BP-storage-1:
// the mount table is the only place a name is decided). Appended at the file tail (line-pinned file).
//
// `MountTable::resolve` decides WHICH volume an EL0 name lands on; `el0_locate` (above) is the FAT
// volume's own walk and yields the slot `(dir_lba, dir_off)` SYS_OPEN's descriptor and the U6 ACL
// are keyed by. The table is used for NAMING only (built, resolved and dropped here, no lock held);
// `FatBackend`'s mount-wide authorize is never consulted, so the per-file owner ACL is unchanged.
// =========================================================================================

/// EL0HOME: `..` refused by the EL0 namespace — announced once per boot, counted every time (the
/// DIRNS witness). The one body both `el0_walk_from` and [`el0_resolve`] call.
fn el0_escape() -> El0LocateError {
    use core::sync::atomic::Ordering;
    let n = EL0_ESCAPE_REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if !EL0_ESCAPE_SAID.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[el0ns] escape refused: `..` is not a component of the EL0 namespace (first of n={} this boot)",
            n
        );
    }
    El0LocateError::Invalid
}

/// EL0HOME: absolute EL0 names refused because the table put them off the EL0 volume.
#[cfg(target_arch = "aarch64")]
static EL0_OTHER_VOLUME: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// EL0HOME: the off-volume refusal and the off-volume home are each said once per boot.
#[cfg(target_arch = "aarch64")]
static EL0_OTHER_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(all(target_arch = "aarch64", feature = "login"))]
static EL0_HOME_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// EL0HOME: how many absolute EL0 names were refused `OtherVolume` this boot.
#[cfg(target_arch = "aarch64")]
pub fn el0_other_volume_refusals() -> u32 {
    EL0_OTHER_VOLUME.load(core::sync::atomic::Ordering::Relaxed)
}

/// EL0HOME (SR184): an EL0 name -> the path it names ON THE EL0 FAT VOLUME (`fat::mount()`, the
/// `Default` source), for `el0_locate`'s walk. `..` is refused before anything (the DIRNS guard).
/// An ABSOLUTE name goes through the mount table: on the EL0 volume it becomes `on_volume(rel)`
/// (`/apps/X` on a FAT root is `/APPS/X`); on another volume it is `OtherVolume` (-ENOTSUP), with
/// no mount `NoVolume` (-ENODEV). A RELATIVE name starts at the session's home (`users::home_of`)
/// when the table puts that home on the EL0 volume (a FAT-root boot: `HOME/<NAME>`), else — no
/// session, or a home off the EL0 volume (a native UnaFS `/home/<name>`) — at the EL0 volume root,
/// the latter said once per boot naming where the home is. SYS_OPEN holds EL0 FAT descriptors; a
/// UnaFS-backed descriptor is owed (SR184).
#[cfg(target_arch = "aarch64")]
pub fn el0_resolve(name: &str) -> Result<alloc::borrow::Cow<'_, str>, El0LocateError> {
    use alloc::borrow::Cow;
    use core::sync::atomic::Ordering;
    if name.split('/').any(|c| c == "..") {
        return Err(el0_escape());
    }
    let relative = !name.starts_with('/');
    let abs: String = if relative {
        match el0_session_home() {
            Some(h) => alloc::format!("{}/{}", h, name),
            None => return Ok(Cow::Borrowed(name)), // no session: the EL0 volume root
        }
    } else {
        name.to_string()
    };
    let mt = table_now();
    let el0 = FatBackend::new_source("el0", KERNEL_PRINCIPAL, false, crate::fs::fat::BlockSource::Default);
    let landed = match mt.resolve(&abs) {
        Ok((b, rel)) if same_storage(b, &el0) => return Ok(Cow::Owned(b.on_volume(rel))),
        Ok((b, _)) => Some(b.volume_name().to_string()),
        Err(VfsError::NoSuchVolume) => None, Err(VfsError::Backend(BUSY)) => if relative { None } else { return Err(El0LocateError::Busy) }, // MASKEDBIND (SR10299): a relative name lands on the EL0 volume whether `/` is native or absent
        Err(_) => return Err(El0LocateError::Io),
    };
    if relative {
        #[cfg(feature = "login")]
        if !EL0_HOME_SAID.swap(true, Ordering::Relaxed) {
            serial_println!(
                "[el0ns] home={} volume={} off the EL0 volume: relative names start at its root (SYS_OPEN holds EL0 FAT descriptors; UnaFS descriptor owed)",
                abs.rsplit_once('/').map(|(h, _)| h).unwrap_or(""),
                landed.as_deref().unwrap_or("none")
            );
        }
        return Ok(Cow::Borrowed(name));
    }
    let Some(vol) = landed else { return Err(El0LocateError::NoVolume) };
    let n = EL0_OTHER_VOLUME.fetch_add(1, Ordering::Relaxed) + 1;
    if !EL0_OTHER_SAID.swap(true, Ordering::Relaxed) {
        serial_println!(
            "[el0ns] open refused path={} volume={} -> ENOTSUP (SYS_OPEN holds EL0 FAT descriptors; first of n={} this boot)",
            abs, vol, n
        );
    }
    Err(El0LocateError::OtherVolume)
}

/// EL0HOME: the open session's home as `users::home_of` spells it (`/home/<name>`), or `None` with
/// no session (or no `login` store).
#[cfg(target_arch = "aarch64")]
fn el0_session_home() -> Option<String> {
    #[cfg(feature = "login")]
    {
        let mut nb = [0u8; crate::fs::users::NAME_MAX];
        let mut hb = [0u8; crate::fs::users::HOME_MAX];
        let n = crate::fs::users::whoami(&mut nb)?;
        let h = crate::fs::users::home_of(&nb[..n], &mut hb)?;
        core::str::from_utf8(&hb[..h]).ok().map(|s| s.to_string())
    }
    #[cfg(not(feature = "login"))]
    {
        None
    }
}

// NLE6EXPORTONE (rmbp-ledger B963; handlers.md §5 NLE6's NLE6EXPORT-WRITE): the ONE whole-file writer over the VFS, the loop
// seven sites spelled (selfdiag `put_file`, bootwit / panicscreen / prefs `write_all`, trash `write_file`, the export, `tests
// nle`'s fixture). VFSPUTONE (rmbp-ledger B964): every one is on it now (selfdiag / bootwit / panicscreen copies deleted,
// prefs `write_all` and trash `write_file` one-line bindings), so the cfg is LIFTED: always compiled, x86_64 and aarch64.
// (A retired cfg's line is this comment, so no line of the file moves.)
impl MountTable {
    /// `data` as the whole of `path`: a directory is refused, an existing file unlinked (FAT has no shrink), the file created
    /// and written from offset 0 (selfdiag's `put_file` semantics). The bytes written.
    ///
    /// READSIDE (SR10244, the read half of BUSYKERNEL SR10235): an unreadable stat is the error, never "absent" (it was
    /// read as absent and the create then failed or raced). This is still unlink-then-create: a failure after the unlink
    /// leaves the name empty or cut. [`put_file_said`](Self::put_file_said) tells a caller which; the safe replace is a
    /// later step (the SAFE-SAVE plan, step S3), not this one.
    pub fn put_file(&self, path: &str, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        self.put_file_said(path, data, principal).map_err(|f| f.err)
    }

    /// [`put_file`](Self::put_file), and on a failure whether the old file was already gone (`cut`): `cut = false` means
    /// nothing at `path` changed; `cut = true` means the old file was removed, or a new file was begun, before the
    /// failure, so `path` may now be absent or hold a cut file. Said on the wire every time it is `true`:
    /// `[vfs] put_file path=<p> FAILED after the old file was removed (<err>): the file may be lost or cut`.
    pub fn put_file_said(&self, path: &str, data: &[u8], principal: &str) -> Result<usize, PutFail> {
        #[cfg(target_arch = "x86_64")] let _save = crate::drivers::diskcmd::saving(); // SAVEBOUND (SR10860): all its steps are one save
        let _fl = self.fat_hold(path, principal).map_err(|e| PutFail { err: e, cut: false })?; // FATREPLACE (SR10253): on FAT the composite holds the volume lock across its steps, so busy comes only before the first. A busy `stat` under it waits like any other (x86: at the block layer; aarch64: `arm_wait`)
        let had = match self.stat(path) {
            Ok(st) if st.kind == NodeKind::Dir => return Err(PutFail { err: VfsError::IsADirectory, cut: false }),
            Ok(_) => true,
            Err(VfsError::NoSuchPath) => false,
            Err(e) => return Err(PutFail { err: e, cut: false }), // READSIDE (SR10244): unreadable is not absent
        };
        if had {
            // BLKBUSY (SR10274): x86 - an existing file goes through the chain swap first; a refusal keeps the old file whole.
            #[cfg(target_arch = "x86_64")]
            if data.len() <= FAT_REPLACE_MAX_BYTES {
                let a = self.replace(path, data, principal, ReplaceOpts::default());
                if let Some(r) = swap_answer(&a, path, "putfile") {
                    // Unsure: the old bytes or the new ones, each whole; `cut` only means "do not say nothing changed".
                    return r.map(|_| data.len()).map_err(|err| PutFail { err, cut: matches!(a.outcome, ReplaceOutcome::Unsure(_)) });
                }
            }
            #[cfg(target_arch = "x86_64")]
            {
                // SAVEBOUND (SR10860): the last moment to give up is before the old file goes. After it the save runs to its end.
                if crate::drivers::diskcmd::save_over() {
                    return Err(PutFail { err: VfsError::Backend("disk-time-over"), cut: false });
                }
                crate::drivers::diskcmd::must_finish();
            }
            if let Err(e) = self.unlink(path, principal) {
                // A FAT unlink marks the entry deleted before it frees the chain, so an error can come after the file is
                // gone: only a stat that still finds it says nothing changed.
                let still = matches!(self.stat(path), Ok(st) if st.kind != NodeKind::Dir);
                return Err(self.put_cut(path, e, !still, had));
            }
        }
        let made = self.create(path, NodeKind::File, principal);
        if let Err(e) = made {
            return Err(self.put_cut(path, e, had, had));
        }
        self.write_all_at(path, 0, data, principal).map_err(|e| self.put_cut(path, e, true, had))
    }

    /// READSIDEFIX (SR10249, F5c): the line names what happened — "after the old file was removed" only when there WAS an
    /// old file (`had`); a NEW file begun and then refused is "may be absent or cut".
    fn put_cut(&self, path: &str, err: VfsError, cut: bool, had: bool) -> PutFail {
        if cut && had {
            serial_println!("[vfs] put_file path={} FAILED after the old file was removed ({:?}): the file may be lost or cut", path, err);
        } else if cut {
            serial_println!("[vfs] put_file path={} FAILED after a new file was begun ({:?}): it may be absent or cut", path, err);
        }
        PutFail { err, cut }
    }

    /// All of `data` at `off` of the existing file `path`, in 64 KiB writes (the export's chunk: one backend call stays
    /// short); a write that makes no progress is `Backend("short-write")`. An append is `off` = the file's end.
    pub fn write_all_at(&self, path: &str, off: u64, data: &[u8], principal: &str) -> Result<usize, VfsError> {
        #[cfg(target_arch = "x86_64")] let _save = crate::drivers::diskcmd::saving(); // SAVEBOUND (SR10860): all its steps are one save
        let _fl = self.fat_hold(path, principal)?; /* FATREPLACE (SR10253): on FAT the composite holds the volume lock across its steps, so busy comes only before the first */ let mut done = 0usize;
        while done < data.len() {
            match self.write(path, off + done as u64, &data[done..(done + 64 * 1024).min(data.len())], principal)? {
                0 => return Err(VfsError::Backend("short-write")),
                w => done += w,
            }
        }
        Ok(done)
    }
}

// VFSPUTREST (rmbp-ledger B969; handlers.md §5 NLE6's VFSPUT-ATOMIC): the ONE temp + read-back + swap over `put_file`; prefs
// `save_domain`'s hand-spelled copy is retired onto it. No backend renames OVER a name (the trait, FAT and UnaFS all refuse an
// existing target with `Backend("exists")`), so the swap is unlink + rename: the window between the two holds only
// `<path>.new`, which a reader adopts (prefs `read_domain`). The VFS has no fsync: "on the medium" is each backend's own
// per-op commit (UnaFS one CoW transaction per op). No lock is held across the steps: a caller serializes the writers of one
// path (prefs holds `SAVE_LOCK`). UNLINKRING-SAVE (SR10262): UnaFS now renames over a name in one transaction
// (`rename_over`), and since NATIVEFILE so does FAT: the two-step swap is for a volume that has neither.
impl MountTable {
    /// `data` as the whole of `path` by the swap: `<path>.new` written through [`put_file`](Self::put_file) and read back
    /// byte-equal, then swapped over the old file ([`swap_in`](Self::swap_in), whose answers these are). On a volume that keeps
    /// versions the new file inherits the old one's, its contents added. A store that must not grow a history asks for
    /// [`put_store_atomic`](Self::put_store_atomic).
    pub fn put_file_atomic(&self, path: &str, data: &[u8], principal: &str) -> Result<bool, VfsError> {
        self.put_swapped(path, data, principal, principal, Keep::Person)
    }

    /// UNLINKRING-SAVE (SR10262): [`put_file_atomic`](Self::put_file_atomic) for a file the SYSTEM keeps for itself: the replaced
    /// contents are not kept as a version. Its callers, each with its reason: the boot log's counter, witness and diagnosis files
    /// (bootwit.rs, panicscreen.rs: a new file or number per boot is their history); the settings files (prefs.rs: rewritten at
    /// every change of a setting); the Bluetooth bonds (bthid.rs: a replaced link key must not stay readable); the hardware
    /// report (video/settings.rs: remade on request); an opened version's scratch copy (video/quarry/ops.rs: a cache).
    pub fn put_store_atomic(&self, path: &str, data: &[u8], principal: &str) -> Result<bool, VfsError> {
        self.put_swapped(path, data, principal, principal, Keep::Never)
    }

    fn put_swapped(&self, path: &str, data: &[u8], principal: &str, who: &str, keep: Keep) -> Result<bool, VfsError> {
        #[cfg(target_arch = "x86_64")] let _save = crate::drivers::diskcmd::saving(); // SAVEBOUND (SR10860): all its steps are one save
        let _fl = self.fat_hold(path, principal)?; // FATREPLACE (SR10253): on FAT the composite holds the volume lock across its steps, so busy comes only before the first
        let tmp = alloc::format!("{}.new", path);
        if let Err(e) = self.put_file(&tmp, data, principal).and_then(|_| self.read_back(&tmp, data)) {
            let _ = self.unlink(&tmp, principal);
            return Err(e);
        }
        self.swap_in(&tmp, path, principal, who, keep)
    }

    /// The swap itself: the finished `tmp` becomes `path`. On UnaFS one step ([`rename_over`](Self::rename_over)): a failure
    /// drops the temp and leaves `path` as it was, and at no point is `path` absent or without the versions it had. On a volume
    /// without it the old file is unlinked, then the temp renamed over its name: an unlink that failed with the old
    /// file still there drops the temp and leaves `path`; a rename failure after it leaves the temp (it is then the only copy).
    /// A volume with no rename gets the temp's bytes copied to `path`, then the temp dropped: `Ok(false)`.
    pub fn swap_in(&self, tmp: &str, path: &str, principal: &str, who: &str, keep: Keep) -> Result<bool, VfsError> {
        let _fl = self.fat_hold(path, principal)?; // FATREPLACE (SR10253): a streamed file comes here with no hold of its own
        match self.rename_over(tmp, path, principal, who, keep) {
            Ok(()) => return Ok(true),
            Err(VfsError::Unsupported) => {}
            Err(e) => {
                if self.stat(path).is_ok() {
                    let _ = self.unlink(tmp, principal); // with no file at `path` the temp is the only copy: kept
                }
                return Err(e);
            }
        }
        if let Err(e) = self.unlink(path, principal) {
            if self.stat(path).is_ok() {
                let _ = self.unlink(tmp, principal);
                return Err(e);
            }
        }
        match self.rename(tmp, path, principal) {
            Ok(()) => Ok(true),
            Err(VfsError::Unsupported) => {
                self.put_file(path, &[], principal)?;
                let size = self.stat(tmp)?.size;
                let mut off = 0u64;
                while off < size {
                    let piece = self.read(tmp, off, (size - off).min(64 * 1024) as usize)?;
                    if piece.is_empty() {
                        return Err(VfsError::Backend("short-read"));
                    }
                    off += self.write_all_at(path, off, &piece, principal)? as u64;
                }
                let _ = self.unlink(tmp, principal);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Is `path` exactly `data`? The size by `stat`, the bytes by 64 KiB `read`s; a mismatch, an empty or an over-long read
    /// is `Backend("read-back")`.
    fn read_back(&self, path: &str, data: &[u8]) -> Result<(), VfsError> {
        if self.stat(path)?.size != data.len() as u64 {
            return Err(VfsError::Backend("read-back"));
        }
        let mut off = 0usize;
        while off < data.len() {
            let want = (data.len() - off).min(64 * 1024);
            let got = self.read(path, off as u64, want)?;
            if got.is_empty() || got.len() > want || got[..] != data[off..off + got.len()] {
                return Err(VfsError::Backend("read-back"));
            }
            off += got.len();
        }
        Ok(())
    }
}

// ── MACHINESTOREKERNELONLY (rmbp-ledger B1174, BP-storage-11) — TAIL-APPENDED ─────────────────────────────────────────
// The no-session settings folder (`/settings`, prefs' MACHINE store) is kernel-written on EVERY volume kind. ROOTACL's
// `system` row walls it on a native root only once prefs has laid and stamped it (B1150/B1162/B1167), and a FAT carries
// no rows at all; so the mutating `MountTable` verbs (create, write, truncate, unlink, rename both ends, remove_dir and
// the attribute writers) ask this ONE path wall on their resolve line, before any I/O. It composes ROOTACL's own
// predicates (`rootacl::machine_store_path`, B1160's folder test; `rootacl::admin_principal`, R100) and VOLID's
// `same_storage`: a non-kernel, non-administrator write whose VOLUME path's first component is `settings` on the ROOT
// volume (so the `/volumes/UnaOS/settings` alias too, never a stick's own `/settings`) is `Denied` (-EACCES). Reads are
// not walled (no ring-3 program reads the store; prefs' `read_all` is kernel-side). Unconditional: the kernel principal
// short-circuits first, and no ring-3 principal writes a FAT mount (every FAT mount is kernel-principal), so on FAT the
// only change is the errno on a sacred root. Wire: `[vfs] machine store refused path=<p> principal=<p> (...)` (once).
impl MountTable {
    /// The machine store's path wall: `Err(Denied)` = a ring-3 principal other than the administrator mutating the
    /// root volume's top-level `settings` folder (or the folder itself); `Ok` otherwise, with no I/O on the pure paths.
    pub(crate) fn machine_store_wall(&self, b: &dyn VfsBackend, rel: &str, principal: &str) -> Result<(), VfsError> {
        use core::sync::atomic::{AtomicBool, Ordering};
        static SAID: AtomicBool = AtomicBool::new(false);
        if principal == KERNEL_PRINCIPAL {
            return Ok(());
        }
        if crate::fs::pathauth::unstamped_refuses(self) {
            return Err(VfsError::Denied); // PATHAUTH3 (SR10257): every non-kernel mutating verb, one place — an unstamped native root
        }
        let vol = b.on_volume(rel);
        if !crate::fs::rootacl::machine_store_path(&vol) && !pathauth_core::kernel_record(&vol) { // PATHAUTH2 (SR10257): the K1 ACL records `/acl-*` too; and the store is the kernel's alone (no ring-3 program and no kernel caller writes it as the administrator)
            return Ok(());
        }
        let on_root = match self.resolve("/") {
            Ok((root, _)) => same_storage(root, b),
            Err(_) => false,
        };
        if !on_root {
            return Ok(());
        }
        if !SAID.swap(true, Ordering::AcqRel) {
            serial_println!("[vfs] machine store refused path={} principal={} (B1174, SR10257: the kernel writes the machine store and its records, on every volume kind)", vol, principal);
        }
        Err(VfsError::Denied)
    }
}

// ── BUSYKERNEL (LEDGER SR10235), READSIDE9 (SR10256) — TAIL-APPENDED: a storage-busy answer at the VFS, the whole-file read ─
// A block claim refused as busy (x86: a masked claimant meeting an xHCI loan holder, WEDGE-8 F3 / Z62; aarch64: any masked
// claimant) reaches the VFS as `Backend("busy")` (`fat_err`, `unafs_err` above). THE ONE-WAIT RULE: on any road from a caller to
// the device there is ONE sleeping wait for busy.
// * x86: it is the park at the block layer (BLKBUSY, `drivers/block.rs` `busy_park` inside a `ParkScope`; a caller without a scope
//   has the block layer's own claim wait). The VFS asks ONCE and hands the answer up: no sleep, no permit, no re-ask here.
// * aarch64 never parks (PARK-ARM), so the VFS wait stays there and only there: the read side of `MountTable` (`stat`, `read`,
//   `open_read`, `read_dir`, `read_dir_kinds`, `get_attr`, `list_attrs`) asks again through `wholefile_core::retry_busy`, 2000 ms
//   of wall clock or 1000 tries, the deadline read before every re-ask. The PERMISSION to sleep is declared, never guessed:
//   `pausable` marks a caller that holds no kernel lock (the path syscall, the fixture), and `busy_pause` also refuses inside a
//   preempt-off span, under an IRQ mask taken in the span, or while the span holds a counted guard. A FAT volume slot is not one
//   (READSIDE10): a composite's own `stat` under its slot waits like any other, and a waiter for the slot never spins masked.
// Writes are never replayed here on either arch. Wire, once per boot: `[vfs] busy -> answered (asked once) op= path=` (x86);
// `[vfs] busy -> retried n= ms= ok= op= path=` and `[vfs] busy -> not retried (<term>) op= path=` (aarch64).

/// The ONE word for a busy device (FATREPLACE's, SR10253): the volume lock, the reader fence, `fat_err`, `unafs_err`, `fat_reason`
/// and `attrsys::errno_of` (-EAGAIN) all spell it so. `tests busyread` prints `:: BUSYWORD:` over it.
const STORAGE_BUSY: VfsError = VfsError::Backend("busy");

/// READSIDE (SR10244): why [`MountTable::put_file_said`] did not land. `cut = true`: the old file was removed (or a new one
/// begun) before `err`, so the name may now be absent or hold a cut file; a caller that reports the failure says so and
/// never says the old file was kept.
#[derive(Debug)]
pub struct PutFail {
    pub err: VfsError,
    pub cut: bool,
}

/// Is `e` the retryable storage-busy refusal?
pub fn is_busy(e: &VfsError) -> bool {
    *e == STORAGE_BUSY
}

/// x86: one read-side backend call, asked ONCE (THE ONE-WAIT RULE above: the block layer has already waited).
#[cfg(not(target_arch = "aarch64"))]
pub(super) fn vfs_busy<T>(op: &'static str, path: &str, mut f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
    static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if inject_hit(path) {
        return Err(fat_err(crate::fs::fat::FatError::Busy)); // as a refused FAT claim arrives, so the fixtures cross the real mapping
    }
    let r = f();
    if matches!(&r, Err(e) if is_busy(e)) && !SAID.swap(true, core::sync::atomic::Ordering::Relaxed) {
        serial_println!("[vfs] busy -> answered (asked once) op={} path={}", op, path);
    }
    r
}

#[cfg(target_arch = "aarch64")]
pub(super) use arm_wait::vfs_busy;
#[cfg(target_arch = "aarch64")]
pub use arm_wait::{pausable, span_hold_drop, span_hold_take};
#[cfg(all(target_arch = "aarch64", feature = "witness"))]
use arm_wait::{busy_retries, pause_terms, permits_free};

/// PARK-ARM: aarch64 never parks at the block layer, so its one bounded busy wait lives here (2000 ms / 1000 tries under a
/// `pausable` permit). It goes away when PARK-ARM lands; no x86 build compiles it.
#[cfg(target_arch = "aarch64")]
mod arm_wait {
    use super::{fat_err, inject_hit, is_busy, VfsError};

    static BUSY_RETRIES: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    static BUSY_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    static BUSY_REFUSED_SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    /// How many busy re-asks the VFS made this boot (the fixture's witness).
    pub fn busy_retries() -> u32 {
        BUSY_RETRIES.load(core::sync::atomic::Ordering::Relaxed)
    }

    /// One read-side backend call with a storage-busy answer retried (see the block comment).
    pub(in crate::fs) fn vfs_busy<T>(op: &'static str, path: &str, mut f: impl FnMut() -> Result<T, VfsError>) -> Result<T, VfsError> {
        use core::sync::atomic::Ordering::Relaxed;
        let injected = core::cell::Cell::new(false); // the fixture's own busy answers never take the once-lines below: they are for a REAL busy
        let r = wholefile_core::retry_busy(wholefile_core::BUSY_BUDGET, || Some(crate::arch::ms()), busy_pause, is_busy, || {
            if inject_hit(path) {
                injected.set(true);
                return Err(fat_err(crate::fs::fat::FatError::Busy)); // as a refused FAT claim arrives, so the fixtures cross the real mapping
            }
            f()
        });
        if r.tries > 0 {
            BUSY_RETRIES.fetch_add(r.tries, Relaxed);
            if !injected.get() && !BUSY_SAID.swap(true, Relaxed) {
                serial_println!("[vfs] busy -> retried n={} ms={} ok={} op={} path={}", r.tries, r.waited_ms, r.result.is_ok() as u8, op, path);
            }
        } else if matches!(&r.result, Err(e) if is_busy(e)) && !injected.get() && !BUSY_REFUSED_SAID.swap(true, Relaxed) {
            let t = pause_terms();
            serial_println!("[vfs] busy -> not retried (permit={} in_task={} preemptoff={} holds={}) op={} path={}", t.permit as u8, t.in_task as u8, t.preemptoff as u8, t.holds, op, path);
        }
        r.result
    }

    /// The pause permits: the task ids inside a [`pausable`] call (0 = free slot).
    static PERMITS: [core::sync::atomic::AtomicU64; 16] = [const { core::sync::atomic::AtomicU64::new(0) }; 16];

    /// Run `f` with a busy pause PERMIT for the calling task: the caller states that it holds no kernel lock across `f`.
    /// Keyed by task id (a task that migrates while it sleeps keeps its permit; nothing stale is left on a CPU). A nested
    /// call, a caller outside a task, or a full table runs `f` without adding a permit.
    pub fn pausable<R>(f: impl FnOnce() -> R) -> R {
        let Some(tid) = crate::arch::sched::current_id() else { return f() };
        if tid == 0 || permitted(tid) {
            return f();
        }
        let took = permit_take(tid);
        let r = f();
        if took {
            permit_drop(tid); // BUSYACCOUNTS (SR10241): by task id — `busy_pause` may have moved this task's permit to another slot
        }
        r
    }

    fn permitted(tid: u64) -> bool {
        PERMITS.iter().any(|p| p.load(core::sync::atomic::Ordering::Acquire) == tid)
    }

    /// BUSYACCOUNTS (SR10241): claim a free permit slot for `tid` (its hold count reset to 0). `false` when the table is full.
    fn permit_take(tid: u64) -> bool {
        permit_take_masked(tid, span_entry_masked())
    }

    /// READSIDEFIX (SR10249, F5d): `permit_take` with the span's ENTRY interrupt state stated (a re-take after the sleep keeps
    /// the state the span began with).
    fn permit_take_masked(tid: u64, masked: bool) -> bool {
        use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
        let Some(i) = PERMITS.iter().position(|p| p.compare_exchange(0, tid, AcqRel, Acquire).is_ok()) else { return false };
        SPAN_MASKED[i].store(masked, Release);
        SPAN_HOLDS[i].store(0, Release);
        PERMITS_LIVE.fetch_add(1, AcqRel);
        true
    }

    /// BUSYACCOUNTS (SR10241): give back every slot `tid` holds (by id, never by a remembered index).
    fn permit_drop(tid: u64) {
        use core::sync::atomic::Ordering::{AcqRel, Acquire};
        for p in PERMITS.iter() {
            if p.compare_exchange(tid, 0, AcqRel, Acquire).is_ok() {
                PERMITS_LIVE.fetch_sub(1, AcqRel);
            }
        }
    }

    /// How many permit slots are free (the fixture's `permits_free=`: 16 when no span is live).
    pub fn permits_free() -> usize {
        PERMITS.iter().filter(|p| p.load(core::sync::atomic::Ordering::Acquire) == 0).count()
    }

    /// BUSYACCOUNTS (SR10241, D10): live permits (0 = no span anywhere: `sync::Mutex` on aarch64 then counts nothing).
    static PERMITS_LIVE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    /// The `sync::Mutex` guards each permit's task holds (the held-lock count). On aarch64 the
    /// `SpinMutex` locks (NAMESPACE, OWNED_FILES, ...) ARE `sync::Mutex` (`arch/aarch64/syscall.rs:28`
    /// `use crate::sync::Mutex as SpinMutex;`), so they are counted here too.
    static SPAN_HOLDS: [core::sync::atomic::AtomicU32; 16] = [const { core::sync::atomic::AtomicU32::new(0) }; 16];
    /// READSIDEFIX (SR10249, F5d): each permit's interrupt state at the span's entry (aarch64): IRQs masked NOW and not at the
    /// entry means an IRQ mask (an `IrqGuard`, a raw `daifset`) was taken inside the span — never slept under.
    static SPAN_MASKED: [core::sync::atomic::AtomicBool; 16] = [const { core::sync::atomic::AtomicBool::new(false) }; 16];

    /// The interrupt state a span begins with.
    fn span_entry_masked() -> bool {
        crate::arch::irqs_masked()
    }

    /// READSIDEFIX (SR10249, F5d): did the current task mask IRQs inside its pausable span (masked now, not at the entry)?
    fn masked_in_span() -> bool {
        let Some(tid) = crate::arch::sched::current_id() else { return false };
        match PERMITS.iter().position(|p| p.load(core::sync::atomic::Ordering::Acquire) == tid) {
            Some(i) => crate::arch::irqs_masked() && !SPAN_MASKED[i].load(core::sync::atomic::Ordering::Acquire),
            None => false,
        }
    }

    /// aarch64 `sync::Mutex::lock`/`try_lock`, after the take: count the guard against the current task's permit slot, if
    /// it holds one. Returns the slot (the guard keeps it) or `u16::MAX` (not counted). One relaxed load while no span is live.
    #[inline]
    pub fn span_hold_take() -> u16 {
        use core::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed};
        if PERMITS_LIVE.load(Relaxed) == 0 {
            return u16::MAX;
        }
        let Some(tid) = crate::arch::sched::current_id() else { return u16::MAX };
        match PERMITS.iter().position(|p| p.load(Acquire) == tid) {
            Some(i) => {
                SPAN_HOLDS[i].fetch_add(1, AcqRel);
                i as u16
            }
            None => u16::MAX,
        }
    }

    /// aarch64 guard drop: the count the take added (saturating — a slot reset meanwhile never goes below 0).
    #[inline]
    pub fn span_hold_drop(slot: u16) {
        use core::sync::atomic::Ordering::{AcqRel, Acquire};
        if let Some(h) = SPAN_HOLDS.get(slot as usize) {
            let _ = h.fetch_update(AcqRel, Acquire, |n| Some(n.saturating_sub(1)));
        }
    }

    /// aarch64's `holds` term: the current task's counted guards (3 = cannot rule one out: no permit slot found).
    fn span_holds_here() -> u8 {
        let Some(tid) = crate::arch::sched::current_id() else { return 3 };
        match PERMITS.iter().position(|p| p.load(core::sync::atomic::Ordering::Acquire) == tid) {
            Some(i) => SPAN_HOLDS[i].load(core::sync::atomic::Ordering::Acquire).min(2) as u8,
            None => 3,
        }
    }

    /// The terms `busy_pause` decides on, printed by the refusal line and the fixture.
    #[derive(Clone, Copy)]
    pub struct PauseTerms {
        pub permit: bool,
        pub in_task: bool,
        pub preemptoff: bool,
        /// The guards counted against this task's permit (BUSYACCOUNTS: 0, 1, 2+ capped at 2, 3 = no slot).
        pub holds: u8,
        /// READSIDEFIX (SR10249, F5d): aarch64 — IRQs were masked inside the span (an `IrqGuard` held): never paused under.
        pub masked: bool,
    }

    impl PauseTerms {
        pub fn may_pause(&self) -> bool {
            self.permit && self.in_task && !self.preemptoff && self.holds == 0 && !self.masked
        }
    }

    pub fn pause_terms() -> PauseTerms {
        let tid = crate::arch::sched::current_id();
        let in_task = tid.is_some_and(|t| t != 0);
        let permit = tid.is_some_and(permitted);
        let preemptoff = crate::arch::sched::preemptoff::witness().0;
        let holds = span_holds_here(); // BUSYACCOUNTS (SR10241, D10): the guards taken inside this span (was a hard 0)
        PauseTerms { permit, in_task, preemptoff, holds, masked: masked_in_span() }
    }

    /// Sleep about 2 ms if this context may, and say whether it did. The sleep/yield unmasks on return, so a masked
    /// caller (the SVC handler, whose epilogue must run I-masked) is re-masked here.
    fn busy_pause() -> bool {
        if !pause_terms().may_pause() {
            return false;
        }
        let tid = crate::arch::sched::current_id().unwrap_or(0);
        debug_assert!(span_holds_here() == 0 && !masked_in_span(), "READSIDEFIX: busy_pause about to sleep holding a lock or under an IRQ mask taken in the span");
        let entry_masked = PERMITS.iter().position(|p| p.load(core::sync::atomic::Ordering::Acquire) == tid).map_or(false, |i| SPAN_MASKED[i].load(core::sync::atomic::Ordering::Acquire)); // READSIDEFIX (SR10249): kept across the re-take
        permit_drop(tid); // BUSYACCOUNTS (SR10241, D10): no permit is held across the sleep, so a task killed in it leaks none
        let masked = crate::arch::irqs_masked();
        if crate::arch::timer::is_live() {
            crate::arch::sched::sleep_ticks(1);
        } else {
            crate::arch::sched::yield_now();
        }
        if masked {
            core::mem::forget(crate::arch::IrqMask::new());
        }
        let _ = permit_take_masked(tid, entry_masked); // retaken by id after the sleep (none free: the span runs on unpermitted; the next busy is not retried)
        true
    }
}

impl MountTable {
    /// The whole of the file `path`, or the error: never a part. `stat` gives the size; a directory is
    /// `IsADirectory`; a size over `max` is `Backend("too-big")` before any byte is read; then ONE `read` of the whole
    /// size (aarch64: one stat + one read = two busy budgets at most, never one per piece) through
    /// `wholefile_core::read_whole`; a short or long answer is `Backend("short-read")`. A read error is never "absent"
    /// (only the backend's `NoSuchPath` from `stat` means that).
    pub fn read_whole(&self, path: &str, max: usize) -> Result<Vec<u8>, VfsError> {
        let st = self.stat(path)?;
        if st.kind == NodeKind::Dir {
            return Err(VfsError::IsADirectory);
        }
        let mut src = wholefile_core::FnSource(|off: u64, len: usize| self.read(path, off, len));
        let chunk = (st.size as usize).max(1);
        wholefile_core::read_whole(&mut src, st.size, max, chunk).map_err(|r| match r {
            wholefile_core::Refusal::TooBig { .. } => VfsError::Backend("too-big"), wholefile_core::Refusal::NoMemory { .. } => VfsError::Backend("no-memory"), // BUSYJOIN (SR10237): the allocation refusal the joined rule names
            wholefile_core::Refusal::Short { .. } | wholefile_core::Refusal::Long { .. } => VfsError::Backend("short-read"),
            wholefile_core::Refusal::Failed { err, .. } => err,
        })
    }
}

/// A UnaFS miss: only `NotFound` / `RootMissing` (`resolve_path`'s miss) or a path through a file is absence; every other failure (storage, codec, inode) is a read error.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub(super) fn native_miss(e: ::unafs::fs::FileSystemError) -> VfsError {
    match e {
        ::unafs::fs::FileSystemError::NotFound | ::unafs::fs::FileSystemError::RootMissing | ::unafs::fs::FileSystemError::NotADirectory => VfsError::NoSuchPath, // READSIDE (SR10244): `resolve_path` answers a missing name `RootMissing` (fs/unafs.rs `is_absent` knows it), a path through a file names nothing
        ::unafs::fs::FileSystemError::CorruptVolume(_) => VfsError::Backend("unafs-damaged"), _ => VfsError::Backend("unafs-read"), // READSIDEFIX (SR10249, F4): the crate's lookup calls a name whose inode is not in the map damage; said as damage (sysleaf's word `damaged`, the accounts screen's cause), never absence
    }
}

/// A new name that was not made: below a file, or for the reason `word`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_make_miss(e: ::unafs::fs::FileSystemError, word: &'static str) -> VfsError {
    if matches!(e, ::unafs::fs::FileSystemError::NotADirectory) { VfsError::NotADirectory } else { VfsError::Backend(word) }
}

/// `ls`'s miss: a non-directory stays `NotADirectory`; any other failure is a read error.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_ls_miss(e: ::unafs::fs::FileSystemError) -> VfsError {
    match e {
        ::unafs::fs::FileSystemError::NotADirectory => VfsError::NotADirectory,
        _ => VfsError::Backend("unafs-read"),
    }
}

// The fault injection (`witness` only): "answer the next N read-side calls on exactly this path, from this task, Busy".
#[cfg(feature = "witness")]
static INJ_ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "witness")]
static INJ: crate::sync::Mutex<Option<(String, u64, u32)>> = crate::sync::Mutex::new(None);

#[cfg(feature = "witness")]
fn inject_hit(path: &str) -> bool {
    if !INJ_ON.load(core::sync::atomic::Ordering::Acquire) {
        return false;
    }
    let me = crate::arch::sched::current_id().unwrap_or(0);
    let mut g = INJ.lock();
    match g.as_mut() {
        Some((p, tid, n)) if *n > 0 && *tid == me && p.as_str() == path => {
            *n -= 1;
            true
        }
        _ => false,
    }
}

#[cfg(not(feature = "witness"))]
#[inline(always)]
fn inject_hit(_path: &str) -> bool {
    false
}

#[cfg(feature = "witness")]
fn inject(path: &str, n: u32) {
    *INJ.lock() = Some((String::from(path), crate::arch::sched::current_id().unwrap_or(0), n));
    INJ_ON.store(true, core::sync::atomic::Ordering::Release);
}

/// How many of the injected answers are still untaken (x86's legs count the asks with it).
#[cfg(all(feature = "witness", not(target_arch = "aarch64")))]
fn inject_left() -> u32 {
    INJ.lock().as_ref().map_or(0, |(_, _, n)| *n)
}

#[cfg(feature = "witness")]
fn inject_clear() {
    INJ_ON.store(false, core::sync::atomic::Ordering::Release);
    *INJ.lock() = None;
}

/// `tests busyread` (BUSYKERNEL, SR10235): an injected storage-busy answer on a fixture-owned file is an ERROR (never a
/// part, never absent): on x86 at the first ask, on aarch64 (PARK-ARM) after the pause permit's budget, retried to the whole file when it clears; it is
/// an error from `stat` too, is classified "error" by sysleaf's one stat classifier, and `put_file` still overwrites an
/// existing file (READSIDE SR10244: the base unlink-then-create; the safe replace is a later step).
/// `:: BUSYREAD: ... -> PASS|FAIL|SKIP ::`.
#[cfg(feature = "witness")]
pub fn busyread_selftest() {
    #[cfg(target_arch = "aarch64")]
    {
        pausable(busyword_body);
        pausable(busyread_body);
        serial_println!("[vfs] busyread permits_free={} (BUSYACCOUNTS: every permit given back after the span)", permits_free());
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        busyword_body();
        busyread_body();
    }
}

/// The word itself, needing no root volume: a `FatError::Busy` (and UnaFS's) through its real mapping is recognised by `is_busy`,
/// asked once by x86's `vfs_busy` (aarch64: again until it clears), and is -EAGAIN to ring 3. `:: BUSYWORD: ... -> PASS|FAIL ::`.
#[cfg(feature = "witness")]
fn busyword_body() {
    let e = fat_err(crate::fs::fat::FatError::Busy);
    let fat = is_busy(&e);
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    let native = is_busy(&unafs_err(crate::fs::unafs::MountError::Busy));
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    let native = true;
    let again = crate::fs::attrsys::errno_of(&e) == una_abi::EAGAIN;
    #[cfg(target_arch = "aarch64")]
    busyword_arm(e, fat, native, again);
    // x86, THE ONE-WAIT RULE: the VFS asks once. Of three injected busy answers one is taken, the answer is busy, no time passes
    // (the wait itself is `tests blkbusy`'s, at the block layer); the same under the FAT volume lock.
    #[cfg(not(target_arch = "aarch64"))]
    {
        const P: &str = "-busyword-";
        let ask = || {
            inject(P, 3);
            let t0 = crate::arch::ms();
            let r = vfs_busy("fixture", P, || Ok(7u8));
            let ms = crate::arch::ms().saturating_sub(t0);
            (matches!(&r, Err(e) if is_busy(e)), 3 - inject_left(), ms)
        };
        let (busy, asks, ms) = ask();
        let vol = match crate::fs::fat::replace::vol_lock("busyword", crate::fs::fat::BlockSource::Default) {
            Some(_vl) => {
                let (b, n, _) = ask();
                if b && n == 1 { "once" } else { "RETRIED" }
            }
            None => "nolock",
        };
        inject_clear();
        let clear = vfs_busy("fixture", P, || Ok(7u8)) == Ok(7);
        let pass = fat && native && again && busy && asks == 1 && ms < 20 && vol == "once" && clear;
        serial_println!(
            ":: BUSYWORD: word={:?} fat={} native={} eagain={} wait=block asks={} ms={} vollock={} clear={} -> {} ::",
            e, fat as u8, native as u8, again as u8, asks, ms, vol, clear as u8, if pass { "PASS" } else { "FAIL" }
        );
    }
}

/// aarch64 (PARK-ARM): the VFS wait's legs of the word fixture: asked again until it clears, under the FAT volume lock too.
#[cfg(all(feature = "witness", target_arch = "aarch64"))]
fn busyword_arm(e: VfsError, fat: bool, native: bool, again: bool) {
    const P: &str = "-busyword-";
    let r0 = busy_retries();
    inject(P, 3);
    let r = vfs_busy("fixture", P, || Ok(7u8));
    inject_clear();
    let n = busy_retries().wrapping_sub(r0);
    let retried = r == Ok(7) && n >= 3;
    // Under the FAT volume lock (a composite's own span) the same wait (READSIDE10: a `stat` in put_file_said / write_all_at).
    let r1 = busy_retries();
    let vol = match crate::fs::fat::replace::vol_lock("busyword", crate::fs::fat::BlockSource::Default) {
        Some(_vl) => {
            inject(P, 3);
            let r = vfs_busy("fixture", P, || Ok(7u8));
            inject_clear();
            if r == Ok(7) && busy_retries().wrapping_sub(r1) >= 3 { "waited" } else { "REFUSED" }
        }
        None => "nolock",
    };
    let after = pause_terms().may_pause();
    let pass = fat && native && again && retried && vol == "waited" && after;
    serial_println!(
        ":: BUSYWORD: word={:?} fat={} native={} eagain={} retried={}:n={} vollock={} after={} -> {} ::",
        e, fat as u8, native as u8, again as u8, retried as u8, n, vol, after as u8, if pass { "PASS" } else { "FAIL" }
    );
}

#[cfg(feature = "witness")]
fn busyread_body() {
    let mt = table_now();
    if mt.stat("/").is_err() {
        serial_println!(":: BUSYREAD: -> SKIP reason=no-root ::");
        return;
    }
    let p = if crate::fs::sysleaf::active() { "/system/busyrd.tmp" } else { "/busyrd.tmp" };
    if crate::fs::fixture::taken(&mt, p) {
        serial_println!(":: BUSYREAD: target={} -> SKIP reason={} ::", p, crate::fs::fixture::taken_why(&mt, p)); // FIXTURESAFE (SR10275)
        return;
    }
    let data: Vec<u8> = (0..3000u32).map(|i| (i.wrapping_mul(7) ^ 0x5A) as u8).collect();
    if let Err(e) = mt.put_file(p, &data, KERNEL_PRINCIPAL) {
        if matches!(e, VfsError::Unsupported) {
            serial_println!(":: BUSYREAD: target={} -> SKIP reason=root-takes-no-files ::", p);
            return;
        }
        serial_println!(":: BUSYREAD: target={} put={:?} -> FAIL ::", p, e);
        return;
    }
    let whole = mt.read_whole(p, 1 << 20);
    let whole_ok = whole.as_deref() == Ok(&data[..]);
    // x86, THE ONE-WAIT RULE: a persistent busy is the answer of the FIRST ask, at once; cleared, the same read is whole.
    #[cfg(not(target_arch = "aarch64"))]
    let (once, asks, once_ms, once_ok, again_ok) = {
        inject(p, 1_000_000);
        let t0 = crate::arch::ms();
        let once = mt.read_whole(p, 1 << 20);
        let ms = crate::arch::ms().saturating_sub(t0);
        let asks = 1_000_000 - inject_left();
        inject_clear();
        let ok = matches!(&once, Err(e) if is_busy(e)) && asks == 1 && ms < 100;
        let again = mt.read_whole(p, 1 << 20).as_deref() == Ok(&data[..]);
        (once, asks, ms, ok, again)
    };
    inject(p, 1_000_000);
    let stat = mt.stat(p);
    inject_clear();
    let stat_ok = matches!(&stat, Err(e) if is_busy(e));
    let leaf_ok = !crate::fs::sysleaf::stat_absent(&STORAGE_BUSY) && crate::fs::sysleaf::stat_absent(&VfsError::NoSuchPath);
    let over = mt.put_file(p, b"new", KERNEL_PRINCIPAL); // READSIDE (SR10244): the base overwrite (unlink, create, write) still lands; the safe replace is a later step
    let back = mt.read_whole(p, 64);
    let over_ok = over.is_ok() && back.as_deref() == Ok(&b"new"[..]);
    let _ = mt.unlink(p, KERNEL_PRINCIPAL);
    #[cfg(target_arch = "aarch64")]
    busyread_arm(&mt, p, whole_ok, stat_ok, leaf_ok, over_ok, &data);
    #[cfg(not(target_arch = "aarch64"))]
    {
        let pass = whole_ok && once_ok && again_ok && stat_ok && leaf_ok && over_ok;
        serial_println!(
            ":: BUSYREAD: target={} whole={} once={}:asks={}:ms={} again={} stat={} leaf={} overwrite={} -> {} ::",
            p,
            if whole_ok { "ok" } else { "bad" },
            match &once { Err(e) if is_busy(e) => "busy", Err(_) => "err", Ok(_) => "PART" },
            asks,
            once_ms,
            if again_ok { "ok" } else { "bad" },
            match &stat { Err(e) if is_busy(e) => "busy", Err(VfsError::NoSuchPath) => "ABSENT", Err(_) => "err", Ok(_) => "ok" },
            if leaf_ok { "error" } else { "absent" },
            if over_ok { "ok" } else { "bad" },
            if pass { "PASS" } else { "FAIL" }
        );
    }
}

/// aarch64 (PARK-ARM): `tests busyread`'s legs over the VFS wait, on the file laid again; prints the line.
#[cfg(all(feature = "witness", target_arch = "aarch64"))]
fn busyread_arm(mt: &MountTable, p: &str, whole_ok: bool, stat_ok: bool, leaf_ok: bool, over_ok: bool, data: &[u8]) {
    let whole_ok = whole_ok && mt.put_file(p, data, KERNEL_PRINCIPAL).is_ok();
    let t = pause_terms();
    let r0 = busy_retries();
    inject(p, 3);
    let retry = mt.read_whole(p, 1 << 20);
    inject_clear();
    let retried = busy_retries().wrapping_sub(r0);
    let retry_ok = retry.as_deref() == Ok(&data[..]) && retried >= 3;
    inject(p, 1_000_000);
    let t0 = crate::arch::ms();
    let spent = mt.read_whole(p, 1 << 20);
    let spent_ms = crate::arch::ms().saturating_sub(t0);
    inject_clear();
    let spent_ok = matches!(&spent, Err(e) if is_busy(e)) && spent_ms <= 2500;
    // BUSYACCOUNTS (SR10241, D10): a busy read asked while THIS task holds a kernel lock is never slept on.
    static HELD: crate::sync::Mutex<u32> = crate::sync::Mutex::new(0);
    let r_held = busy_retries();
    let g = HELD.lock();
    let terms_held = pause_terms();
    inject(p, 5);
    let held = mt.stat(p);
    inject_clear();
    drop(g);
    let held_ok = matches!(&held, Err(e) if is_busy(e)) && busy_retries() == r_held && !terms_held.may_pause();
    let _ = mt.unlink(p, KERNEL_PRINCIPAL);
    let pass = whole_ok && t.may_pause() && retry_ok && spent_ok && stat_ok && leaf_ok && over_ok && held_ok;
    serial_println!(
        ":: BUSYREAD: target={} in_task={} permit={} preemptoff={} holds={} whole={} retry={}:n={} spent={}:ms={} stat={} leaf={} overwrite={} heldlock={}:holds={} -> {} ::",
        p,
        t.in_task as u8,
        t.permit as u8,
        t.preemptoff as u8,
        t.holds,
        if whole_ok { "ok" } else { "bad" },
        match &retry { Ok(_) if retry_ok => "ok", Ok(_) => "few", Err(e) if is_busy(e) => "busy", Err(_) => "err" },
        retried,
        match &spent { Err(e) if is_busy(e) => "busy", Err(_) => "err", Ok(_) => "PART" },
        spent_ms,
        if stat_ok { "busy" } else { "bad" },
        if leaf_ok { "error" } else { "absent" },
        if over_ok { "ok" } else { "bad" },
        if held_ok { "refused" } else { "RETRIED" },
        terms_held.holds,
        if pass { "PASS" } else { "FAIL" }
    );
}

// ── FATREPLACE (LEDGER SR10253, BP-storage-29) — TAIL-APPENDED ────────────────────────────────────────────────────────
// THE one whole-file replace through the mount table. A caller gets EXACTLY ONE of three answers, each with what the
// device promised about ordering; the type has no conversion to `VfsError`, so `Unsure` can never be folded into a
// plain failure or into "kept" by a `?` (the syscall step gives it its own errno). On FAT the rule is
// `fatswap_core::replace` (the chain swap; `fs/fat/replace.rs` is its device); the native UnaFS backend will answer
// the same type from the crate's replace verbs (Landed -> Replaced, NotLanded -> Kept, Unknown that its own resolve
// cannot settle -> Unsure).

/// What the device promised about ordering for this answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// After a successful barrier every earlier write was on the medium: the answer holds across a power cut.
    Durable,
    /// The device has no flush: the writes were answered in issue order and the answer describes what the next
    /// reader gets while power stays on; a power cut on a volatile-cache device may lose any unsettled write.
    IssueOrderOnly,
}

/// The three answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceOutcome {
    /// The next reader gets the new bytes.
    Replaced,
    /// Nothing changed (the old file is untouched, or the name is still absent — `Backend("exists")` alone means
    /// someone else's file now holds the name, untouched); retrying the identical request is safe.
    Kept(VfsError),
    /// One of the two, each whole (the commit's sector write failed in a way that does not say whether it landed).
    Unsure(&'static str),
}

/// [`MountTable::replace`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceAnswer {
    pub outcome: ReplaceOutcome,
    pub order: Order,
    /// Clusters may have been left allocated and named by nothing (lost clusters, for a checker). May be true when
    /// nothing was lost (a refusal reported as an I/O error); never false when something was.
    pub leaked: bool,
}

impl ReplaceAnswer {
    pub fn kept(why: VfsError, order: Order) -> Self {
        ReplaceAnswer { outcome: ReplaceOutcome::Kept(why), order, leaked: false }
    }
}

/// Options for [`MountTable::replace`]. Empty today. An absent name: on FAT an 8.3 name is created by the core's
/// `create` (SR1307; Replaced = the name now names exactly the new bytes); a long name, or a backend without a
/// create rule, answers Kept(Unsupported) / Kept(NoSuchPath) — the name is still absent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplaceOpts {}

/// The FAT replace's size bounds: the new bytes, and the old chain's length in clusters. BLKBUSY (SR10274): 16384 (8 MiB at spc=1, 64 KiB of `u32`
/// heap), so a ring-3 TRUNC and `put_file` over a real file take the swap; its free costs today's `truncate(0)` of the same file under the same slot (FREECHAINBATCH).
pub const FAT_REPLACE_MAX_BYTES: usize = 32 * 1024;
pub const FAT_REPLACE_MAX_OLD_CLUSTERS: usize = 16384;

impl MountTable {
    /// `data` as the whole of the existing file `path`, by the backend's replace: exactly one of Replaced / Kept /
    /// Unsure (see [`ReplaceOutcome`]), with the device's [`Order`]. A refusal before any I/O (no volume, the
    /// machine store's wall, the backend's ACL, a backend without the verb) is Kept.
    pub fn replace(&self, path: &str, data: &[u8], principal: &str, opts: ReplaceOpts) -> ReplaceAnswer {
        let (b, rel) = match self.resolve(path) {
            Ok(x) => x,
            Err(e) => return ReplaceAnswer::kept(e, Order::IssueOrderOnly),
        };
        if let Err(e) = self.machine_store_wall(b, rel, principal) {
            return ReplaceAnswer::kept(e, Order::IssueOrderOnly);
        }
        let a = b.replace(rel, data, principal, opts);
        if !matches!(a.outcome, ReplaceOutcome::Kept(_)) {
            let _ = crate::fs::ns_bump(Ok::<(), ()>(())); // NSGEN: the size a listing prints may have changed
        }
        a
    }

    /// The composite hold: on a FAT-backed path, the FAT volume lock for the composite's whole span (re-entrant, so
    /// its own steps never meet it); `Err(busy)` before the first step; `None` off FAT. The write is authorized first: a
    /// principal the volume refuses never waits for it (READSIDE10).
    pub(crate) fn fat_hold(&self, path: &str, principal: &str) -> Result<Option<crate::fs::fat::replace::VolGuard>, VfsError> {
        match self.resolve(path) {
            Ok((b, rel)) => match b.fat_source() {
                Some(src) => {
                    b.authorize_write(rel, principal, pathauth_core::Want::Modify)?;
                    crate::fs::fat::replace::vol_lock("composite", src).map(Some).ok_or(VfsError::Backend("busy"))
                }
                None => Ok(None),
            },
            Err(_) => Ok(None),
        }
    }
}

impl FatBackend {
    /// FATREPLACE: the chain swap of `rel`'s existing file, under the FAT volume lock from the locate to the old
    /// chain's free; the owner row (aarch64 EL0 volume) zeroed before and re-keyed after, inside the lock.
    fn replace_whole(&self, rel: &str, data: &[u8], principal: &str, _opts: ReplaceOpts) -> ReplaceAnswer {
        use crate::fs::fat::replace as fr;
        use fatswap_core::{BarrierKind, Freed, KeptWhy, Outcome, UnsureWhy};
        let order = match fr::barrier_kind_of(self.source) {
            BarrierKind::Durable => Order::Durable,
            BarrierKind::IssueOrderOnly => Order::IssueOrderOnly,
        };
        let kept = |e: VfsError| ReplaceAnswer::kept(e, order);
        if let Err(e) = self.authorize_write(rel, principal, pathauth_core::Want::Modify) {
            return kept(e);
        }
        if data.len() > FAT_REPLACE_MAX_BYTES {
            return kept(VfsError::Unsupported);
        }
        let Some(_vl) = fr::vol_lock("replace", self.source) else { return kept(VfsError::Backend("busy")) };
        let fs = match crate::fs::fat::mount_source(self.source) {
            Ok(f) => f,
            Err(e) => return kept(fat_err(e)),
        };
        let (parent, leaf) = match self.parent(&fs, rel) {
            Ok(x) => x,
            Err(e) => return kept(e),
        };
        let (de, lba, off) = match fs.locate_in_dir(parent, &leaf) {
            Ok(x) => x,
            Err(crate::fs::fat::FatError::NotFound) => return self.create_whole(&fs, parent, &leaf, data, order),
            Err(e) => return kept(fat_err(e)),
        };
        if de.is_dir {
            return kept(VfsError::IsADirectory);
        }
        #[cfg(target_arch = "x86_64")]
        {
            if crate::flight_recorder::holds(self.source, de.first_cluster()) {
                return kept(VfsError::Backend("held")); // the flight recorder writes this chain by its remembered head
            }
        }
        match fs.chain_clusters(de.first_cluster()) {
            Ok(c) if c.len() <= FAT_REPLACE_MAX_OLD_CLUSTERS => {}
            Ok(_) => return kept(VfsError::Unsupported),
            Err(e) => return kept(fat_err(e)),
        }
        if fr::slot_attr(&fs, lba, off).is_some_and(|a| a & 0x05 != 0) {
            return kept(VfsError::Backend("read-only")); // the read-only or system bit: the file is not ours to replace
        }
        let name = match fr::slot_read(&fs, lba, off) {
            Ok(Some((n, _))) => n,
            Ok(None) => return kept(VfsError::NoSuchPath),
            Err(e) => return kept(fat_err(e)),
        };
        // SR10299: a marked file's row may be on the volume only: brought into RAM first, or nothing is replaced.
        let marked = match { let _ns = fr::ns_hold(self.source); fr::acl_load(&fs, self.source, lba, off, de.first_cluster()) } {
            Ok(m) => m == Some(true),
            Err(rc) => return kept(row_err(rc)),
        };
        if !fr::acl_zero(self.source, lba, off, marked) {
            return kept(VfsError::Backend("acl"));
        }
        let at = fr::SlotAt { lba, off, name };
        let (a, impl_leaked, lost) = {
            let mut vol = fr::FatSwapVol::new(&fs);
            let a = fatswap_core::replace(&mut vol, at, data);
            let (lost, _) = vol.lost(); // R15: the empty-file read-back runs inside, under the volume's NAMESPACE hold
            (a, vol.finish().0, lost)
        }; // the volume (and its NAMESPACE hold, aarch64) is dropped here, before the rekey
        let order = match a.order {
            BarrierKind::Durable => Order::Durable,
            BarrierKind::IssueOrderOnly => Order::IssueOrderOnly,
        };
        let leaked_of = |f: &Freed<crate::fs::fat::FatError>| matches!(f, Freed::Leaked(_));
        match a.outcome {
            Outcome::Replaced { first, old, .. } => {
                // R14: the read-back before the free found the slot naming the old chain again, or could not read it:
                // the old chain was NOT freed, and the answer is Unsure, never Replaced, never a rekey. A swap from an
                // EMPTY file has no free and so no read-back in the core: `FatSwapVol::lost` runs it (R17.2, R15).
                if let Some(w) = lost {
                    return ReplaceAnswer { outcome: ReplaceOutcome::Unsure(w), order, leaked: true };
                }
                // Re-keyed after a swap that is only issued in order too (every FAT replace today): a row left at 0 is
                // matched by name alone after the next boot. `lost` above read the slot back naming `first`. A device
                // that then keeps this row but loses the earlier publish at a power cut has a row that does not match:
                // the rebuild installs no owner for that file.
                if !fr::acl_rekey(self.source, lba, off, first, marked) {
                    serial_println!("[fatreplace] owner row left at 0 (rekey refused) lba={} off={}", lba, off);
                }
                ReplaceAnswer { outcome: ReplaceOutcome::Replaced, order, leaked: impl_leaked || leaked_of(&old) }
            }
            Outcome::Kept { why, new } => {
                if !fr::acl_rekey(self.source, lba, off, de.first_cluster(), marked) {
                    serial_println!("[fatreplace] owner row left at 0 (rekey refused) lba={} off={}", lba, off);
                }
                let e = match why {
                    KeptWhy::TooLarge => VfsError::Unsupported,
                    KeptWhy::NotAFile | KeptWhy::Changed(_) => VfsError::Backend("changed"),
                    KeptWhy::Claim(fatswap_core::Fault::NoSpace) => VfsError::Backend("nospace"),
                    KeptWhy::Claim(fatswap_core::Fault::Busy) | KeptWhy::Publish(fatswap_core::Fault::Busy) | KeptWhy::ReadEntry(fatswap_core::Fault::Busy) | KeptWhy::Barrier(fatswap_core::Fault::Busy) => VfsError::Backend("busy"),
                    KeptWhy::Claim(f) | KeptWhy::Write(f) | KeptWhy::ReadBack(f) | KeptWhy::ReadEntry(f) if matches!(f, fatswap_core::Fault::Busy | fatswap_core::Fault::Device(crate::fs::fat::FatError::Busy)) => VfsError::Backend(BUSY), // a busy disk, nothing published: asked again, never `io`
                    KeptWhy::Mismatch { .. } => VfsError::Backend("read-back"),
                    KeptWhy::Barrier(_) => VfsError::Backend("barrier"),
                    _ => VfsError::Backend("io"),
                };
                ReplaceAnswer { outcome: ReplaceOutcome::Kept(e), order, leaked: impl_leaked || leaked_of(&new) }
            }
            Outcome::Unsure { why } => {
                let w = match why {
                    UnsureWhy::Publish(_) => "publish-unknown",
                    UnsureWhy::Barrier(_) => "barrier-after-publish",
                };
                ReplaceAnswer { outcome: ReplaceOutcome::Unsure(w), order, leaked: true }
            }
        }
    }
}

impl FatBackend {
    /// FATREPLACE Revision 10: a first save of an ABSENT 8.3 name by `fatswap_core::create` (SR1307), under the
    /// caller's FAT volume lock. A long name (or the internal SD card with `sdw`, whose PEND exclusion the create
    /// path does not carry) answers Kept(Unsupported) with nothing written: the caller keeps `put_file`.
    fn create_whole(&self, fs: &crate::fs::fat::FatFs, parent: u32, leaf: &str, data: &[u8], order: Order) -> ReplaceAnswer {
        use crate::fs::fat::replace as fr;
        use fatswap_core::{BarrierKind, CreateKept, CreateOutcome, Freed, UnsureWhy};
        if crate::fs::fat::is_long_name(leaf) || fr::create_refused(self.source) {
            return ReplaceAnswer::kept(VfsError::Unsupported, order);
        }
        let (a, impl_leaked) = {
            let mut vol = fr::FatSwapVol::new(fs);
            let a = fatswap_core::create(&mut vol, parent, leaf, data);
            (a, vol.finish().0)
        };
        let order = match a.order {
            BarrierKind::Durable => Order::Durable,
            BarrierKind::IssueOrderOnly => Order::IssueOrderOnly,
        };
        let leaked_of = |f: &Freed<crate::fs::fat::FatError>| matches!(f, Freed::Leaked(_));
        match a.outcome {
            CreateOutcome::Created { .. } => ReplaceAnswer { outcome: ReplaceOutcome::Replaced, order, leaked: impl_leaked },
            CreateOutcome::Kept { why, new } => {
                let e = match why {
                    CreateKept::Present { .. } => VfsError::Backend("exists"),
                    CreateKept::TooLarge => VfsError::Unsupported,
                    CreateKept::DirFull | CreateKept::NoRoom => VfsError::Backend("dir-full"),
                    CreateKept::Claim(fatswap_core::Fault::NoSpace) => VfsError::Backend("nospace"),
                    CreateKept::Claim(fatswap_core::Fault::Busy) | CreateKept::Publish(fatswap_core::Fault::Busy) | CreateKept::Lookup(fatswap_core::Fault::Busy) | CreateKept::Stage(fatswap_core::Fault::Busy) | CreateKept::StageBarrier(fatswap_core::Fault::Busy) | CreateKept::Barrier(fatswap_core::Fault::Busy) => VfsError::Backend("busy"),
                    CreateKept::Lookup(f) | CreateKept::Claim(f) | CreateKept::Write(f) | CreateKept::ReadBack(f) | CreateKept::Link(f) if matches!(f, fatswap_core::Fault::Busy | fatswap_core::Fault::Device(crate::fs::fat::FatError::Busy)) => VfsError::Backend(BUSY), // a busy disk, nothing published: asked again, never `io`
                    CreateKept::Disturbed => VfsError::Backend("changed"),
                    CreateKept::Mismatch { .. } | CreateKept::ZeroMismatch { .. } => VfsError::Backend("read-back"),
                    _ => VfsError::Backend("io"),
                };
                ReplaceAnswer { outcome: ReplaceOutcome::Kept(e), order, leaked: impl_leaked || leaked_of(&new) }
            }
            CreateOutcome::Unsure { why } => {
                let w = match why {
                    UnsureWhy::Publish(_) => "create-publish-unknown",
                    UnsureWhy::Barrier(_) => "create-barrier-after-publish",
                };
                ReplaceAnswer { outcome: ReplaceOutcome::Unsure(w), order, leaked: true }
            }
        }
    }
}

// ══════════ BLKBUSY (LEDGER SR10274) — the answer table of a whole-file write that goes through the chain swap ══════════
//
// TAIL-APPENDED. A ring-3 `PATH_W_TRUNC` over an existing file (`fs::pathauth::write_in`) and x86 `put_file` call
// `MountTable::replace` first: `Replaced` = the bytes are in; `Kept(Unsupported)` / `Kept(NoSuchPath)` = no swap for this
// file or volume (a long name, UnaFS, a `RemFat` stick, an old chain over the bound): today's path; any other `Kept` = the
// old file is intact and the refusal is the answer (`Backend("busy")` -> -EAGAIN); `Unsure` = -EIO with one line.

/// LNXZEROPAGE (SR10336): did the DISK not answer (busy, or its own error)? Such an error says nothing about the file.
pub fn is_disk(e: &VfsError) -> bool {
    matches!(e, VfsError::Backend("busy" | "io" | "gone" | "unafs-read" | "unafs-mount" | "unafs-damaged"))
}

/// BLKBUSY: apply the swap answer table to `a` for `path` (`tag` names the caller on the Unsure line). `None` = fall back to
/// today's path. A `leaked` Replaced / Kept is said (`[blkbusy] swap leaked`, rate-capped) and counted; not a failure.
pub fn swap_answer(a: &ReplaceAnswer, path: &str, tag: &str) -> Option<Result<(), VfsError>> {
    if a.leaked && !matches!(a.outcome, ReplaceOutcome::Unsure(_)) {
        crate::drivers::block::note_swap_leaked(path);
    }
    match &a.outcome {
        ReplaceOutcome::Replaced => {
            crate::drivers::block::note_trunc_swap();
            Some(Ok(()))
        }
        ReplaceOutcome::Kept(VfsError::Unsupported) | ReplaceOutcome::Kept(VfsError::NoSuchPath) => None,
        ReplaceOutcome::Kept(e) => Some(Err(e.clone())),
        ReplaceOutcome::Unsure(w) => {
            serial_println!("[{}] replace unsure path={} why={}", tag, path, w);
            Some(Err(VfsError::Backend("replace-unsure")))
        }
    }
}

// ── PATHAUTH2 (LEDGER SR10257) — TAIL-APPENDED ─────────────────────────────────────────────────────────────────────────
// The path door AUTHORIZES FIRST (`fs::pathauth::may_write_at`): it asks the volume's write posture at the path (or its
// nearest existing ancestor) before any answer can depend on what the path holds. This is that question through the
// mount table: the resolve, the path wall the mutating verbs ask, then the backend's own `authorize_write`.
impl MountTable {
    /// `Ok` = `principal` may write `path` (an existing object: write it; a directory: create in it).
    pub fn authorize_write(&self, path: &str, principal: &str, want: pathauth_core::Want) -> Result<(), VfsError> {
        let (b, rel) = self.resolve(path)?;
        self.machine_store_wall(b, rel, principal)?;
        b.authorize_write(rel, principal, want)
    }
}

/// PATHAUTH2 (SR10257): the object's OWN `owner` row (no parent walk), for `create_row`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_own_row(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64) -> Option<String> {
    match fs.read_inode(id).ok()?.attributes.get("owner") {
        Some(::unafs::inode::AttributeValue::String(s)) => Some(s.clone()),
        _ => None,
    }
}

/// PATHAUTH2 (SR10257): one wire line per boot per operation when a program is refused the kernel-only set on a FAT
/// mount that is not the boot FAT — `[pathauth] foreign-fat <op> refused volume=<v> path=<p> principal=<who>`.
fn foreign_store_refused(volume: &str, vol_path: &str, principal: &str, op: &'static str) {
    use core::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let bit = if op == "read" { 1 } else { 2 };
    if SAID.fetch_or(bit, Ordering::AcqRel) & bit == 0 {
        serial_println!("[pathauth] foreign-fat {} refused volume={} path={} principal={}", op, volume, vol_path, principal);
    }
}

// PATHAUTH3 R1c (LEDGER SR10269): the HOME tree of a FAT volume that is not the boot FAT.
impl FatBackend {
    /// `None` = the mount's own posture answers. Under `HOME`: on the users store's own volume (the pinned source and
    /// fingerprint) the boot posture (own home by name, bound to the uid by its record); on any other FAT volume
    /// `pathauth_core::foreign_fat_read` (the active session's user only).
    fn foreign_home_read(&self, rel: &str, principal: &str) -> Option<Result<(), VfsError>> {
        if principal == KERNEL_PRINCIPAL {
            return None;
        }
        let vol = self.on_volume(rel);
        let under_home = pathauth_core::foreign_fat_read(&vol, "-", None, None).is_some_and(|v| matches!(v.reason(), "foreign-home" | "set-aside" | "doubt")); // HELDHOME (SR10305): a set-aside home too, or the mount's own posture (everyone reads) answered for it
        if !under_home {
            return None;
        }
        #[cfg(feature = "login")]
        if crate::fs::fat::mount_source(self.source).is_ok_and(|fs| crate::fs::users::is_store_volume(&fs)) {
            return Some(self.boot_read(rel, principal));
        }
        let session = crate::fs::pathauth::session_principal();
        let v = pathauth_core::foreign_fat_read(&vol, principal, session.as_deref(), self.disk_admin(principal))?;
        if v.permitted() {
            Some(Ok(()))
        } else {
            serial_println!("[pathauth] foreign-fat read refused volume={} path={} principal={} reason={}", self.volume, vol, principal, v.reason());
            Some(Err(VfsError::Denied))
        }
    }
}

// PATHAUTH3 R2.2 (LEDGER SR10269): the volume-bind gate of a FAT backend over a `/volumes` medium.
impl FatBackend {
    /// `Some(administrator?)` when this volume is on a fixed disk, or one whose kind is not known to be removable (review
    /// R2; SR10298); `None` for a removable medium.
    fn disk_admin(&self, principal: &str) -> Option<bool> {
        if crate::fs::volbind::kind_of(crate::fs::volbind::Key::Src(self.source), principal).is_some_and(|(k, _)| k == crate::fs::volbind::Kind::Removable) {
            return None;
        }
        #[cfg(feature = "login")]
        return Some(crate::fs::users::admin_session());
        #[cfg(not(feature = "login"))]
        Some(false)
    }

    /// SR10502: may a program running as `principal` change `rel` because the disk is that person's own plugged one? Exactly
    /// what their desktop may change there ([`desk_admits`](Self::desk_admits)). Never a fixed disk, the boot FAT, or the
    /// disk the accounts are on.
    fn own_stick(&self, rel: &str, principal: &str) -> bool {
        if self.boot || self.disk_admin(principal).is_some() {
            return false;
        }
        self.accounts_disk() == Some(false) && self.desk_admits(rel, principal)
    }

    /// Are the accounts on this volume? `None`: it could not be read now, which is not a no (F58, SR10509).
    fn accounts_disk(&self) -> Option<bool> {
        #[cfg(feature = "login")]
        return crate::fs::fat::mount_source(self.source).ok().map(|fs| crate::fs::users::is_store_volume(&fs));
        #[cfg(not(feature = "login"))]
        Some(false)
    }

    /// `None` = this medium has no instance (the boot FAT, an unbound path) or the store volume (R2.0 answer 2).
    fn bind_check(&self, principal: &str) -> Option<Result<(), VfsError>> {
        if self.boot {
            return None;
        }
        let r = crate::fs::volbind::check(crate::fs::volbind::Key::Src(self.source), &self.volume, principal)?;
        #[cfg(feature = "login")]
        if r.is_err() && crate::fs::fat::mount_source(self.source).is_ok_and(|fs| crate::fs::users::is_store_volume(&fs)) {
            return None; // the users store's own volume follows the boot posture, never a session bind
        }
        Some(r)
    }
}

// =====================================================================================================================
// PATHAUTH3 R2.5 / R2.6 (LEDGER SR10269) — the native half of an open object: bound by inode id inside one MOUNT hold
// (the OPEN entry is inserted there: MOUNT -> OPEN), then read, stated, written and truncated by that id, so a rename
// or a new occupant of the name never changes what a descriptor reaches.
// =====================================================================================================================

#[path = "folderat.rs"]
pub mod folderat; // NATIVEFILE: names that start at a folder somebody holds
use folderat::HeldFolders;
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
use folderat::End;

/// The native volume's id (the `MountKey.vol` of every native pin).
pub const NATIVE_VOL: u64 = volid_mix(VOLID_SEED, b"vfs:unafs:");

/// Bind the native object at volume path `abs` for `principal`: read authorized (and write when `write`) in the hold,
/// and `on_bind(id)` called in the same hold (the open-object entry). `(id, size, is_dir)`. A staged change open in
/// the mount answers `Backend("staged")` (the caller retries): a bound id always names a committed inode.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_open(from: Option<folderat::From>, abs: &str, principal: &str, read: bool, write: bool, on_bind: &mut dyn FnMut(u64)) -> Result<(u64, u64, bool), VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| {
        if fs.has_staged() {
            return Err(VfsError::Backend("staged"));
        }
        let id = match &from {
            Some(f) => f.find(fs, abs, principal, write)?,
            None => fs.resolve_path(abs).map_err(native_miss)?,
        };
        let hint = from.is_none().then_some(abs);
        if read && !matches!(crate::fs::unafs::read_authz_at(fs, id, principal, hint), crate::fs::unafs::ReadAuthz::Permit) {
            native_say_doubt(fs, id, principal, hint); return Err(VfsError::Denied);
        }
        if write {
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, hint)?;
        }
        let ino = fs.read_inode(id).map_err(native_miss)?;
        on_bind(id);
        Ok((id, ino.size, matches!(native_kind(ino.kind), NodeKind::Dir)))
    })
    .map_err(unafs_err)?
}

/// SR10299: an object whose record is absent is gone; one that could not be read is not.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn obj_gone(e: ::unafs::fs::FileSystemError) -> VfsError {
    if crate::fs::unafs::is_absent(&e) { VfsError::NoSuchPath } else { VfsError::Backend("unafs-read") }
}

/// Bytes of the bound native object `id` (authorized at open).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_read(id: u64, off: u64, len: usize) -> Result<Vec<u8>, VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| {
        let ino = fs.read_inode(id).map_err(obj_gone)?;
        if off >= ino.size || len == 0 {
            return Ok(Vec::new());
        }
        fs.read_data(id, off, ((ino.size - off) as usize).min(len) as u64).map_err(|_| VfsError::Backend("unafs-read"))
    })
    .map_err(unafs_err)?
}

/// `(is_dir, size, mtime)` of the bound native object `id`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_times(id: u64) -> Result<(bool, u64, Option<u64>, u64), VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| {
        let ino = fs.read_inode(id).map_err(obj_gone)?;
        Ok((matches!(native_kind(ino.kind), NodeKind::Dir), ino.size, if ino.mtime == 0 { None } else { Some(ino.mtime) }, ino.atime))
    })
    .map_err(unafs_err)?
}

/// NATIVEFILE: who owns the bound native object (a row that names nobody: ""). `None`: it has no owner row, nor has a folder above it.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_owner(id: u64) -> Result<Option<String>, VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| {
        let ino = fs.read_inode(id).map_err(obj_gone)?;
        Ok(crate::fs::unafs::effective_row(fs, &ino, None).owner())
    })
    .map_err(unafs_err)?
}

/// NATIVEFILE: set the times that are given of the bound native object, as [`native_obj_write`] writes to it.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_set_times(id: u64, modified: Option<u64>, accessed: Option<u64>, principal: &str, named: bool, abs: Option<&str>) -> Result<(), VfsError> {
    crate::fs::unafs::with_unafs_write(|fs| {
        if named {
            let p = abs.filter(|a| fs.resolve_path(a).ok() == Some(id));
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, p)?;
        }
        let ino = fs.read_inode(id).map_err(obj_gone)?;
        fs.set_times(id, ino.ctime, modified.unwrap_or(ino.mtime), accessed.unwrap_or(ino.atime)).map_err(truncate_err)
    })
    .map_err(unafs_err)?
}

/// Write the bound native object `id` as `principal`; the ACL is asked again while the object has a name (`named`). `off` `None`
/// (NATIVEFILE): at the end the file has inside this hold. Where the bytes went, and how many.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_write(id: u64, off: Option<u64>, data: &[u8], principal: &str, named: bool, abs: Option<&str>, spent: &AtomicBool) -> Result<(u64, usize), VfsError> {
    let mut kept = false; // the history rule of a program's open (UNLINKRING-SAVE SR10262, [`kept_by`])
    let r = crate::fs::unafs::with_unafs_write(|fs| {
        kept = false;
        if named {
            let p = abs.filter(|a| fs.resolve_path(a).ok() == Some(id)); // review C2: the opening path, only while it still names this object
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, p)?;
        }
        let size = fs.read_inode(id).map_err(obj_gone)?.size;
        let off = off.unwrap_or(size);
        kept_by(fs, id, off < size, Some(spent), &mut kept, |fs| crate::fs::unafs::diskfull::write_root(fs, "native", id, off, data))?;
        Ok((off, data.len()))
    })
    .map_err(unafs_err)
    .and_then(|r| {
        crate::fs::unafs::diskfull::after_hold();
        r
    });
    landed(r, Some(spent), kept)
}

/// Truncate (or zero-extend) the bound native object `id` to `size` as `principal`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_truncate(id: u64, size: u64, principal: &str, named: bool, abs: Option<&str>, spent: &AtomicBool) -> Result<(), VfsError> {
    let mut kept = false; // as `native_obj_write`
    let r = crate::fs::unafs::with_unafs_write(|fs| {
        kept = false;
        if named {
            let p = abs.filter(|a| fs.resolve_path(a).ok() == Some(id)); // review C2: the opening path, only while it still names this object
            native_write_or_say(fs, id, principal, pathauth_core::Want::Modify, p)?;
        }
        let ino = fs.read_inode(id).map_err(obj_gone)?;
        if matches!(native_kind(ino.kind), NodeKind::Dir) {
            return Err(VfsError::IsADirectory);
        }
        if size == ino.size {
            return Ok(());
        }
        if size > ino.size {
            return crate::fs::unafs::diskfull::write_root(fs, "native", id, size - 1, &[0]); // NATIVEFILE: the blocks between are holes and read as zeros
        }
        kept_by(fs, id, true, Some(spent), &mut kept, |fs| fs.truncate_data(id, size)).map_err(truncate_err)
    })
    .map_err(unafs_err)
    .and_then(|r| {
        crate::fs::unafs::diskfull::after_hold();
        r
    });
    landed(r, Some(spent), kept)
}

/// The UnaFS path (`/`-rooted on the volume) of the mount-table path `path`.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_volume_abs(mt: &MountTable, path: &str) -> Result<String, VfsError> {
    let (_, rel) = mt.resolve(path)?;
    Ok(native_abs(rel))
}

/// `/var/orphans`, the kernel's: found, or made now (SR10927: an open file may lose its name before the boot sweep of the folder, or in a boot
/// whose sweep failed). Its owner row is in place before anything is moved in.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_orphans_dir(fs: &mut crate::fs::unafs::KernelUnaFS) -> Result<u64, ::unafs::fs::FileSystemError> {
    use ::unafs::{fs::FileSystemError::NotFound, inode::{AttributeValue, FileKind}};
    let mut at = ::unafs::superblock::ROOT_INODE_ID;
    for leaf in crate::fs::openobj::ORPHANS.split('/').filter(|l| !l.is_empty()) {
        at = match fs.ls(at)?.into_iter().find(|e| e.name == leaf) {
            Some(e) if e.kind == FileKind::Directory => e.inode_id,
            Some(_) => return Err(NotFound),
            None => fs.mkdir(at, String::from(leaf))?,
        };
    }
    if native_own_row(fs, at).as_deref() != Some(KERNEL_PRINCIPAL) {
        fs.set_attribute(at, String::from("owner"), AttributeValue::String(String::from(KERNEL_PRINCIPAL)))?;
    }
    Ok(at)
}

/// PATHAUTH3 R2.5 (SR10269) step 3 of a native unlink of a PINNED file, in the caller's one `with_unafs_write` hold (no
/// new pin can bind meanwhile: binding takes the same hold): move it to `/var/orphans/<id 16 hex>`, make it the
/// kernel's (owner row `kernel`, every grant gone), then mark it `Orphan` — or free it now if its last pin went.
/// Failure → `Live` again: `Backend("busy")` when the disk was busy (the call runs again), else what failed, said once per call.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_unlink_pinned(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64, parent_id: u64, leaf: &str) -> Result<(), VfsError> {
    use crate::fs::openobj;
    let failed = |fs: &crate::fs::unafs::KernelUnaFS, why: &str, e: ::unafs::fs::FileSystemError| {
        openobj::native_set_state(id, openobj::State::Live);
        if crate::fs::unafs::runs_again(fs) {
            return VfsError::Backend("busy");
        }
        serial_println!("[openobj] unlink failed id={} step={} reason={:?}", id, why, e);
        VfsError::Backend(if matches!(e, ::unafs::fs::FileSystemError::NoSpace) { "nospace" } else { "unafs-unlink" })
    };
    let od = native_orphans_dir(fs).map_err(|e| failed(fs, "orphans-folder", e))?;
    let ol = openobj::orphan_leaf(id);
    fs.rename(parent_id, leaf, od, &ol).map_err(|e| failed(fs, "rename", e))?;
    let _ = fs.set_attribute(id, String::from("owner"), ::unafs::inode::AttributeValue::String(String::from(KERNEL_PRINCIPAL)));
    let grants: Vec<String> = fs.read_inode(id).map(|i| i.attributes.keys().filter(|k| k.starts_with("grants:")).cloned().collect()).unwrap_or_default();
    for g in grants.iter() {
        let _ = fs.remove_attribute(id, g);
    }
    if !openobj::native_mark_orphan(id) {
        let _ = fs.unlink(od, &ol); // the last pin went while it moved: nothing holds it
    }
    serial_println!("[openobj] orphan id={} grants-dropped={}", id, grants.len());
    Ok(())
}

/// RENAMEOPEN (LEDGER SR10883): `from` lands on the name `to`, whose file `old` somebody has open: `old` goes to `/var/orphans` as at an
/// unlink ([`native_unlink_pinned`]) and `id` takes the name with the access `rows`, in one commit. A crash leaves the one or the other
/// under the name, never none. `keeps`: the name has versions, so they and `old`'s contents go with it (SR10927). A failure stages nothing: the
/// mount is read again from the disk.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_replace_open(fs: &mut crate::fs::unafs::KernelUnaFS, old: u64, id: u64, from: (u64, &str), to: (u64, &str), rows: &[(String, Option<::unafs::inode::AttributeValue>)], keeps: bool) -> Result<(), VfsError> {
    use crate::fs::openobj;
    use ::unafs::{fs::FileSystemError, inode::AttributeValue};
    fs.set_autocommit(false);
    let mut step = || -> Result<(), FileSystemError> {
        let (od, ol) = (native_orphans_dir(fs)?, openobj::orphan_leaf(old));
        fs.rename(to.0, to.1, od, &ol)?;
        fs.rename(from.0, from.1, to.0, to.1)?;
        if keeps {
            fs.versions_hand_over(old, id)?;
        }
        for (k, v) in rows {
            match v {
                Some(v) => fs.set_attribute(id, k.clone(), v.clone())?,
                None => { fs.remove_attribute(id, k)?; }
            }
        }
        fs.set_attribute(old, String::from("owner"), AttributeValue::String(String::from(KERNEL_PRINCIPAL)))?;
        let grants: Vec<String> = fs.read_inode(old)?.attributes.keys().filter(|k| k.starts_with("grants:")).cloned().collect();
        for g in &grants {
            fs.remove_attribute(old, g)?;
        }
        if !openobj::native_mark_orphan(old) {
            fs.unlink(od, &ol)?; // the last holder closed it meanwhile
        }
        #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
        fs.commit()?; // under `wc` the commit is `with_unafs_write`'s, as in `set_attrs`
        Ok(())
    };
    let r = step();
    if r.is_err() {
        crate::fs::unafs::request_mount_discard();
    }
    fs.set_autocommit(true);
    r.map_err(|e| {
        serial_println!("[openobj] rename-over of an open file failed id={} reason={:?}", old, e);
        VfsError::Backend(if matches!(e, FileSystemError::NoSpace) { "nospace" } else { "unafs-rename" })
    })
}

/// PATHAUTH3 R2.5 (SR10269): free the queued orphans `ids` (their last pins went). The count freed. A busy disk freed none.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_orphans_free(ids: &[u64]) -> Result<usize, VfsError> {
    crate::fs::unafs::with_unafs_write(|fs| {
        let Ok(od) = fs.resolve_path(crate::fs::openobj::ORPHANS) else { return 0 };
        ids.iter().filter(|&&id| crate::fs::openobj::native_pins(id).0 == 0 && fs.unlink(od, &crate::fs::openobj::orphan_leaf(id)).is_ok()).count()
    })
    .map_err(unafs_err)
}

// =====================================================================================================================
// PATHAUTH3 R2.5 / R2.6 (LEDGER SR10269) — the FAT half of an open object (fs/openobj.rs holds the table).
// =====================================================================================================================

/// A FAT directory entry's slot: `(source, dir_lba, dir_off, raw 32 bytes)`.
pub type FatSlot = (crate::fs::fat::BlockSource, u64, usize, [u8; 32]);

/// One write through a FAT pin: the slot, the chain and size the table holds now, the offset and bytes, the opener,
/// and whether the object still has a name (an orphan is written in place only, with no ACL re-ask).
#[derive(Clone, Copy)]
pub struct FatPinWrite<'a> {
    /// `(named, first cluster, size, slot)` of the pinned object, asked AFTER the volume lock is taken: facts read before it may
    /// describe a chain a replace or unlink has since freed to another file.
    pub now: &'a dyn Fn() -> Result<(bool, u32, u32, (u64, usize)), VfsError>,
    pub op: FatPinOp<'a>,
    pub who: &'a str,
    pub named: bool,
}

/// NATIVEFILE: what a [`FatPinWrite`] does. "The size" is the one found under the volume lock.
#[derive(Clone, Copy)]
pub enum FatPinOp<'a> {
    /// The bytes at this offset.
    At(u32, &'a [u8]),
    /// The bytes at the end the file has now.
    End(&'a [u8]),
    /// Zeros from the size up to this length (a longer file is left alone).
    Grow(u32),
    /// The file ends at this length (a shorter file is left alone).
    Cut(u32),
    /// The last change and the last access, in Unix seconds that [`fat_when`] has a form for.
    Times(Option<u64>, Option<u64>),
}

/// Where a [`FatPinWrite`] wrote and how much, and the file's first cluster now.
#[derive(Clone, Copy)]
pub struct FatPut {
    pub at: u32,
    pub n: usize,
    pub first: u32,
}

impl MountTable {
    /// The FAT slot of `path` (`None`: not a FAT entry — another backend, or a volume root).
    pub fn fat_slot(&self, path: &str) -> Option<Result<FatSlot, VfsError>> {
        let (b, rel) = self.resolve(path).ok()?;
        if components(rel).next().is_none() {
            return None;
        }
        b.fat_slot(rel)
    }

    /// A write through a FAT pin opened at `path` (the mount it was opened on).
    #[allow(clippy::too_many_arguments)]
    pub fn fat_pin_write(&self, path: &str, w: FatPinWrite<'_>) -> Result<FatPut, VfsError> {
        let (b, rel) = self.resolve(path)?;
        b.fat_pin_write(rel, w)
    }
}

impl FatBackend {
    fn fat_slot_of(&self, rel: &str) -> Result<FatSlot, VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (parent, leaf) = self.parent(&fs, rel)?;
        let (_, lba, off) = fs.locate_in_dir(parent, &leaf).map_err(fat_err)?;
        let raw = fs.entry_raw_at(lba, off).map_err(fat_err)?;
        Ok((self.source, lba, off, raw))
    }

    fn fat_pin_write_of(&self, rel: &str, w: FatPinWrite<'_>) -> Result<FatPut, VfsError> {
        if w.named {
            self.authorize_write(rel, w.who, pathauth_core::Want::Modify)?;
        }
        crate::fs::fat::replace::wrhook::race(); // witness: the pin-race legs' other writer runs here
        let _vl = crate::fs::fat::replace::vol_lock("pin-write", self.source).ok_or(VfsError::Backend("busy"))?; // FATREPLACE (SR10253): as every FAT write verb
        let mut fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        fs.ns_pub = true; // R16: as `write` (NAMESPACE only around write_grow's publish, which compares the slot)
        let (named, cluster, size, slot) = (w.now)()?;
        let zeros;
        let still = FatPut { at: size, n: 0, first: cluster };
        let (off, data) = match w.op {
            FatPinOp::Cut(len) if len >= size || !named => return Ok(still), // an orphan's length is the table's alone
            FatPinOp::Cut(len) => return self.fat_pin_cut(&fs, slot, cluster, len).map(|first| FatPut { at: len, n: 0, first }),
            FatPinOp::Grow(len) if len <= size => return Ok(still),
            FatPinOp::Grow(len) => { zeros = crate::usermem::try_zeroed((len - size) as usize).ok_or(VfsError::Backend("nomem"))?; (size, &zeros[..]) }
            FatPinOp::Times(m, a) => {
                let form = |t: Option<u64>| t.and_then(fat_when);
                return if named { fs.times_located(slot.0, slot.1, cluster, form(m), form(a).map(|w| w.1)).map(|()| still).map_err(fat_err) } else { Err(VfsError::Unsupported) };
            }
            FatPinOp::At(off, data) => (off, data),
            FatPinOp::End(data) => (size, data),
        };
        if !named {
            if off as u64 + data.len() as u64 > size as u64 {
                serial_println!("[openobj] fat orphan grow refused");
                return Err(VfsError::Backend("io"));
            }
            return fs.write_at(cluster, size, off, data).map(|n| FatPut { at: off, n, first: cluster }).map_err(fat_err);
        }
        match fs.write_grow(cluster, size, slot.0, slot.1, off, data) {
            Ok((n, _, first)) => {
                crate::fs::openobj::fat_first_is(self.source, slot, first); // while the volume lock is held: a cut after it is not undone in the table
                Ok(FatPut { at: off, n, first })
            }
            Err(crate::fs::fat::FatError::BadChain) if off > size => Err(VfsError::Unsupported),
            Err(e) => Err(fat_err(e)),
        }
    }
}

impl FatBackend {
    /// NATIVEFILE: cut the pinned, named file at `slot` to `len` bytes, less than it has. The volume lock is held. The entry is
    /// written before any cluster is freed, so a power cut leaves clusters nobody names, never a file over free ones. The
    /// new first cluster.
    fn fat_pin_cut(&self, fs: &crate::fs::fat::FatFs, slot: (u64, usize), first: u32, len: u32) -> Result<u32, VfsError> {
        use crate::fs::fat::replace;
        if len > 0 {
            fs.cut_located(slot.0, slot.1, first, len).map_err(fat_err)?;
            return Ok(first);
        }
        // To nothing: the steps of `truncate(0)` (R16, R17), and the open files of this slot stay open.
        fs.chain_clusters(first).map_err(|e| { serial_println!("[openobj] fat to nothing: the chain {} cannot be walked err={:?}", first, e); fat_err(e) })?;
        let ns = replace::ns_hold(self.source);
        let mut adm = replace::admit_old(&ns, slot.0, slot.1).map_err(|_| VfsError::Backend(BUSY))?;
        replace::acl_emptied(fs, self.source, slot.0, slot.1).map_err(row_err)?;
        crate::fs::openobj::fat_first_is(self.source, slot, 0); // before the entry says so: no reader takes it for another file
        if let Err(e) = fs.empty_located(slot.0, slot.1, first) {
            crate::fs::openobj::fat_first_is(self.source, slot, first);
            serial_println!("[openobj] fat to nothing: the entry was not written err={:?}", e);
            return Err(fat_err(e));
        }
        replace::seq_moved();
        let held = replace::defer_old(&ns, &mut adm, self.source, slot.0, slot.1, first, false);
        drop(ns);
        if first != 0 && !held {
            fs.free_chain(first).map_err(|e| {
                serial_println!("[openobj] fat emptied, but the chain {} was not freed err={:?} (lost clusters)", first, e);
                fat_err(e)
            })?;
        }
        Ok(0)
    }
}

/// PATHAUTH3 R2.14 (SR10269): the native id `abs` names now (`None`: nothing).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_id(abs: &str) -> Result<Option<u64>, VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| fs.resolve_path(abs).ok()).map_err(unafs_err)
}

/// PATHAUTH3 R2.14 (SR10269): the volume path of native object `id`, walked up by each inode's `parent` and `name`
/// (at most 64 steps; a link without a name, a cycle or an unreadable inode answers `None`).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn native_obj_path(id: u64) -> Result<Option<String>, VfsError> {
    crate::fs::unafs::with_unafs_read(|fs| {
        let root = fs.resolve_path("/").ok()?;
        let mut names: Vec<String> = Vec::new();
        let mut cur = id;
        for _ in 0..64 {
            if cur == root {
                names.reverse();
                return Some(if names.is_empty() { String::from("/") } else { alloc::format!("/{}", names.join("/")) });
            }
            let ino = fs.read_inode(cur).ok()?;
            names.push(ino.name.clone()?);
            if ino.parent == cur {
                return None;
            }
            cur = ino.parent;
        }
        None
    })
    .map_err(unafs_err)
}

/// PATHAUTH3 R2.7 (SR10269): a listing shows its caller only the entries it may read (each entry asked through the
/// same read door; a Doubt hides it). The kernel sees every entry. LISTBUSY (SR10792): a busy disk is no answer about an
/// entry: the whole listing answers busy and is asked again; it never comes back short.
impl MountTable {
    fn shows(&self, dir: &str, name: &str, who: &str) -> Result<bool, VfsError> {
        match self.open_read(&alloc::format!("{}/{}", dir.trim_end_matches('/'), name), who) {
            Err(STORAGE_BUSY) => Err(STORAGE_BUSY),
            r => Ok(pathauth_core::list_entry_visible(Some(r.is_ok()))),
        }
    }

    fn list_filter(&self, path: &str, ents: Vec<DirEnt>, who: &str) -> Result<Vec<DirEnt>, VfsError> {
        if who == KERNEL_PRINCIPAL {
            return Ok(ents);
        }
        let n = ents.len(); let _quiet = crate::fs::pathauth::QuietDoubts::hold();
        let mut kept = Vec::new();
        for e in ents {
            if e.name == "." || e.name == ".." || self.shows(path, &e.name, who)? {
                kept.push(e);
            }
        }
        if kept.len() != n {
            serial_println!("[pathauth] list filtered path={} hidden={} principal={}", path, n - kept.len(), who);
        }
        Ok(kept)
    }
}

/// Review c10cdcc19 C2 (SR10269): the volume path of `rel`'s parent directory (`/` for a top-level name).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_parent_abs(rel: &str) -> String {
    let p = native_abs(rel);
    let t = p.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&t[..i]),
    }
}

// =====================================================================================================================
// Review dfa26850e C4c (LEDGER SR10269) — "File not opened" is said by the doors that open or change a file, never by a
// stat, an access probe, a listing or a search, which ask the same rules.
// =====================================================================================================================

/// `principal` was refused object `id` at a door that opens or changes it: when the reason is a Doubt, say it in words.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_say_doubt(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64, principal: &str, path: Option<&str>) {
    if principal == KERNEL_PRINCIPAL {
        return;
    }
    let Ok(ino) = fs.read_inode(id) else { return };
    if let crate::fs::unafs::EffRow::Doubt = crate::fs::unafs::effective_row(fs, &ino, path) {
        crate::fs::pathauth::say_doubt(id, principal);
    }
}

/// [`native_write_authz`] for a door that is changing the object now.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub(crate) fn native_write_or_say(fs: &mut crate::fs::unafs::KernelUnaFS, id: u64, principal: &str, want: pathauth_core::Want, path: Option<&str>) -> Result<(), VfsError> {
    let r = native_write_authz(fs, id, principal, want, path);
    if r == Err(VfsError::Denied) {
        native_say_doubt(fs, id, principal, path);
    }
    r
}

impl MountTable {
    /// An open of `path` for `principal` was refused before the object was bound: say it when the reason is a Doubt.
    pub fn say_doubt_at(&self, path: &str, principal: &str) {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        if self.volume_id(path).ok().flatten() == Some(NATIVE_VOL) {
            if let Ok(abs) = native_volume_abs(self, path) {
                let _ = crate::fs::unafs::with_unafs_read(|fs| {
                    if let Ok(id) = fs.resolve_path(&abs) {
                        native_say_doubt(fs, id, principal, Some(&abs));
                    }
                });
            }
        }
        let _ = (path, principal);
    }
}

// HELDHOME (LEDGER SR10305): the read question for a walk that lists as a person.
impl MountTable {
    /// May `principal` read `path`? The backend's own `authorize_read`, without the stat [`MountTable::open_read`] adds.
    pub fn may_read(&self, path: &str, principal: &str) -> bool {
        self.resolve(path).is_ok_and(|(b, rel)| b.authorize_read(rel, principal).is_ok())
    }

    /// The names in `path`, each with its inode id on a native volume (0 elsewhere). Nobody was asked: give them to
    /// [`MountTable::may_read_each`] before anything is shown.
    pub fn names_in(&self, path: &str) -> Result<Vec<NameId>, VfsError> {
        let (b, rel) = self.resolve(path)?;
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        if b.volume_name() == "native" {
            let abs = native_abs(rel);
            let ents = crate::fs::unafs::with_unafs_read(|fs| {
                let id = fs.resolve_path(&abs).map_err(native_miss)?;
                fs.ls(id).map_err(native_ls_miss)
            })
            .map_err(unafs_err)??;
            return Ok(ents
                .into_iter()
                .filter(|e| e.name != "." && e.name != ".." && e.kind != ::unafs::FileKind::System)
                .map(|e| NameId { kind: native_kind(e.kind), id: e.inode_id, name: e.name })
                .collect());
        }
        Ok(b.read_dir_kinds(rel)?.into_iter().filter(|(n, _)| n != "." && n != "..").map(|(name, kind)| NameId { name, kind, id: 0 }).collect())
    }

    /// May `principal` read each of `ents` in `dir`? By inode id in ONE hold where there is one (keep the slice short):
    /// asking by path resolves every name from the root again (63 s for the 4904 names of the lane's volume).
    /// `None`: the volume did not answer (busy). That is not a refusal: ask again.
    pub fn may_read_each(&self, dir: &str, ents: &[NameId], principal: &str) -> Option<Vec<bool>> {
        let base = dir.trim_end_matches('/');
        let full = |e: &NameId| alloc::format!("{}/{}", base, e.name);
        let mut out = alloc::vec![false; ents.len()];
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        if let Some(rel) = self.resolve(dir).ok().filter(|(b, _)| b.volume_name() == "native").map(|(_, r)| native_abs(r)) {
            let rel = rel.trim_end_matches('/');
            crate::fs::unafs::with_unafs_read(|fs| {
                for (yes, e) in out.iter_mut().zip(ents).filter(|(_, e)| e.id != 0) {
                    let p = alloc::format!("{}/{}", rel, e.name);
                    *yes = matches!(crate::fs::unafs::read_authz_at(fs, e.id, principal, Some(&p)), crate::fs::unafs::ReadAuthz::Permit);
                }
            })
            .ok()?;
        }
        for (yes, e) in out.iter_mut().zip(ents).filter(|(_, e)| e.id == 0) {
            *yes = match self.resolve(&full(e)).and_then(|(b, rel)| b.authorize_read(rel, principal)) {
                Ok(()) => true,
                Err(VfsError::Backend(_)) => return None,
                Err(_) => false,
            };
        }
        Some(out)
    }
}

/// One name of a folder, as a search walks it.
pub struct NameId {
    pub name: String,
    pub kind: NodeKind,
    /// The inode on a native volume; 0 = ask by path.
    pub id: u64,
}

// ── MASKEDBIND (LEDGER SR10299): the UnaFS volume refused for now. At the tail: no line above moves. ──

/// The [`VfsError::Backend`] word of a disk that is busy for now: nothing changed, ask again (`attrsys::errno_of` -> `-EAGAIN`).
///
/// The word is `busy`, the one exec-readside (SR10244) uses for every storage device: after the merge ONE constant stays.
pub const BUSY: &str = "busy";
/// What a person is told.
pub const BUSY_WORDS: &str = "The disk is busy. Try again.";
/// The backend word for a file that cannot be renamed or moved while a program has it open (`-EBUSY`, SR10299).
pub const IN_USE: &str = "in-use";

/// The backend word for a move that may have left the file under both names (`-EIO`, SR10299).
pub const HALF_MOVED: &str = "half-moved";
const HALF_MOVED_TAIL: &str = "Deleting either one damages the other. Copy it to another disk first.";
const IN_USE_TAIL: &str = "is open in a program. Close it and try again.";

/// Does this error text carry [`HALF_MOVED`]'s sentence? Then nothing may offer to delete the file.
pub fn says_half_moved(s: &str) -> bool {
    s.contains(HALF_MOVED_TAIL)
}

/// Does it carry a sentence of [`in_use_words`]? Then it is shown to the person as it is.
pub fn says_move_words(s: &str) -> bool {
    says_half_moved(s) || s.contains(IN_USE_TAIL)
}

/// The sentence for a person whose rename or move of `path` ended in [`IN_USE`] or [`HALF_MOVED`]; `None` for any other error.
pub fn in_use_words(e: &VfsError, path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    match e {
        VfsError::Backend(IN_USE) => Some(alloc::format!("{} {}", name, IN_USE_TAIL)),
        VfsError::Backend(HALF_MOVED) => Some(alloc::format!(
            "The disk failed: {} may now be in two places, as one file. {}",
            name, HALF_MOVED_TAIL
        )),
        _ => None,
    }
}

impl MountTable {
    /// This table has no `/` because the root's volume could not be bound for now: a path no mount claims answers [`BUSY`].
    pub fn root_refused(&mut self) {
        self.root_busy = true;
    }
}

impl MountTable {
    /// QUARRYPRINCIPAL C2 (SR10298): could the row that governs `path` not be decided (a Doubt), so that a refusal there
    /// is "its permissions could not be checked" and not "you don't have permission"? Asked for the words only.
    pub fn doubt_at(&self, path: &str) -> bool {
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
        if self.volume_id(path).ok().flatten() == Some(NATIVE_VOL) {
            if let Ok(abs) = native_volume_abs(self, path) {
                return crate::fs::unafs::with_unafs_read(|fs| {
                    let Ok(id) = fs.resolve_path(&abs) else { return false };
                    let Ok(ino) = fs.read_inode(id) else { return false };
                    matches!(crate::fs::unafs::effective_row(fs, &ino, Some(&abs)), crate::fs::unafs::EffRow::Doubt)
                })
                .unwrap_or(false);
            }
        }
        let _ = path;
        false
    }
}

// QUARRYPRINCIPAL C10 (LEDGER SR10298) — the desktop's writes on a FAT volume, for a person (`pathauth::Actor::hand`).
impl FatBackend {
    /// `pathauth_core::desk_fat_write` with this volume's facts. A volume bound to no session is not the person's.
    fn desk_admits(&self, rel: &str, principal: &str) -> bool {
        let vol = self.on_volume(rel);
        let store = if self.boot { false } else { let Some(s) = self.accounts_disk() else { return false }; s };
        let session = crate::fs::pathauth::session_principal();
        let (kind, row, exists) = if self.boot || store {
            let exists = match self.stat(rel) {
                Ok(_) => true,
                Err(VfsError::NoSuchPath) => false,
                Err(_) => return false,
            };
            (pathauth_core::FatDesk::System, crate::fs::pathauth::owner_row(self.source, &vol, principal), exists)
        } else {
            let mine = matches!(self.bind_check(principal), Some(Ok(())));
            let disk = self.disk_admin(principal);
            (pathauth_core::FatDesk::Medium { mine, fixed: disk.is_some(), admin: disk == Some(true) }, pathauth_core::Row::None, true)
        };
        let v = pathauth_core::desk_fat_write(kind, &vol, principal, session.as_deref(), row, exists);
        crate::fs::pathauth::home_gate(v, principal).permitted()
    }
}

impl MountTable {
    /// The volume's [`VfsBackend::desk_write`] at `path`.
    pub fn desk_write(&self, path: &str, principal: &str) -> bool {
        self.resolve(path).is_ok_and(|(b, rel)| b.desk_write(rel, principal))
    }
}

/// The mount table as it is now.
fn table_now() -> MountTable {
    crate::shell::vfs_mount_table()
}

// UNAFSPERMIT (SR10262, review L1) — TAIL-APPENDED. A writer that STREAMS a file (the export, a shot's mask, `cp -f`) cannot
// hand `put_file_atomic` its bytes. It used to unlink the old file first and stream into its name, so a volume that filled
// half way left the person with neither file. It streams into `<path>.new` instead and swaps only a finished file in.
/// A file being streamed beside the one it will replace. `path` is not touched before [`finish`](Self::finish).
pub struct StreamOut {
    pub path: String,
    /// Where the bytes go ([`MountTable::write_all_at`]).
    pub tmp: String,
}

impl StreamOut {
    /// `<path>.new` created empty (a leftover one replaced). A directory at `path` is refused.
    pub fn begin(mt: &MountTable, path: &str, principal: &str) -> Result<StreamOut, VfsError> {
        if mt.stat(path).is_ok_and(|s| s.kind == NodeKind::Dir) {
            return Err(VfsError::IsADirectory);
        }
        let tmp = alloc::format!("{}.new", path);
        mt.put_file(&tmp, &[], principal)?;
        Ok(StreamOut { path: String::from(path), tmp })
    }

    /// Every byte is written: swap it in ([`MountTable::swap_in`]). `cp -f` is a person's save; an export or a shot's mask is
    /// output, made again on request ([`Keep::Never`]).
    pub fn finish(&self, mt: &MountTable, principal: &str, keep: Keep) -> Result<(), VfsError> {
        mt.swap_in(&self.tmp, &self.path, principal, principal, keep).map(|_| ())
    }

    /// The stream failed: the partial goes, the old file is as it was. `true`: no partial is left.
    pub fn abandon(&self, mt: &MountTable, principal: &str) -> bool {
        matches!(mt.unlink(&self.tmp, principal), Ok(()) | Err(VfsError::NoSuchPath))
    }
}

// UNAFSPERMIT (SR10262, review L4) — TAIL-APPENDED. A person's SAVE keeps the document itself: its object id and every attribute.
// `put_file_atomic` keeps its history too (UNLINKRING-SAVE), but puts a new object under the name.
impl MountTable {
    /// Save `data` as the whole of `path`. An existing file on a volume that keeps versions is replaced in place
    /// ([`VfsBackend::replace_contents`]): same object, same attributes, its versions kept and the replaced contents added. A new
    /// file, or a volume without that, goes by [`put_file_atomic`](Self::put_file_atomic). A failure leaves the old file.
    /// Everything here is asked as `principal`: a person's save passes the person (`fs::pathauth::Actor::save_file`).
    pub fn save_file(&self, path: &str, data: &[u8], principal: &str) -> Result<(), VfsError> {
        if self.stat(path).is_ok_and(|s| s.kind == NodeKind::File) {
            let (b, rel) = self.resolve(path)?;
            self.machine_store_wall(b, rel, principal)?;
            match crate::fs::ns_bump(b.replace_contents(rel, data, principal)) {
                Err(VfsError::Unsupported) => {}
                r => return r,
            }
        }
        self.put_file_atomic(path, data, principal).map(|_| ())
    }
}

/// NATIVEFILE: the folder `from` lands on the name `to`, an empty folder `old`: the one goes and the other has its name in one commit
/// (`rename(2)`'s rule for folders). A failure stages nothing, as in [`native_replace_open`].
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn native_replace_dir(fs: &mut crate::fs::unafs::KernelUnaFS, old: u64, from: (u64, &str), to: (u64, &str)) -> Result<(), VfsError> {
    use ::unafs::fs::FileSystemError;
    if !fs.ls(old).map_err(|_| VfsError::Backend("unafs-read"))?.is_empty() {
        return Err(VfsError::Backend("not-empty"));
    }
    fs.set_autocommit(false);
    let mut step = || -> Result<(), FileSystemError> {
        fs.rmdir(to.0, to.1)?;
        fs.rename(from.0, from.1, to.0, to.1)?;
        #[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
        fs.commit()?; // under `wc` the commit is `with_unafs_write`'s
        Ok(())
    };
    let r = step();
    if r.is_err() {
        crate::fs::unafs::request_mount_discard();
    }
    fs.set_autocommit(true);
    match r {
        Ok(()) => {
            crate::fs::openobj::native_set_state(old, crate::fs::openobj::State::Gone);
            Ok(())
        }
        Err(FileSystemError::NoSpace) => Err(VfsError::Backend("nospace")),
        Err(_) => Err(VfsError::Backend("unafs-rename")),
    }
}

/// NATIVEFILE: a Unix second as a FAT writes it, `(time, date)`, to the 2 s below. `None`: before 1980 or after 2107.
pub fn fat_when(secs: u64) -> Option<(u16, u16)> {
    let (y, mo, d, h, mi, s) = crate::clock::civil_from_unix(secs.min(1 << 40));
    let y = u16::try_from(y - 1980).ok().filter(|y| *y < 128)?;
    Some(((h << 11 | mi << 5 | s / 2) as u16, y << 9 | (mo << 5 | d) as u16))
}
