// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. MATRIX-VIEW-TRASH (LEDGER SR1855): the disk under `trash_core`, the ONE Trash (BP-storage-14),
//! for the file window's [`Bin`]. Which Trash:
//!
//! - a thing under the person's home folder and on its disk: `<home>/.Trash`, where trash_core has it on UnaOS too;
//! - any other: `.Trash` at the root of the volume it is on; where that cannot be made, it is refused and stays.
//!
//! So a thing only ever changes its folder, by ONE rename on its own disk: nothing is copied, and [`HostFs`] cannot remove a
//! file: emptying is [`crate::empty`]'s alone, on a thread (SR1858). A rename goes over nothing ([`rename_new`]). Two windows take turns by a lock on the folder that holds the Trash, so neither loses the other's note.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime};

use trash_core::{Attr, Ctx, INDEX, Node, TrashFs, join, trash_dir};
use usage_core::browse::Known;
use usage_core::model::{Config, Usage};
use usage_core::trash::{self, Agreed, Bin, Emptied, Frees, Taken, Thing, Weight, Weights};
use usage_core::{Facts, Held};

use crate::browser::Sizes;
use crate::empty::{Hook, clear};
use crate::volume::StdVolume;

/// How long one window waits for another at the same Trash.
const TURN: Duration = Duration::from_secs(2);

/// The Trash for what is under `root`, as the file window names it.
pub struct HostTrash {
    root: PathBuf,
    home: Option<PathBuf>,
    /// The disk a thing is on ([`dev`]; a test says its own).
    dev: fn(&Path) -> Result<u64, String>,
    /// The Trashes this window has put things in, beside those it would put the next one in.
    used: BTreeSet<String>,
    /// What was last said to be in them, each with the walk of its Trash, and those walks.
    shown: Vec<(usize, Thing)>,
    counts: Vec<Count>,
    /// It is being emptied.
    job: Option<Receiver<Emptied>>,
    /// A test's: told of each thing before it is removed.
    #[cfg_attr(not(test), allow(dead_code))]
    hook: Option<Hook>,
}

/// One Trash, counted.
struct Count {
    sizes: Sizes,
    /// What its notes hold.
    notes: u64,
}

/// The number a file has on this computer.
pub(crate) fn id_of(ino: u64, dev: u64) -> u64 {
    ino ^ dev.rotate_left(48)
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) fn words(e: std::io::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "this may not be changed here".into(),
        ErrorKind::CrossesDevices => "it is on another disk than the Trash".into(),
        ErrorKind::StorageFull => "the disk is full".into(),
        ErrorKind::ResourceBusy => "it is in use as the place of another disk".into(),
        _ => e.to_string(),
    }
}

fn dev(p: &Path) -> Result<u64, String> {
    std::fs::symlink_metadata(p).map(|m| m.dev()).map_err(words)
}

impl HostTrash {
    /// The window's `root`, and the person's home folder if there is one.
    pub fn new(root: PathBuf, home: Option<PathBuf>) -> HostTrash {
        let whole = |p: PathBuf| std::fs::canonicalize(&p).unwrap_or(p);
        HostTrash { root: whole(root), home: home.map(whole), dev, used: BTreeSet::new(), shown: Vec::new(), counts: Vec::new(), job: None, hook: None }
    }

