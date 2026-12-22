// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core (FIXTURESAFE, LEDGER SR10275: the one way a `tests` fixture touches a volume a person owns)
//!
//! The `tests <name>` verb ships on every build, so every fixture it can run executes on the person's own volumes:
//! their home, the boot volume's root, `/system`, `/apps`, a card under `/volumes/<leaf>`. Before this file several
//! fixtures unlinked or overwrote names they had not made (a file of the same name the person kept was gone), one
//! emptied the person's Trash for good, and one deleted any folder of its scratch name recursively.
//!
//! THE RULE, held here and by `unaos/scripts/fixture-unlink-gate.sh`:
//! * a fixture works only inside a fresh folder it makes itself with an exclusive create ([`Fx::open`]);
//! * if that name is already there it SKIPs (`-> SKIP reason=folder-exists`) and touches nothing;
//! * it never unlinks a name before it creates it: every file is an exclusive create ([`Fx::file`]), so an existing
//!   name is refused and keeps its bytes, never overwritten;
//! * it removes only the names it made ([`Fx::remove`], [`Fx::close`]), then its folder if that is empty;
//! * a name the code under test made inside the folder is recorded with [`Fx::own`] before it may be removed;
//! * a folder a killed run leaves is taken back only by its marker ([`marked_open`]: [`MARK`], written first, holding the
//!   fixture's own text); any other folder of that name is left as it is and the fixture SKIPs;
//! * it never empties the Trash: a Trash fixture trashes and restores, or removes, only its own items.
//!
//! The creates are exclusive because both writable backends refuse an existing name (`FAT`'s create and UnaFS's
//! create answer an error for a taken name); the fixture never asks for anything else. That holds for the MOUNT TABLE's
//! create only: a fixture on a raw `FatFs` checks with [`taken_fat`] first.

use crate::fs::fat::{FatError, FatFs};
use crate::fs::vfs::{MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL};
use alloc::string::String;
use alloc::vec::Vec;

/// `parent/leaf`, with no doubled slash at the root.
pub fn join(parent: &str, leaf: &str) -> String {
    if parent.ends_with('/') {
        alloc::format!("{}{}", parent, leaf)
    } else {
        alloc::format!("{}/{}", parent, leaf)
    }
}

/// Is `path` taken? Only the volume's own "no such name" (`NoSuchPath`) is free. A check that failed for any other reason
/// (a read error, no volume) is NOT "absent": it answers taken, so the fixture SKIPs, and the error is on the wire.
/// (UnaFS's `stat` itself folds a failed resolve into `NoSuchPath`; there the exclusive create is what refuses.)
pub fn taken(t: &MountTable, path: &str) -> bool {
    match t.stat(path) {
        Err(VfsError::NoSuchPath) => false,
        Ok(_) => true,
        Err(e) => {
            serial_println!("[fixture] check failed path={} err={:?}: counted as taken", path, e);
            true
        }
    }
}

/// Why [`taken`] answered true, in one word: the name is there, no volume is mounted there, or the check failed.
pub fn taken_word(t: &MountTable, path: &str) -> &'static str {
    match t.stat(path) {
        Err(VfsError::NoSuchVolume) => "no-such-volume",
        Ok(_) | Err(VfsError::NoSuchPath) => "name-exists", // `NoSuchPath`: gone again since `taken` was asked
        Err(_) => "check-failed",
    }
}

/// The reason of the SKIP after [`taken`]: `<word> name=<path>`, with [`LEFTOVER`] only when the name is there.
pub fn taken_why(t: &MountTable, path: &str) -> String {
    match taken_word(t, path) {
        "name-exists" => alloc::format!("name-exists name={} {}", path, LEFTOVER),
        w => alloc::format!("{} name={}", w, path),
    }
}

/// [`taken_why`] for a fixture's folder: `folder-exists path=<path>`.
pub fn taken_why_dir(t: &MountTable, path: &str) -> String {
    match taken_word(t, path) {
        "name-exists" => alloc::format!("folder-exists path={} {}", path, LEFTOVER),
        w => alloc::format!("{} path={}", w, path),
    }
}

