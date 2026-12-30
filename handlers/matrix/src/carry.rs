// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. MATRIX-CARRY (LEDGER SR1918): the thread that copies and moves for the file window (usage_core `carry`).
//!
//! - **Counted first.** Everything that is to be copied, its names (can that disk hold them?), its bytes, and the room there is for them on the disk
//!   it goes to (R141): what cannot go is said before anything is written.
//! - **A move on one disk is a rename**, over nothing ([`rename_new`]).
//! - **A copy is written beside** its place, as [`HALF`]`<process>-<n>`, and has its name, over nothing, once it is whole: contents, holes, times,
//!   modes (not set-user and set-group; the owner is who copies), a link as a link. Attributes, access lists and names shared by hard links are not
//!   kept. Files are reached from folder to folder by descriptors, no link is opened and no other disk entered; a device, a pipe or a socket is
//!   never opened. A file that is not the same when it is read to its end as when it was opened is not copied, and that is said.
//! - **Stopped, or failed:** what is whole stays. Of what is not, only what THIS job made is taken away again: known by the numbers its own
//!   descriptors gave, never by its name ([`Made::away`]). A crash can leave such a file; nothing sweeps it.
//! - An original that was to be moved to another disk stays where it is: what happens to it is the window's one decision.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;

use matrix_core::Kind;
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, Stat, Timespec, Timestamps, fchmod, fstat, fstatvfs, futimens, mkdirat, openat, readlinkat, statat, symlinkat, unlinkat, utimensat};
use rustix::io::Errno;
use usage_core::Held as _;
use usage_core::carry::{Carrying, Ended, Give, HALF, Went, no_room};
use usage_core::mend::Part;
use usage_core::model::{Budget, Config, build};
use usage_core::name::{Holds, refused};

use crate::bin::{id_of, inside, just_before, rename_new, words};
use crate::empty::folder;
use crate::hands::{holds, no_name};
use crate::volume::StdVolume;

/// Told of what is about to be done, and to what (a test's).
pub(crate) type Hook = Box<dyn FnMut(&str, &Path) + Send>;

const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const CHUNK: usize = 1 << 20;
const HOLE: usize = 1 << 16;
/// The largest file FAT can hold.
const FAT_MOST: u64 = u32::MAX as u64;
const FAT: u64 = 0x4d44;

/// How far it is, for the face; and whether to stop.
#[derive(Default)]
pub(crate) struct Told {
    pub stop: AtomicBool,
    counted: AtomicBool,
    things: AtomicU64,
    of: AtomicU64,
    bytes: AtomicU64,
    of_bytes: AtomicU64,
}

/// A lot on its way.
pub(crate) struct Job {
    told: Arc<Told>,
    ends: Receiver<Ended>,
    n: usize,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    pub fn begin(root: PathBuf, gives: Vec<Give>, hook: Option<Hook>) -> Result<Job, String> {
        let (told, (tx, ends), n) = (Arc::new(Told::default()), channel(), gives.len());
        let t = told.clone();
        let thread = std::thread::Builder::new()
            .name("matrix-carry".into())
            .spawn(move || drop(tx.send(run(&root, gives, &t, hook))))
            .map_err(|_| "the computer has too much to do".to_string())?;
        Ok(Job { told, ends, n, thread: Some(thread) })
    }
    pub fn stop(&self) {
        self.told.stop.store(true, Relaxed);
    }
    pub fn far(&self) -> Carrying {
        let t = &self.told;
        match self.ends.try_recv() {
            Ok(e) => Carrying::Ended(e),
            Err(TryRecvError::Disconnected) => Carrying::Ended(Ended { not: vec![(String::new(), "it broke off".into())], stopped: Some(self.n), ..Ended::default() }),
            Err(TryRecvError::Empty) if !t.counted.load(Relaxed) => Carrying::Counting { things: t.of.load(Relaxed), bytes: t.of_bytes.load(Relaxed) },
            Err(TryRecvError::Empty) => {
                let (of, of_bytes) = (t.of.load(Relaxed), t.of_bytes.load(Relaxed));
                Carrying::Going { things: t.things.load(Relaxed).min(of), of, bytes: t.bytes.load(Relaxed).min(of_bytes), of_bytes }
            }
        }
    }
}

/// A window that closes stops it, and it tidies up before the window is gone: no longer than a piece of a file takes.
impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Why one thing did not go.
enum No {
    /// This one; the others may.
    This(String),
    /// Nor will any other.
    All(String),
    Stopped,
}
impl From<Errno> for No {
    fn from(e: Errno) -> No {
        match e {
            Errno::NOSPC | Errno::DQUOT => No::All("the disk is full".into()),
            Errno::LOOP | Errno::NOTDIR => No::This("something else was put in its place meanwhile".into()),
            Errno::XDEV => No::This("it holds the place of another disk".into()),
            e => No::This(no_name(e.into())),
        }
    }
}
impl From<std::io::Error> for No {
    fn from(e: std::io::Error) -> No {
        if e.kind() == ErrorKind::StorageFull { No::All("the disk is full".into()) } else { No::This(words(e)) }
    }
}