    /// This process's person's.
    pub fn of_person(root: PathBuf) -> HostTrash {
        HostTrash::new(root, std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()))
    }

    /// What is called `name` in the Trash of `home`, as the window names it, if it is under the window's root.
    fn named(&self, home: &str, name: &str) -> Option<String> {
        let at = Path::new(home).join(trash_core::TRASH_DIR_NAME).join(name);
        at.strip_prefix(&self.root).ok()?.to_str().map(String::from)
    }

    /// The folder whose Trash takes `abs`, by the rule above.
    fn home_of(&self, abs: &Path) -> Result<PathBuf, String> {
        let dev = self.dev;
        let folder = abs.parent().ok_or("it is the disk itself")?;
        let on = dev(folder)?;
        if dev(abs).map_err(|_| String::from("it is no longer there"))? != on {
            return Err("it is the place of another disk".into());
        }
        Ok(self.home_for(abs, folder, on))
    }

    /// The same for what is, or would be, `abs` in `folder` on the disk `on`.
    fn home_for(&self, abs: &Path, folder: &Path, on: u64) -> PathBuf {
        let dev = self.dev;
        if let Some(h) = self.home.as_ref().filter(|h| abs.starts_with(h) && abs != h.as_path() && dev(h) == Ok(on)) {
            return h.clone();
        }
        let mut top = folder;
        while let Some(up) = top.parent().filter(|up| dev(up) == Ok(on)) {
            top = up;
        }
        top.to_path_buf()
    }

    /// The Trashes a Delete here can go to, and went to.
    fn homes(&self) -> BTreeSet<String> {
        let mut v = self.used.clone();
        let next = (self.dev)(&self.root).map(|on| self.home_for(&self.root.join("x"), &self.root, on));
        v.extend(self.home.iter().cloned().chain(next).filter_map(|h| h.to_str().map(String::from)));
        v
    }

    /// `path`, a whole one, as the window names it: from its own folder on, where it is in it.
    fn name_of(&self, path: &str) -> String {
        Path::new(path).strip_prefix(&self.root).ok().and_then(Path::to_str).unwrap_or(path).into()
    }
}

/// The thing `path` in a window on `root`, itself: no link followed on the way to it or at it.
pub(crate) fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let path = path.trim_matches('/');
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    // As it is: a name may begin or end with a space.
    if matches!(name, "" | "." | "..") {
        return Err("it is the folder this window was opened on".into());
    }
    let mut vol = StdVolume::new(root);
    let folder = matrix_core::resolve(&mut vol, folder)?;
    Ok(vol.abs(&folder).join(name))
}

/// Alone at the Trash of `home`, until it is let go of.
pub(crate) fn turn(home: &Path) -> Result<File, String> {
    let f = File::open(home).map_err(words)?;
    let began = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(f),
            Err(TryLockError::WouldBlock) if began.elapsed() < TURN => std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock) => return Err("another window is busy with the Trash".into()),
            Err(TryLockError::Error(e)) => return Err(words(e)),
        }
    }
}

/// Notes about what is no longer in the Trash (somebody cleared it by hand) go, so that a thing of the same name that comes now is
/// not later put back where that one was.
pub(crate) fn forget_what_is_gone(home: &str) -> Result<(), String> {
    let index = join(&trash_dir(home), INDEX);
    let Some(b) = HostFs.read_file(&index) else { return Ok(()) };
    let left = trash_core::index_without(&b, |e| HostFs.stat(&join(&trash_dir(home), &e.name)).is_none());
    left.map_or(Ok(()), |left| HostFs.write_file(&index, &left))
}

impl HostTrash {
    /// One thing, at the Trashes whose `turns` are held already, or taken for it.
    fn take_at(&mut self, path: &str, turns: &mut BTreeMap<PathBuf, File>) -> Result<Taken, String> {
        if self.job.is_some() {
            return Err(trash::BUSY.into());
        }
        let abs = inside(&self.root, path)?;
        let home = self.home_of(&abs)?;
        let (Some(at), Some(home)) = (abs.to_str(), home.to_str()) else { return Err("its name is not text".into()) };
        if !turns.contains_key(Path::new(home)) {
            let mine = turn(Path::new(home))?;
            forget_what_is_gone(home)?;
            turns.insert(home.into(), mine);
        }
        let user = std::env::var("USER").unwrap_or_default();
        let t = trash::take(&mut HostFs, &Ctx { home, user: &user, now: now() }, at, path)?;
        self.used.insert(home.into());
        Ok(Taken { now: self.named(home, &t.name), ..t })
    }
}

