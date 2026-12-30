// CHARTER: Aether — the kernel PDF face's files (PDFRANGES, LEDGER SR10656)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Where a PDF off the network lies while it is open: one that is too long to hold (`net::BODY_MAX`). It is somebody's bank
// statement as often as not, so:
//
// * WHERE. `<home>/.cache/aether/open/<tag>-<window>-<ms>`, numbers of ours: nothing of the address or of the answer's fields is in
//   the name. The home's owner row keeps other people out. Quarry's "recent" list is written by its own opener alone, and
//   thumbnails are drawn of the files in a folder window that is open, so neither comes here by itself.
// * SEALED. What is written is ChaCha20 under a key of 32 random bytes that this process made and only its memory has. Whatever way
//   the program ends, what may still be on the disk (UnaFS does not wipe what it frees) can be read by nobody, Aether included.
// * GONE. With its page: the tab closed, another page loaded, a load that failed (`Volume`'s Drop). With the program: every road
//   that ends it here goes through `main::quit` or the panic handler, and both call [`remove_all`]. The kernel's own ends (Log Out, which
//   does not ask a program first, a fault, the power) leave a sealed file, and the next Aether takes it ([`sweep`]).
// * SEEN. `:: AETHER: spool <what> files=<of this program> left=<in the folder> ::` on the wire, never a name.
// * WHOSE. Two Aethers can run, and one must not take the other's open file. A program can ask for no list of programs, nor what
//   boot this is; what it can ask makes the rule ([`dead`]), and where that does not say that a file's owner has ended, it stays:
//   - A bus tag ([`TAGS`]) belongs to one program for as long as it lives. An Aether that has one names its files by it, and a tag
//     that can be had is nobody's. Both PC images have that registry (UNAOS_BUSREG).
//   - An Aether without one (no registry in the kernel, or all tags taken) names them by 0 and its window. Aether has a window from
//     before its first file until it ends, and the kernel tells of a window's number whether it is nobody's, ours or another's. A
//     number that some other program has by now may keep a dead one's file until a later look.
//   - The time since the boot at which it was made is in the name: one from later than now is from another boot. (The clock on the
//     wall is not asked: it is set while programs run, and then a file of this boot can look older than the boot.)
// * HOW MUCH. `net::SPOOL_MAX` for all files there together, every tab's and every Aether's: counted before one is begun, and again
//   each [`COUNT`] bytes of it, as another Aether may be loading too.
//
// How full the disk is no program can ask (QUEUE SPOOLFREE). UnaFS itself refuses data at its reserve (2 % of the volume, 16 MiB
// at most); a load that meets that ends, and what it wrote is removed at once.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use crypto_core::chacha20::ChaCha20;
use crypto_core::ct::Zeroize;

use crate::net::clock;
use crate::thread::Lock;

const DIR: &str = "/.cache/aether/open";
/// As many as one program may register: one of its own, and those of dead ones it swept. No other program uses these.
const TAGS: RangeInclusive<u8> = 224..=231;
const _: () = assert!(231 - 224 < una_abi::BUS_REG_MAX_PER_ROW && 224 > una_abi::BUS_VERB_HOLOCRON_LAST);
/// A folder's list: some thousands of names.
const LIST_MAX: usize = 64 << 10;

const AGAIN_MS: u64 = 3000;

/// What this program knows of its files there. The window's thread and every worker that loads a page come here (SR10656, joined with
/// AETHERLOAD SR10735): each takes the lock for a look at the lists and never holds it over a disk write, a bus call or a sleep. A file
/// itself belongs to the load that writes it and then to the tab that shows it ([`Own`], in `pdf::Volume`).
struct Spool {
    /// Ours, once it is ours; 0 when there is none to be had.
    tag: Option<u8>,
    win: i64,
    key: Option<[u8; 32]>,
    made: u32,
    /// The files that are there now.
    live: Vec<String>,
    /// Those whose page is gone and that a busy disk would not let go: asked again, at this time.
    left: Vec<String>,
    next: u64,
    /// Writes under way.
    writing: usize,
    /// The program ends: no file is begun and nothing more is written.
    over: bool,
}