fn number(s: &Stat) -> u64 {
    id_of(s.st_ino as u64, s.st_dev as u64)
}
fn kind(s: &Stat) -> FileType {
    FileType::from_raw_mode(s.st_mode)
}
/// What it holds on the disk, a hole not counted.
fn weight(s: &Stat) -> u64 {
    (s.st_size as u64).min(s.st_blocks as u64 * 512)
}
fn cname(n: &OsStr) -> Result<CString, No> {
    CString::new(n.as_bytes()).map_err(|_| No::This("its name is not one a file can have".into()))
}
fn times(s: &Stat) -> Timestamps {
    let t = |sec: i64, nsec: i64| Timespec { tv_sec: sec, tv_nsec: nsec };
    Timestamps { last_access: t(s.st_atime as i64, s.st_atime_nsec as i64), last_modification: t(s.st_mtime as i64, s.st_mtime_nsec as i64) }
}
/// What a file was when it was opened: is it still, it was read whole.
fn state(s: &Stat) -> (i64, i64, i64, i64, i64) {
    (s.st_size as i64, s.st_mtime as i64, s.st_mtime_nsec as i64, s.st_ctime as i64, s.st_ctime_nsec as i64)
}
fn names(d: &OwnedFd) -> Result<Vec<CString>, Errno> {
    let mut v = Vec::new();
    for e in Dir::read_from(d)? {
        let e = e?;
        if !matches!(e.file_name().to_bytes(), b"." | b"..") {
            v.push(e.file_name().to_owned());
        }
    }
    Ok(v)
}

/// Where a thing goes: the folder, its disk, and what that can hold.
struct Place {
    path: PathBuf,
    fd: OwnedFd,
    dev: u64,
    holds: Holds,
    most: u64,
}
impl Place {
    fn of(path: PathBuf) -> Result<Place, String> {
        let fd = openat(CWD, &path, FOLDER, Mode::empty()).map_err(|e| no_name(e.into()))?;
        let dev = fstat(&fd).map_err(|e| no_name(e.into()))?.st_dev as u64;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let most = if rustix::fs::fstatfs(&fd).is_ok_and(|s| s.f_type as u64 & 0xffff_ffff == FAT) { FAT_MOST } else { u64::MAX };
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let most = u64::MAX;
        Ok(Place { holds: holds(&path), path, fd, dev, most })
    }
    /// The bytes a person may still write there.
    fn free(&self) -> u64 {
        fstatvfs(&self.fd).map_or(u64::MAX, |v| v.f_bavail.saturating_mul(v.f_frsize))
    }
    /// Could it hold a thing of this name and kind?
    fn can(&self, name: &CStr, s: &Stat) -> Result<(), No> {
        if self.holds == Holds::Windows {
            let n = name.to_str().map_err(|_| No::This("the disk it goes to cannot have a name that is no text".into()))?;
            if let Some(why) = refused(n, self.holds) {
                return Err(No::This(format!("\u{201c}{n}\u{201d}: {}", why.replace("the disk it is on", "the disk it goes to"))));
            }
            if kind(s) == FileType::Symlink {
                return Err(No::This(format!("\u{201c}{n}\u{201d} is a link, and the disk it goes to has none")));
            }
        }
        if kind(s) == FileType::RegularFile && s.st_size as u64 > self.most {
            return Err(No::This(format!("\u{201c}{}\u{201d} is larger than a file can be on the disk it goes to", name.to_string_lossy())));
        }
        Ok(())
    }
}

/// What this job has made of the thing at hand, by number.
#[derive(Default)]
struct Made(HashSet<u64>);

impl Made {
    /// Take away `name` in `at`, if this job made it, and what is in it that this job made. Whatever else is found stays, and what holds it.
    fn away(&self, at: &OwnedFd, name: &CStr) {
        let Ok(s) = statat(at, name, AtFlags::SYMLINK_NOFOLLOW) else { return };
        if !self.0.contains(&number(&s)) {
            return;
        }
        if kind(&s) != FileType::Directory {
            let _ = unlinkat(at, name, AtFlags::empty());
            return;
        }
        let Ok(d) = folder(at, name, Some(s.st_dev as u64)) else { return };
        let _ = fchmod(&d, Mode::RWXU); // it may have its own mode already
        for n in names(&d).unwrap_or_default() {
            self.away(&d, &n);
        }
        let _ = unlinkat(at, name, AtFlags::REMOVEDIR);
    }
}

struct Run<'a> {
    told: &'a Told,
    hook: Option<Hook>,
    made: Made,
    special: u64,
}

/// A thing as it was counted.
struct Counted {
    abs: PathBuf,
    things: u64,
    bytes: u64,
    needs: u64,
    special: u64,
    renamed: bool,
}