impl Bin for HostTrash {
    fn take(&mut self, path: &str) -> Result<Taken, String> {
        self.take_at(path, &mut BTreeMap::new())
    }
    /// The Trash's notes are looked through once, not once a thing (KEY-TOGGLE, LEDGER SR1916: 5,000 at once).
    fn take_all(&mut self, paths: &[String]) -> (Vec<Taken>, Option<String>) {
        let (mut turns, mut v) = (BTreeMap::new(), Vec::new());
        for p in paths {
            match self.take_at(p, &mut turns) {
                Ok(t) => v.push(t),
                Err(why) => return (v, Some(why)),
            }
        }
        (v, None)
    }
    fn put_back(&mut self, t: &Taken) -> Result<(), String> {
        if self.job.is_some() {
            return Err(trash::BUSY.into());
        }
        let _turn = turn(Path::new(&t.home))?;
        trash::put_back(&mut HostFs, t)
    }

    /// trash_core puts each back; the notes are read once and written once (KEY-TOGGLE, LEDGER SR1916: 5,000 took 23 s, a reading and a writing
    /// of all of them each). Broken off in between, they say more than is there, and [`forget_what_is_gone`] clears that.
    fn put_all(&mut self, things: &[Taken]) -> Vec<Option<String>> {
        if self.job.is_some() {
            return things.iter().map(|_| Some(trash::BUSY.into())).collect();
        }
        let mut lots: BTreeMap<&str, Result<(File, Lot), String>> = BTreeMap::new();
        let not = things.iter().map(|t| {
            let lot = lots.entry(&t.home).or_insert_with(|| turn(Path::new(&t.home)).map(|mine| (mine, Lot::of(&t.home))));
            match lot {
                Ok((_, lot)) => lot.back(t).err(),
                Err(why) => Some(why.clone()),
            }
        });
        let not = not.collect();
        for (_, lot) in lots.into_values().flatten() {
            let _ = lot.done(); // those that are back stay back; what is said of them too much is cleared by the next
        }
        not
    }

    fn things(&mut self) -> Result<Vec<Thing>, String> {
        (self.shown, self.counts) = (Vec::new(), Vec::new());
        let mut disk = StdVolume::new("/");
        for home in self.homes() {
            let dir = trash_dir(&home);
            // One that is not there, not a folder, or another person's.
            let Some(names) = HostFs.stat(&dir).filter(|n| n.dir).and_then(|_| std::fs::read_dir(&dir).ok()) else { continue };
            let notes = trash_core::entries(&mut HostFs, &home);
            // A name once: which of two notes of it counts is trash_core's to say (SR10578).
            let known: std::collections::HashMap<&str, &trash_core::Entry> = notes.iter().map(|e| (e.name.as_str(), e)).collect();
            for name in names.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n != INDEX) {
                let at = join(&dir, &name);
                let Some(facts) = disk.facts(&at) else { continue };
                let e = known.get(name.as_str());
                let taken = Taken {
                    path: e.map_or(String::new(), |e| self.name_of(&e.orig)),
                    now: self.named(&home, &name),
                    when: e.map_or(0, |e| e.when),
                    home: home.clone(),
                    name,
                    made: false,
                };
                self.shown.push((self.counts.len(), Thing { taken, at, facts, order: self.shown.len() }));
            }
            let notes = disk.facts(&join(&dir, INDEX)).map_or(0, |f| f.own.count());
            let config = Config { now: now(), old_days: None, old_min_blocks: 0, whole_volume: false };
            self.counts.push(Count { sizes: Sizes::new("/".into(), &dir, config), notes });
        }
        Ok(self.shown.iter().map(|s| s.1.clone()).collect())
    }

    fn sizes(&mut self) -> Weights<'_> {
        self.counts.iter_mut().for_each(|c| c.sizes.frame(true));
        let file = |f: &Facts| Weight { blocks: f.own.count(), items: 1, done: true };
        let each = self.shown.iter().map(|(c, t)| match t.facts.kind {
            matrix_core::Kind::Dir => self.counts[*c].sizes.counted(&t.at).map(|t| Weight { blocks: t.blocks, items: t.items, done: t.done }),
            _ => Some(file(&t.facts)),
        });
        let each: Vec<Option<Weight>> = each.collect();
        let (mut all, mut whole, mut trees) = (0, true, Vec::new());
        let mut linked = self.shown.iter().any(|(_, t)| t.facts.link_id.is_some());
        for c in &self.counts {
            match c.sizes.known() {
                Known::Whole(u) => {
                    let top: &usage_core::Node = &u.nodes[u.root];
                    all += top.blocks.saturating_sub(top.own + c.notes);
                    linked |= top.linked;
                    trees.push(u as &Usage);
                }
                _ if c.sizes.stopped() => whole = false,
                _ => return Weights { unit: 512, now: now(), each, all: None, trees: Vec::new() },
            }
        }
        let all = match (whole, linked) {
            (false, _) => Frees::AtLeast(each.iter().flatten().map(|w| w.blocks).sum()),
            (_, true) => Frees::AtMost(all),
            _ => Frees::Exactly(all),
        };
        Weights { unit: 512, now: now(), each, all: Some(all), trees }
    }

    fn empty(&mut self, yes: Agreed) -> Result<(), String> {
        if self.job.is_some() {
            return Err(trash::BUSY.into());
        }
        let ((tx, rx), hook) = (channel(), self.hook.take());
        std::thread::Builder::new()
            .name("matrix-empty-trash".into())
            .spawn(move || drop(tx.send(clear(yes.things(), hook))))
            .map_err(|_| "the computer has too much to do".to_string())?;
        self.job = Some(rx);
        Ok(())
    }

    fn emptied(&mut self) -> Option<Emptied> {
        let e = match self.job.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(e) => e,
            Err(TryRecvError::Disconnected) => Emptied::Stopped { removed: 0, left: self.shown.len(), why: "it broke off".into() },
        };
        self.job = None;
        Some(e)
    }
}

