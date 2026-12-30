// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core's host face. MATRIX-TRASH-EMPTY (LEDGER SR1858): THE ONE PLACE OF THE FILE WINDOW THAT REMOVES FILES. `trash_core::empty`
//! does it, over a disk that is one Trash folder and nothing else ([`Inside`]):
//!
//! - what may go is a list, made by the question a person answered (usage_core's `Agreed`): each thing by its name and its number on the
//!   disk. The Trash is looked at first, under the lock, and if it holds anything else, nothing is removed;
//! - every step goes from the Trash folder's own descriptor, one name at a time, and opens no link: no path is ever followed from
//!   the root of the disk. A link in the Trash is removed itself; what it points to is not touched. What is swapped for a link
//!   between the look and the removal is not followed, for the removal does not open it either;
//! - no other disk is gone into, a folder mounted there included;
//! - what cannot be removed ends it, and the Trash's notes are then of what is still there.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat, fstat, openat, statat, unlinkat};
use rustix::io::Errno;
use trash_core::{Attr, INDEX, Node, TrashFs, join, trash_dir};
use usage_core::trash::{Counted, Emptied};

use crate::bin::{forget_what_is_gone, id_of, turn, words};

/// Called with the path of what is about to be removed, after it was looked at (a test's).
pub(crate) type Hook = Box<dyn FnMut(&str) + Send>;

const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

fn said(e: Errno) -> String {
    match e {
        Errno::XDEV => "it is the place of another disk".into(),
        // A link, or a file, where a folder was a moment ago.
        Errno::LOOP | Errno::NOTDIR => "something else was put in its place meanwhile".into(),
        Errno::NOTEMPTY | Errno::EXIST => "something new came into it meanwhile".into(),
        e => words(e.into()),
    }
}

fn number(s: &Stat) -> u64 {
    id_of(s.st_ino as u64, s.st_dev as u64)
}

/// The folder `name` in `at`, on the same disk and no link.
pub(crate) fn folder(at: impl AsFd, name: &CStr, dev: Option<u64>) -> Result<OwnedFd, Errno> {
    #[cfg(target_os = "linux")]
    let fd = {
        use rustix::fs::{ResolveFlags, openat2};
        // A folder of the same disk mounted there is told by nothing but this.
        let within = ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH;
        match openat2(&at, name, FOLDER, Mode::empty(), within) {
            Err(Errno::NOSYS) => openat(&at, name, FOLDER, Mode::empty()),
            r => r,
        }?
    };
    #[cfg(not(target_os = "linux"))]
    let fd = openat(&at, name, FOLDER, Mode::empty())?;
    if dev.is_some_and(|d| fstat(&fd).map(|s| s.st_dev as u64) != Ok(d)) {
        return Err(Errno::XDEV);
    }
    Ok(fd)
}

/// One Trash folder as `trash_core`'s disk, and all there is of it.
struct Inside<'a> {
    home: &'a str,
    dir: String,
    fd: OwnedFd,
    dev: u64,
    /// What may go: its name and its number.
    may: HashMap<&'a str, u64>,
    hook: Option<&'a mut Hook>,
}

