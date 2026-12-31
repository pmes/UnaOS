// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! NATIVEFILE — names that start at a folder a program holds: una-abi's SYS_FILE_OPEN_AT to SYS_RENAME_AT.
//!
//! The lookup starts at the folder's own object: its inode on UnaFS, its first cluster on a FAT. A path for it is worked out only to
//! ask the rules that are written as paths, in the hold that does the work, so another folder that takes the old name meanwhile is
//! never reached. A volume whose folders have no identity here (exFAT, a camera) answers `Unsupported`.

use super::*;
use crate::fs::openobj::Pin;

/// The folders that a call's names start at. `to`: where a rename goes, with the mount it is reached by.
pub struct HeldFolders<'a> {
    pub from: &'a Pin,
    pub to: Option<(&'a Pin, &'a dyn VfsBackend)>,
    /// The machine store's wall stands on this volume for this caller.
    pub wall: bool,
}

/// What a volume says of its room, in bytes.
pub struct Room {
    pub total: u64,
    pub free: u64,
    pub block: u32,
    pub read_only: bool,
}

/// The machine store or one of the kernel's records at the volume's root.
fn store_or_record(vol: &str) -> bool {
    crate::fs::rootacl::machine_store_path(vol) || pathauth_core::kernel_record(vol)
}

impl MountTable {
    fn volume_of<'a>(&'a self, p: &'a Pin) -> Result<&'a dyn VfsBackend, VfsError> {
        let (b, _) = self.resolve(&p.path)?;
        if b.volume_id().unwrap_or(0) == p.mk.vol { Ok(b) } else { Err(VfsError::NoSuchPath) } // another disk is there now
    }

    /// The room on the volume of the open object `p`.
    pub fn room_of(&self, p: &Pin) -> Result<Room, VfsError> {
        self.volume_of(p)?.room()
    }

    /// `f` with the volume of the folder `from` as seen from there, for `who`. `change`: `f` changes something.
    pub fn in_folder(&self, from: &Pin, to: Option<&Pin>, who: &str, change: bool, f: &mut dyn FnMut(&dyn VfsBackend) -> Result<(), VfsError>) -> Result<(), VfsError> {
        let b = self.volume_of(from)?;
        let to = match to {
            Some(t) if t.mk.vol != from.mk.vol => return Err(VfsError::Backend("two-volumes")),
            Some(t) => Some((t, self.volume_of(t)?)),
            None => None,
        };
        if change && who != KERNEL_PRINCIPAL && crate::fs::pathauth::unstamped_refuses(self) {
            return Err(VfsError::Denied);
        }
        let wall = who != KERNEL_PRINCIPAL && self.resolve("/").is_ok_and(|(root, _)| same_storage(root, b));
        let r = b.in_folder(&HeldFolders { from, to, wall }, change, f);
        if change { crate::fs::ns_bump(r) } else { r }
    }

    pub fn create_at(&self, dir: &Pin, name: &str, kind: NodeKind, who: &str) -> Result<(), VfsError> {
        self.in_folder(dir, None, who, true, &mut |b| b.create(name, kind, who).map(|_| ()))
    }

    /// Remove a file, or an empty folder.
    pub fn remove_at(&self, dir: &Pin, name: &str, folder: bool, who: &str) -> Result<(), VfsError> {
        self.in_folder(dir, None, who, true, &mut |b| if folder { b.remove_dir(name, who) } else { b.unlink(name, who) })
    }

    /// `new`: nothing may have the name `to_name`; else what has it is replaced, as a program's rename does.
    pub fn rename_at(&self, from: &Pin, name: &str, to: &Pin, to_name: &str, who: &str, new: bool) -> Result<(), VfsError> {
        self.in_folder(from, Some(to), who, true, &mut |b| {
            if new { b.rename_new(name, to_name, who) } else { b.rename_over(name, to_name, who, who, Keep::Program) }
        })
    }