#[cfg(test)]
thread_local! {
    /// A test's: told of the place something is about to be put at, after everything that is looked at before.
    pub(crate) static JUST_BEFORE: std::cell::RefCell<Option<Box<dyn FnMut(&Path)>>> = const { std::cell::RefCell::new(None) };
}
/// Called with the place right before it is taken.
pub(crate) fn just_before(_dst: &Path) {
    #[cfg(test)]
    JUST_BEFORE.with_borrow_mut(|h| h.iter_mut().for_each(|h| h(_dst)));
}

/// `src` becomes `dst`, never in place of something, a link to nowhere included: in one step where the system can, else after a look.
pub(crate) fn rename_new(src: &Path, dst: &Path) -> std::io::Result<()> {
    just_before(dst);
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use rustix::io::Errno;
        match renameat_with(CWD, src, CWD, dst, RenameFlags::NOREPLACE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {} // not on this kernel or file system
            r => return r.map_err(Into::into),
        }
    }
    if std::fs::symlink_metadata(dst).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(src, dst)
}

/// The disk for one lot that goes back: `trash_core` sees of the notes those of the thing at hand.
struct Lot {
    index: String,
    /// The note of each name, by trash_core's rule, and whether its thing is back.
    notes: std::collections::HashMap<String, (trash_core::Entry, bool)>,
    at: Option<String>,
}

impl Lot {
    fn of(home: &str) -> Lot {
        let notes = trash_core::entries(&mut HostFs, home).into_iter().map(|e| (e.name.clone(), (e, false))).collect();
        Lot { index: join(&trash_dir(home), INDEX), notes, at: None }
    }
    fn back(&mut self, t: &Taken) -> Result<(), String> {
        self.at = Some(t.name.clone());
        trash::put_back(self, t)
    }
    fn done(self) -> Result<(), String> {
        let index = HostFs.read_file(&self.index).unwrap_or_default();
        let left = trash_core::index_without(&index, |e| self.notes.get(&e.name).is_some_and(|n| n.1));
        left.map_or(Ok(()), |left| HostFs.write_file(&self.index, &left))
    }
}

