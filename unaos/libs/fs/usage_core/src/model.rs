// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE USAGE MODEL. CHARTER: Amber Bytes — shared-core (R139).
//!
//! **Attribution, exact and stated.** Every physical block is attributed ONCE, to the first holder in this order:
//! an entry's own live blocks (the walk visits a directory before its children, children in the volume's order), then
//! that file's kept versions newest first, then the snapshots, lowest generation first. UnaFS shares a block only
//! between one file, its own versions and snapshots (no reflink: measured at 99a98dab6), so "first holder" is "the
//! live file when it still holds the block, else its newest version that does, else the oldest snapshot".
//!
//! **The parts sum to the volume.** With the volume's totals: files + kept versions + the Trash + snapshots + the
//! file system's own share + held back for safety + free = every block, where the file system's own share is
//! `used - attributed` and `used = block_count - free - reserve`. [`Parts::exact`] says whether that holds as an
//! equality: it does not when the volume is inside its safety reserve (UnaFS's `free_blocks()` then reads 0, so the
//! true free count is not readable), and the model says so rather than claiming it.
//!
//! **Budget.** The walk counts every entry (every sum is exact) but RETAINS at most `top_n` children per folder and
//! `max_depth` levels; the rest of a folder is one "everything else" node whose size is the exact sum. A limit is
//! refused BEFORE the model allocates past it ([`Refusal::Budget`]). Which children are kept does not depend on when the
//! walk met them: a folder lets go of its smallest as it goes, and its three largest ([`Node::largest`]) are taken over
//! every child, kept or not (WALK-LARGEST, LEDGER SR1826).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use matrix_core::Kind;

use crate::class::{Class, class_of};
use crate::held::{Blocks, Costs, Held, Totals, Version, child};

/// Who is asking (R141): only a PERSON is ever offered the removal of kept versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// A person's own direct action (a save, a copy they started).
    Person,
    /// A job running without a person at the controls.
    Unattended,
    /// A system store (settings, the users table).
    System,
}

/// The walk's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Entries the walk may visit.
    pub max_entries: u64,
    /// Nodes the model may retain.
    pub max_nodes: usize,
    /// Children retained per folder (the rest is one "everything else" node).
    pub top_n: usize,
    /// Levels retained below the walk's root.
    pub max_depth: usize,
    /// Levels the walk may descend at all (a deeper tree is refused, never silently cut).
    pub max_walk_depth: usize,
    /// Bytes of block bitmap (attribution + snapshot reach) the walk may allocate.
    pub max_bitmap_bytes: u64,
    /// Files with kept versions, and Trash items, remembered for the candidates.
    pub max_listed: usize,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget {
            max_entries: 2_000_000,
            max_nodes: 20_000,
            top_n: 64,
            max_depth: 8,
            max_walk_depth: 256,
            max_bitmap_bytes: 64 << 20,
            max_listed: 4096,
        }
    }
}

/// What the caller decides (never a constant of the core): the clock, and what "large and old" means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Now, in unix seconds.
    pub now: u64,
    /// A file not changed for this many days is "old" (None: no large-old candidates).
    pub old_days: Option<u64>,
    /// ... and holds at least this many blocks.
    pub old_min_blocks: u64,
    /// The walk's root is the whole volume (the parts are computed only then).
    pub whole_volume: bool,
}

/// Why a walk was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A limit of the [`Budget`] would be passed: what, how far the walk got, the limit.
    Budget { what: &'static str, seen: u64, limit: u64 },
    /// The walk's root cannot be read.
    Walk(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Dir,
    File,
    Link,
    Other,
    /// Everything past the folder's retained children: `count` entries.
    Rest { count: u64 },
}

/// A kept version as the model shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionView {
    pub seq: u64,
    pub mtime: u64,
    pub size: u64,
    pub kept: u64,
    /// Blocks attributed to this version (held by no newer holder of the file).
    pub only: u64,
}

/// One retained node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub kind: NodeKind,
    pub class: Class,
    pub id: u64,
    pub mtime: u64,
    pub size: u64,
    /// Blocks attributed to the entry itself (live contents, its own record).
    pub own: u64,
    /// Blocks attributed to its versions (a file) or to every version below it (a folder), the Trash excluded.
    pub vers: u64,
    /// Blocks of the Trash at or below it.
    pub trash_b: u64,
    /// Everything at or below it: own + its versions + its children.
    pub blocks: u64,
    /// Entries at or below it (itself included).
    pub items: u64,
    /// The oldest and newest change of a file at or below it (unix seconds; 0 = none known).
    pub oldest: u64,
    pub newest: u64,
    /// Inside a Trash folder (or the Trash folder itself).
    pub in_trash: bool,
    /// The Trash folder of a home.
    pub is_trash: bool,
    pub trashed_at: Option<u64>,
    pub versions: Vec<VersionView>,
    pub children: Vec<usize>,
    /// The [`LARGEST`] largest of everything directly in it, whether kept as a node or not.
    pub largest: Vec<Large>,
    /// It is a file of several names, or has one in it: what goes with one of them only a walk can say (MATRIX-TRASH-BYSIZE, LEDGER SR1857).
    pub linked: bool,
    /// `oldest` or `newest` may be of something that has left "everything else" since: not to be said.
    pub undated: bool,
    pub parent: Option<usize>,
}