impl Run<'_> {
    fn tell(&mut self, what: &str, p: &Path) {
        if let Some(h) = &mut self.hook {
            h(what, p);
        }
    }
    fn on(&self) -> Result<(), No> {
        if self.told.stop.load(Relaxed) { Err(No::Stopped) } else { Ok(()) }
    }

    /// Everything in `name` of `at`: is there anything the place cannot hold, how much is it.
    fn count(&self, at: &OwnedFd, name: &CStr, dev: u64, to: &Place, c: &mut Counted, depth: usize) -> Result<(), No> {
        self.on()?;
        let s = statat(at, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if depth > 0 {
            to.can(name, &s)?; // the top one gets the name that was planned for it
        }
        match kind(&s) {
            FileType::Directory => {
                let d = folder(at, name, Some(dev))?;
                if depth > 1000 {
                    return Err(No::This("its folders lie too deep in each other".into()));
                }
                for n in names(&d)? {
                    self.count(&d, &n, dev, to, c, depth + 1)?;
                }
                c.needs += 4096;
            }
            FileType::RegularFile => {
                let w = weight(&s);
                c.bytes += w;
                c.needs += w.next_multiple_of(4096);
                self.told.of_bytes.fetch_add(w, Relaxed);
            }
            FileType::Symlink => c.needs += 4096,
            _ => {
                c.special += 1;
                return Ok(());
            }
        }
        c.things += 1;
        self.told.of.fetch_add(1, Relaxed);
        Ok(())
    }

    /// One thing of the lot, looked at and counted; nothing is written.
    fn look(&self, root: &Path, g: &Give, to: &Place) -> Result<Counted, No> {
        let abs = inside(root, &g.from).map_err(No::This)?;
        let (Some(up), Some(leaf)) = (abs.parent(), abs.file_name()) else { return Err(No::This("it is the disk itself".into())) };
        let (at, leaf) = (openat(CWD, up, FOLDER, Mode::empty())?, cname(leaf)?);
        let s = statat(&at, &leaf, AtFlags::SYMLINK_NOFOLLOW)?;
        if number(&s) != g.id {
            return Err(No::This("something else has its place now".into()));
        }
        if to.path.starts_with(&abs) {
            return Err(No::This("it cannot go into itself".into()));
        }
        to.can(&cname(OsStr::new(&g.name))?, &s)?;
        let renamed = g.cut && s.st_dev as u64 == to.dev;
        let mut c = Counted { abs, things: 0, bytes: 0, needs: 0, special: 0, renamed };
        if renamed {
            c.things = 1;
            self.told.of.fetch_add(1, Relaxed);
            return Ok(c);
        }
        if kind(&s) == FileType::Directory && fstat(&at)?.st_dev != s.st_dev {
            return Err(No::This("it is the place of another disk".into()));
        }
        self.count(&at, &leaf, s.st_dev as u64, to, &mut c, 0)?;
        if c.things == 0 {
            return Err(No::This("a device, a pipe or a socket is never copied".into()));
        }
        if g.cut && c.special > 0 {
            return Err(No::This("it holds devices, pipes or sockets, which are never copied".into()));
        }
        Ok(c)
    }

    /// The contents of a file into a new one, holes as holes.
    fn pour(&mut self, from: &mut File, to: &mut File, s: &Stat, name: &Path) -> Result<(), No> {
        let sparse = (s.st_blocks as u64) * 512 < s.st_size as u64;
        let (mut buf, mut at) = (vec![0u8; CHUNK], 0u64);
        loop {
            self.on()?;
            self.tell("read", name);
            let mut n = 0;
            while n < CHUNK {
                match from.read(&mut buf[n..]) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) => return Err(e.into()),
                }
            }
            if n == 0 {
                break;
            }
            for piece in buf[..n].chunks(HOLE) {
                if sparse && piece.iter().all(|b| *b == 0) {
                    to.seek(SeekFrom::Current(piece.len() as i64))?;
                } else {
                    to.write_all(piece)?;
                    self.told.bytes.fetch_add(piece.len() as u64, Relaxed);
                }
            }
            at += n as u64;
        }
        to.set_len(at)?;
        if at != s.st_size as u64 || state(&fstat(&*from)?) != state(s) {
            return Err(No::This("it changed while it was being copied".into()));
        }
        Ok(())
    }

    /// `name` of `at`, and all that is in it, as `new` in `to`, which is not there yet.
    fn copy(&mut self, at: &OwnedFd, name: &CStr, to: &OwnedFd, new: &CStr, shown: &Path) -> Result<(), No> {
        self.on()?;
        let s = statat(at, name, AtFlags::SYMLINK_NOFOLLOW)?;
        match kind(&s) {
            FileType::Directory => {
                let d = folder(at, name, Some(s.st_dev as u64))?;
                mkdirat(to, new, Mode::RWXU)?;
                let n = folder(to, new, None)?;
                self.made.0.insert(number(&fstat(&n)?));
                for e in names(&d)? {
                    self.copy(&d, &e, &n, &e, &shown.join(OsStr::from_bytes(e.to_bytes())))?;
                }
                fchmod(&n, Mode::from_raw_mode(s.st_mode & 0o1777))?;
                futimens(&n, &times(&s))?;
            }
            FileType::RegularFile => {
                let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
                #[cfg(any(target_os = "linux", target_os = "android"))]
                let fd = match openat(at, name, flags | OFlags::NOATIME, Mode::empty()) {
                    Err(Errno::PERM) => openat(at, name, flags, Mode::empty()),
                    r => r,
                }?;
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                let fd = openat(at, name, flags, Mode::empty())?;
                let is = fstat(&fd)?;
                if number(&is) != number(&s) || kind(&is) != FileType::RegularFile {
                    return Err(No::This("something else was put in its place meanwhile".into()));
                }
                let out = openat(to, new, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR)?;
                self.made.0.insert(number(&fstat(&out)?));
                let (mut from, mut out) = (File::from(fd), File::from(out));
                self.pour(&mut from, &mut out, &is, shown)?;
                fchmod(&out, Mode::from_raw_mode(is.st_mode & 0o1777))?;
                futimens(&out, &times(&is))?;
            }
            FileType::Symlink => {
                let goes = readlinkat(at, name, Vec::new())?;
                symlinkat(&goes, to, new)?;
                self.made.0.insert(number(&statat(to, new, AtFlags::SYMLINK_NOFOLLOW)?));
                // Its own time, where the disk keeps one.
                let _ = utimensat(to, new, &times(&s), AtFlags::SYMLINK_NOFOLLOW);
            }
            _ => {
                self.special += 1;
                return Ok(());
            }
        }
        self.told.things.fetch_add(1, Relaxed);
        Ok(())
    }

    /// The whole thing written beside its place, then given its name. Whatever goes wrong, nothing of it is left.
    fn beside(&mut self, c: &Counted, g: &Give, to: &Place) -> Result<(), No> {
        let (up, leaf) = (openat(CWD, c.abs.parent().unwrap_or(&c.abs), FOLDER, Mode::empty())?, cname(c.abs.file_name().unwrap_or_default())?);
        let mut n = 0u32;
        let half = loop {
            let half = format!("{HALF}{}-{n}", std::process::id());
            // A name nothing has: what is there, by whatever name, is not this job's.
            match statat(&to.fd, half.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
                Err(Errno::NOENT) => break half,
                _ if n > 10_000 => return Err(No::This("there are too many unfinished copies there".into())),
                _ => n += 1,
            }
        };
        let raw = cname(OsStr::new(&half))?;
        self.made = Made::default();
        let r = self.copy(&up, &leaf, &to.fd, &raw, &c.abs).and_then(|()| {
            self.tell("name", &to.path.join(&g.name));
            just_before(&to.path);
            let (a, b) = (to.path.join(&half), to.path.join(&g.name));
            // By the folder's path: is it the folder it was? Its descriptor says where it is now.
            let same = statat(CWD, &to.path, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|s| fstat(&to.fd).is_ok_and(|f| number(&f) == number(&s)));
            if !same {
                return Err(No::This("the folder it was to go to is no longer there".into()));
            }
            rename_new(&a, &b).map_err(|e| No::This(no_name(e)))
        });
        if r.is_err() {
            self.made.away(&to.fd, &raw);
        }
        r
    }
}