impl TrashFs for Lot {
    fn stat(&mut self, path: &str) -> Option<Node> {
        HostFs.stat(path)
    }
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String> {
        HostFs.rename(src, dst)
    }
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        let (e, back) = self.notes.get(self.at.as_ref().filter(|_| path == self.index)?)?;
        (!back).then(|| trash_core::render_index(std::slice::from_ref(e)).into_bytes())
    }
    /// The thing is back: what is left of the notes it saw is none.
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let at = self.at.as_ref().filter(|_| path == self.index && bytes.is_empty()).ok_or(NEVER)?;
        self.notes.get_mut(at).ok_or(NEVER)?.1 = true;
        Ok(())
    }
    fn mkdir(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn set_attr(&mut self, _: &str, _: &str, _: Attr) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn get_attr(&mut self, _: &str, _: &str) -> Option<Attr> {
        None
    }
    fn remove_attr(&mut self, _: &str, _: &str) {}
    fn query(&mut self, _: &str) -> Vec<(u64, String)> {
        Vec::new()
    }
    fn list(&mut self, _: &str) -> Result<Vec<String>, String> {
        Err(NEVER.into())
    }
    fn unlink(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn rmdir(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn append_file(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
        Err(NEVER.into())
    }
}

/// The host's disk for `trash_core`, by absolute path. It has no identity to write a record on, so the Trash keeps its index.
struct HostFs;

const NEVER: &str = "only the emptying of the Trash removes anything";

impl TrashFs for HostFs {
    /// The thing itself: a link in the Trash's place is no folder.
    fn stat(&mut self, path: &str) -> Option<Node> {
        std::fs::symlink_metadata(path).ok().map(|m| Node { dir: m.is_dir(), id: None })
    }
    /// The Trash is its person's alone.
    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        DirBuilder::new().mode(0o700).create(path).map_err(|e| format!("no Trash can be made on its disk ({})", words(e)))
    }
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String> {
        rename_new(Path::new(src), Path::new(dst)).map_err(|e| if e.kind() == ErrorKind::AlreadyExists { format!("{dst} already exists") } else { words(e) })
    }
    fn set_attr(&mut self, _: &str, _: &str, _: Attr) -> Result<(), String> {
        Err("no attributes".into())
    }
    fn get_attr(&mut self, _: &str, _: &str) -> Option<Attr> {
        None
    }
    fn remove_attr(&mut self, _: &str, _: &str) {}
    fn query(&mut self, _: &str) -> Vec<(u64, String)> {
        Vec::new()
    }
    fn list(&mut self, _: &str) -> Result<Vec<String>, String> {
        Err(NEVER.into())
    }
    fn unlink(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn rmdir(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
    /// The Trash's own index, whole or not at all: written beside it under a name nothing has, then put in its place.
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let (new, f) = (0..100)
            .map(|n| format!("{path}.new{n}"))
            .find_map(|new| match OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None, // somebody's file, or one left by a crash
                r => Some((new, r)),
            })
            .ok_or("the Trash's notes cannot be written")?;
        f.map_err(words)?.write_all(bytes).map_err(words)?;
        std::fs::rename(&new, path).map_err(words)
    }
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let mut f = OpenOptions::new().append(true).create(true).mode(0o600).custom_flags(NOFOLLOW).open(path).map_err(words)?;
        f.write_all(bytes).map_err(words)
    }
}

const NOFOLLOW: i32 = rustix::fs::OFlags::NOFOLLOW.bits() as i32;

#[cfg(test)]
mod tests {
    use super::*;