/// How many of a folder's largest are named.
pub const LARGEST: usize = 3;

/// One of a folder's largest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Large {
    pub name: String,
    pub blocks: u64,
    pub is_trash: bool,
}

/// Put `name` among `top`, largest first and then by name, if it is one of the [`LARGEST`]: true when it is.
pub(crate) fn rank(top: &mut Vec<Large>, name: &str, blocks: u64, is_trash: bool) -> bool {
    let at = top.partition_point(|l| l.blocks > blocks || (l.blocks == blocks && l.name.as_str() < name));
    if at < LARGEST {
        top.truncate(LARGEST - 1);
        top.insert(at, Large { name: String::from(name), blocks, is_trash });
    }
    at < LARGEST
}

/// A file with kept versions (the plan simulates removals on these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VFile {
    pub path: String,
    pub id: u64,
    pub mtime: u64,
    pub size: u64,
    pub live: Vec<(u64, u64)>,
    pub versions: Vec<Version>,
}

/// One item in a Trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashItem {
    pub path: String,
    pub home: String,
    pub blocks: u64,
    pub trashed_at: Option<u64>,
    pub mtime: u64,
}

/// A home's Trash folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashDir {
    pub home: String,
    pub path: String,
    /// Everything in it, the folder's own record included.
    pub blocks: u64,
    /// The folder's own record (kept when the Trash is emptied).
    pub own: u64,
}

/// A large file not changed for a long time (the caller's thresholds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldFile {
    pub path: String,
    pub id: u64,
    /// What removing it returns: its own blocks and its versions'.
    pub blocks: u64,
    pub mtime: u64,
    pub size: u64,
    pub runs: Vec<(u64, u64)>,
    pub versions: usize,
}

/// A snapshot as the model shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapView {
    pub generation: u64,
    pub name: String,
    pub timestamp: u64,
    /// Data blocks only this snapshot (and no live file, version or earlier snapshot) reaches.
    pub only: u64,
}

/// The volume's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub block_count: u64,
    pub files: u64,
    pub versions: u64,
    pub trash: u64,
    pub snapshots: u64,
    /// The file system's own share (`used - attributed`), snapshot-pinned metadata included.
    pub overhead: u64,
    pub reserve: u64,
    pub free: u64,
    pub used: u64,
    pub attributed: u64,
    /// The file system's own structures hold at least this (the adapter's lower bound).
    pub meta_min: u64,
    /// The volume is inside its safety reserve: its free count is not readable exactly.
    pub at_reserve: bool,
    /// The identity holds as an equality and the own share is at least `meta_min`.
    pub exact: bool,
}

impl Parts {
    /// Files + versions + Trash + snapshots + own share + reserve + free.
    pub fn sum(&self) -> u64 {
        self.files + self.versions + self.trash + self.snapshots + self.overhead + self.reserve + self.free
    }
}

/// The model.
#[derive(Clone, Debug)]
pub struct Usage {
    pub nodes: Vec<Node>,
    pub root: usize,
    pub costs: Costs,
    pub totals: Option<Totals>,
    pub parts: Option<Parts>,
    pub vfiles: Vec<VFile>,
    pub trash_items: Vec<TrashItem>,
    /// The Trash folders found.
    pub trash_dirs: Vec<TrashDir>,
    pub old: Vec<OldFile>,
    pub snaps: Vec<SnapView>,
    /// Snapshot data reach (sorted, merged runs): a candidate touching it frees nothing while the snapshot stays.
    pub pinned: Vec<(u64, u64)>,
    /// Entries visited.
    pub entries: u64,
    /// Entries whose facts could not be read (skipped, counted).
    pub unreadable: u64,
    /// Remembered lists that hit `max_listed` (the candidates then say they are not the whole list).
    pub listed_truncated: bool,
    pub config: Config,
    /// Slots of `nodes` that what has left the tree left ([`crate::mend`]).
    pub(crate) free: Vec<usize>,
    /// The folders to be put in order once several things have moved ([`Usage::moved_all`]).
    pub(crate) late: Option<BTreeSet<usize>>,
}

/// A growable block bitmap with a byte limit.
struct Bits {
    words: Vec<u64>,
    limit: u64,
}