    /// [`rename_over`](Self::rename_over) that refuses with `exists` whatever has the name `to`.
    pub fn rename_new(&self, from: &str, to: &str, who: &str) -> Result<(), VfsError> {
        self.rename_by(from, to, who, |b, f, t| b.rename_new(f, t, who))
    }

    /// The names in the held folder that `who` may see, as [`list_as`](Self::list_as) of a path.
    pub fn list_at(&self, dir: &Pin, who: &str) -> Result<Vec<DirEnt>, VfsError> {
        let mut out = Vec::new();
        self.in_folder(dir, None, who, false, &mut |b| {
            b.authorize_read("", who)?;
            out = b.read_dir("")?;
            if who == KERNEL_PRINCIPAL {
                return Ok(());
            }
            let _quiet = crate::fs::pathauth::QuietDoubts::hold();
            let mut busy = None;
            out.retain(|e| match b.authorize_read(&e.name, who) {
                Err(e) if is_busy(&e) => {
                    busy = Some(e);
                    false
                }
                r => r.is_ok(),
            });
            busy.map_or(Ok(()), Err) // a busy disk is no answer about a name
        })?;
        Ok(out)
    }

    /// The path that the volume path `vol` has through the mount that `path` goes through.
    pub fn path_beside(&self, path: &str, vol: &str) -> Option<String> {
        let (b, rel) = self.resolve(path).ok()?;
        let below = under_mount_root(b.mount_root(), vol.trim_end_matches('/'))?;
        let s = alloc::format!("{}{}", path.strip_suffix(rel)?.trim_end_matches('/'), below);
        Some(if s.is_empty() { String::from("/") } else { s })
    }
}

// ── FAT: a mount rooted at the folder's path of this moment, whose walks start at the folder's first cluster. The volume lock is
// held from the look for that path to the end of the work, and every change of a name on the volume takes that lock. ──

pub(super) struct HeldFat {
    start: u32,
    wall: bool,
    /// The folder a rename goes to, on the mount it is reached by.
    dest: Option<FatBackend>,
}

impl FatBackend {
    /// The cluster that this volume's names start at. 0: the root.
    pub(super) fn start(&self) -> u32 {
        self.held.as_ref().map_or(0, |h| h.start)
    }

    /// Where a rename's new name starts.
    pub(super) fn dest(&self) -> &FatBackend {
        self.held.as_ref().and_then(|h| h.dest.as_ref()).unwrap_or(self)
    }

    pub(super) fn walled(&self, rel: &str) -> bool {
        self.held.as_ref().is_some_and(|h| h.wall) && store_or_record(&self.on_volume(rel))
    }

    /// Between held folders: a folder does not go into itself. (Of two paths the caller of the rename says so.)
    pub(super) fn not_into_itself(&self, from_rel: &str, to_rel: &str) -> Result<(), VfsError> {
        if self.held.is_none() {
            return Ok(());
        }
        match under_mount_root(&self.on_volume(from_rel), &self.dest().on_volume(to_rel)) {
            Some(below) if !below.is_empty() => Err(VfsError::Backend("loop")),
            _ => Ok(()),
        }
    }

    pub(super) fn from_folders(&self, h: &HeldFolders<'_>) -> Result<FatBackend, VfsError> {
        let mut b = self.folder_of(h.from, h.wall)?;
        if let (Some((pin, on)), Some(held)) = (h.to, b.held.as_mut()) {
            held.dest = Some(on.fat_folder(pin, h.wall).ok_or(VfsError::Unsupported)??);
        }
        Ok(b)
    }