const NONE: Spool = Spool { tag: None, win: -1, key: None, made: 0, live: Vec::new(), left: Vec::new(), next: 0, writing: 0, over: false };
static SPOOL: Lock<Spool> = Lock::new(NONE);

/// The disk, the bus and the clock, as this file and `pdf::Volume` ask for them.
#[cfg(not(test))]
pub mod disk {
    use super::*;
    use vein_ring3::files::{self, Files};
    pub use crate::store::home;
    pub use files::{stat, unlink, unlink_waiting};
    pub use vein_ring3::sys::getrandom;
    pub fn append(path: &str, at: u64, part: &[u8], req: &mut [u8]) -> i64 {
        files::append(Files::Path, path.as_bytes(), at, at == 0, part, req)
    }
    pub fn read(path: &str, at: u64, out: &mut [u8]) -> i64 {
        files::read(Files::Path, path.as_bytes(), at, out)
    }
    pub fn list(dir: &str) -> Vec<u8> {
        files::list_whole(dir.as_bytes(), LIST_MAX).unwrap_or_default()
    }
    pub fn register(tag: u8) -> Result<(), i64> {
        vein_ring3::bus::ask(una_abi::BUS_VERB_REGISTER, &[tag], &mut []).map(|_| ())
    }
}
/// The host's test has a disk in memory.
#[cfg(test)]
#[path = "../../../../handlers/aether/tests/elf_chrome/disk.rs"]
pub mod disk;

/// The tag is ours now, or was: no living program has it. `None`: this kernel has no registry (it does not know the verb). Any other
/// answer says nothing of the tag's owner, who may live.
fn claim(tag: u8) -> Option<bool> {
    match disk::register(tag) {
        Ok(()) => {
            SPOOL.lock().tag.get_or_insert(tag);
            Some(true)
        }
        Err(una_abi::EINVAL) => None,
        Err(_) => Some(false),
    }
}

/// Window `n` is ours, or nobody's. (Another program's cannot be named by us, and is not: the kernel looks at whose it is first.)
fn window_free(n: i64) -> bool {
    let ours = SPOOL.lock().win;
    n == ours || crate::sys::sys(una_abi::SYS_WIN_SET_TITLE, n as u64, [0u8; 1].as_ptr() as u64, 0, 0) == una_abi::EBADF
}

/// Whoever made the file of this name has ended, for certain.
fn dead(name: &str) -> bool {
    let mut n = name.split('-').map(|n| n.parse::<u64>().ok());
    let (Some(Some(tag)), Some(Some(win)), Some(Some(ms)), None) = (n.next(), n.next(), n.next(), n.next()) else {
        return true; // not a name of ours: nobody has it open
    };
    let now = clock();
    if now > 0 && ms > now {
        return true;
    }
    match u8::try_from(tag) {
        Ok(0) => i64::try_from(win).is_ok_and(window_free),
        // Without a registry nobody has a tag: it was made under another kernel, so in another boot.
        Ok(tag) if TAGS.contains(&tag) => claim(tag).unwrap_or(true),
        _ => true,
    }
}

fn names(dir: &str) -> Vec<String> {
    let list = disk::list(dir);
    list.split(|&b| b == b'\n').filter_map(|n| core::str::from_utf8(n).ok()).filter(|n| !n.is_empty()).map(|n| alloc::format!("{dir}/{n}")).collect()
}

fn gone(r: i64) -> bool {
    matches!(r, 0 | una_abi::ENOENT)
}

fn remove(path: &str) -> bool {
    gone(disk::unlink_waiting(path.as_bytes()))
}

fn say(what: &str, files: usize, left: usize) {
    crate::Line::new(b":: AETHER: spool ").put(what.as_bytes()).put(b" files=").dec(files as i64).put(b" left=").dec(left as i64).put(b" ::").wire();
}

