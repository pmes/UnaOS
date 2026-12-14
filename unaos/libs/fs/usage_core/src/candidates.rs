// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! OUTDATED FIRST. CHARTER: Amber Bytes — shared-core (R139: "make the visual easy to remove outdated stuff they
//! may want to get rid of 1st").
//!
//! A [`Candidate`] says what could go, why it is suggested, EXACTLY how much space removing it returns and whether
//! removing it can be undone. The kinds this crate computes truthfully from the walk: items in the Trash (oldest
//! trashed first) and the whole Trash, kept versions (oldest first: the lowest capture number anywhere, the order the
//! file system itself drops them in), snapshots, and large files not changed for a long time (the CALLER's thresholds,
//! [`Config`](crate::model::Config)). Left out, by name: duplicate files (finding them needs every candidate's
//! contents hashed — a platform cost, owed with its measurement) and caches (no rule in the tree names a path a
//! cache).
//!
//! **What "returns" means.** Blocks that become FREE. A kept version returns the blocks no other holder of its file
//! still references; a file with versions returns its live blocks, every version's blocks and its own record — not
//! its size alone. [`plan`] simulates an ordered removal and gives each step's cumulative return: two versions that
//! share a block free it only when both are gone. On a volume with snapshots a removal can return less than it
//! seems (a snapshot keeps what it reaches): every figure there is [`Returns::AtMost`], [`Returns::Pinned`] when a
//! snapshot certainly keeps the blocks, and a snapshot's own is [`Returns::AtLeast`]; only [`Returns::Exact`]
//! enters the arithmetic of the fit check and the full-save answer.
//!
//! NOTHING is removed here: a [`Plan`] is data a face shows and a person carries out.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::model::{Usage, VFile, touches};

/// How much a removal returns, and how sure that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Returns {
    Exact(u64),
    /// A snapshot may keep some of it.
    AtMost(u64),
    /// A snapshot keeps its blocks: nothing comes back while that snapshot stays.
    Pinned { generation: u64 },
    /// A snapshot's own data, at least (its pinned records are not readable here).
    AtLeast(u64),
}

impl Returns {
    pub fn exact(&self) -> Option<u64> {
        match self {
            Returns::Exact(n) => Some(*n),
            _ => None,
        }
    }
    /// The figure a face shows beside the words "about" / "at most" / "at least".
    pub fn shown(&self) -> u64 {
        match self {
            Returns::Exact(n) | Returns::AtMost(n) | Returns::AtLeast(n) => *n,
            Returns::Pinned { .. } => 0,
        }
    }
}

/// Can the removal be undone?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// It goes to the Trash first and can be put back from there; its space comes back only when the Trash is
    /// emptied (the figure is what emptying it then returns).
    TrashFirst,
    /// Removing a kept version, emptying the Trash, dropping a snapshot: it cannot.
    No,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateKind {
    /// Everything in one home's Trash (`Usage::trash_dirs[i]`).
    EmptyTrash(usize),
    /// One item in a Trash (`Usage::trash_items[i]`).
    TrashItem(usize),
    /// One kept version: `Usage::vfiles[file]`, capture number `seq`.
    Version { file: usize, seq: u64 },
    /// A snapshot (`Usage::snaps[i]`).
    Snapshot(usize),
    /// A large file not changed for a long time (`Usage::old[i]`): moved to the Trash first.
    OldFile(usize),
}

/// One candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub kind: CandidateKind,
    /// What it is (a path; the Trash folder for EmptyTrash; the snapshot's name).
    pub path: String,
    /// The time that makes it outdated: trashed at, replaced at (a version), last changed, taken (a snapshot).
    pub when: u64,
    pub returns: Returns,
    pub undo: Undo,
}

fn newest_gen(u: &Usage) -> u64 {
    u.snaps.iter().map(|s| s.generation).max().unwrap_or(0)
}