impl Bits {
    fn new(limit: u64) -> Bits {
        Bits { words: Vec::new(), limit }
    }
    fn reserve_for(&mut self, block: u64) -> Result<(), Refusal> {
        let need = (block / 64 + 1) as usize;
        if need > self.words.len() {
            let bytes = (need as u64).saturating_mul(8);
            if bytes > self.limit {
                return Err(Refusal::Budget { what: "block bitmap bytes", seen: bytes, limit: self.limit });
            }
            self.words.resize(need, 0);
        }
        Ok(())
    }
    /// Set `b`; true when it was clear.
    fn set(&mut self, b: u64) -> Result<bool, Refusal> {
        self.reserve_for(b)?;
        let (w, m) = ((b / 64) as usize, 1u64 << (b % 64));
        let was = self.words[w] & m == 0;
        self.words[w] |= m;
        Ok(was)
    }
}

/// What a walked entry returns to its parent.
struct Sum {
    oldest: u64,
    newest: u64,
    blocks: u64,
    vers: u64,
    trash_b: u64,
    items: u64,
    linked: bool,
    node: Option<usize>,
}

/// What a walk has counted of one folder that lies directly in the one it walks (BROWSER-CARD-BIG, LEDGER SR1828). While
/// it is under way every figure is of what was met so far: none ever goes down, none passes the final one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Entries at or below it, itself included.
    pub items: u64,
    pub blocks: u64,
    /// The largest of what is directly in it and wholly counted.
    pub largest: Vec<Large>,
    /// The oldest and newest change of a file below it; only once it is done.
    pub changed: (u64, u64),
    /// All of it is counted.
    pub done: bool,
}

/// How many entries a watched walk visits between two words about the folder it is in.
pub const SAY_EVERY: u64 = 1024;

/// What a face keeps of a walk under way ([`build_watched`]'s words): the folder being counted and the finished ones, at
/// most [`Count::most`] of them.
#[derive(Clone, Debug)]
pub struct Count {
    pub costs: Costs,
    pub config: Config,
    /// The walk ended before its end (a limit): what is here is all there will be.
    pub stopped: bool,
    pub most: usize,
    under_way: Option<(String, Tally)>,
    done: BTreeMap<String, Tally>,
}

impl Count {
    pub fn new(costs: Costs, config: Config) -> Count {
        Count { costs, config, stopped: false, most: Budget::default().max_listed, under_way: None, done: BTreeMap::new() }
    }
    /// The walk says `t` of the folder at `path`.
    pub fn note(&mut self, path: &str, t: &Tally) {
        if !t.done {
            self.under_way = Some((String::from(path), t.clone()));
            return;
        }
        self.under_way = self.under_way.take().filter(|u| u.0 != path);
        if self.done.len() < self.most {
            self.done.insert(String::from(path), t.clone());
        }
    }
    /// Take over all that `newer` holds, leaving it empty.
    pub fn take(&mut self, newer: &mut Count) {
        if newer.under_way.is_some() || !newer.done.is_empty() {
            self.under_way = newer.under_way.take();
        }
        for (p, t) in core::mem::take(&mut newer.done) {
            if self.done.len() < self.most {
                self.done.insert(p, t);
            }
        }
    }
    /// What is counted of the folder at `path`.
    pub fn of(&self, path: &str) -> Option<&Tally> {
        self.done.get(path).or_else(|| self.under_way.as_ref().filter(|u| u.0 == path).map(|u| &u.1))
    }
}

/// What a folder's children past the kept ones come to.
#[derive(Default)]
struct Rest {
    blocks: u64,
    items: u64,
    vers: u64,
    trash_b: u64,
    oldest: u64,
    newest: u64,
    linked: bool,
}

impl Rest {
    fn add(&mut self, blocks: u64, items: u64, vers: u64, trash_b: u64, changed: (u64, u64), linked: bool) {
        self.linked |= linked;
        self.blocks += blocks;
        self.items += items;
        self.vers += vers;
        self.trash_b += trash_b;
        span(&mut self.oldest, &mut self.newest, changed);
    }
}

/// Widen `oldest..newest` (0: none known) to take in `changed`.
pub(crate) fn span(oldest: &mut u64, newest: &mut u64, changed: (u64, u64)) {
    if changed.0 > 0 && (*oldest == 0 || changed.0 < *oldest) {
        *oldest = changed.0;
    }
    *newest = (*newest).max(changed.1);
}

/// Who is told, as the walk goes, what is counted of the folder it is in.
type Watch<'b> = &'b mut dyn FnMut(&str, &Tally);

