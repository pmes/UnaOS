// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10795) — what a name was, for as long as nothing it depends on has changed. A compiler asks `stat`,
//! `access` and `readlink` of the same folders thousands of times, and each ask walked the path on the disk.
//!
//! Kept: the answer (what is there, or that nothing is, or that this person may not look) for one path and one person, with its
//! [`Chain`]: every object the path goes through, from the volume's root, and the number of its last change (`change_of`). The answer
//! rests on those alone: names and "no such name" are in the folders, size and times in the object, and an access row on the object
//! or on a folder above it. Each change of an object gives it a number never given before, so the answer stands while the numbers do.
//! A commit elsewhere on the volume takes nothing from it. What a folder's names are is kept the same way ([`Kids`]): a new
//! question reads only the folders that changed.
//!
//! Not kept: names under `/volumes` (other disks) and answers of a busy or failing disk. Nothing outlives one session of programs
//! ([`forget`]) or a change of the disks.

use crate::fs::unafs::{read_authz_at, with_unafs_read, KernelUnaFS, ReadAuthz};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub type Seen = Result<(bool, u64, super::meta::Times), i64>;

/// So many answers, and so many names of folders.
const MOST: usize = 16384;
/// Longer paths, and deeper ones, are asked each time: what is kept is bounded in bytes too (16 MiB at the very worst).
const LONGEST: usize = 512;
const DEEPEST: usize = 32;
const MOST_KIDS: usize = 16384;

/// Each object a path goes through, the volume's root first, and the number of its last change.
type Chain = Vec<(u64, u64)>;

/// Names looked for in one folder as its change `at` left it; `None` = no such name.
struct Kids {
    at: u64,
    of: BTreeMap<String, Option<u64>>,
}

struct Names {
    disks: (u64, u64, u64),
    who: String,
    seen: BTreeMap<String, (Chain, Seen)>,
    runs: BTreeMap<String, (Chain, bool)>,
    kids: BTreeMap<u64, Kids>,
    n_kids: usize,
}

impl Names {
    fn clear(&mut self) {
        self.seen.clear();
        self.runs.clear();
        self.kids.clear();
        self.n_kids = 0;
    }

    /// Start again for these disks and `who` unless this is still theirs.
    fn turn(&mut self, disks: (u64, u64, u64), who: &str) {
        if self.disks != disks || self.who != who || self.seen.len() + self.runs.len() >= MOST {
            self.clear();
            self.disks = disks;
            self.who = String::from(who);
        }
    }
}

static NAMES: crate::sync::Mutex<Names> = crate::sync::Mutex::new(Names {
    disks: (0, 0, 0),
    who: String::new(),
    seen: BTreeMap::new(),
    runs: BTreeMap::new(),
    kids: BTreeMap::new(),
    n_kids: 0,
});
pub static HITS: AtomicU64 = AtomicU64::new(0);
/// Folders read for a name.
pub static READS: AtomicU64 = AtomicU64::new(0);

/// `tests linuxnames`: every answer kept is taken as good, which is the fault the test must see.
#[cfg(feature = "witness")]
pub static STALE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Taken inside the volume's hold and never the other way round.
fn names<R>(f: impl FnOnce(&mut Names) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut NAMES.lock()))
}

fn stands(fs: &KernelUnaFS, id: u64, at: u64) -> bool {
    #[cfg(feature = "witness")]
    if STALE.load(Relaxed) {
        return true;
    }
    fs.change_of(id).0 == at
}

/// `f` on the volume. A program's call is masked, so the commit ticket answers it busy at once: the wait is the one of its other calls
/// (`diskwait`, 30 s), as a sleep (review M2). `None`: the disk did not answer.
fn read<R>(mut f: impl FnMut(&mut KernelUnaFS) -> R) -> Option<R> {
    crate::fs::diskwait::run(|| with_unafs_read(&mut f).map_err(super::meta::mount)).ok()
}