/// Wrap an exact figure for a volume that may hold snapshots.
fn qualify(u: &Usage, n: u64, runs: Option<&[(u64, u64)]>) -> Returns {
    if !u.has_snapshots() {
        return Returns::Exact(n);
    }
    match runs {
        Some(r) if touches(r, &u.pinned) => Returns::Pinned { generation: newest_gen(u) },
        _ => Returns::AtMost(n),
    }
}

/// Blocks of `f` freed when the versions `gone` are removed and the file stays.
fn versions_free(f: &VFile, gone: &BTreeSet<u64>) -> u64 {
    if gone.is_empty() {
        return 0;
    }
    // block -> (live holds it, a version that stays holds it)
    let mut held: BTreeMap<u64, (bool, bool, bool)> = BTreeMap::new(); // (live, kept by a staying version, named by a removed one)
    for &(s, l) in &f.live {
        for b in s..s + l {
            held.entry(b).or_default().0 = true;
        }
    }
    for v in &f.versions {
        let removed = gone.contains(&v.seq);
        for &(s, l) in &v.runs {
            for b in s..s + l {
                let e = held.entry(b).or_default();
                if removed {
                    e.2 = true;
                } else {
                    e.1 = true;
                }
            }
        }
    }
    held.values().filter(|&&(live, stays, named)| named && !live && !stays).count() as u64
}

/// [`versions_free`] for the view's versions level.
pub fn versions_free_pub(f: &VFile, gone: &BTreeSet<u64>) -> u64 {
    versions_free(f, gone)
}

/// The candidates, in the order a person would most likely want them gone: the Trash (each Trash whole, then its
/// items oldest trashed first), kept versions oldest first, snapshots oldest first, then large old files largest
/// first.
pub fn candidates(u: &Usage) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (i, t) in u.trash_dirs.iter().enumerate() {
        let n = t.blocks.saturating_sub(t.own);
        if n > 0 {
            out.push(Candidate { kind: CandidateKind::EmptyTrash(i), path: t.path.clone(), when: 0, returns: qualify(u, n, None), undo: Undo::No });
        }
    }
    for (i, t) in u.trash_items.iter().enumerate() {
        out.push(Candidate {
            kind: CandidateKind::TrashItem(i),
            path: t.path.clone(),
            when: t.trashed_at.unwrap_or(0),
            returns: qualify(u, t.blocks, None),
            undo: Undo::No,
        });
    }
    let mut vers: Vec<(u64, usize, u64)> = Vec::new();
    for (fi, f) in u.vfiles.iter().enumerate() {
        for v in &f.versions {
            vers.push((v.seq, fi, v.mtime));
        }
    }
    vers.sort();
    for (seq, fi, mtime) in vers {
        let f = &u.vfiles[fi];
        let mut gone = BTreeSet::new();
        gone.insert(seq);
        let n = versions_free(f, &gone);
        let runs: Vec<(u64, u64)> = f.versions.iter().filter(|v| v.seq == seq).flat_map(|v| v.runs.iter().copied()).collect();
        out.push(Candidate {
            kind: CandidateKind::Version { file: fi, seq },
            path: f.path.clone(),
            when: mtime,
            returns: qualify(u, n, Some(&runs)),
            undo: Undo::No,
        });
    }
    let mut snaps: Vec<usize> = (0..u.snaps.len()).collect();
    snaps.sort_by_key(|&i| u.snaps[i].generation);
    for i in snaps {
        let s = &u.snaps[i];
        out.push(Candidate { kind: CandidateKind::Snapshot(i), path: s.name.clone(), when: s.timestamp, returns: Returns::AtLeast(s.only), undo: Undo::No });
    }
    for (i, o) in u.old.iter().enumerate() {
        out.push(Candidate { kind: CandidateKind::OldFile(i), path: o.path.clone(), when: o.mtime, returns: qualify(u, o.blocks, Some(&o.runs)), undo: Undo::TrashFirst });
    }
    out
}

