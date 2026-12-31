// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// INSTALL — the buffered self-clone payload primitive (the installer engine's payload seam for a
// same-device clone).
//
// The Pi self-clone (INSTALL-PI-2) reproduces the running system's own boot media onto the target card.
// Unlike the Orin flow (installer_engine.md §INSTALL-2), where the clone SOURCE (the USB boot stick) is a
// DIFFERENT block device from the target (the microSD) and the copy can stream read-source→write-target,
// the Pi has ONE block device: the seated `emmc2` card is BOTH the boot media it reads its source from
// AND the install target it writes onto. A streaming copy (the Orin `copy_dir`) would read the source
// AFTER the GPT write had already destroyed it. So the same-device clone is TWO PHASES:
//   1. SNAPSHOT — read the WHOLE source boot tree into memory (bounded), through the in-tree FAT reader
//      (`fs::fat`), BEFORE any destructive write.
//   2. CHECK (`check`) — everything that can keep the tree off the new partition and can be known: a name
//      FAT cannot hold, a file or a whole that is too large. Before the partition table is touched.
//   3. WRITE (`write_tree`) — format the partition and lay the tree with `amber_core::fat32_tree` (long names
//      and their short aliases), then read the volume back: its structure by `fat32_check`, each file's SHA-256.
//
// Both phases are engine-level and target-agnostic (any `InstallTarget`, any `fs::fat` source), so this
// is the engine's payload seam — NOT a Pi-only fork. The Orin's streaming clone could adopt the buffered
// path later without changing this module; two targets, one engine.
//
// SAFETY / BOUNDS. The snapshot materializes the source tree in the kernel heap, so it is bounded on
// every axis a malformed or hostile source could exploit: per-file size, TOTAL bytes (kept well under the
// heap), and recursion depth. A `.`/`..` self/parent entry is skipped (it is structure, not payload). A
// short read (chain ended before the directory-recorded size) is a malformed source — refused, never
// cloned partially.

use super::{hash, InstallError, InstallTarget};
use crate::fs::fat::FatFs;
use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use amber_core::block::{self as core_block, Block, BlockError};
use amber_core::fat32_check;
use amber_core::fat32_format::{FormatParams, Geometry};
use amber_core::fat32_tree::{Planned, Tree, TreeError};

/// Why a copy cannot be made, or where it stopped: a sentence that names the file.
#[derive(Debug)]
pub struct Stopped {
    pub why: String,
    pub err: InstallError,
}

impl core::fmt::Display for Stopped {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.why)
    }
}

impl From<Stopped> for InstallError {
    fn from(s: Stopped) -> Self {
        s.err
    }
}

impl From<InstallError> for Stopped {
    fn from(err: InstallError) -> Self {
        Stopped { why: alloc::format!("{:?}", err), err }
    }
}

fn stopped(err: InstallError, why: String) -> Stopped {
    Stopped { why, err }
}

/// The boot ESP tree is shallow (root → EFI → BOOT); refuse a pathological or looping source rather than
/// exhaust the kernel stack.
const MAX_DEPTH: u32 = 8;
/// Per-file cap — the Pi boot payload's largest file (the GPU firmware / the kernel image) is a few MB;
/// refuse an implausibly large file rather than exhaust the heap reading it whole.
const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
/// Total-tree cap — the whole snapshot is buffered before the destructive write, so keep it well under
/// the kernel heap. A boot tree is a handful of MB; 40 MiB is a generous ceiling.
const MAX_TOTAL_BYTES: usize = 40 * 1024 * 1024;

/// One file materialized off the source: its name and its whole content.
pub struct SnapFile {
    pub name: String,
    pub data: Vec<u8>,
}

/// One directory materialized off the source: its files and its subdirectories (each a `SnapDir`). The
/// `.`/`..` entries are NOT stored — they are re-emitted by the writer from the actual cluster layout.
pub struct SnapDir {
    pub files: Vec<SnapFile>,
    pub subdirs: Vec<(String, SnapDir)>,
}

/// A whole source boot tree read into memory before any destructive write.
pub struct SnapTree {
    pub root: SnapDir,
    pub file_count: usize,
    pub total_bytes: usize,
}

impl SnapTree {
    /// The accounts file is not copied to a start partition beside a native volume: its password hashes would stand readable there,
    /// next to the disk the password locks, and an internal disk's start partition is never written again to remove it.
    pub fn without_accounts(mut self) -> Self {
        let (count, bytes) = (&mut self.file_count, &mut self.total_bytes);
        self.root.files.retain(|f| {
            let accounts = ["USERS.DAT", "USERS.NEW"].iter().any(|n| f.name.eq_ignore_ascii_case(n));
            if accounts {
                *count -= 1;
                *bytes -= f.data.len();
            }
            !accounts
        });
        self
    }
}

/// A cloned file as it was read back: its path on the boot tree, the SHA-256 of what was to be written, and whether the volume
/// holds just that.
pub struct FileRec {
    pub path: String,
    pub sha: [u8; 32],
    pub size: usize,
    pub same: bool,
}