/// The answer kept for `path` in the map `of`, if all it rests on is as it was. Changes staged elsewhere do not matter: one of an
/// object of the chain would have moved its number.
fn kept<T: Copy>(path: &str, who: &str, of: impl Fn(&Names) -> &BTreeMap<String, (Chain, T)>) -> Option<T> {
    let disks = crate::fs::mountcache::generation();
    if names(|n| n.disks != disks || n.who != who || !of(n).contains_key(path)) {
        return None;
    }
    read(|fs| {
        names(|n| {
            if n.disks != disks || n.who != who {
                return None;
            }
            let (chain, t) = of(n).get(path)?;
            chain.iter().all(|&(id, at)| stands(fs, id, at)).then_some(*t)
        })
    })
    .flatten()
}

/// What `name` is in the folder `dir`, from memory or the disk. `None` = the volume did not say.
fn child(fs: &mut KernelUnaFS, dir: u64, at: u64, name: &str) -> Option<Option<u64>> {
    let had = names(|n| n.kids.get(&dir).and_then(|k| k.of.get(name).copied().map(|c| (k.at, c))));
    if let Some((was, c)) = had {
        if stands(fs, dir, was) {
            return Some(c);
        }
    }
    READS.fetch_add(1, Relaxed);
    let c = fs.child_of(dir, name).ok()?;
    names(|n| {
        if n.n_kids >= MOST_KIDS {
            n.kids.clear();
            n.n_kids = 0;
        }
        let k = n.kids.entry(dir).or_insert_with(|| Kids { at, of: BTreeMap::new() });
        if k.at != at {
            n.n_kids -= k.of.len();
            (k.at, k.of) = (at, BTreeMap::new());
        }
        if k.of.insert(String::from(name), c).is_none() {
            n.n_kids += 1;
        }
    });
    Some(c)
}

/// The objects `abs` (a path of the volume) goes through, and whether the last of them is what it names: else that is the nearest there
/// is, a folder without the next name or a file where a folder should be. `None` = the volume did not say, or changes are staged.
fn walk(fs: &mut KernelUnaFS, abs: &str) -> Option<(Chain, bool)> {
    if fs.has_staged() {
        return None;
    }
    let mut id = ::unafs::superblock::ROOT_INODE_ID;
    let mut chain: Chain = Vec::with_capacity(12);
    chain.push((id, fs.change_of(id).0));
    for part in abs.split('/').filter(|p| !p.is_empty()) {
        let at = chain.last()?.1;
        let next = match child(fs, id, at, part) {
            Some(c) => c,
            None if fs.read_inode(id).ok()?.kind != ::unafs::inode::FileKind::Directory => None,
            None => return None,
        };
        let Some(next) = next else { return Some((chain, false)) };
        id = next;
        chain.push((id, fs.change_of(id).0));
    }
    Some((chain, true))
}

/// The chain of `abs`, and the answer where the volume gives it in this one hold: what is there for one who may look, or that nothing is
/// for one who may look at the nearest folder above (`pathauth::hide_absent`'s rule). A refusal is left to the caller's own question.
/// `None`: the disk did not say, also where only the rights could not be read. That is refused as a doubt, and a doubt is never kept (review M3).
fn look(fs: &mut KernelUnaFS, abs: &str, who: &str) -> Option<(Chain, Option<Seen>)> {
    let (chain, there) = walk(fs, abs)?;
    let id = chain.last()?.0;
    let near = if there { Some(String::from(abs)) } else { above(abs, chain.len()) };
    if !matches!(read_authz_at(fs, id, who, near.as_deref()), ReadAuthz::Permit) {
        let i = fs.read_inode(id).ok()?;
        if matches!(crate::fs::unafs::effective_row(fs, &i, near.as_deref()), crate::fs::unafs::EffRow::Doubt) {
            return None;
        }
        return Some((chain, None));
    }
    if !there {
        return Some((chain, Some(Err(-2))));
    }
    let i = fs.read_inode(id).ok()?;
    let t = super::meta::times3(&fs.stat(id).ok()?);
    Some((chain, Some(Ok((i.kind == ::unafs::inode::FileKind::Directory, i.size, t)))))
}

