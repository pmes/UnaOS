// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10795) — what a name was, for as long as nothing on the volume has changed. A compiler asks `stat`,
//! `access` and `readlink` of the same folders thousands of times, and each ask walked the path on the disk.
//!
//! Kept: the answer (what is there, or that nothing is, or that this person may not look) for one path and one person. It is
//! used only while the volume's root generation is the one it was given under: every change of a name, a file, a stamp or an
//! access list on the volume moves that number. Names under `/volumes` (other disks) and answers of a busy or failing disk are
//! not kept, and nothing outlives one session of programs ([`forget`]).

use alloc::collections::BTreeMap;
use alloc::string::String;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub type Seen = Result<(bool, u64, super::meta::Times), i64>;

const MOST: usize = 4096;

struct Names {
    root: (u64, u64),
    who: String,
    seen: BTreeMap<String, Seen>,
    runs: BTreeMap<String, bool>,
}

impl Names {
    /// Start again for `root` and `who` unless this is still theirs.
    fn turn(&mut self, root: (u64, u64), who: &str) {
        if self.root != root || self.who != who || self.seen.len() + self.runs.len() >= MOST {
            self.seen.clear();
            self.runs.clear();
            self.root = root;
            self.who = String::from(who);
        }
    }
}

static NAMES: crate::sync::Mutex<Names> = crate::sync::Mutex::new(Names { root: (0, 0), who: String::new(), seen: BTreeMap::new(), runs: BTreeMap::new() });
pub static HITS: AtomicU64 = AtomicU64::new(0);

fn names<R>(f: impl FnOnce(&mut Names) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut NAMES.lock()))
}

/// `ask()`'s answer about `path` for `who`, from memory when the volume is as it was.
pub fn of(path: &str, who: &str, ask: impl FnOnce() -> Seen) -> Seen {
    let root = if path.starts_with("/volumes") { None } else { super::pages::root() };
    let Some(root) = root else { return ask() };
    if let Some(s) = names(|n| if n.root == root && n.who == who { n.seen.get(path).copied() } else { None }) {
        HITS.fetch_add(1, Relaxed);
        return s;
    }
    let s = ask();
    // -ENOENT, -EACCES, -ENOTDIR are answers about the name; anything else is the disk's trouble. Only the volume the number
    // is of: on a machine whose root is a FAT it says nothing about `path`.
    if matches!(s, Ok(_) | Err(-2 | -13 | -20)) && native(path) && super::pages::root() == Some(root) {
        names(|n| {
            n.turn(root, who);
            n.seen.insert(String::from(path), s);
        });
    }
    s
}

pub fn native(path: &str) -> bool {
    crate::fs::bootdisk::live_table().volume_name(path).is_ok_and(|v| v == "native")
}

/// Does `path` begin as a program does (`dev.rs`)? `ask` answers `None` when the file could not be read: said as no, not kept.
pub fn runs(path: &str, who: &str, ask: impl FnOnce() -> Option<bool>) -> bool {
    let root = if path.starts_with("/volumes") { None } else { super::pages::root() };
    if let Some(b) = names(|n| if Some(n.root) == root && n.who == who { n.runs.get(path).copied() } else { None }) {
        return b;
    }
    let b = ask();
    if let (Some(b), Some(root)) = (b, root) {
        if native(path) && super::pages::root() == Some(root) {
            names(|n| {
                n.turn(root, who);
                n.runs.insert(String::from(path), b);
            });
        }
    }
    b.unwrap_or(false)
}

/// A session of programs starts or ends.
pub fn forget() {
    names(|n| {
        n.seen.clear();
        n.runs.clear();
        n.who.clear();
    });
}