    pub(super) fn folder_of(&self, pin: &Pin, wall: bool) -> Result<FatBackend, VfsError> {
        let fs = crate::fs::fat::mount_source(self.source).map_err(fat_err)?;
        let (start, root) = match crate::fs::openobj::fat_folder_now(pin, self.source)? {
            Some(c) => (c, Self::climb(&fs, c)?),
            // The mount's own top: no directory entry names it.
            None => match self.entry(&fs, "")? {
                None => (0, String::new()),
                Some(e) if e.is_dir => (e.first_cluster(), self.root.clone()),
                Some(_) => return Err(VfsError::NotADirectory),
            },
        };
        if under_mount_root(&self.root, &root).is_none() {
            return Err(VfsError::NoSuchPath); // it was moved out of what this mount shows
        }
        Ok(FatBackend {
            held: Some(Box::new(HeldFat { start, wall, dest: None })),
            volume: self.volume.clone(),
            principal: self.principal.clone(),
            world_readable: self.world_readable,
            source: self.source,
            root,
            boot: self.boot,
        })
    }

    /// The volume path of the folder at `cluster`, by the `..` of each folder up to the root.
    fn climb(fs: &crate::fs::fat::FatFs, cluster: u32) -> Result<String, VfsError> {
        const DAMAGED: VfsError = VfsError::Backend("io");
        let (mut at, mut names) = (cluster, Vec::new());
        while at != 0 && at != fs.top() {
            if names.len() == 256 {
                return Err(DAMAGED);
            }
            let up = fs.read_dir(at).map_err(fat_err)?.iter().find(|e| e.name() == "..").map(|e| e.first_cluster()).ok_or(DAMAGED)?;
            let above = fs.read_dir(up).map_err(fat_err)?;
            let e = above.iter().find(|e| e.is_dir && e.first_cluster() == at && e.name() != "." && e.name() != "..").ok_or(DAMAGED)?;
            names.push(String::from(e.name()));
            at = up;
        }
        Ok(names.iter().rev().fold(String::new(), |p, n| p + "/" + n))
    }
}

// ── UnaFS: the verbs that `NativeBackend` answers from a held folder are list, stat, the two questions of rights, create, unlink,
// remove_dir and the renames. Each does its walk, its questions and its work in one hold of the volume. ──

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub use native::{End, From, HeldNative};

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
mod native {
    use super::*;
    use crate::fs::openobj::{native_pins, ObjKey, State, ORPHANS};
    use crate::fs::unafs::KernelUnaFS;