struct Walker<'b> {
    budget: &'b Budget,
    watch: Option<Watch<'b>>,
    /// Watched: the folder directly in the root that the walk is in, its count so far, and the walk's own figures
    /// (`met`, `held`) when it went in.
    under: Option<(String, Tally, u64, u64)>,
    /// Entries read, and the blocks attributed to them.
    met: u64,
    held: u64,
    config: Config,
    nodes: Vec<Node>,
    free_slots: Vec<usize>,
    live: usize,
    /// The largest folder that was closed for want of room, and when to look for others again.
    bar: Option<u64>,
    thin_again: u64,
    bits: Bits,
    links: BTreeSet<u64>,
    trash_dirs: BTreeMap<String, String>,
    found_trash: Vec<TrashDir>,
    vfiles: Vec<VFile>,
    trash_items: Vec<TrashItem>,
    old: Vec<OldFile>,
    entries: u64,
    unreadable: u64,
    truncated: bool,
    files_b: u64,
    vers_b: u64,
    trash_total: u64,
}

impl Walker<'_> {
    /// Tell the watcher where the folder under way stands.
    fn say(&mut self) {
        if let (Some(w), Some((path, t, met, held))) = (&mut self.watch, &mut self.under) {
            (t.items, t.blocks) = (self.met - *met, self.held - *held);
            w(path, t);
        }
    }

    fn alloc(&mut self, n: Node) -> Option<usize> {
        if self.live >= self.budget.max_nodes && self.entries >= self.thin_again {
            self.close_smallest(self.budget.max_nodes / 2);
            // Where nothing was left to close, it is not looked for at every entry.
            self.thin_again = self.entries + if self.live >= self.budget.max_nodes { self.budget.max_nodes as u64 / 4 } else { 0 };
        }
        if self.live >= self.budget.max_nodes {
            return None;
        }
        Some(self.slot(n))
    }

    fn slot(&mut self, n: Node) -> usize {
        self.live += 1;
        match self.free_slots.pop() {
            Some(i) => {
                self.nodes[i] = n;
                i
            }
            None => {
                self.nodes.push(n);
                self.nodes.len() - 1
            }
        }
    }

    /// The "everything else" of the folder `me` at `path`. Always allowed: it stands for nodes, never adds detail.
    fn rest_node(&mut self, path: &str, in_trash: bool, me: usize, rest: Rest) -> usize {
        self.slot(Node {
            path: child(path, "\u{2026}"),
            kind: NodeKind::Rest { count: rest.items },
            class: if in_trash { Class::Trash } else { Class::Smaller },
            vers: rest.vers,
            trash_b: rest.trash_b,
            blocks: rest.blocks,
            items: rest.items,
            oldest: rest.oldest,
            newest: rest.newest,
            in_trash,
            linked: rest.linked,
            parent: Some(me),
            ..unreachable_node()
        })
    }

    /// BYSIZE-NODES-EVEN (LEDGER SR1923): the limit of kept parts is reached. What is inside the smallest finished folders goes under their
    /// "everything else", until no more than `to` are kept. [`Walker::bar`] is then the largest folder closed so.
    fn close_smallest(&mut self, to: usize) {
        // A folder has its children only once it is finished. What is in a folder is no larger, and goes before it.
        let mut dirs: Vec<(u64, core::cmp::Reverse<usize>, usize)> = (0..self.nodes.len()).filter(|&i| self.opened(i)).map(|i| (self.nodes[i].blocks, core::cmp::Reverse(self.nodes[i].path.len()), i)).collect();
        dirs.sort();
        for (blocks, _, i) in dirs {
            if self.live <= to {
                break;
            }
            self.close(i);
            self.bar = self.bar.max(Some(blocks));
        }
    }

    /// Something in folder `i` is kept one by one.
    fn opened(&self, i: usize) -> bool {
        self.nodes[i].children.iter().any(|&c| !matches!(self.nodes[c].kind, NodeKind::Rest { .. }))
    }

    /// All that is in folder `i` under its "everything else"; its own figures, its largest among them, stay.
    fn close(&mut self, i: usize) {
        let mut rest = Rest::default();
        for c in core::mem::take(&mut self.nodes[i].children) {
            let n = &self.nodes[c];
            rest.add(n.blocks, n.items, n.vers, n.trash_b, (n.oldest, n.newest), n.linked);
            self.release(c);
        }
        let (path, in_trash) = (self.nodes[i].path.clone(), self.nodes[i].in_trash);
        let r = self.rest_node(&path, in_trash, i, rest);
        self.nodes[i].children = alloc::vec![r];
    }

    /// The walk is over: one bound for all of the tree. No folder that is not larger than one that was closed stays open, but the `root`.
    fn even(&mut self, root: usize) {
        let Some(bar) = self.bar else { return };
        let mut small: Vec<(core::cmp::Reverse<usize>, usize)> = (0..self.nodes.len()).filter(|&i| i != root && self.nodes[i].blocks <= bar && self.opened(i)).map(|i| (core::cmp::Reverse(self.nodes[i].path.len()), i)).collect();
        small.sort();
        for (_, i) in small {
            if self.opened(i) {
                self.close(i);
            }
        }
    }

    fn release(&mut self, i: usize) {
        let kids = core::mem::take(&mut self.nodes[i].children);
        for k in kids {
            self.release(k);
        }
        self.nodes[i].name = String::new();
        self.nodes[i].path = String::new();
        self.nodes[i].versions = Vec::new();
        self.nodes[i].largest = Vec::new();
        self.live -= 1;
        self.free_slots.push(i);
    }

    /// Keep the `n` largest of `kept` (then by name) and let the others go into `rest`.
    fn keep(&mut self, kept: &mut Vec<(u64, String, usize)>, n: usize, rest: &mut Rest) {
        kept.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, _, i) in kept.drain(n.min(kept.len())..) {
            let nd = &self.nodes[i];
            rest.add(nd.blocks, nd.items, nd.vers, nd.trash_b, (nd.oldest, nd.newest), nd.linked);
            self.release(i);
        }
    }

    /// Attribute `blocks`: how many were not attributed before.
    fn attribute(&mut self, blocks: &Blocks, link: Option<u64>) -> Result<u64, Refusal> {
        match blocks {
            Blocks::Runs(runs) => {
                let mut n = 0u64;
                for &(s, l) in runs {
                    for b in s..s.saturating_add(l) {
                        if self.bits.set(b)? {
                            n += 1;
                        }
                    }
                }
                Ok(n)
            }
            Blocks::Count(c) => match link {
                Some(id) if !self.links.insert(id) => Ok(0),
                _ => Ok(*c),
            },
        }
    }

    fn walk<H: Held>(&mut self, vol: &mut H, path: &str, name: &str, depth: usize, in_trash: bool) -> Result<Option<Sum>, Refusal> {
        if depth > self.budget.max_walk_depth {
            return Err(Refusal::Budget { what: "folder depth", seen: depth as u64, limit: self.budget.max_walk_depth as u64 });
        }
        // A watched walk counts up to the limit and stops there (its watcher has the figures so far); an unwatched one is
        // refused by the listing that would pass it, below.
        if self.watch.is_some() && self.entries >= self.budget.max_entries {
            self.say();
            return Err(Refusal::Budget { what: "entries", seen: self.entries + 1, limit: self.budget.max_entries });
        }
        self.entries += 1;
        if self.entries % SAY_EVERY == 0 {
            self.say();
        }
        let Some(f) = vol.facts(path) else {
            if depth == 0 {
                return Err(Refusal::Walk(String::from(path)));
            }
            self.unreadable += 1;
            return Ok(None);
        };
        let is_trash = self.trash_dirs.contains_key(path);
        let in_trash = in_trash || is_trash;
        let own = self.attribute(&f.own, f.link_id)?;
        // Versions, newest first.
        let mut views: Vec<VersionView> = Vec::with_capacity(f.versions.len());
        let mut vers = 0u64;
        for v in f.versions.iter().rev() {
            let only = self.attribute(&Blocks::Runs(v.runs.clone()), None)?;
            vers += only;
            views.push(VersionView { seq: v.seq, mtime: v.mtime, size: v.size, kept: v.kept, only });
        }
        views.reverse();
        if self.watch.is_some() && depth == 1 && f.kind == Kind::Dir {
            self.under = Some((String::from(path), Tally::default(), self.met, self.held));
        }
        self.met += 1;
        self.held += own + vers;
        let kind = match f.kind {
            Kind::Dir => NodeKind::Dir,
            Kind::File => NodeKind::File,
            Kind::Symlink => NodeKind::Link,
            Kind::Other => NodeKind::Other,
        };
        let known = f.kind == Kind::File && f.mtime > 0;
        let mut sum = Sum { oldest: if known { f.mtime } else { 0 }, newest: if known { f.mtime } else { 0 }, blocks: own + vers, vers: if in_trash { 0 } else { vers }, trash_b: 0, items: 1, linked: f.link_id.is_some(), node: None };
        let retained_here = depth <= self.budget.max_depth;
        let node = if retained_here {
            self.alloc(Node {
                name: String::from(name),
                path: String::from(path),
                kind,
                class: if is_trash { Class::Trash } else { class_of(path, name, f.kind) },
                id: f.id,
                mtime: f.mtime,
                size: f.size,
                own,
                vers: sum.vers,
                trash_b: 0,
                blocks: 0,
                items: 1,
                oldest: 0,
                newest: 0,
                in_trash,
                is_trash,
                trashed_at: f.trashed_at,
                versions: views,
                children: Vec::new(),
                largest: Vec::new(),
                linked: false,
                undated: false,
                parent: None,
            })
        } else {
            None
        };
        if in_trash {
            self.trash_total += own + vers;
        } else {
            self.files_b += own;
            self.vers_b += vers;
        }
        if f.kind == Kind::File && !in_trash {
            if !f.versions.is_empty() {
                if self.vfiles.len() < self.budget.max_listed {
                    let live = match &f.own {
                        Blocks::Runs(r) => r.clone(),
                        Blocks::Count(_) => Vec::new(),
                    };
                    self.vfiles.push(VFile { path: String::from(path), id: f.id, mtime: f.mtime, size: f.size, live, versions: f.versions.clone() });
                } else {
                    self.truncated = true;
                }
            }
            self.consider_old(path, &f, own + vers);
        }
        if f.kind == Kind::Dir {
            let mut names = vol.names(path).map_err(|_| ()).unwrap_or_default();
            names.retain(|n| !n.is_empty() && n != "." && n != "..");
            let n = names.len() as u64;
            if self.watch.is_none() && self.entries.saturating_add(n) > self.budget.max_entries {
                return Err(Refusal::Budget { what: "entries", seen: self.entries.saturating_add(n), limit: self.budget.max_entries });
            }
            let mut kept: Vec<(u64, String, usize)> = Vec::new();
            let mut rest = Rest::default();
            let mut largest = Vec::new();
            for name in names {
                let cp = child(path, &name);
                let Some(s) = self.walk(vol, &cp, &name, depth + 1, in_trash)? else { continue };
                if is_trash {
                    if self.trash_items.len() < self.budget.max_listed {
                        let (ta, mt) = match s.node {
                            Some(i) => (self.nodes[i].trashed_at, self.nodes[i].mtime),
                            None => (None, 0),
                        };
                        let home = self.trash_dirs.get(path).cloned().unwrap_or_default();
                        let (ta, mt) = if s.node.is_none() {
                            match vol.facts(&cp) {
                                Some(cf) => (cf.trashed_at, cf.mtime),
                                None => (ta, mt),
                            }
                        } else {
                            (ta, mt)
                        };
                        self.trash_items.push(TrashItem { path: cp.clone(), home, blocks: s.blocks, trashed_at: ta, mtime: mt });
                    } else {
                        self.truncated = true;
                    }
                }
                sum.blocks += s.blocks;
                sum.vers += s.vers;
                sum.trash_b += s.trash_b;
                sum.items += s.items;
                sum.linked |= s.linked;
                span(&mut sum.oldest, &mut sum.newest, (s.oldest, s.newest));
                if node.is_some() || (depth == 1 && self.under.is_some()) {
                    let new = rank(&mut largest, &name, s.blocks, self.trash_dirs.contains_key(&cp));
                    if let (true, 1, Some(u)) = (new, depth, &mut self.under) {
                        u.1.largest.clone_from(&largest);
                    }
                }
                match s.node {
                    Some(i) => {
                        kept.push((s.blocks, name, i));
                        // As it goes, not at the end: a folder of any size then holds few nodes at once, and what is
                        // kept of it is its largest, not what came first.
                        if kept.len() > 2 * self.budget.top_n {
                            self.keep(&mut kept, self.budget.top_n, &mut rest);
                        }
                    }
                    None => rest.add(s.blocks, s.items, s.vers, s.trash_b, (s.oldest, s.newest), s.linked),
                }
            }
            if is_trash {
                sum.trash_b = sum.blocks;
                let home = self.trash_dirs.get(path).cloned().unwrap_or_default();
                self.found_trash.push(TrashDir { home, path: String::from(path), blocks: sum.blocks, own: own + vers });
            }
            if let Some(me) = node {
                self.keep(&mut kept, self.budget.top_n, &mut rest);
                let mut children = Vec::new();
                for (_, _, i) in kept {
                    self.nodes[i].parent = Some(me);
                    children.push(i);
                }
                if rest.items > 0 {
                    let ri = self.rest_node(path, in_trash, me, rest);
                    children.push(ri);
                }
                self.nodes[me].children = children;
                self.nodes[me].largest = largest;
            }
            if depth == 1 {
                if let Some(u) = &mut self.under {
                    (u.1.changed, u.1.done) = ((sum.oldest, sum.newest), true);
                }
                self.say();
                self.under = None;
            }
        } else if in_trash {
            sum.trash_b = 0;
        }
        if let Some(me) = node {
            let nd = &mut self.nodes[me];
            nd.blocks = sum.blocks;
            nd.vers = sum.vers;
            nd.trash_b = sum.trash_b;
            nd.items = sum.items;
            nd.oldest = sum.oldest;
            nd.newest = sum.newest;
            nd.linked = sum.linked;
        }
        sum.node = node;
        Ok(Some(sum))
    }

    fn consider_old(&mut self, path: &str, f: &crate::held::Facts, blocks: u64) {
        let Some(days) = self.config.old_days else { return };
        if f.mtime == 0 || blocks < self.config.old_min_blocks {
            return;
        }
        if self.config.now.saturating_sub(f.mtime) < days.saturating_mul(86_400) {
            return;
        }
        let mut runs = match &f.own {
            Blocks::Runs(r) => r.clone(),
            Blocks::Count(_) => Vec::new(),
        };
        for v in &f.versions {
            runs.extend_from_slice(&v.runs);
        }
        let o = OldFile { path: String::from(path), id: f.id, blocks, mtime: f.mtime, size: f.size, runs, versions: f.versions.len() };
        let cap = self.budget.top_n.max(1);
        self.old.push(o);
        self.old.sort_by(|a, b| b.blocks.cmp(&a.blocks).then_with(|| a.path.cmp(&b.path)));
        if self.old.len() > cap {
            self.old.truncate(cap);
        }
    }
}