/// [`taken`] for a fixture that works below the mount table, on a mounted `FatFs`: `name` in the directory whose first
/// cluster is `dir` (0 = the root). Needed all the more there: `FatFs::create_dir` and `create_in_dir` do NOT refuse an
/// existing name, they add a second entry of the same name; the caller's check is the only guard.
pub fn taken_fat(fs: &crate::fs::fat::FatFs, dir: u32, name: &str) -> bool {
    match fs.locate_in_dir(dir, name) {
        Err(crate::fs::fat::FatError::NotFound) => false,
        Ok(_) => true,
        Err(e) => {
            serial_println!("[fixture] check failed fat name={} err={:?}: counted as taken", name, e);
            true
        }
    }
}

/// What a SKIP for a taken name tells the person: whose it may be, and that this fixture SKIPs until it is gone.
pub const LEFTOVER: &str = "(yours, or left by a stopped run: remove it to run this test)";

/// The marker: the first file a marked folder gets, holding [`mark_text`] of its fixture. It is what lets a later boot
/// tell a folder a killed boot left from a folder of the person's with the same name.
pub const MARK: &str = "OWNER.TAG";

fn mark_text(tag: &str) -> String {
    alloc::format!("UnaOS test folder, emptied and removed by the kernel: {}\n", tag)
}

/// The first cluster of root folder `name` when it is a folder holding [`MARK`] with `tag`'s text, else `None`.
pub fn marked(fs: &FatFs, name: &str, tag: &str) -> Option<u32> {
    let (de, _, _) = fs.locate_in_dir(0, name).ok()?;
    let c = de.first_cluster();
    if !de.is_dir || c < 2 {
        return None;
    }
    let (m, _, _) = fs.locate_in_dir(c, MARK).ok()?;
    let want = mark_text(tag);
    let mut b = Vec::new();
    let read = !m.is_dir && m.size as usize == want.len() && fs.read_at(m.first_cluster(), m.size, 0, &mut b, want.len()).is_ok();
    (read && b[..] == *want.as_bytes()).then_some(c)
}

/// Make root folder `name` and write its marker before anything else goes in. The caller has found the name free
/// ([`taken_fat`]). A marker that would not write takes the new, empty folder back out.
pub fn marked_make(fs: &FatFs, name: &str, tag: &str) -> Result<u32, FatError> {
    let c = fs.create_dir(0, name)?.0.first_cluster();
    if c < 2 {
        return Err(FatError::BadChain);
    }
    let text = mark_text(tag);
    let wrote = fs.create_in_dir(c, MARK, 0x20).and_then(|(de, l, o)| fs.write_grow(de.first_cluster(), de.size, l, o, 0, text.as_bytes()));
    match wrote {
        Ok((n, _, _)) if n == text.len() => Ok(c),
        r => {
            if let Ok((de, l, o)) = fs.locate_in_dir(c, MARK) {
                let _ = fs.delete_located(l, o, de.first_cluster());
            }
            let _ = fs.remove_dir(0, name);
            Err(r.err().unwrap_or(FatError::Io))
        }
    }
}

/// Take out root folder `name` when nothing is in it, or only a zero-length [`MARK`]: what a power cut leaves between the
/// folder's create and its marker's first byte, or between the marker's delete and the folder's. It holds nothing of the
/// person's, and `remove_dir` itself refuses a folder with an entry in it. True when it is gone.
pub fn take_vacant(fs: &FatFs, name: &str) -> bool {
    let Ok((de, _, _)) = fs.locate_in_dir(0, name) else { return false };
    let c = de.first_cluster();
    if !de.is_dir || c < 2 {
        return false;
    }
    let Ok(list) = fs.read_dir(c) else { return false };
    let mut mark = false;
    for e in list.iter().filter(|e| e.name() != "." && e.name() != "..") {
        if mark || e.is_dir || e.size != 0 || !e.name().eq_ignore_ascii_case(MARK) {
            return false;
        }
        mark = true;
    }
    let bare = !mark || fs.locate_in_dir(c, MARK).is_ok_and(|(m, l, o)| m.size == 0 && fs.delete_located(l, o, m.first_cluster()).is_ok());
    bare && fs.remove_dir(0, name).is_ok()
}