/// THE LOT, from the first look to the last name.
pub(crate) fn run(root: &Path, gives: Vec<Give>, told: &Told, hook: Option<Hook>) -> Ended {
    let mut r = Run { told, hook, made: Made::default(), special: 0 };
    let (mut e, n) = (Ended::default(), gives.len());
    // Most lots go to one folder; one that goes back goes to where each thing was.
    let mut places: HashMap<String, Result<Place, String>> = HashMap::new();
    for g in &gives {
        if !places.contains_key(&g.folder) {
            let path = if g.folder.trim_matches('/').is_empty() { Ok(root.to_path_buf()) } else { inside(root, &g.folder) };
            places.insert(g.folder.clone(), path.and_then(Place::of));
        }
    }
    let to = |g: &Give| places[&g.folder].as_ref();
    let mut lot: Vec<(Give, Counted)> = Vec::new();
    for g in gives {
        let c = to(&g).map_err(|why| No::This(why.clone())).and_then(|p| r.look(root, &g, p));
        match c {
            Ok(c) => lot.push((g, c)),
            Err(No::This(why) | No::All(why)) => e.not.push((g.from, why)),
            Err(No::Stopped) => {
                e.stopped = Some(n);
                return e;
            }
        }
    }
    // Room for all of it, before the first is begun.
    let needs: u64 = lot.iter().map(|l| l.1.needs).sum();
    if let Some(free) = lot.iter().find(|l| l.1.needs > 0).and_then(|l| to(&l.0).ok()).map(Place::free).filter(|&f| needs > f) {
        let why = no_room(needs, free);
        e.not = lot.into_iter().map(|l| (l.0.from, why.clone())).chain(e.not).collect();
        return e;
    }
    told.counted.store(true, Relaxed);
    let mut all: Option<String> = None;
    for (g, c) in lot {
        if let Some(why) = &all {
            e.not.push((g.from, why.clone()));
            continue;
        }
        if let Some(n) = &mut e.stopped {
            *n += 1;
            continue;
        }
        if told.stop.load(Relaxed) {
            e.stopped = Some(1);
            continue;
        }
        let Ok(p) = to(&g) else { continue };
        let at = p.path.join(&g.name);
        let mut itself = c.renamed;
        let did = if c.renamed {
            r.tell("move", &c.abs);
            match rename_new(&c.abs, &at) {
                Ok(()) => {
                    told.things.fetch_add(1, Relaxed);
                    Ok(())
                }
                // One disk mounted in two places: a copy after all.
                Err(e) if e.kind() == ErrorKind::CrossesDevices => {
                    itself = false;
                    r.look(root, &Give { cut: false, ..g.clone() }, p).and_then(|c| if c.needs > p.free() { Err(No::This(no_room(c.needs, p.free()))) } else { r.beside(&c, &g, p) })
                }
                Err(e) => Err(No::This(no_name(e))),
            }
        } else {
            r.beside(&c, &g, p)
        };
        match did {
            Ok(()) => {
                let path = matrix_core::join(&g.folder, &g.name);
                let mut vol = StdVolume::new(root);
                let facts = vol.facts(&path);
                let part = facts.as_ref().filter(|_| !itself).and_then(|f| if f.kind == Kind::Dir { counted(vol, &path) } else { Some(Part::one(&path, f)) });
                e.went.push(Went { from: g.from, to: path, id: facts.map_or(0, |f| f.id), itself, leaves: g.cut && !itself, bytes: c.bytes, part });
            }
            Err(No::This(why)) => e.not.push((g.from, why)),
            Err(No::All(why)) => {
                e.not.push((g.from, why.clone()));
                all = Some(why);
            }
            Err(No::Stopped) => e.stopped = Some(1),
        }
    }
    e.special = r.special;
    e
}

