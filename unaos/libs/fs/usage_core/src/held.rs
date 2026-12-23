// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE WALK SEAM. CHARTER: Amber Bytes — shared-core (R139). [`Held`] EXTENDS matrix_core's one
//! [`Volume`](matrix_core::Volume) seam (list / stat / read): the usage view walks the same seam the Finder lists,
//! and asks each entry the one thing a file list does not show — the blocks it actually holds on the volume.
//!
//! Units: every count is in the volume's own allocation unit ([`Costs::unit`] bytes): 4096 on UnaFS, 512 for a
//! host's `st_blocks`. Facts of the FILE SYSTEM (what one more file costs, the margin the file system's own write
//! check adds) arrive through [`Costs`], never as constants of this crate (R4 of the AMBERUSAGE measure).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use matrix_core::{Entry, Kind, Stat, Volume, join};

/// The blocks an entry holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocks {
    /// Physical runs `(first block, length)`: the volume can say WHICH blocks, so a block two holders share is seen
    /// once (UnaFS: the live extents, the large attributes and the inode block).
    Runs(Vec<(u64, u64)>),
    /// Only a count (a host's `st_blocks`): sharing below the file is invisible; hard links are deduplicated by
    /// [`Facts::link_id`].
    Count(u64),
}

impl Blocks {
    /// How many blocks, counting a block once per run that names it.
    pub fn count(&self) -> u64 {
        match self {
            Blocks::Runs(r) => r.iter().fold(0u64, |a, &(_, n)| a.saturating_add(n)),
            Blocks::Count(n) => *n,
        }
    }
}

/// One kept version of a file (UnaFS FILEVERSIONS: the old extent list, kept instead of reclaimed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// The volume-wide capture number: the file system drops the LOWEST first.
    pub seq: u64,
    /// The replaced contents' modification time (unix seconds).
    pub mtime: u64,
    /// The replaced contents' size in bytes.
    pub size: u64,
    /// What the file system recorded as this version's cost when it was captured.
    pub kept: u64,
    /// The blocks this version references.
    pub runs: Vec<(u64, u64)>,
}

/// One entry's facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The object's identity on the volume (an inode id).
    pub id: u64,
    pub kind: Kind,
    /// Last change of the contents (unix seconds; 0 = unknown).
    pub mtime: u64,
    /// Logical size in bytes (what a file list shows).
    pub size: u64,
    /// What it holds itself: for a directory, its OWN listing storage, never its children.
    pub own: Blocks,
    /// Its kept versions, oldest first.
    pub versions: Vec<Version>,
    /// When it was moved to the Trash (`una:trash-time`), if it was.
    pub trashed_at: Option<u64>,
    /// Set when the object has more than one name (a host hard link): counted once per id.
    pub link_id: Option<u64>,
}

/// The volume's totals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Totals {
    /// Every block of the volume.
    pub block_count: u64,
    /// Blocks a new file's contents may use now (UnaFS `free_blocks()`: the safety reserve excluded).
    pub free: u64,
    /// Blocks held back for the file system's own safety (UnaFS's metadata reserve, BP-storage-25).
    pub reserve: u64,
}

/// What the file system charges, in its own unit: the fit check's leaf owns it (STRIAEXPORT-FIT SR1459).
pub use fit_core::Costs;

/// A snapshot's reach: the DATA blocks its files reference (its pinned metadata is not readable through the
/// UnaFS pub API at this cut: the AMBERUSAGE design's S1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapReach {
    pub generation: u64,
    pub name: String,
    pub timestamp: u64,
    pub runs: Vec<(u64, u64)>,
}