/// Merge runs into sorted, non-overlapping runs.
pub fn merge_runs(mut r: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    r.retain(|&(_, l)| l > 0);
    r.sort();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(r.len());
    for (s, l) in r {
        match out.last_mut() {
            Some((ps, pl)) if s <= *ps + *pl => {
                let end = (*ps + *pl).max(s + l);
                *pl = end - *ps;
            }
            _ => out.push((s, l)),
        }
    }
    out
}

/// Do `a` (any runs) and the merged runs `pinned` share a block?
pub fn touches(a: &[(u64, u64)], pinned: &[(u64, u64)]) -> bool {
    a.iter().any(|&(s, l)| {
        let i = pinned.partition_point(|&(ps, pl)| ps + pl <= s);
        pinned.get(i).is_some_and(|&(ps, _)| ps < s + l)
    })
}

/// Walk `root` on `vol` and build the model.
pub fn build<H: Held>(vol: &mut H, root: &str, budget: &Budget, config: Config) -> Result<Usage, Refusal> {
    built(vol, root, budget, config, None)
}

/// [`build`], telling `watch` as it goes what is counted of each folder directly in `root` (BROWSER-CARD-BIG SR1828): the
/// one it is in every [`SAY_EVERY`] entries, each finished one once. The model is the same; past the budget's entries it
/// counts up to the limit before it is refused.
pub fn build_watched<H: Held>(vol: &mut H, root: &str, budget: &Budget, config: Config, watch: &mut dyn FnMut(&str, &Tally)) -> Result<Usage, Refusal> {
    built(vol, root, budget, config, Some(watch))
}