    /// In a test everything under a folder named `disk2` is on another disk than the rest.
    fn two_disks(p: &Path) -> Result<u64, String> {
        dev(p).map(|_| p.components().any(|c| c.as_os_str() == "disk2") as u64)
    }
    struct Place {
        _d: tempfile::TempDir,
        top: PathBuf,
    }
    /// `home/a.txt`, `home/sub/`, `disk2/b.txt`, `disk2/deep/er/c.txt`.
    fn place() -> (Place, HostTrash) {
        let d = tempfile::tempdir().unwrap();
        let top = std::fs::canonicalize(d.path()).unwrap();
        for f in ["home/sub", "disk2/deep/er"] {
            std::fs::create_dir_all(top.join(f)).unwrap();
        }
        for f in ["home/a.txt", "disk2/b.txt", "disk2/deep/er/c.txt"] {
            std::fs::write(top.join(f), f).unwrap();
        }
        let t = HostTrash { dev: two_disks, ..HostTrash::new(top.clone(), Some(top.join("home"))) };
        (Place { _d: d, top }, t)
    }

    #[test]
    fn hosttrash_the_persons_own_on_their_disk_else_the_volumes() {
        let (p, mut t) = place();
        let a = t.take("home/a.txt").unwrap();
        assert_eq!((Path::new(&a.home), a.name.as_str()), (p.top.join("home").as_path(), "a.txt"));
        assert_eq!(std::fs::read(p.top.join("home/.Trash/a.txt")).unwrap(), b"home/a.txt");
        assert_eq!(std::fs::metadata(p.top.join("home/.Trash")).unwrap().mode() & 0o777, 0o700);
        for f in ["disk2/b.txt", "disk2/deep/er/c.txt"] {
            let b = t.take(f).unwrap();
            assert_eq!(Path::new(&b.home), p.top.join("disk2"), "{f}");
            assert!(!p.top.join(f).exists() && p.top.join("disk2/.Trash").join(&b.name).exists());
            t.put_back(&b).unwrap();
            assert_eq!(std::fs::read(p.top.join(f)).unwrap(), f.as_bytes());
        }
        t.put_back(&a).unwrap();
        assert!(p.top.join("home/a.txt").exists());
        // The home folder is on another disk than what is in it: that disk's.
        let mut t = HostTrash { dev: |p| dev(p).map(|_| !p.ends_with("home") as u64), ..HostTrash::new(p.top.clone(), Some(p.top.join("home"))) };
        assert_eq!(t.home_of(&p.top.join("home/sub")).unwrap_err(), "it is the place of another disk");
        t.dev = |p| dev(p).map(|_| p.components().any(|c| c.as_os_str() == "sub") as u64);
        std::fs::write(p.top.join("home/sub/x"), "x").unwrap();
        assert_eq!(t.home_of(&p.top.join("home/sub/x")).unwrap(), p.top.join("home/sub"));
    }

    #[test]
    fn hosttrash_what_cannot_go_stays_as_it_was() {
        let (p, mut t) = place();
        let refused = |t: &mut HostTrash, f: &str, why: &str| {
            let e = t.take(f).unwrap_err();
            assert!(e.contains(why), "{f}: {e}");
        };
        // No Trash can be made there: something else has its name; a link is no Trash either, wherever it leads.
        std::fs::write(p.top.join("disk2/.Trash"), "mine").unwrap();
        refused(&mut t, "disk2/b.txt", ".Trash is a file");
        std::os::unix::fs::symlink(p.top.join("home/sub"), p.top.join("home/.Trash")).unwrap();
        refused(&mut t, "home/a.txt", ".Trash is a file");
        std::fs::remove_file(p.top.join("home/.Trash")).unwrap();
        // The Trash's own notes' name, in a Trash that has none yet.
        std::fs::write(p.top.join("home/.index"), "a person's").unwrap();
        refused(&mut t, "home/.index", "keeps its own notes");
        refused(&mut t, "home/nothing.txt", "no longer there");
        refused(&mut t, "", "the folder this window was opened on");
        refused(&mut t, "home/../home/a.txt", "escapes the workspace root");
        // The rename fails: the second of a name as long as a name can be has none left in the Trash.
        let long = "n".repeat(255);
        for d in ["home", "home/sub"] {
            std::fs::write(p.top.join(d).join(&long), d).unwrap();
        }
        let first = t.take(&format!("home/{long}")).unwrap();
        refused(&mut t, &format!("home/sub/{long}"), "too long");
        // It did not go, and the Trash says nothing of it.
        for (f, is) in [("home/a.txt", "home/a.txt"), ("home/.index", "a person's"), ("disk2/b.txt", "disk2/b.txt"), ("disk2/.Trash", "mine"), (&format!("home/sub/{long}"), "home/sub")] {
            assert_eq!(std::fs::read_to_string(p.top.join(f)).unwrap(), is, "{f}");
        }
        assert_eq!(trash_core::entries(&mut HostFs, &first.home).len(), 1);
    }