/// Remove everything in folder `dir` of a marked folder (its marker stays unless `mark` is false). `forget(lba, off)` is
/// asked about each file first: it drops what else is kept about the slot, and `false` leaves the file (still open).
/// True when nothing is left.
fn empty_dir(fs: &FatFs, dir: u32, mark: bool, depth: u32, forget: &mut dyn FnMut(u64, u32) -> bool) -> bool {
    let Ok(list) = fs.read_dir(dir) else { return false };
    let mut ok = true;
    for e in list {
        let n = e.name();
        if n == "." || n == ".." || (mark && n.eq_ignore_ascii_case(MARK)) {
            continue;
        }
        let Ok((de, l, o)) = fs.locate_in_dir(dir, n) else {
            ok = false;
            continue;
        };
        let c = de.first_cluster();
        ok &= if de.is_dir && c >= 2 {
            c != dir && depth < 4 && empty_dir(fs, c, false, depth + 1, forget) && fs.remove_dir(dir, n).is_ok()
        } else {
            forget(l, o as u32) && fs.delete_located(l, o, c).is_ok() // a file, or a folder entry that owns no cluster
        };
    }
    ok
}

/// Root folder `name` for a fixture that works below the mount table: made with its marker, or, when a stopped run left
/// it and the marker is `tag`'s, emptied and used again (`true`); an empty one ([`take_vacant`]) is made anew (`true`).
/// `Err(reason)` is the SKIP's reason and nothing was touched: any other folder or file of that name, or a check that failed (never read as absent).
pub fn marked_open(fs: &FatFs, name: &str, tag: &str, forget: &mut dyn FnMut(u64, u32) -> bool) -> Result<(u32, bool), String> {
    if let Some(v) = fs.write_veto() {
        return Err(alloc::format!("read-only path=/{} ({})", name, v));
    }
    match fs.locate_in_dir(0, name) {
        Err(FatError::NotFound) => match marked_make(fs, name, tag) {
            Ok(c) => Ok((c, false)),
            Err(e) => Err(alloc::format!("folder-not-made path=/{} err={:?}", name, e)),
        },
        Err(e) => Err(alloc::format!("folder-check-failed path=/{} err={:?}", name, e)),
        Ok(_) => match marked(fs, name, tag) {
            None if take_vacant(fs, name) => match marked_make(fs, name, tag) {
                Ok(c) => Ok((c, true)),
                Err(e) => Err(alloc::format!("folder-not-made path=/{} err={:?}", name, e)),
            },
            None => Err(alloc::format!("folder-exists path=/{} (no {} of this test in it) {}", name, MARK, LEFTOVER)),
            Some(c) if empty_dir(fs, c, true, 0, forget) => Ok((c, true)),
            Some(_) => Err(alloc::format!("leftover-not-emptied path=/{}", name)),
        },
    }
}

/// Empty and remove a marked folder, the marker last. Nothing is touched when the marker is not `tag`'s.
pub fn marked_close(fs: &FatFs, name: &str, tag: &str, forget: &mut dyn FnMut(u64, u32) -> bool) -> bool {
    let Some(c) = marked(fs, name, tag) else { return false };
    empty_dir(fs, c, true, 0, forget) && empty_dir(fs, c, false, 0, &mut |_, _| true) && fs.remove_dir(0, name).is_ok()
}

/// A fixture's own folder and the names it made in it.
pub struct Fx {
    dir: String,
    who: String,
    /// Every name made here, in creation order: `(path, is_dir)`.
    made: Vec<(String, bool)>,
    /// The folder is the fixture's own (made by [`Fx::open`]) and goes at [`Fx::close`]; false for [`Fx::names_in`].
    own_dir: bool,
}