/// At the program's start, with its window.
pub fn begin(win: i64) {
    SPOOL.lock().win = win;
    sweep();
}

/// Remove what no living Aether has open: at the start, and before a file is made. (A file of ours stands in `live` before its first
/// byte is written, so one that another worker makes meanwhile is known when its name is seen here.)
fn sweep() {
    let Ok(home) = disk::home() else { return };
    let all = names(&(home + DIR));
    let ours = |p: &String| SPOOL.lock().live.contains(p);
    let gone = all.iter().filter(|p| !ours(p) && dead(p.rsplit('/').next().unwrap_or("")) && remove(p)).count();
    if !all.is_empty() {
        let files = SPOOL.lock().live.len();
        say("swept", files, all.len() - gone);
    }
}

/// The program ends, whatever thread says so: nothing more is written, the key is forgotten, and every file of this program is removed.
/// A write under way on another thread is waited for, 3 s at most: it would put its file there again. This is asked in a panic too, so
/// it allocates nothing, and where the lock cannot be had (its holder is who panicked) it leaves the files, sealed, to the next Aether.
pub fn remove_all() {
    let mut had = 0;
    let mut kept = 0;
    let mut waits = 300;
    loop {
        let path = {
            let Some(mut s) = SPOOL.lock_for(300) else { return };
            s.over = true;
            if let Some(key) = &mut s.key {
                key.zeroize();
            }
            s.key = None;
            if s.writing > 0 && waits > 0 {
                None
            } else {
                match s.live.pop() {
                    Some(p) => Some(p),
                    None => match s.left.pop() {
                        Some(p) => Some(p),
                        None => break,
                    },
                }
            }
        };
        match path {
            Some(p) => {
                had += 1;
                kept += !remove(&p) as usize;
                core::mem::forget(p); // a panic may have come out of the heap
            }
            None => {
                waits -= 1;
                pause(10);
            }
        }
    }
    if had > 0 {
        say("removed-all", 0, kept);
    }
}

/// Whether the program ends.
pub fn over() -> bool {
    SPOOL.lock().over
}