    /// Which of the two folders of a rename a name starts at. Every other call has `From`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum End {
        From,
        To,
    }

    /// The folders' inode ids.
    pub struct HeldNative {
        from: u64,
        to: u64,
        wall: bool,
    }

    impl HeldNative {
        pub fn of(h: &HeldFolders<'_>) -> Result<Self, VfsError> {
            let id = |p: &Pin| if let ObjKey::Native(id) = p.key { Ok(id) } else { Err(VfsError::Unsupported) };
            let from = id(h.from)?;
            Ok(HeldNative { from, to: h.to.map_or(Ok(from), |(p, _)| id(p))?, wall: h.wall })
        }

        fn folder(&self, end: End) -> u64 {
            if end == End::To { self.to } else { self.from }
        }
    }

    /// The object `id` and each folder above it, up to the root and without it, with the names they have. A name of more than 255
    /// bytes is not in the object's record. An object from before parent links: nobody's rights on it can be told from here.
    fn up(fs: &mut KernelUnaFS, id: u64) -> Result<Vec<(u64, Option<String>)>, VfsError> {
        let (mut at, mut v) = (id, Vec::new());
        while at != ::unafs::superblock::ROOT_INODE_ID {
            let ino = fs.read_inode(at).map_err(obj_gone)?;
            if ino.parent == 0 {
                return Err(VfsError::Denied);
            }
            if v.len() == 4096 {
                return Err(VfsError::Backend("unafs-damaged"));
            }
            v.push((at, ino.name));
            at = ino.parent;
        }
        Ok(v)
    }

    /// The volume path of `rel` below the object `id`, for the rules that are written as paths. A name that is not in the record
    /// stands as a zero byte: no rule names it.
    fn path_of(fs: &mut KernelUnaFS, id: u64, rel: &str) -> Result<String, VfsError> {
        let names = up(fs, id)?;
        let above = names.iter().rev().map(|(_, n)| n.as_deref().unwrap_or("\0"));
        let p = above.chain(components(rel)).fold(String::new(), |p, n| p + "/" + n);
        Ok(if p.is_empty() { String::from("/") } else { p })
    }

    /// The held folder is in the tree still.
    fn there(id: u64) -> Result<(), VfsError> {
        if native_pins(id).1 == State::Live { Ok(()) } else { Err(VfsError::NoSuchPath) }
    }

    /// Where an open by a held folder starts.
    pub struct From {
        pub folder: u64,
        pub wall: bool,
    }

    impl From {
        /// What `rel` names, for an open by `who`: the folder itself when it is empty. Behind the refusals that an open by path meets.
        pub fn find(&self, fs: &mut KernelUnaFS, rel: &str, who: &str, write: bool) -> Result<u64, VfsError> {
            there(self.folder)?;
            let id = fs.resolve_from(self.folder, rel).map_err(native_miss)?;
            if who != KERNEL_PRINCIPAL {
                let vol = path_of(fs, id, "")?;
                let orphan = vol.strip_prefix(ORPHANS).is_some_and(|r| r.is_empty() || r.starts_with('/'));
                if orphan || write && self.wall && store_or_record(&vol) {
                    return Err(VfsError::Denied);
                }
            }
            Ok(id)
        }
    }

    impl NativeBackend {
        /// What `rel` names: from `/`, or from a held folder's object.
        pub(in crate::fs::vfs) fn find(&self, fs: &mut KernelUnaFS, end: End, rel: &str) -> Result<u64, ::unafs::fs::FileSystemError> {
            match &self.at {
                Some(a) => {
                    there(a.folder(end)).map_err(|_| ::unafs::fs::FileSystemError::NotFound)?;
                    fs.resolve_from(a.folder(end), rel)
                }
                None => fs.resolve_path(&native_abs(rel)),
            }
        }

        /// [`native_parent`] of `rel`, from where [`find`](Self::find) starts.
        pub(in crate::fs::vfs) fn parent(&self, fs: &mut KernelUnaFS, end: End, rel: &str) -> Result<(u64, String), VfsError> {
            native_parent_from(fs, self.at.as_ref().map(|a| a.folder(end)), rel)
        }

        /// A path to ask rights with, for objects from before parent links. From a held folder nothing goes by a path.
        pub(in crate::fs::vfs) fn hint<'a>(&self, path: &'a str) -> Option<&'a str> {
            self.at.is_none().then_some(path)
        }

        /// The volume path of `rel`. From a held folder: it must be in the tree still, and the walls that `MountTable` puts before a
        /// path are asked here, of the path that the folder has in this hold.
        pub(in crate::fs::vfs) fn place(&self, fs: &mut KernelUnaFS, end: End, rel: &str, who: &str) -> Result<String, VfsError> {
            let Some(a) = &self.at else { return Ok(native_abs(rel)) };
            there(a.folder(end))?;
            let vol = path_of(fs, a.folder(end), rel)?;
            let walled = a.wall && store_or_record(&vol) || end == End::To && pathauth_core::kernel_only(&vol);
            if walled && who != KERNEL_PRINCIPAL { Err(VfsError::Denied) } else { Ok(vol) }
        }

        /// Between held folders: what `MountTable::rename_by` asks of paths, that the object may leave the one folder and enter the
        /// other, and that this one is not inside it.
        pub(in crate::fs::vfs) fn may_move(&self, fs: &mut KernelUnaFS, id: u64, sparent: u64, dparent: u64, who: &str) -> Result<(), VfsError> {
            if self.at.is_none() {
                return Ok(());
            }
            let row = native_own_row(fs, id);
            native_write_or_say(fs, sparent, who, pathauth_core::Want::Leave(row.as_deref()), None)?;
            native_write_or_say(fs, dparent, who, pathauth_core::Want::Enter, None)?;
            if up(fs, dparent)?.iter().any(|(above, _)| *above == id) { Err(VfsError::Backend("loop")) } else { Ok(()) }
        }
    }
}