fn built<'b, H: Held>(vol: &mut H, root: &str, budget: &'b Budget, config: Config, watch: Option<Watch<'b>>) -> Result<Usage, Refusal> {
    let costs = vol.costs();
    let totals = vol.totals();
    if let Some(t) = totals {
        let bytes = t.block_count.div_ceil(64).saturating_mul(8);
        if bytes > budget.max_bitmap_bytes {
            return Err(Refusal::Budget { what: "block bitmap bytes", seen: bytes, limit: budget.max_bitmap_bytes });
        }
    }
    let homes = vol.homes();
    let mut trash_dirs = BTreeMap::new();
    for h in homes {
        trash_dirs.insert(trash_core::trash_dir(&h), h);
    }
    let mut w = Walker {
        budget,
        watch,
        under: None,
        met: 0,
        held: 0,
        config,
        nodes: Vec::new(),
        free_slots: Vec::new(),
        live: 0,
        bar: None,
        thin_again: 0,
        bits: Bits::new(budget.max_bitmap_bytes),
        links: BTreeSet::new(),
        trash_dirs,
        found_trash: Vec::new(),
        vfiles: Vec::new(),
        trash_items: Vec::new(),
        old: Vec::new(),
        entries: 0,
        unreadable: 0,
        truncated: false,
        files_b: 0,
        vers_b: 0,
        trash_total: 0,
    };
    let name = root.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let top = w.walk(vol, root, name, 0, false)?;
    let root_i = match top.and_then(|s| s.node) {
        Some(i) => i,
        None => return Err(Refusal::Budget { what: "nodes", seen: 0, limit: budget.max_nodes as u64 }),
    };
    w.even(root_i);
    // Snapshots: their data reach, attributed after every live holder, lowest generation first.
    let mut snaps_in = vol.snapshots();
    snaps_in.sort_by_key(|s| s.generation);
    let mut snaps = Vec::new();
    let mut pin_runs = Vec::new();
    let mut snap_b = 0u64;
    for s in snaps_in {
        let only = w.attribute(&Blocks::Runs(s.runs.clone()), None)?;
        snap_b += only;
        pin_runs.extend_from_slice(&s.runs);
        snaps.push(SnapView { generation: s.generation, name: s.name, timestamp: s.timestamp, only });
    }
    let pinned = merge_runs(pin_runs);
    let parts = match totals {
        Some(t) if config.whole_volume => {
            let attributed = w.files_b + w.vers_b + w.trash_total + snap_b;
            let used = t.block_count.saturating_sub(t.free).saturating_sub(t.reserve);
            let meta_min = vol.meta_min();
            let at_reserve = t.free == 0;
            let overhead = used.saturating_sub(attributed);
            let exact = !at_reserve && used >= attributed && overhead >= meta_min;
            Some(Parts {
                block_count: t.block_count,
                files: w.files_b,
                versions: w.vers_b,
                trash: w.trash_total,
                snapshots: snap_b,
                overhead,
                reserve: t.reserve,
                free: t.free,
                used,
                attributed,
                meta_min,
                at_reserve,
                exact,
            })
        }
        _ => None,
    };
    // Compact the arena: drop released slots, remap indices.
    let mut map = alloc::vec![usize::MAX; w.nodes.len()];
    let mut order = Vec::with_capacity(w.live);
    let mut stack = alloc::vec![root_i];
    while let Some(i) = stack.pop() {
        map[i] = order.len();
        order.push(i);
        for &c in w.nodes[i].children.iter().rev() {
            stack.push(c);
        }
    }
    let mut old_nodes: Vec<Option<Node>> = w.nodes.into_iter().map(Some).collect();
    let mut nodes = Vec::with_capacity(order.len());
    for &i in &order {
        let mut n = old_nodes[i].take().unwrap_or_else(|| unreachable_node());
        n.children = n.children.iter().map(|&c| map[c]).collect();
        n.parent = n.parent.map(|p| map[p]);
        nodes.push(n);
    }
    if let Some(r) = nodes.first_mut() {
        r.parent = None;
    }
    w.trash_items.sort_by(|a, b| a.trashed_at.unwrap_or(0).cmp(&b.trashed_at.unwrap_or(0)).then_with(|| a.path.cmp(&b.path)));
    Ok(Usage {
        nodes,
        root: 0,
        costs,
        totals,
        parts,
        vfiles: w.vfiles,
        trash_items: w.trash_items,
        trash_dirs: w.found_trash,
        old: w.old,
        snaps,
        pinned,
        entries: w.entries,
        unreadable: w.unreadable,
        listed_truncated: w.truncated,
        config,
        free: Vec::new(),
        late: None,
    })
}