    /// An index with two notes of one name (an older window left it): the listing, one put back alone and a lot agree with trash_core on
    /// the last, and a line that is no note stays as it is (SR10578).
    #[test]
    fn hosttrash_of_two_notes_of_a_name_all_take_the_last() {
        for lot in [false, true] {
            let (p, mut t) = place();
            let (home, index) = (p.top.join("home").to_string_lossy().into_owned(), p.top.join("home/.Trash/.index"));
            std::fs::create_dir(p.top.join("home/new")).unwrap();
            std::fs::write(p.top.join("home/new/a.txt"), "the newer").unwrap();
            std::fs::remove_file(p.top.join("home/a.txt")).unwrap();
            t.take("home/new/a.txt").unwrap();
            let note = std::fs::read_to_string(&index).unwrap();
            std::fs::write(&index, [b"a person's words \xff\n".as_slice(), format!("{home}/a.txt\ta.txt\t1\n{note}").as_bytes()].concat()).unwrap();
            let shown = t.things().unwrap();
            assert_eq!(shown.iter().map(|x| x.taken.path.as_str()).collect::<Vec<_>>(), ["home/new/a.txt"]);
            if lot {
                assert_eq!(t.put_all(&[shown[0].taken.clone()]), [None]);
            } else {
                t.put_back(&shown[0].taken).unwrap();
            }
            assert_eq!(std::fs::read_to_string(p.top.join("home/new/a.txt")).unwrap(), "the newer");
            assert!(!p.top.join("home/a.txt").exists());
            assert_eq!(std::fs::read(&index).unwrap(), b"a person's words \xff\n");
        }
    }

    #[test]
    fn hosttrash_a_link_goes_itself_and_comes_back() {
        let (p, mut t) = place();
        std::os::unix::fs::symlink("a.txt", p.top.join("home/way")).unwrap();
        let l = t.take("home/way").unwrap();
        assert!(p.top.join("home/a.txt").exists() && std::fs::symlink_metadata(p.top.join("home/way")).is_err());
        t.put_back(&l).unwrap();
        assert_eq!(std::fs::read_link(p.top.join("home/way")).unwrap(), Path::new("a.txt"));
    }

    /// Two windows at one Trash: every note is kept, and everything comes back.
    #[test]
    fn hosttrash_two_windows_lose_no_note() {
        let (p, _) = place();
        for i in 0..80 {
            std::fs::write(p.top.join(format!("home/f{i}")), i.to_string()).unwrap();
        }
        let window = |who: usize| {
            let top = p.top.clone();
            std::thread::spawn(move || {
                let mut t = HostTrash::new(top.clone(), Some(top.join("home")));
                let all: Vec<Taken> = (0..40).map(|i| t.take(&format!("home/f{}", 2 * i + who)).unwrap()).collect();
                // Half of them come back while the other window goes on.
                all.iter().step_by(2).for_each(|x| t.put_back(x).unwrap());
                all.into_iter().skip(1).step_by(2).collect::<Vec<_>>()
            })
        };
        let left: Vec<Taken> = [window(0), window(1)].into_iter().flat_map(|w| w.join().unwrap()).collect();
        let home = p.top.join("home").to_string_lossy().into_owned();
        assert_eq!((left.len(), trash_core::entries(&mut HostFs, &home).len()), (40, 40));
        let mut t = HostTrash::new(p.top.clone(), Some(p.top.join("home")));
        left.iter().for_each(|x| t.put_back(x).unwrap());
        assert!((0..80).all(|i| std::fs::read_to_string(p.top.join(format!("home/f{i}"))).unwrap() == i.to_string()));
        assert_eq!(std::fs::read_dir(p.top.join("home/.Trash")).unwrap().count(), 1, "its notes alone");
    }