/// A name that is no text, as text no name can be: trash_core speaks of names in text.
fn text(name: &CStr) -> String {
    name.to_str().map(String::from).unwrap_or_else(|_| name.to_bytes().iter().fold(String::from("\0"), |s, b| s + &format!("{b:02x}")))
}
fn name(text: &str) -> Result<CString, String> {
    let raw = match text.strip_prefix('\0') {
        Some(hex) => (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect(),
        None => text.as_bytes().to_vec(),
    };
    CString::new(raw).map_err(|_| "its name is not one a file can have".into())
}

fn names(fd: &OwnedFd) -> Result<Vec<String>, String> {
    let mut v = Vec::new();
    for e in Dir::read_from(fd).map_err(said)? {
        let e = e.map_err(said)?;
        if !matches!(e.file_name().to_bytes(), b"." | b"..") {
            v.push(text(e.file_name()));
        }
    }
    Ok(v)
}

impl<'a> Inside<'a> {
    fn of(home: &'a str, may: HashMap<&'a str, u64>, hook: Option<&'a mut Hook>) -> Result<Inside<'a>, String> {
        let top = openat(rustix::fs::CWD, home, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty()).map_err(said)?;
        let fd = folder(&top, &name(trash_core::TRASH_DIR_NAME)?, None).map_err(said)?;
        let dev = fstat(&fd).map_err(said)?.st_dev as u64;
        Ok(Inside { home, dir: trash_dir(home), fd, dev, may, hook })
    }

    /// The names of the things in the Trash itself, without its notes; one that is no text was never put there by a window of ours.
    fn things(&self) -> Result<Vec<String>, String> {
        Ok(names(&self.fd)?.into_iter().filter(|n| n != INDEX && !n.starts_with('\0')).collect())
    }
    /// It holds what may go, all of it and nothing else.
    fn as_counted(&self) -> Result<bool, String> {
        let now = self.things()?;
        Ok(now.len() == self.may.len() && now.iter().all(|n| self.may.get(n.as_str()).is_some_and(|&id| self.number(n) == Some(id))))
    }
    fn number(&self, thing: &str) -> Option<u64> {
        statat(&self.fd, name(thing).ok()?, AtFlags::SYMLINK_NOFOLLOW).ok().map(|s| number(&s))
    }

    /// `f` on the folder a path below the Trash lies in, and its name there. Gone to from the Trash anew each time: a descriptor kept from
    /// before would go on naming a folder that somebody has moved out of the Trash since.
    fn at<R>(&self, path: &str, f: impl FnOnce(&OwnedFd, &CStr) -> Result<R, Errno>) -> Result<R, String> {
        let below = path.strip_prefix(&self.dir).and_then(|p| p.strip_prefix('/')).filter(|p| !p.is_empty()).ok_or("it is not in the Trash")?;
        if below.split('/').any(|c| matches!(c, "" | "." | "..")) {
            return Err("it is not in the Trash".into());
        }
        let (parent, leaf) = below.rsplit_once('/').unwrap_or(("", below));
        let leaf = name(leaf)?;
        if parent.is_empty() {
            return f(&self.fd, &leaf).map_err(said);
        }
        let mut fd = self.fd.try_clone().map_err(words)?;
        for (k, c) in parent.split('/').enumerate() {
            let next = folder(&fd, &name(c)?, Some(self.dev)).map_err(said)?;
            // The thing itself is the one that was counted.
            if k == 0 && fstat(&next).map(|s| number(&s)).ok().as_ref() != self.may.get(c) {
                return Err("something else was put in its place meanwhile".into());
            }
            fd = next;
        }
        f(&fd, &leaf).map_err(said)
    }
    fn remove(&mut self, path: &str, flags: AtFlags) -> Result<(), String> {
        if let Some(h) = &mut self.hook {
            h(path);
        }
        self.at(path, |fd, n| unlinkat(fd, n, flags))
    }
}

const NEVER: &str = "a Trash that is being emptied is only emptied";

impl TrashFs for Inside<'_> {
    fn stat(&mut self, path: &str) -> Option<Node> {
        if path == self.home || path == self.dir {
            return Some(Node { dir: true, id: None });
        }
        let s = self.at(path, |fd, n| statat(fd, n, AtFlags::SYMLINK_NOFOLLOW)).ok()?;
        // A thing itself: what was counted, not something that has its name now.
        let thing = path.strip_prefix(&self.dir)?.trim_start_matches('/');
        if !thing.contains('/') && self.may.get(thing) != Some(&number(&s)) {
            return None;
        }
        Some(Node { dir: FileType::from_raw_mode(s.st_mode) == FileType::Directory, id: None })
    }
    fn list(&mut self, dir: &str) -> Result<Vec<String>, String> {
        if dir == self.dir {
            let may: Vec<String> = self.things()?;
            return Ok(may.into_iter().filter(|n| self.may.contains_key(n.as_str())).collect());
        }
        let dev = self.dev;
        let fd = self.at(dir, |fd, n| folder(fd, n, Some(dev)))?;
        names(&fd)
    }
    /// Anything but a folder, a link itself among it.
    fn unlink(&mut self, path: &str) -> Result<(), String> {
        self.remove(path, AtFlags::empty())
    }
    fn rmdir(&mut self, path: &str) -> Result<(), String> {
        self.remove(path, AtFlags::REMOVEDIR)
    }
    fn write_file(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
        Err(NEVER.into())
    }
    /// None: this sees only what was counted. The notes follow what is there ([`clear`]), what came meanwhile too.
    fn read_file(&mut self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn mkdir(&mut self, _: &str) -> Result<(), String> {
        Err(NEVER.into())
    }
    fn rename(&mut self, _: &str, _: &str) -> Result<(), String> {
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
    fn append_file(&mut self, _: &str, _: &[u8]) -> Result<(), String> {
        Err(NEVER.into())
    }
    /// A person's folders are deeper than a kernel's stack; each level here is one small frame.
    fn max_depth(&self) -> usize {
        1024
    }
}

/// Remove `things` for good, the Trashes they are in holding nothing else.
pub(crate) fn clear(things: &[Counted], mut hook: Option<Hook>) -> Emptied {
    let mut homes: Vec<&str> = things.iter().map(|t| t.home.as_str()).collect();
    homes.sort();
    homes.dedup();
    let none = |why| Emptied::Stopped { removed: 0, left: things.len(), why };
    // Alone at every one of them, and each as it was counted, before the first thing goes.
    let mut turns = Vec::new();
    for h in &homes {
        match turn(Path::new(h)) {
            Ok(t) => turns.push(t),
            Err(why) => return none(why),
        }
    }
    let of = |h: &str| -> HashMap<&str, u64> { things.iter().filter(|t| t.home == h).map(|t| (t.name.as_str(), t.id)).collect() };
    for &h in &homes {
        match Inside::of(h, of(h), None).and_then(|i| i.as_counted()) {
            Ok(true) => {}
            Ok(false) => return Emptied::Changed,
            Err(why) => return none(why),
        }
    }
    let mut stopped = None;
    for &h in &homes {
        let r = Inside::of(h, of(h), hook.as_mut()).and_then(|mut i| trash_core::empty(&mut i, h)).and_then(|_| forget_what_is_gone(h));
        if let Err(why) = r {
            stopped = Some(why);
            break;
        }
    }
    let left = things.iter().filter(|t| std::fs::symlink_metadata(join(&trash_dir(&t.home), &t.name)).is_ok()).count();
    match stopped {
        None if left == 0 => Emptied::Done(things.len()),
        why => {
            for h in &homes {
                let _ = forget_what_is_gone(h);
            }
            Emptied::Stopped { removed: things.len() - left, left, why: why.unwrap_or_else(|| "something came back meanwhile".into()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::path::PathBuf;

    struct Place {
        _d: tempfile::TempDir,
        top: PathBuf,
        home: String,
    }
    /// `home/.Trash` with a file, a folder and its notes; beside it things that are nobody's to remove.
    fn place() -> Place {
        let d = tempfile::tempdir().unwrap();
        let top = std::fs::canonicalize(d.path()).unwrap();
        let p = Place { home: top.join("home").to_str().unwrap().into(), top, _d: d };
        std::fs::create_dir_all(p.t("pack/deep/er")).unwrap();
        std::fs::create_dir_all(p.top.join("mine/folder")).unwrap();
        for f in ["mine/a.txt", "mine/folder/b.txt"] {
            std::fs::write(p.top.join(f), f).unwrap();
        }
        for f in ["one.txt", "pack/x", "pack/deep/y", "pack/deep/er/z"] {
            std::fs::write(p.t(f), f).unwrap();
        }
        let e = |n: &str| trash_core::Entry { orig: format!("{}/{n}", p.home), name: n.into(), when: 7, by: String::new(), id: None };
        std::fs::write(p.t(INDEX), trash_core::render_index(&[e("one.txt"), e("pack")])).unwrap();
        p
    }
    impl Place {
        fn t(&self, f: &str) -> PathBuf {
            Path::new(&self.home).join(".Trash").join(f)
        }
        /// All that is in the Trash, as the question lists it.
        fn counted(&self) -> Vec<Counted> {
            let all = std::fs::read_dir(self.t("")).unwrap().flatten().filter(|e| e.file_name() != INDEX);
            all.map(|e| {
                let m = std::fs::symlink_metadata(e.path()).unwrap();
                Counted { home: self.home.clone(), name: e.file_name().into_string().unwrap(), id: id_of(m.ino(), m.dev()) }
            })
            .collect()
        }
        fn notes(&self) -> Vec<String> {
            trash_core::parse_index(&std::fs::read_to_string(self.t(INDEX)).unwrap()).into_iter().map(|e| e.name).collect()
        }
        fn untouched(&self) {
            for f in ["mine/a.txt", "mine/folder/b.txt"] {
                assert_eq!(std::fs::read_to_string(self.top.join(f)).unwrap(), f, "outside the Trash");
            }
        }
    }

    #[test]
    fn emptytrash_all_that_was_counted_and_its_notes() {
        let p = place();
        // A name that is no text, in a folder.
        use std::os::unix::ffi::OsStrExt;
        std::fs::write(p.t("pack").join(std::ffi::OsStr::from_bytes(b"\xff\xfe.txt")), "x").unwrap();
        assert_eq!(clear(&p.counted(), None), Emptied::Done(2));
        assert_eq!(std::fs::read_dir(p.t("")).unwrap().count(), 1, "its notes alone");
        assert!(p.notes().is_empty());
        // What nobody can read in the notes stays, as in the kernel (SR10578).
        let p = place();
        let mut notes = b"dear \xff diary\n".to_vec();
        notes.extend(std::fs::read(p.t(INDEX)).unwrap());
        std::fs::write(p.t(INDEX), notes).unwrap();
        assert_eq!(clear(&p.counted(), None), Emptied::Done(2));
        assert_eq!(std::fs::read(p.t(INDEX)).unwrap(), b"dear \xff diary\n");
        p.untouched();
    }

    /// A link goes itself: to a file and to a folder, outside the Trash and in it, at the top and inside a folder.
    #[test]
    fn emptytrash_no_link_is_followed() {
        let p = place();
        for (link, to) in [("way", "mine/a.txt"), ("pack/way", "mine/a.txt"), ("ways", "mine/folder"), ("pack/deep/ways", "mine/folder")] {
            symlink(p.top.join(to), p.t(link)).unwrap();
        }
        symlink(p.t("one.txt"), p.t("pack/inside")).unwrap();
        symlink("deep", p.t("pack/around")).unwrap();
        assert_eq!(clear(&p.counted(), None), Emptied::Done(4));
        assert_eq!(std::fs::read_dir(p.t("")).unwrap().count(), 1);
        p.untouched();
        // The Trash itself is a link: it is nobody's Trash.
        std::fs::remove_dir_all(p.t("")).unwrap();
        symlink(p.top.join("mine"), Path::new(&p.home).join(".Trash")).unwrap();
        let list = [Counted { home: p.home.clone(), name: "a.txt".into(), id: std::fs::metadata(p.top.join("mine/a.txt")).map(|m| id_of(m.ino(), m.dev())).unwrap() }];
        assert!(matches!(clear(&list, None), Emptied::Stopped { removed: 0, left: 1, .. }));
        p.untouched();
    }

    /// Between the look and the removal somebody puts something else in a thing's place.
    #[test]
    fn emptytrash_a_swap_is_not_followed() {
        // A folder in the Trash becomes a link to a person's folder of the same names, just before a file in it goes.
        let p = place();
        std::fs::write(p.top.join("mine/folder/z"), "mine").unwrap();
        let (er, away, mine) = (p.t("pack/deep/er"), p.top.join("away"), p.top.join("mine/folder"));
        let hook: Hook = Box::new(move |path| {
            if path.ends_with("/pack/deep/er/z") && !away.exists() {
                std::fs::rename(&er, &away).unwrap();
                symlink(&mine, &er).unwrap();
            }
        });
        let Emptied::Stopped { left, why, .. } = clear(&p.counted(), Some(hook)) else { panic!("it went on") };
        assert!(left >= 1 && why == "something else was put in its place meanwhile", "{left} {why}");
        assert_eq!(std::fs::read_to_string(p.top.join("mine/folder/z")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(p.top.join("away/z")).unwrap(), "pack/deep/er/z", "what was taken out of the Trash is not looked for");
        p.untouched();
        // A folder becomes a link just before it would go: the link is no folder, and stays.
        let p = place();
        let (er, mine) = (p.t("pack/deep/er"), p.top.join("mine/folder"));
        let hook: Hook = Box::new(move |path| {
            if path.ends_with("/pack/deep/er") {
                std::fs::remove_dir(&er).unwrap();
                symlink(&mine, &er).unwrap();
            }
        });
        assert!(matches!(clear(&p.counted(), Some(hook)), Emptied::Stopped { .. }));
        p.untouched();
        // The thing itself is another by then: a folder of the same name with a file in it that nobody counted.
        let p = place();
        let (pack, away) = (p.t("pack"), p.top.join("away"));
        let hook: Hook = Box::new(move |path| {
            if path.contains("/pack/") && !away.exists() {
                std::fs::rename(&pack, &away).unwrap();
                std::fs::create_dir_all(pack.join("deep/er")).unwrap();
                ["x", "deep/y", "deep/er/z"].iter().for_each(|f| std::fs::write(pack.join(f), "new").unwrap());
            }
        });
        let r = clear(&p.counted(), Some(hook));
        assert!(matches!(r, Emptied::Stopped { .. }), "{r:?}");
        assert_eq!(["x", "deep/y", "deep/er/z"].map(|f| std::fs::read_to_string(p.t("pack").join(f)).unwrap()), ["new"; 3]);
    }

    /// Something came into the Trash, went from it, or is another thing of the same name: nothing at all is removed.
    #[test]
    fn emptytrash_only_what_was_counted() {
        for how in ["came", "went", "another"] {
            let p = place();
            let list = p.counted();
            match how {
                "came" => std::fs::write(p.t("new.txt"), "new").unwrap(),
                "went" => std::fs::rename(p.t("one.txt"), p.top.join("home/one.txt")).unwrap(),
                _ => {
                    std::fs::rename(p.t("one.txt"), p.top.join("home/one.txt")).unwrap();
                    std::fs::write(p.t("one.txt"), "another").unwrap();
                }
            }
            assert_eq!(clear(&list, None), Emptied::Changed, "{how}");
            assert!(p.t("pack/deep/er/z").exists() && p.t("pack/x").exists(), "{how}");
            assert_eq!(p.t("one.txt").exists(), how != "went");
        }
    }

    /// It stops half way: what went and what did not is said, and the notes are of what is there.
    #[test]
    fn emptytrash_stopped_half_way_says_so() {
        let p = place();
        // Somebody's program puts a file into a folder that is being emptied, again and again.
        let er = p.t("pack/deep/er");
        let hook: Hook = Box::new(move |path| {
            if path.ends_with("/pack/deep/er") {
                std::fs::write(er.join("again"), "x").unwrap();
            }
        });
        let Emptied::Stopped { removed, left, why } = clear(&p.counted(), Some(hook)) else { panic!("it went on") };
        assert_eq!((removed + left, why.as_str()), (2, "something new came into it meanwhile"));
        assert_eq!((p.t("one.txt").exists(), p.t("pack").exists()), (removed == 0, true));
        let here: Vec<String> = ["one.txt", "pack"].into_iter().filter(|n| p.t(n).exists()).map(String::from).collect();
        assert_eq!(p.notes(), here, "the notes are true");
        // The next time it goes on from there.
        assert_eq!(clear(&p.counted(), None), Emptied::Done(left));
        // A folder nothing may be taken out of (nobody is kept out who may do anything).
        let p = place();
        std::fs::set_permissions(p.t("pack/deep"), std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = clear(&p.counted(), None);
        if rustix_root() {
            assert_eq!(r, Emptied::Done(2));
        } else {
            assert!(matches!(&r, Emptied::Stopped { why, .. } if why == "this may not be changed here"), "{r:?}");
            std::fs::set_permissions(p.t("pack/deep"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    fn rustix_root() -> bool {
        std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
    }

    /// Another disk mounted in a trashed folder is not gone into. It wants the right to mount; without that it says so and holds nothing.
    #[test]
    fn emptytrash_no_other_disk_is_gone_into() {
        for (what, args) in [("another disk", ["-t", "tmpfs", "none"]), ("a folder of the same disk", ["--bind", "SRC", ""])] {
            let p = place();
            let (at, src) = (p.t("pack/deep/er"), p.top.join("mine/folder"));
            let args: Vec<&str> = args.iter().map(|a| if *a == "SRC" { src.to_str().unwrap() } else { a }).filter(|a| !a.is_empty()).collect();
            let mounted = std::process::Command::new("mount").args(args).arg(&at).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
            if !mounted {
                crate::test_fetch::skipped(&format!("{what}: nothing can be mounted here, so nothing was tested"));
                continue;
            }
            std::fs::write(at.join("theirs"), "x").unwrap();
            let r = clear(&p.counted(), None);
            let there = at.join("theirs").exists();
            assert!(std::process::Command::new("umount").arg(&at).status().unwrap().success());
            assert!(matches!(&r, Emptied::Stopped { why, .. } if why == "it is the place of another disk"), "{what}: {r:?}");
            assert!(there, "{what}");
            p.untouched();
        }
    }
}