/// A slot of the tree nothing is in.
pub(crate) fn unreachable_node() -> Node {
    Node {
        name: String::new(),
        path: String::new(),
        kind: NodeKind::Other,
        class: Class::Other,
        id: 0,
        mtime: 0,
        size: 0,
        own: 0,
        vers: 0,
        trash_b: 0,
        blocks: 0,
        items: 0,
        oldest: 0,
        newest: 0,
        in_trash: false,
        is_trash: false,
        trashed_at: None,
        versions: Vec::new(),
        children: Vec::new(),
        largest: Vec::new(),
        linked: false,
        undated: false,
        parent: None,
    }
}

impl Usage {
    /// The retained node at `path`.
    pub fn find(&self, path: &str) -> Option<usize> {
        // An empty slot has the empty path, as the root of a relative walk has.
        if self.nodes[self.root].path == path {
            return Some(self.root);
        }
        // From folder to folder, not through every node: a lot asks this many times (KEY-TOGGLE, LEDGER SR1916).
        let mut at = self.root;
        loop {
            let holds = |n: &Node| !matches!(n.kind, NodeKind::Rest { .. }) && path.strip_prefix(n.path.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/'));
            at = self.nodes[at].children.iter().copied().find(|&c| holds(&self.nodes[c]))?;
            if self.nodes[at].path == path {
                return Some(at);
            }
        }
    }

    /// The volume has snapshots (every exact figure is then at most, or pinned).
    pub fn has_snapshots(&self) -> bool {
        !self.snaps.is_empty()
    }

    /// Bytes of one block.
    pub fn unit(&self) -> u64 {
        self.costs.unit
    }

    /// Blocks held by the Trash folders together.
    pub fn trash_blocks(&self) -> u64 {
        self.trash_dirs.iter().map(|t| t.blocks).sum()
    }

    /// An estimate of the model's heap (the retained nodes, their strings and lists).
    pub fn heap_estimate(&self) -> usize {
        let n = self.nodes.capacity() * core::mem::size_of::<Node>()
            + self.nodes.iter().map(|n| n.name.capacity() + n.path.capacity() + n.children.capacity() * 8 + n.versions.capacity() * core::mem::size_of::<VersionView>() + n.largest.iter().map(|l| l.name.capacity() + core::mem::size_of::<Large>()).sum::<usize>()).sum::<usize>();
        let v = self.vfiles.iter().map(|f| f.path.capacity() + f.live.capacity() * 16 + f.versions.iter().map(|v| v.runs.capacity() * 16 + 48).sum::<usize>()).sum::<usize>();
        n + v + self.trash_items.capacity() * core::mem::size_of::<TrashItem>() + self.old.capacity() * core::mem::size_of::<OldFile>()
    }
}