/// The candidates OFFERED for freeing space (the face's outdated-first list, `amber usage`'s numbers): those that
/// return more than nothing BY THEMSELVES — never `Exact(0)`, `AtMost(0)`, `AtLeast(0)` or `Pinned`. [`candidates`]
/// stays the complete set the arithmetic uses (a kept version that frees nothing alone frees its blocks once the
/// older ones are gone, the order the file system drops them in); one not offered stays visible in its file's
/// versions.
pub fn offered(u: &Usage) -> Vec<Candidate> {
    candidates(u).into_iter().filter(|c| !matches!(c.returns, Returns::Pinned { .. }) && c.returns.shown() > 0).collect()
}

/// What removing the candidates `set` (indices into `cands`) together returns, counting only EXACT candidates: the
/// sum of exact returns, with shared blocks counted once and a file's versions folded into its own removal.
pub fn freed(u: &Usage, cands: &[Candidate], set: &[usize]) -> u64 {
    let mut empty_homes: BTreeSet<usize> = BTreeSet::new();
    let mut items: BTreeSet<usize> = BTreeSet::new();
    let mut gone: BTreeMap<usize, BTreeSet<u64>> = BTreeMap::new();
    let mut old: BTreeSet<usize> = BTreeSet::new();
    for &c in set {
        let Some(cd) = cands.get(c) else { continue };
        if cd.returns.exact().is_none() {
            continue;
        }
        match cd.kind {
            CandidateKind::EmptyTrash(i) => {
                empty_homes.insert(i);
            }
            CandidateKind::TrashItem(i) => {
                items.insert(i);
            }
            CandidateKind::Version { file, seq } => {
                gone.entry(file).or_default().insert(seq);
            }
            CandidateKind::OldFile(i) => {
                old.insert(i);
            }
            CandidateKind::Snapshot(_) => {}
        }
    }
    let mut total = 0u64;
    for &i in &empty_homes {
        let t = &u.trash_dirs[i];
        total += t.blocks.saturating_sub(t.own);
    }
    for &i in &items {
        let it = &u.trash_items[i];
        let covered = empty_homes.iter().any(|&h| u.trash_dirs[h].home == it.home);
        if !covered {
            total += it.blocks;
        }
    }
    let old_paths: BTreeSet<&str> = old.iter().map(|&i| u.old[i].path.as_str()).collect();
    for &i in &old {
        total += u.old[i].blocks;
    }
    for (fi, g) in &gone {
        let f = &u.vfiles[*fi];
        if old_paths.contains(f.path.as_str()) {
            continue; // the file's own removal already returns every version's blocks
        }
        total += versions_free(f, g);
    }
    total
}

/// A removal plan: the steps in order with each step's CUMULATIVE return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// `(candidate index, cumulative exact return after this step)`.
    pub steps: Vec<(usize, u64)>,
    /// The exact total.
    pub total: u64,
    /// Steps whose return is not exact (a snapshot may keep blocks): their space is NOT in `total`.
    pub unsure: Vec<usize>,
    /// Steps that cannot be undone.
    pub irreversible: Vec<usize>,
}

/// The plan for removing `order` (indices into `cands`) in that order. Nothing is removed.
pub fn plan(u: &Usage, cands: &[Candidate], order: &[usize]) -> Plan {
    let mut steps = Vec::with_capacity(order.len());
    let mut unsure = Vec::new();
    let mut irreversible = Vec::new();
    for k in 0..order.len() {
        let c = order[k];
        let cum = freed(u, cands, &order[..=k]);
        steps.push((c, cum));
        if let Some(cd) = cands.get(c) {
            if cd.returns.exact().is_none() {
                unsure.push(c);
            }
            if cd.undo == Undo::No {
                irreversible.push(c);
            }
        }
    }
    let total = steps.last().map(|s| s.1).unwrap_or(0);
    Plan { steps, total, unsure, irreversible }
}

/// The kept-version candidates in the order the file system drops them (oldest capture first).
pub fn versions_oldest_first(cands: &[Candidate]) -> Vec<usize> {
    cands.iter().enumerate().filter(|(_, c)| matches!(c.kind, CandidateKind::Version { .. })).map(|(i, _)| i).collect()
}