fn pause(ms: u64) {
    crate::sys::sleep_ms(ms);
    #[cfg(test)]
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

/// Every turn of the program's loop: a file that a busy disk would not let go is asked for again each few seconds.
pub fn again() {
    let mut mine = {
        let mut s = SPOOL.lock();
        if s.left.is_empty() || clock() < s.next {
            return;
        }
        core::mem::take(&mut s.left)
    };
    mine.retain(|p| !gone(disk::unlink(p.as_bytes())));
    let (files, left) = {
        let mut s = SPOOL.lock();
        mine.append(&mut s.left); // what another thread left meanwhile
        s.left = mine;
        s.next = clock() + AGAIN_MS;
        (s.live.len(), s.left.len())
    };
    if left == 0 {
        say("removed", files, 0);
    }
}

/// What the files in `dir` come to, but for `path`.
fn others(dir: &str, path: &str) -> u64 {
    names(dir).iter().filter(|p| *p != path).filter_map(|p| disk::stat(p.as_bytes()).ok()).map(|s| s.size).sum()
}

/// How often the others are counted again.
const COUNT: u64 = 16 << 20;

/// A file of our own, sealed. It belongs to one load, and then to the tab that shows it.
pub struct Own {
    /// The number no other file of this program has: it is the nonce.
    no: u32,
    /// What it may come to beside the others that are there.
    pub most: u64,
    /// The length at which they are counted again.
    next: u64,
}

/// While it lives, a write of ours is under way ([`remove_all`] waits for it).
pub struct Writing(());

impl Drop for Writing {
    fn drop(&mut self) {
        SPOOL.lock().writing -= 1;
    }
}

impl Own {
    /// Its path, and itself: nothing is on the disk before the first byte is written. `Err`: why there can be none.
    pub fn new() -> Result<(String, Own), &'static str> {
        let dir = disk::home().map_err(|_| "pdf-no-home")? + DIR;
        sweep();
        let had = SPOOL.lock().tag;
        if had.is_none() {
            let tag = TAGS.into_iter().find(|&t| claim(t) == Some(true)).unwrap_or(0);
            SPOOL.lock().tag.get_or_insert(tag); // two loads that begin at once have the one that came first
        }
        let mut fresh = [0u8; 32];
        let random = disk::getrandom(&mut fresh).is_ok();
        let made = loop {
            let mut s = SPOOL.lock();
            if s.over || s.key.is_none() && !random || s.live.try_reserve(1).is_err() {
                break Err("pdf-disk");
            }
            let path = alloc::format!("{dir}/{}-{}-{}", s.tag.unwrap_or(0), s.win, clock());
            if s.live.contains(&path) || s.left.contains(&path) {
                drop(s);
                pause(1); // another load began in this millisecond: the name is the time's, and never one to come (`dead`)
                continue;
            }
            s.key.get_or_insert(fresh);
            s.made += 1;
            s.live.push(path.clone());
            break Ok((path, s.made, s.live.len()));
        };
        fresh.zeroize();
        let (path, no, files) = made?;
        say("begun", files, 0);
        let most = crate::net::SPOOL_MAX.saturating_sub(others(&dir, &path));
        Ok((path, Own { no, most, next: COUNT }))
    }

    /// Seal, or open, the bytes that stand at `at` of the file. `false`: the key is gone and `b` is as it was, so it must not be written.
    #[must_use]
    pub fn seal(&self, at: u64, b: &mut [u8]) -> bool {
        let Some(mut key) = SPOOL.lock().key else { return false };
        let mut nonce = [0u8; 12];
        nonce[..4].copy_from_slice(&self.no.to_le_bytes());
        ChaCha20::at(&key, &nonce, at).apply_keystream(b);
        key.zeroize();
        true
    }

    /// [`Own::seal`] for bytes that are written while the answer is held. `None`: they must not be.
    pub fn write(&self, at: u64, b: &mut [u8]) -> Option<Writing> {
        {
            let mut s = SPOOL.lock();
            if s.over {
                return None;
            }
            s.writing += 1;
        }
        let w = Writing(());
        self.seal(at, b).then_some(w)
    }

    /// It is `len` long now.
    pub fn grown(&mut self, path: &str, len: u64) {
        if len >= self.next {
            self.next = len + COUNT;
            self.most = crate::net::SPOOL_MAX.saturating_sub(others(path.rsplit_once('/').map_or("", |(d, _)| d), path));
        }
    }

    /// Its page is gone.
    pub fn close(&self, path: &str) {
        let gone = remove(path);
        let (files, left) = {
            let mut s = SPOOL.lock();
            s.live.retain(|p| p != path);
            if !gone && s.left.try_reserve(1).is_ok() {
                s.left.push(path.into());
                s.next = clock() + AGAIN_MS;
            }
            (s.live.len(), s.left.len())
        };
        say("removed", files, left);
    }
}

/// The program has just started.
#[cfg(test)]
pub fn reset() {
    let old = core::mem::replace(&mut *SPOOL.lock(), NONE);
    drop(old);
}

/// S54: a file of ours is never written in clear. (No test makes a key.)
#[test]
fn without_a_key_nothing_is_sealed_or_written() {
    let _net = crate::net::stand::network(Vec::new()); // the state is one for the process
    let own = || Own { no: 1, most: 100, next: COUNT };
    let mut b = *b"%PDF-1.7";
    assert!(!own().seal(0, &mut b) && own().write(0, &mut b).is_none());
    assert_eq!(&b, b"%PDF-1.7");
    let mut v = crate::pdf::Volume::of(own());
    assert_eq!(v.append(&mut b, &mut Vec::new()), Err(una_abi::EIO));
    assert_eq!(v.len, 0);
    core::mem::forget(v); // its end would ask the kernel
}