impl Fx {
    /// Make `parent/name` with an exclusive create, as the kernel principal. `Err(reason)` is the SKIP's reason and
    /// nothing was touched: `folder-exists` when the name is taken (a folder or a file of the person's, or one a
    /// stopped run left), `folder-check-failed` when the check itself failed (never read as absent), `folder-not-made` when the create refused for another reason (read-only, no such parent).
    pub fn open(t: &MountTable, parent: &str, name: &str) -> Result<Fx, String> {
        Self::open_as(t, parent, name, KERNEL_PRINCIPAL)
    }

    /// [`Fx::open`] as `who`; every create and remove this folder does is done as `who`.
    pub fn open_as(t: &MountTable, parent: &str, name: &str, who: &str) -> Result<Fx, String> {
        let dir = join(parent, name);
        match t.stat(&dir) {
            Err(VfsError::NoSuchPath) => {}
            Ok(_) => return Err(alloc::format!("folder-exists path={} {}", dir, LEFTOVER)),
            Err(e) => return Err(alloc::format!("folder-check-failed path={} err={:?}", dir, e)),
        }
        match t.create(&dir, NodeKind::Dir, who) {
            Ok(_) => Ok(Fx { dir, who: String::from(who), made: Vec::new(), own_dir: true }),
            Err(e) if t.stat(&dir).is_ok() => Err(alloc::format!("folder-exists path={} err={:?} {}", dir, e, LEFTOVER)),
            Err(e) => Err(alloc::format!("folder-not-made path={} err={:?}", dir, e)),
        }
    }

    /// For a fixture whose LOCATION is what it tests (a root ACL, a card's root directory, `/apps`): no folder is
    /// made; the names it makes in `dir`, each by an exclusive create, are the only names it may remove, and
    /// [`Fx::close`] leaves `dir` itself. A refused create ([`Fx::file`] answers `None`) means the name is taken: the
    /// fixture SKIPs (`reason=name-exists`) and touches nothing of the person's.
    pub fn names_in(dir: &str, who: &str) -> Fx {
        Fx { dir: String::from(dir.trim_end_matches('/')), who: String::from(who), made: Vec::new(), own_dir: false }
    }

    /// The folder's path.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// `leaf` inside the folder (a path; nothing is made).
    pub fn at(&self, leaf: &str) -> String {
        if self.dir.is_empty() { alloc::format!("/{}", leaf) } else { join(&self.dir, leaf) }
    }

    /// Is `path` strictly inside this folder?
    pub fn inside(&self, path: &str) -> bool {
        if self.dir.is_empty() {
            return path.len() > 1 && path.starts_with('/'); // `names_in("/")`: the root itself
        }
        path.len() > self.dir.len() + 1 && path.as_bytes()[self.dir.len()] == b'/' && path[..self.dir.len()].eq_ignore_ascii_case(&self.dir)
    }

    /// Make the file `leaf` (or a deeper relative path under the folder) with an exclusive create and write `data`.
    /// `None` when the name exists or the write failed; a name that exists is never touched. The path when made.
    pub fn file(&mut self, t: &MountTable, leaf: &str, data: &[u8]) -> Option<String> {
        let p = self.at(leaf);
        self.file_at(t, &p, data).then_some(p)
    }

    /// [`Fx::file`] by full path; refuses a path outside the folder.
    pub fn file_at(&mut self, t: &MountTable, path: &str, data: &[u8]) -> bool {
        if !self.inside(path) || t.create(path, NodeKind::File, &self.who).is_err() {
            return false;
        }
        self.made.push((String::from(path), false));
        data.is_empty() || t.write_all_at(path, 0, data, &self.who).is_ok()
    }