/// PHASE 1 — read the whole source boot tree into memory through the in-tree FAT reader, BEFORE any
/// destructive write. `src` is a mounted source volume (on the Pi, the seated card's own FAT boot
/// partition). Every file is materialized whole; bounds guard the heap. Returns the buffered tree.
pub fn snapshot(src: &FatFs) -> Result<SnapTree, Stopped> {
    snapshot_capped(src, MAX_FILE_BYTES, MAX_TOTAL_BYTES)
}

/// SELFINSTALL: [`snapshot`] with the per-file and total caps as parameters — the x86 card carries a
/// multi-MiB SRC.TGZ and the x86 heap is 256 MiB, so its caller raises the Pi-sized defaults.
pub fn snapshot_capped(src: &FatFs, max_file: usize, max_total: usize) -> Result<SnapTree, Stopped> {
    let caps = (max_file, max_total);
    let root_entries = src.read_root().map_err(|e| stopped(InstallError::Io, alloc::format!("its first folder could not be read ({:?})", e)))?;
    let mut file_count = 0usize;
    let mut total_bytes = 0usize;
    let root = snap_dir(src, &root_entries, "", 0, &mut file_count, &mut total_bytes, caps)?;
    Ok(SnapTree { root, file_count, total_bytes })
}

fn snap_dir(
    src: &FatFs,
    entries: &[crate::fs::fat::DirEntry],
    path: &str,
    depth: u32,
    file_count: &mut usize,
    total_bytes: &mut usize,
    caps: (usize, usize),
) -> Result<SnapDir, Stopped> {
    if depth > MAX_DEPTH {
        return Err(stopped(InstallError::BadArg, alloc::format!("{}: more than {} folders deep", path, MAX_DEPTH)));
    }
    let mut dir = SnapDir { files: Vec::new(), subdirs: Vec::new() };
    for e in entries {
        let name = e.name();
        if name == "." || name == ".." {
            continue;
        }
        let at = alloc::format!("{}{}", path, name);
        let unread = |why: &dyn core::fmt::Debug| stopped(InstallError::Io, alloc::format!("{}: could not be read ({:?})", at, why));
        if e.is_dir {
            let child_entries = src.read_dir(e.first_cluster()).map_err(|e| unread(&e))?;
            let sub = snap_dir(src, &child_entries, &alloc::format!("{}/", at), depth + 1, file_count, total_bytes, caps)?;
            dir.subdirs.push((String::from(name), sub));
        } else {
            let size = e.size as usize;
            if size > caps.0 {
                return Err(stopped(InstallError::BadArg, alloc::format!("{}: {} MiB, and a file may have {} MiB", at, size >> 20, caps.0 >> 20)));
            }
            if total_bytes.saturating_add(size) > caps.1 {
                return Err(stopped(InstallError::NoSpace, alloc::format!("{}: with it the files are over {} MiB", at, caps.1 >> 20)));
            }
            let mut data: Vec<u8> = Vec::new();
            src.read_file(e, &mut data, size).map_err(|e| unread(&e))?;
            if data.len() != size {
                // Short read (chain ended before the recorded size) — a malformed source; do not clone it.
                return Err(unread(&"it is shorter than its folder says"));
            }
            *file_count += 1;
            *total_bytes += size;
            dir.files.push(SnapFile { name: String::from(name), data });
        }
    }
    Ok(dir)
}

/// The tree with a place for everything on a volume of `sectors`, and its files in the order of their numbers.
fn plan<'a>(tree: &'a SnapTree, sectors: u64, hidden: u64) -> Result<(Planned, Vec<(String, &'a SnapFile)>), Stopped> {
    fn walk<'a>(d: &'a SnapDir, path: &str, seen: &mut BTreeSet<String>, t: &mut Tree, files: &mut Vec<(String, &'a SnapFile)>) -> Result<(), Stopped> {
        let mut once = |name: &str| {
            let at = alloc::format!("{}{}", path, name);
            // FAT does not tell capitals from small letters; the tree would keep the last of the two.
            let new = seen.insert(at.to_uppercase());
            new.then_some(at).ok_or_else(|| stopped(InstallError::BadArg, alloc::format!("{}{}: this name is there twice", path, name)))
        };
        let (mut folders, mut names) = (Vec::new(), Vec::new());
        for (name, sub) in &d.subdirs {
            folders.push((once(name)?, sub));
        }
        for f in &d.files {
            names.push((once(&f.name)?, f));
        }
        for (at, f) in names {
            t.file(&at, f.data.len() as u64, files.len()).map_err(refused)?;
            files.push((at, f));
        }
        for (at, sub) in folders {
            t.folder(&at).map_err(refused)?;
            walk(sub, &alloc::format!("{}/", at), seen, t, files)?;
        }
        Ok(())
    }
    let (mut t, mut files) = (Tree::new(), Vec::new());
    walk(&tree.root, "", &mut BTreeSet::new(), &mut t, &mut files)?;
    if let Some(now) = crate::clock::unix_now() {
        t.date(now);
    }
    // Its own serial (SR10302): the source's volume, of the same content, may be in the machine at the next start.
    let mut b = [0u8; 32];
    crate::rand::fill(&mut b);
    t.salt([b[0], b[1], b[2], b[3]]);
    let p = FormatParams { sectors_per_cluster: None, ..FormatParams::installer_esp(hidden) };
    Ok((t.plan(sectors, &p).map_err(refused)?, files))
}

fn refused(e: TreeError) -> Stopped {
    let err = match e {
        TreeError::Full { .. } => InstallError::NoSpace,
        TreeError::Fat(_) => InstallError::TooSmall,
        _ => InstallError::BadArg,
    };
    stopped(err, e.to_string())
}

/// PHASE 2 — whether [`write_tree`] has a place and a name for everything on a partition of `sectors`: asked BEFORE the
/// partition table is touched. The same plan as the write's, so what passes here is not refused there.
pub fn check(tree: &SnapTree, sectors: u64) -> Result<(), Stopped> {
    plan(tree, sectors, 0).map(drop)
}

/// The partition as the core's `Block`; it remembers where the target refused, and with what.
struct Volume<'a, T> {
    t: &'a mut T,
    first: u64,
    sectors: u64,
    bad: Option<(u64, InstallError)>,
}