    /// KEY-TOGGLE (LEDGER SR1916): a lot goes back as its things would one by one, and the notes after it are the same.
    #[test]
    fn hosttrash_a_lot_is_as_one_by_one() {
        let run = |lot: bool| {
            let (p, mut t) = place();
            for d in ["home", "home/sub"] {
                for f in ["x", "y", "z"] {
                    std::fs::write(p.top.join(d).join(f), format!("{d}/{f}")).unwrap();
                }
            }
            let paths = ["home/x", "home/sub/x", "disk2/b.txt", "home/y", "home/sub/y", "home/z"].map(String::from);
            let (all, not) = t.take_all(&paths);
            assert_eq!((all.len(), not), (6, None));
            // One's name is taken, one's folder has another's note besides, one is gone by hand, one stays.
            std::fs::write(p.top.join("home/x"), "new").unwrap();
            std::fs::remove_file(p.top.join("home/.Trash/z")).unwrap();
            let some: Vec<Taken> = [1, 0, 2, 5, 4].map(|i| all[i].clone()).into();
            let not: Vec<Option<String>> = if lot { t.put_all(&some) } else { some.iter().map(|x| t.put_back(x).err()).collect() };
            let mut left: Vec<String> = [("home"), ("disk2")].iter().flat_map(|h| trash_core::entries(&mut HostFs, p.top.join(h).to_str().unwrap())).map(|e| e.name).collect();
            left.sort();
            (not, left, std::fs::read_to_string(p.top.join("home/sub/x")).unwrap(), std::fs::read_to_string(p.top.join("home/x")).unwrap())
        };
        let (a, b) = (run(true), run(false));
        assert_eq!(a, b);
        assert_eq!((a.0.iter().map(Option::is_some).collect::<Vec<_>>(), a.1, a.3.as_str()), (vec![false, true, false, true, false], vec!["x".into(), "y".into(), "z".into()], "new"));
    }

    /// The Trash was cleared by hand and its notes were not: what comes now goes back where IT was.
    #[test]
    fn hosttrash_old_notes_are_not_believed() {
        let (p, mut t) = place();
        t.take("home/a.txt").unwrap();
        std::fs::remove_file(p.top.join("home/.Trash/a.txt")).unwrap();
        std::fs::write(p.top.join("home/sub/a.txt"), "another").unwrap();
        let b = t.take("home/sub/a.txt").unwrap();
        t.put_back(&b).unwrap();
        assert_eq!(std::fs::read_to_string(p.top.join("home/sub/a.txt")).unwrap(), "another");
        assert!(!p.top.join("home/a.txt").exists());
    }

    /// trash_core's own "empty", over this disk: refused, and everything is still there.
    #[test]
    fn hosttrash_this_disk_can_remove_nothing() {
        let (p, mut t) = place();
        let a = t.take("home/a.txt").unwrap();
        assert_eq!(trash_core::empty(&mut HostFs, &a.home).unwrap_err(), NEVER);
        let file = p.top.join("home/.Trash/a.txt");
        assert_eq!((HostFs.unlink(file.to_str().unwrap()), HostFs.rmdir(p.top.join("home/sub").to_str().unwrap())), (Err(NEVER.into()), Err(NEVER.into())));
        assert!(file.exists() && p.top.join("home/sub").exists());
        t.put_back(&a).unwrap();
    }

    /// Somebody else took the name in the same moment: what is there stays.
    #[test]
    fn hosttrash_a_rename_goes_over_nothing() {
        let (p, _) = place();
        let (a, b) = (p.top.join("home/a.txt"), p.top.join("home/b.txt"));
        std::fs::write(&b, "theirs").unwrap();
        assert_eq!(rename_new(&a, &b).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "theirs");
        assert!(a.exists());
    }
}