    /// Make the folder `leaf` under the fixture's folder (exclusive). The path when made.
    pub fn mkdir(&mut self, t: &MountTable, leaf: &str) -> Option<String> {
        let p = self.at(leaf);
        if t.create(&p, NodeKind::Dir, &self.who).is_err() {
            return None;
        }
        self.made.push((p.clone(), true));
        Some(p)
    }

    /// Record a name the code under test made inside the folder (a copy, a rename's target), so [`Fx::close`]
    /// removes it. Refused (false) outside the folder.
    pub fn own(&mut self, path: &str, is_dir: bool) -> bool {
        if !self.inside(path) {
            return false;
        }
        if !self.made.iter().any(|(p, _)| p == path) {
            self.made.push((String::from(path), is_dir));
        }
        true
    }

    /// Record every entry now in the folder (one level) as made here: for a fixture whose program under test writes
    /// names of its own choosing into the fixture's fresh folder (a compiler's temp files). The folder did not exist
    /// before the fixture made it, so everything in it was made by this run. Only for an [`Fx::open`] folder.
    pub fn own_listing(&mut self, t: &MountTable) {
        if !self.own_dir {
            return;
        }
        for e in t.read_dir(&self.dir).unwrap_or_default() {
            if e.name == "." || e.name == ".." {
                continue;
            }
            let p = join(&self.dir, &e.name);
            self.own(&p, matches!(e.kind, NodeKind::Dir));
        }
    }

    /// [`Fx::own_listing`] to every depth: for a fixture whose code under test lays a nested tree inside the folder this
    /// fixture made fresh (so every name in it is the run's). Parents are recorded before children, so `close` (which
    /// removes in reverse) empties each folder before removing it. A no-op for [`Fx::names_in`].
    pub fn own_tree(&mut self, t: &MountTable) {
        if !self.own_dir {
            return;
        }
        let mut todo = alloc::vec![self.dir.clone()];
        while let Some(d) = todo.pop() {
            for e in t.read_dir(&d).unwrap_or_default() {
                if e.name == "." || e.name == ".." {
                    continue;
                }
                let p = join(&d, &e.name);
                let is_dir = matches!(e.kind, NodeKind::Dir);
                self.own(&p, is_dir);
                if is_dir {
                    todo.push(p);
                }
            }
        }
    }

    /// Remove `path` now, only if this fixture made it (or [`Fx::own`]ed it). False for any other name.
    pub fn remove(&mut self, t: &MountTable, path: &str) -> bool {
        let Some(i) = self.made.iter().position(|(p, _)| p == path) else { return false };
        let is_dir = self.made[i].1;
        let r = if is_dir { t.remove_dir(path, &self.who) } else { t.unlink(path, &self.who) };
        if r.is_ok() || matches!(t.stat(path), Err(VfsError::NoSuchPath)) {
            self.made.remove(i);
            return true;
        }
        false
    }

    /// Forget a made name the code under test moved or removed itself (a rename's source, a trashed file).
    pub fn forget(&mut self, path: &str) {
        self.made.retain(|(p, _)| p != path);
    }

    /// Remove every made name still present (last made first), then the folder. Returns the paths left behind (a
    /// name that would not go, or the folder when something else is in it), each also named on the wire.
    pub fn close(mut self, t: &MountTable) -> Vec<String> {
        let mut left = Vec::new();
        while let Some((p, is_dir)) = self.made.pop() {
            if matches!(t.stat(&p), Err(VfsError::NoSuchPath)) {
                continue;
            }
            let r = if is_dir { t.remove_dir(&p, &self.who) } else { t.unlink(&p, &self.who) };
            if r.is_err() {
                left.push(p);
            }
        }
        if self.own_dir && t.remove_dir(&self.dir, &self.who).is_err() && !matches!(t.stat(&self.dir), Err(VfsError::NoSuchPath)) {
            left.push(self.dir.clone());
        }
        if !left.is_empty() {
            serial_println!("[fixture] left {:?}: not removed (a name not made here, or a refusal)", left);
        }
        left
    }
}