impl<T: InstallTarget> Volume<'_, T> {
    fn told(&mut self, lba: u64, r: Result<(), InstallError>) -> Result<(), BlockError> {
        r.map_err(|e| {
            self.bad = Some((lba, e));
            BlockError::Io
        })
    }
}

impl<T: InstallTarget> Block for Volume<'_, T> {
    fn sectors(&self) -> u64 {
        self.sectors
    }
    fn read(&mut self, lba: u64, buf: &mut [u8]) -> Result<(), BlockError> {
        core_block::check(self.sectors, lba, buf.len())?;
        let r = self.t.read_sectors(self.first + lba, buf);
        self.told(lba, r)
    }
    fn write(&mut self, lba: u64, buf: &[u8]) -> Result<(), BlockError> {
        core_block::check(self.sectors, lba, buf.len())?;
        let r = self.t.write_sectors(self.first + lba, buf);
        self.told(lba, r)
    }
}

/// PHASE 3 — format `sectors` sectors at `first` of `t` and lay the tree there, then read the volume back and judge it. `hidden`:
/// the partition's place on its disk, for the boot sector. A `FileRec` per file; the volume's own faults are an error.
pub fn write_tree<T: InstallTarget>(t: &mut T, first: u64, sectors: u64, hidden: u64, tree: &SnapTree) -> Result<Vec<FileRec>, Stopped> {
    let (plan, files) = plan(tree, sectors, hidden)?;
    let mut vol = Volume { t, first, sectors, bad: None };
    let mut now = None;
    let laid = plan.write(&mut vol, &mut |id, at, buf| {
        now = Some(id);
        let bytes = files.get(id).and_then(|(_, f)| f.data.get(at as usize..at as usize + buf.len()));
        bytes.map(|b| buf.copy_from_slice(b)).is_some()
    });
    let data = Geometry::new(sectors, amber_core::fat32_format::default_spc(sectors)).map_or(0, |g| g.data_start as u64);
    laid.map_err(|e| {
        let (lba, err) = vol.bad.unwrap_or((0, InstallError::Io));
        let what = match now {
            _ if lba < data => "the volume's tables",
            Some(id) => files.get(id).map_or("?", |f| f.0.as_str()),
            None => "the folders",
        };
        stopped(err, alloc::format!("{}: could not be written ({:?}, {})", what, err, e))
    })?;
    let found = fat32_check::check(&mut vol).map_err(|e| stopped(InstallError::VerifyFailed, alloc::format!("read back, the volume is wrong: {}", e)))?;
    if found.files.len() != files.len() {
        return Err(stopped(InstallError::VerifyFailed, alloc::format!("read back, the volume has {} files of {}", found.files.len(), files.len())));
    }
    let mut recs = Vec::new();
    for (path, f) in files {
        let sha = hash::sha256(&f.data);
        let mut same = false;
        if let Some(on) = found.files.iter().find(|o| o.path == path) {
            let mut h = hash::Sha256::new();
            found.read(&mut vol, on, &mut |b| h.update(b)).map_err(|e| stopped(InstallError::Io, alloc::format!("{}: could not be read back ({})", path, e)))?;
            same = on.size as usize == f.data.len() && h.finalize() == sha;
        }
        recs.push(FileRec { path, sha, size: f.data.len(), same });
    }
    Ok(recs)
}

/// Lower-hex a 32-byte digest for the per-file clone manifest line.
pub fn sha_hex(d: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in d {
        s.push(core::char::from_digit((b >> 4) as u32, 16).unwrap());
        s.push(core::char::from_digit((b & 0xf) as u32, 16).unwrap());
    }
    s
}