/// The path of the first `n` objects of `abs`, the root counted.
fn above(abs: &str, n: usize) -> Option<String> {
    let mut s = String::new();
    for p in abs.split('/').filter(|p| !p.is_empty()).take(n.checked_sub(1)?) {
        s.push('/');
        s.push_str(p);
    }
    Some(if s.is_empty() { String::from("/") } else { s })
}

/// The volume's own path of `path`, for a name whose answers may be kept.
fn volume_path(path: &str) -> Option<String> {
    let mt = crate::fs::bootdisk::live_table();
    let native = mt.volume_name(path).is_ok_and(|v| v == "native");
    (native && !super::sys::mount_ancestor(&mt, path)).then(|| crate::fs::vfs::native_volume_abs(&mt, path).ok()).flatten()
}

/// `ask()`'s answer about `path` for `who`, from memory when all it rests on is as it was.
pub fn of(path: &str, who: &str, ask: impl FnOnce() -> Seen) -> Seen {
    if path.starts_with("/volumes") || path.len() > LONGEST {
        return ask();
    }
    let mut span = super::cost::span(super::cost::KNOWN);
    if let Some(s) = kept(path, who, |n| &n.seen) {
        HITS.fetch_add(1, Relaxed);
        return s;
    }
    if let Some(k) = &mut span {
        k.becomes(super::cost::ASKED);
    }
    let disks = crate::fs::mountcache::generation();
    let Some(abs) = volume_path(path) else { return ask() };
    if crate::fs::vfs::inject_hit(path) {
        return ask(); // `tests listbusy`: the disk is busy at this name
    }
    let Some((chain, s)) = read(|fs| look(fs, &abs, who)).flatten() else { return ask() };
    let s = match s {
        Some(s) => {
            #[cfg(feature = "witness")]
            super::sys::ASKS.fetch_add(1, Relaxed); // asked, by this road
            s
        }
        None => {
            let s = ask();
            // -ENOENT, -EACCES, -ENOTDIR are answers about the name; anything else is the disk's trouble.
            if !matches!(s, Ok(_) | Err(-2 | -13 | -20)) || chain_of(&abs).as_ref() != Some(&chain) {
                return s;
            }
            s
        }
    };
    if chain.len() > DEEPEST {
        return s;
    }
    names(|n| {
        n.turn(disks, who);
        n.seen.insert(String::from(path), (chain, s));
    });
    s
}

fn chain_of(abs: &str) -> Option<Chain> {
    read(|fs| walk(fs, abs)).flatten().map(|(c, _)| c)
}

pub fn native(path: &str) -> bool {
    crate::fs::bootdisk::live_table().volume_name(path).is_ok_and(|v| v == "native")
}

/// Does `path` begin as a program does (`dev.rs`)? `ask` answers `None` when the file could not be read: said as no, not kept.
pub fn runs(path: &str, who: &str, ask: impl FnOnce() -> Option<bool>) -> bool {
    if path.starts_with("/volumes") || path.len() > LONGEST {
        return ask().unwrap_or(false);
    }
    if let Some(b) = kept(path, who, |n| &n.runs) {
        return b;
    }
    let disks = crate::fs::mountcache::generation();
    let abs = volume_path(path);
    let before = abs.as_deref().and_then(chain_of);
    let b = ask();
    if let (Some(b), Some(abs), Some(chain)) = (b, abs, before) {
        if chain.len() <= DEEPEST && chain_of(&abs).as_ref() == Some(&chain) {
            names(|n| {
                n.turn(disks, who);
                n.runs.insert(String::from(path), (chain, b));
            });
        }
    }
    b.unwrap_or(false)
}

/// A session of programs starts or ends.
pub fn forget() {
    names(|n| {
        n.clear();
        n.who.clear();
    });
}
