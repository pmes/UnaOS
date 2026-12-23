// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The UnaFS adapter (feature `unafs`). CHARTER: Amber Bytes — shared-core (R139). It lives in the core, not in a
//! face, because both the host's image path (`amber usage <image>`) and the UnaOS face need it.
//!
//! READ ONLY, over the unafs lib's pub API at 99a98dab6: `resolve_path`, `ls`, `read_inode`, `inode_block`,
//! `free_blocks`, `reserve_blocks`, `map_block_total`, `snapshot_index`, `open_snapshot`, `get_attribute`, and
//! `fs::versions::decode_ring`. An entry's own blocks are its live extents, its large attributes' extents and its
//! inode block (one block per inode: measured, an unlink of a 3-block file frees 4). An inode's extent-spill index
//! blocks are not readable through the pub API: they fall in the file system's own share (a heavily fragmented file
//! then returns slightly more than its figure says). The adapter never calls a mutating method.

use alloc::string::String;
use alloc::vec::Vec;

use matrix_core::{Entry, Kind, Stat, Volume};
use unafs::fs::versions::decode_ring;
use unafs::fs::FileSystemError;
use unafs::{AttributeValue, BLOCK_SIZE, BlockDevice, ExtentList, FileKind, UnaFS};

use crate::held::{Blocks, Costs, Facts, Held, SnapReach, Totals, Version};

/// What UnaFS charges (BP-storage-24/25, read at 99a98dab6): a file's inode block; `write_data`'s own room check
/// adds one block (`fs.rs` `write_data_staged`: `need = blocks + 1`).
pub const UNAFS_COSTS: Costs = Costs { unit: BLOCK_SIZE, per_file_blocks: 1, write_margin: 1 };

/// [`Held`] over a mounted UnaFS volume.
pub struct UnaFsHeld<'a, D: BlockDevice> {
    pub fs: &'a mut UnaFS<D>,
}

impl<'a, D: BlockDevice> UnaFsHeld<'a, D> {
    pub fn new(fs: &'a mut UnaFS<D>) -> Self {
        UnaFsHeld { fs }
    }
}

fn kind(k: FileKind) -> Kind {
    match k {
        FileKind::Directory => Kind::Dir,
        FileKind::File => Kind::File,
        FileKind::Symlink => Kind::Symlink,
        FileKind::System => Kind::Other,
    }
}

/// The blocks an extent list covers, as runs.
pub fn runs_of(extents: &ExtentList) -> Vec<(u64, u64)> {
    extents.iter().filter(|e| e.length > 0).map(|e| (e.physical_block, e.length.div_ceil(BLOCK_SIZE))).collect()
}

impl<D: BlockDevice> Volume for UnaFsHeld<'_, D> {
    type Error = FileSystemError;

    fn list(&mut self, dir: &str) -> Result<Vec<Entry>, FileSystemError> {
        let id = self.fs.resolve_path(dir)?;
        let mut out = Vec::new();
        for e in self.fs.ls(id)? {
            let k = kind(e.kind);
            let size = if k == Kind::File { self.fs.read_inode(e.inode_id).map(|i| i.size).unwrap_or(0) } else { 0 };
            out.push(Entry { name: e.name, kind: k, size });
        }
        Ok(out)
    }

    fn stat(&mut self, path: &str) -> Option<Stat> {
        let id = self.fs.resolve_path(path).ok()?;
        let i = self.fs.read_inode(id).ok()?;
        let k = kind(i.kind);
        Some(Stat { kind: k, size: if k == Kind::File { i.size } else { 0 } })
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let id = self.fs.resolve_path(path).ok()?;
        let size = self.fs.read_inode(id).ok()?.size;
        self.fs.read_data(id, 0, size).ok()
    }
}

impl<D: BlockDevice> Held for UnaFsHeld<'_, D> {
    /// The directory alone, no file's inode read.
    fn names(&mut self, dir: &str) -> Result<Vec<String>, Self::Error> {
        let id = self.fs.resolve_path(dir)?;
        Ok(self.fs.ls(id)?.into_iter().map(|e| e.name).collect())
    }
    fn facts(&mut self, path: &str) -> Option<Facts> {
        let id = self.fs.resolve_path(path).ok()?;
        let ino = self.fs.read_inode(id).ok()?;
        let mut own = runs_of(&ino.chunks);
        for ext in ino.large_attributes.values() {
            own.extend(runs_of(ext));
        }
        if let Some(pb) = self.fs.inode_block(id) {
            own.push((pb, 1));
        }
        let versions = decode_ring(&ino.versions)
            .unwrap_or_default()
            .into_iter()
            .map(|e| Version { seq: e.seq, mtime: e.mtime, size: e.size, kept: e.kept, runs: runs_of(&e.extents) })
            .collect();
        let trashed_at = match self.fs.get_attribute(id, una_abi::ATTR_KEY_TRASH_TIME) {
            Ok(Some(AttributeValue::Int(t))) if t > 0 => Some(t as u64),
            _ => None,
        };
        Some(Facts {
            id,
            kind: kind(ino.kind),
            mtime: ino.mtime,
            size: ino.size,
            own: Blocks::Runs(own),
            versions,
            trashed_at,
            link_id: None,
        })
    }

    fn totals(&mut self) -> Option<Totals> {
        Some(Totals { block_count: self.fs.superblock.block_count, free: self.fs.free_blocks(), reserve: self.fs.reserve_blocks() })
    }

    fn costs(&self) -> Costs {
        UNAFS_COSTS
    }

    /// Each snapshot's DATA reach (live extents and large attributes of every object it can see).
    fn snapshots(&mut self) -> Vec<SnapReach> {
        let Ok(index) = self.fs.snapshot_index() else { return Vec::new() };
        let mut out = Vec::new();
        for e in index {
            let mut runs = Vec::new();
            if let Ok(mut view) = self.fs.open_snapshot(e.generation) {
                let mut stack: Vec<u64> = match view.resolve_path("/") {
                    Ok(r) => alloc::vec![r],
                    Err(_) => Vec::new(),
                };
                let mut guard = 0usize;
                while let Some(d) = stack.pop() {
                    guard += 1;
                    if guard > 1_000_000 {
                        break;
                    }
                    if let Ok(i) = view.read_inode(d) {
                        runs.extend(runs_of(&i.chunks));
                        for ext in i.large_attributes.values() {
                            runs.extend(runs_of(ext));
                        }
                        if i.kind == FileKind::Directory {
                            if let Ok(kids) = view.ls(d) {
                                stack.extend(kids.into_iter().map(|k| k.inode_id));
                            }
                        }
                    }
                }
            }
            out.push(SnapReach { generation: e.generation, name: e.name, timestamp: e.timestamp, runs });
        }
        out
    }

    fn meta_min(&mut self) -> u64 {
        self.fs.map_block_total()
    }

    fn homes(&mut self) -> Vec<String> {
        let Ok(h) = self.fs.resolve_path("/home") else { return Vec::new() };
        let Ok(list) = self.fs.ls(h) else { return Vec::new() };
        list.into_iter().filter(|e| e.kind == FileKind::Directory).map(|e| matrix_core::join("/home", &e.name)).collect()
    }
}