/// THE WALK SEAM: matrix_core's [`Volume`] plus what a usage view needs.
pub trait Held: Volume {
    /// The names in `dir`, in [`Volume::list`]'s order: all the walk wants of a listing, for it asks each entry's
    /// [`Held::facts`] itself. A volume whose listing looks at every entry for its size says only the names here, so
    /// nothing is looked at twice (WALK-STAT-ONCE, LEDGER SR1827).
    fn names(&mut self, dir: &str) -> Result<Vec<String>, Self::Error> {
        Ok(self.list(dir)?.into_iter().map(|e| e.name).collect())
    }
    /// `path`'s facts, without following a link; `None` when it cannot be read.
    fn facts(&mut self, path: &str) -> Option<Facts>;
    /// The volume's totals, when the platform can read them (`None`: "This computer's free space was not read").
    fn totals(&mut self) -> Option<Totals>;
    /// What the file system charges.
    fn costs(&self) -> Costs;
    /// The volume's snapshots (none by default).
    fn snapshots(&mut self) -> Vec<SnapReach> {
        Vec::new()
    }
    /// Blocks the file system's own structures hold at least (a lower bound the model checks its remainder against).
    fn meta_min(&mut self) -> u64 {
        0
    }
    /// The homes whose Trash (`trash_core::trash_dir`) is shown as the Trash.
    fn homes(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// One fixture row.
#[derive(Clone, Debug)]
struct Row {
    path: String,
    facts: Facts,
}

/// The fixture [`Held`]: rows of `(path, facts)` in the volume's own namespace (absolute: `/home/a/x`), parents
/// implied, like matrix_core's `MemVolume`. Present in the core (not behind `cfg(test)`) so a host KAT and a ring-3
/// witness prove the same walk, and so a test can build a million-entry volume without a disk.
pub struct MemHeld {
    rows: Vec<Row>,
    index: BTreeMap<String, usize>,
    children: BTreeMap<String, Vec<usize>>,
    pub totals: Option<Totals>,
    pub costs: Costs,
    pub snaps: Vec<SnapReach>,
    pub meta: u64,
    pub home_list: Vec<String>,
    next_id: u64,
}

impl MemHeld {
    pub fn new(costs: Costs) -> MemHeld {
        MemHeld {
            rows: Vec::new(),
            index: BTreeMap::new(),
            children: BTreeMap::new(),
            totals: None,
            costs,
            snaps: Vec::new(),
            meta: 0,
            home_list: Vec::new(),
            next_id: 1,
        }
    }

    fn norm(path: &str) -> String {
        let p = path.trim_end_matches('/');
        let mut s = String::from("/");
        s.push_str(p.trim_start_matches('/'));
        s
    }

    fn parent_of(p: &str) -> String {
        match p.rsplit_once('/') {
            Some(("", _)) | None => String::from("/"),
            Some((a, _)) => String::from(a),
        }
    }

    fn ensure_dir(&mut self, p: &str) {
        if p == "/" || self.index.contains_key(p) {
            return;
        }
        let parent = Self::parent_of(p);
        self.ensure_dir(&parent);
        let id = self.next_id;
        self.next_id += 1;
        let facts = Facts {
            id,
            kind: Kind::Dir,
            mtime: 0,
            size: 0,
            own: Blocks::Count(0),
            versions: Vec::new(),
            trashed_at: None,
            link_id: None,
        };
        self.push(String::from(p), facts);
    }

    fn push(&mut self, p: String, facts: Facts) {
        let parent = Self::parent_of(&p);
        let i = self.rows.len();
        self.rows.push(Row { path: p.clone(), facts });
        self.index.insert(p, i);
        self.children.entry(parent).or_default().push(i);
    }

    /// Add (or replace the facts of) an entry; its parent directories are implied with no blocks of their own.
    /// `facts.id` 0 is replaced by a fresh id.
    pub fn put(&mut self, path: &str, mut facts: Facts) -> &mut MemHeld {
        let p = Self::norm(path);
        if facts.id == 0 {
            facts.id = self.next_id;
            self.next_id += 1;
        }
        if let Some(&i) = self.index.get(&p) {
            self.rows[i].facts = facts;
            return self;
        }
        let parent = Self::parent_of(&p);
        self.ensure_dir(&parent);
        self.push(p, facts);
        self
    }

    /// A file of `blocks` blocks in one run starting at `first`, modified at `mtime`, `size` bytes.
    pub fn file(&mut self, path: &str, first: u64, blocks: u64, size: u64, mtime: u64) -> &mut MemHeld {
        let runs = if blocks == 0 { Vec::new() } else { alloc::vec![(first, blocks)] };
        self.put(path, Facts {
            id: 0,
            kind: Kind::File,
            mtime,
            size,
            own: Blocks::Runs(runs),
            versions: Vec::new(),
            trashed_at: None,
            link_id: None,
        })
    }

    /// A file counted only (no runs), the host's shape.
    pub fn counted(&mut self, path: &str, blocks: u64, size: u64, mtime: u64) -> &mut MemHeld {
        self.put(path, Facts {
            id: 0,
            kind: Kind::File,
            mtime,
            size,
            own: Blocks::Count(blocks),
            versions: Vec::new(),
            trashed_at: None,
            link_id: None,
        })
    }

    /// The facts at `path`, to edit in place (a test adds versions or a trash time this way).
    pub fn facts_mut(&mut self, path: &str) -> Option<&mut Facts> {
        let p = Self::norm(path);
        let i = *self.index.get(&p)?;
        Some(&mut self.rows[i].facts)
    }

    /// How many entries the fixture holds.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl Volume for MemHeld {
    type Error = ();

    fn list(&mut self, dir: &str) -> Result<Vec<Entry>, ()> {
        let p = Self::norm(dir);
        if p != "/" {
            match self.index.get(&p) {
                Some(&i) if self.rows[i].facts.kind == Kind::Dir => {}
                _ => return Err(()),
            }
        }
        let Some(kids) = self.children.get(&p) else { return Ok(Vec::new()) };
        Ok(kids
            .iter()
            .map(|&i| {
                let r = &self.rows[i];
                let name = String::from(r.path.rsplit('/').next().unwrap_or(""));
                Entry { name, kind: r.facts.kind, size: if r.facts.kind == Kind::File { r.facts.size } else { 0 } }
            })
            .collect())
    }

    fn stat(&mut self, path: &str) -> Option<Stat> {
        let p = Self::norm(path);
        if p == "/" {
            return Some(Stat { kind: Kind::Dir, size: 0 });
        }
        let r = &self.rows[*self.index.get(&p)?];
        Some(Stat { kind: r.facts.kind, size: r.facts.size })
    }

    fn read(&mut self, _path: &str) -> Option<Vec<u8>> {
        None
    }
}

impl Held for MemHeld {
    fn facts(&mut self, path: &str) -> Option<Facts> {
        let p = Self::norm(path);
        if p == "/" {
            return Some(Facts {
                id: 0,
                kind: Kind::Dir,
                mtime: 0,
                size: 0,
                own: Blocks::Count(0),
                versions: Vec::new(),
                trashed_at: None,
                link_id: None,
            });
        }
        Some(self.rows[*self.index.get(&p)?].facts.clone())
    }
    fn totals(&mut self) -> Option<Totals> {
        self.totals
    }
    fn costs(&self) -> Costs {
        self.costs
    }
    fn snapshots(&mut self) -> Vec<SnapReach> {
        self.snaps.clone()
    }
    fn meta_min(&mut self) -> u64 {
        self.meta
    }
    fn homes(&mut self) -> Vec<String> {
        self.home_list.clone()
    }
}

/// `name` in `dir`, the one joiner (matrix_core's).
pub fn child(dir: &str, name: &str) -> String {
    join(dir, name)
}