/// The new thing's own sizes, by a walk of it alone.
fn counted(mut vol: StdVolume, path: &str) -> Option<Part> {
    let config = Config { now: 0, old_days: None, old_min_blocks: 0, whole_volume: false };
    build(&mut vol, path, &Budget::default(), config).ok().and_then(|u| Part::from_tree(&u, path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::time::{Duration, SystemTime};

    struct Two {
        _d: tempfile::TempDir,
        top: PathBuf,
    }
    /// `src` with things in it, `dst` with nothing.
    fn two() -> Two {
        let d = tempfile::tempdir().unwrap();
        let t = Two { top: std::fs::canonicalize(d.path()).unwrap(), _d: d };
        std::fs::create_dir_all(t.top.join("src/pack/deep")).unwrap();
        std::fs::create_dir(t.top.join("dst")).unwrap();
        t
    }
    /// Bytes that are not zeros, `n` of them.
    fn noise(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[3] | 1).collect()
    }
    impl Two {
        fn put(&self, p: &str, b: &[u8]) {
            std::fs::write(self.top.join(p), b).unwrap();
        }
        fn read(&self, p: &str) -> Vec<u8> {
            std::fs::read(self.top.join(p)).unwrap()
        }
        fn give(&self, from: &str, name: &str, cut: bool) -> Give {
            let m = std::fs::symlink_metadata(self.top.join(from)).unwrap();
            Give { from: from.into(), id: id_of(m.ino(), m.dev()), folder: "dst".into(), name: name.into(), cut }
        }
        /// What is in `dst`, sorted.
        fn there(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(self.top.join("dst")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            v.sort();
            v
        }
        fn run(&self, gives: Vec<Give>, hook: impl FnMut(&str, &Path) + Send + 'static) -> Ended {
            run(&self.top, gives, &Told::default(), Some(Box::new(hook)))
        }
    }
    fn why(e: &Ended) -> Vec<&str> {
        e.not.iter().map(|n| n.1.as_str()).collect()
    }
    fn half(n: u32) -> String {
        format!("{HALF}{}-{n}", std::process::id())
    }

    #[test]
    fn carry_a_copy_is_the_thing() {
        let t = two();
        t.put("src/pack/big", &noise(3 * CHUNK + 77));
        t.put("src/pack/none", b"");
        t.put("src/pack/deep/x", b"x");
        // 40 MB of which 8 KB are written, the last in the middle of nothing.
        let holes = File::create(t.top.join("src/pack/holes")).unwrap();
        holes.set_len(40 << 20).unwrap();
        std::os::unix::fs::FileExt::write_all_at(&holes, &[7; 4096], 20 << 20).unwrap();
        symlink("deep/x", t.top.join("src/pack/way")).unwrap();
        symlink("/nowhere", t.top.join("src/pack/lost")).unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::new(1_000_000_000, 123_000_000);
        for (p, mode) in [("big", 0o640), ("none", 0o4755), ("holes", 0o600), ("deep/x", 0o444), ("deep", 0o555), ("", 0o2750)] {
            let p = t.top.join("src/pack").join(p);
            File::open(&p).unwrap().set_times(std::fs::FileTimes::new().set_modified(old).set_accessed(old - Duration::from_secs(9))).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let link = Timestamps { last_access: Timespec { tv_sec: 5, tv_nsec: 0 }, last_modification: Timespec { tv_sec: 77, tv_nsec: 0 } };
        utimensat(CWD, t.top.join("src/pack/way"), &link, AtFlags::SYMLINK_NOFOLLOW).unwrap();
        let e = t.run(vec![t.give("src/pack", "pack", false), t.give("src/pack/deep/x", "alone", false)], |_, _| {});
        assert!(e.not.is_empty() && e.stopped.is_none() && e.special == 0, "{e:?}");
        assert_eq!(t.there(), ["alone", "pack"], "nothing half is left");
        assert_eq!(std::fs::metadata(t.top.join("src/pack/big")).unwrap().atime(), 1_000_000_000 - 9, "and it was not touched by being read");
        for p in ["big", "none", "holes", "deep/x", "deep", "", "way", "lost"] {
            let [a, b] = ["src/pack", "dst/pack"].map(|d| std::fs::symlink_metadata(t.top.join(d).join(p)).unwrap());
            assert_eq!((a.mtime(), a.mtime_nsec(), a.mode() & !0o6000, a.len()), (b.mtime(), b.mtime_nsec(), b.mode(), b.len()), "{p}");
            assert_ne!(a.ino(), b.ino());
            if a.is_file() {
                assert!(t.read(&format!("src/pack/{p}")) == t.read(&format!("dst/pack/{p}")), "{p}");
            }
        }
        let held = |p: &str| std::fs::metadata(t.top.join(p)).unwrap().blocks() * 512;
        assert!(held("dst/pack/holes") < 1 << 20 && held("src/pack/holes") < 1 << 20, "{}", held("dst/pack/holes"));
        for (p, to) in [("way", "deep/x"), ("lost", "/nowhere")] {
            assert_eq!(std::fs::read_link(t.top.join("dst/pack").join(p)).unwrap(), Path::new(to));
        }
        // It is counted as a walk of it counts.
        let part = e.went[0].part.as_ref().unwrap();
        let sum: u64 = ["", "big", "none", "holes", "deep", "deep/x", "way", "lost"].iter().map(|p| std::fs::symlink_metadata(t.top.join("dst/pack").join(p)).unwrap().blocks()).sum();
        assert_eq!((part.blocks(), e.went[0].leaves, e.went[0].itself), (sum, false, false));
        std::fs::set_permissions(t.top.join("src/pack/deep"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(t.top.join("dst/pack/deep"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Stopped in the middle: what was whole stays, the rest is not there; and a person's files that have such a name, before or put there meanwhile, are.
    #[test]
    fn carry_stopped_takes_away_only_its_own() {
        for swapped in [false, true] {
            let t = two();
            t.put("src/first", b"first");
            t.put("src/last", b"last");
            t.put("src/pack/a", &noise(5 * CHUNK));
            t.put("src/pack/deep/x", b"x");
            t.put(&format!("dst/{}", half(0)), b"a person's");
            let gives = vec![t.give("src/first", "first", false), t.give("src/pack", "pack", false), t.give("src/last", "last", false)];
            let (told, top) = (Arc::new(Told::default()), t.top.clone());
            let (stop, mut n) = (told.clone(), 0);
            let e = run(&t.top, gives, &told, Some(Box::new(move |what, p| {
                if what == "read" && p.ends_with("pack/a") {
                    n += 1;
                    if n == 3 {
                        let mine = top.join("dst").join(half(1));
                        assert!(mine.join("a").exists(), "it is under way");
                        if swapped {
                            // Another thing has the name of what is being written; what was written is elsewhere now.
                            std::fs::rename(&mine, top.join("src/taken")).unwrap();
                            std::fs::write(&mine, "another person's").unwrap();
                        } else {
                            std::fs::write(mine.join("theirs"), "put into it").unwrap();
                        }
                        stop.stop.store(true, Relaxed);
                    }
                }
            })));
            assert_eq!((e.went.len(), e.stopped, e.not.len()), (1, Some(2), 0));
            assert_eq!((t.read("dst/first").as_slice(), t.read(&format!("dst/{}", half(0))).as_slice()), (&b"first"[..], &b"a person's"[..]));
            if swapped {
                assert_eq!((t.there().len(), t.read(&format!("dst/{}", half(1))).as_slice()), (3, &b"another person's"[..]));
            } else {
                // The folder stays for what it holds that this job did not make, and holds nothing else.
                assert_eq!(std::fs::read_dir(t.top.join("dst").join(half(1))).unwrap().count(), 1);
                assert_eq!(t.read(&format!("dst/{}/theirs", half(1))), b"put into it");
            }
            assert_eq!(t.read("src/pack/a").len(), 5 * CHUNK);
        }
        // With nobody else about, nothing is left at all.
        let t = two();
        t.put("src/pack/a", &noise(5 * CHUNK));
        std::fs::set_permissions(t.top.join("src/pack/deep"), std::fs::Permissions::from_mode(0o500)).unwrap();
        let told = Arc::new(Told::default());
        let stop = told.clone();
        let e = run(&t.top, vec![t.give("src/pack", "pack", false)], &told, Some(Box::new(move |w, _| if w == "read" { stop.stop.store(true, Relaxed) })));
        assert_eq!((e.stopped, t.there().len()), (Some(1), 0));
    }

    #[test]
    fn carry_what_changed_is_not_copied_half_old() {
        for how in ["longer", "the same length", "another file"] {
            let t = two();
            t.put("src/log", &noise(3 * CHUNK));
            t.put("src/other", b"other");
            let (top, mut n) = (t.top.clone(), 0);
            let e = t.run(vec![t.give("src/log", "log", false), t.give("src/other", "other", false)], move |what, p| {
                n += (what == "read" && p.ends_with("log")) as u32;
                if n == 2 {
                    n += 1;
                    std::thread::sleep(Duration::from_millis(12));
                    match how {
                        "longer" => std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(p).unwrap(), b"more").unwrap(),
                        "the same length" => std::os::unix::fs::FileExt::write_all_at(&std::fs::OpenOptions::new().write(true).open(p).unwrap(), b"new", 0).unwrap(),
                        // Saved as most programs do: what is being read is the old one, whole.
                        _ => {
                            std::fs::write(top.join("src/new"), "new").unwrap();
                            std::fs::rename(top.join("src/new"), p).unwrap();
                        }
                    }
                }
            });
            // The old file lost its name, which its own record says too.
            assert_eq!((why(&e), t.there(), e.went.len()), (vec!["it changed while it was being copied"], vec!["other".to_string()], 1), "{how}");
        }
    }

    #[test]
    fn carry_goes_over_nothing_that_comes_late() {
        for cut in [false, true] {
            let t = two();
            t.put("src/a", b"mine");
            let top = t.top.clone();
            let e = t.run(vec![t.give("src/a", "a", cut)], move |what, _| {
                if matches!(what, "name" | "move") {
                    std::fs::write(top.join("dst/a"), "theirs").unwrap();
                }
            });
            assert_eq!((why(&e), t.read("dst/a").as_slice(), t.read("src/a").as_slice()), (vec!["something else has this name here"], &b"theirs"[..], &b"mine"[..]));
            assert_eq!(t.there(), ["a"]);
        }
        // The folder it goes to went away meanwhile: nothing is written elsewhere.
        let t = two();
        t.put("src/a", b"mine");
        let top = t.top.clone();
        let e = t.run(vec![t.give("src/a", "a", false)], move |what, _| {
            if what == "name" {
                std::fs::rename(top.join("dst"), top.join("gone")).unwrap();
                std::fs::create_dir(top.join("dst")).unwrap();
            }
        });
        assert_eq!((why(&e), t.there().len(), std::fs::read_dir(t.top.join("gone")).unwrap().count()), (vec!["the folder it was to go to is no longer there"], 0, 0));
    }

    /// A link is never gone through, one that comes in the place of a folder or a file meanwhile neither; what is no file is left out.
    #[test]
    fn carry_opens_no_link_and_no_device() {
        let t = two();
        std::fs::create_dir(t.top.join("secret")).unwrap();
        t.put("secret/word", b"secret");
        for f in ["src/pack/deep/word", "src/pack/word"] {
            t.put(f, b"open");
        }
        t.put("src/pack/a", b"a");
        std::fs::remove_file(t.top.join("src/pack/word")).unwrap();
        symlink(t.top.join("secret/word"), t.top.join("src/pack/word")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(t.top.join("src/pack/talk")).unwrap();
        let top = t.top.clone();
        let e = t.run(vec![t.give("src/pack", "pack", false)], move |what, p| {
            if what == "read" && !top.join("src/was").exists() && p.starts_with(top.join("src/pack")) {
                std::fs::rename(top.join("src/pack/deep"), top.join("src/was")).unwrap();
                symlink(top.join("secret"), top.join("src/pack/deep")).unwrap();
            }
        });
        let all = std::process::Command::new("grep").args(["-r", "secret"]).arg(t.top.join("dst")).output().unwrap(); // -r follows no link
        assert!(all.stdout.is_empty(), "{}", String::from_utf8_lossy(&all.stdout));
        assert_eq!((e.special, t.there().iter().filter(|n| n.starts_with(HALF)).count()), (1, 0), "{e:?}");
        // Alone it is refused, and to be moved to another disk a folder that holds one would be.
        let e = t.run(vec![t.give("src/pack/talk", "talk", false)], |_, _| {});
        assert_eq!(why(&e), ["a device, a pipe or a socket is never copied"]);
    }

    /// Said before anything is written: names and sizes the disk cannot hold, a folder into itself, what is gone or is another thing.
    #[test]
    fn carry_refused_before_it_begins() {
        let t = two();
        for f in ["src/pack/deep/why?", "src/pack/a"] {
            t.put(f, b"x");
        }
        let told = Told::default();
        let r = Run { told: &told, hook: None, made: Made::default(), special: 0 };
        let mut fat = Place::of(t.top.join("dst")).unwrap();
        (fat.holds, fat.most) = (Holds::Windows, FAT_MOST);
        let no = |g: &Give| match r.look(&t.top, g, &fat) {
            Err(No::This(w)) => w,
            _ => String::new(),
        };
        assert_eq!(no(&t.give("src/pack", "pack", false)), "\u{201c}why?\u{201d}: the disk it goes to cannot have \u{201c}?\u{201d} in a name");
        assert_eq!(no(&t.give("src/pack/a", "a.", false)), "\u{201c}a.\u{201d}: on the disk it goes to a name cannot end with a dot or a space");
        std::fs::remove_file(t.top.join("src/pack/deep/why?")).unwrap();
        symlink("a", t.top.join("src/pack/deep/way")).unwrap();
        assert!(no(&t.give("src/pack", "pack", false)).ends_with("is a link, and the disk it goes to has none"));
        std::fs::remove_file(t.top.join("src/pack/deep/way")).unwrap();
        File::create(t.top.join("src/pack/film")).unwrap().set_len(5 << 30).unwrap();
        assert!(no(&t.give("src/pack", "pack", false)).ends_with("is larger than a file can be on the disk it goes to"));
        std::fs::remove_file(t.top.join("src/pack/film")).unwrap();
        assert_eq!(no(&t.give("src/pack", "pack", false)), "");
        for cut in [false, true] {
            let mut g = t.give("src/pack", "pack", cut);
            g.folder = "src/pack/deep".into();
            assert_eq!(why(&t.run(vec![g], |_, _| {})), ["it cannot go into itself"]);
            let g = Give { id: 1, ..t.give("src/pack/a", "a", cut) };
            assert_eq!(why(&t.run(vec![g], |_, _| {})), ["something else has its place now"]);
        }
        assert!(t.there().is_empty());
    }

    /// Two disks. It wants the right to mount; without that it says so and holds nothing.
    #[test]
    fn carry_to_another_disk_and_only_if_there_is_room() {
        let t = two();
        let at = t.top.join("dst");
        let mount = |args: &[&str], at: &Path| std::process::Command::new("mount").args(args).arg(at).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        if !mount(&["-t", "tmpfs", "-o", "size=4m", "tmpfs"], &at) {
            crate::test_fetch::skipped("nothing can be mounted here, so nothing was tested");
            return;
        }
        let r = std::panic::catch_unwind(|| {
            t.put("src/small", b"small");
            t.put("src/pack/big", &noise(6 << 20));
            // Too much for it, together: nothing is begun, the small one neither.
            let e = t.run(vec![t.give("src/small", "small", true), t.give("src/pack", "pack", true)], |_, _| {});
            assert!(e.not.len() == 2 && why(&e).iter().all(|w| w.starts_with("it needs 6.3 MB, and 4.2 MB are free there")), "{e:?}");
            assert!(t.there().is_empty() && t.read("src/small") == b"small");
            // One that fits: a copy, and the original is left to the window.
            let e = t.run(vec![t.give("src/small", "small", true)], |_, _| {});
            assert_eq!((e.went[0].itself, e.went[0].leaves, t.read("dst/small").as_slice(), t.read("src/small").as_slice()), (false, true, &b"small"[..], &b"small"[..]));
            // A folder with the place of another disk in it is not copied: that would be part of it.
            let g = Give { folder: "src".into(), ..t.give("dst/small", "back", true) };
            assert!(t.run(vec![g], |_, _| {}).went[0].leaves);
            std::fs::create_dir(t.top.join("src/pack/deep/other")).unwrap();
            assert!(mount(&["-t", "tmpfs", "tmpfs"], &t.top.join("src/pack/deep/other")));
            let g = Give { folder: "src".into(), ..t.give("src/pack", "again", false) };
            let e = t.run(vec![g], |_, _| {});
            assert!(std::process::Command::new("umount").arg(t.top.join("src/pack/deep/other")).status().unwrap().success());
            assert_eq!(why(&e), ["it holds the place of another disk"]);
        });
        assert!(std::process::Command::new("umount").arg(&at).status().unwrap().success());
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    }
}
