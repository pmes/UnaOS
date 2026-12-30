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
use vein_ring3::files;

const DIR: &str = "/.cache/aether/open";
/// As many as one program may register: one of its own, and those of dead ones it swept. No other program uses these.
const TAGS: RangeInclusive<u8> = 224..=231;
const _: () = assert!(231 - 224 < una_abi::BUS_REG_MAX_PER_ROW && 224 > una_abi::BUS_VERB_HOLOCRON_LAST);
/// A folder's list: some thousands of names.
const LIST_MAX: usize = 64 << 10;

const AGAIN_MS: u64 = 3000;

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
}

static mut SPOOL: Spool = Spool { tag: None, win: -1, key: None, made: 0, live: Vec::new(), left: Vec::new(), next: 0 };

fn state() -> &'static mut Spool {
    // SAFETY: AETHER.ELF is single-threaded, and no borrow of it is held across a call that takes another.
    unsafe { &mut *core::ptr::addr_of_mut!(SPOOL) }
}

/// The tag is ours now, or was: no living program has it. `None`: this kernel has no registry (it does not know the verb). Any other
/// answer says nothing of the tag's owner, who may live.
fn claim(tag: u8) -> Option<bool> {
    match vein_ring3::bus::ask(una_abi::BUS_VERB_REGISTER, &[tag], &mut []) {
        Ok(_) => {
            state().tag.get_or_insert(tag);
            Some(true)
        }
        Err(una_abi::EINVAL) => None,
        Err(_) => Some(false),
    }
}

/// Window `n` is ours, or nobody's. (Another program's cannot be named by us, and is not: the kernel looks at whose it is first.)
fn window_free(n: i64) -> bool {
    n == state().win || vein_ring3::sys::sys(una_abi::SYS_WIN_SET_TITLE, n as u64, [0u8; 1].as_ptr() as u64, 0, 0) == una_abi::EBADF
}

/// Whoever made the file of this name has ended, for certain.
fn dead(name: &str) -> bool {
    let mut n = name.split('-').map(|n| n.parse::<u64>().ok());
    let (Some(Some(tag)), Some(Some(win)), Some(Some(ms)), None) = (n.next(), n.next(), n.next(), n.next()) else {
        return true; // not a name of ours: nobody has it open
    };
    let now = crate::now_ms();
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
    let list = files::list_whole(dir.as_bytes(), LIST_MAX).unwrap_or_default();
    list.split(|&b| b == b'\n').filter_map(|n| core::str::from_utf8(n).ok()).filter(|n| !n.is_empty()).map(|n| alloc::format!("{dir}/{n}")).collect()
}

fn remove(path: &str) -> bool {
    matches!(files::unlink_waiting(path.as_bytes()), 0 | una_abi::ENOENT)
}

fn say(what: &str, left: usize) {
    crate::Line::new(b":: AETHER: spool ").put(what.as_bytes()).put(b" files=").dec(state().live.len() as i64).put(b" left=").dec(left as i64).put(b" ::").wire();
}

/// At the program's start, with its window.
pub fn begin(win: i64) {
    state().win = win;
    sweep();
}

/// Remove what no living Aether has open: at the start, and before a file is made.
fn sweep() {
    let Ok(home) = crate::store::home() else { return };
    let all = names(&(home + DIR));
    let gone = all.iter().filter(|p| !state().live.contains(p) && dead(p.rsplit('/').next().unwrap_or("")) && remove(p)).count();
    if !all.is_empty() {
        say("swept", all.len() - gone);
    }
}

/// The program ends: every file of this one is removed first, and the key forgotten.
pub fn remove_all() {
    // Not taken out of the list: this is asked in a panic too.
    let s = state();
    let kept = s.live.iter().chain(&s.left).filter(|p| !remove(p)).count();
    if let Some(key) = &mut s.key {
        key.zeroize();
    }
    s.key = None;
    if !s.live.is_empty() || !s.left.is_empty() {
        say("removed-all", kept);
    }
}

/// Every turn of the program's loop: a file that a busy disk would not let go is asked for again each few seconds.
pub fn again() {
    let s = state();
    if s.left.is_empty() || crate::now_ms() < s.next {
        return;
    }
    s.left.retain(|p| !matches!(files::unlink(p.as_bytes()), 0 | una_abi::ENOENT));
    s.next = crate::now_ms() + AGAIN_MS;
    if s.left.is_empty() {
        say("removed", 0);
    }
}

/// What the files in `dir` come to, but for `path`.
fn others(dir: &str, path: &str) -> u64 {
    names(dir).iter().filter(|p| *p != path).filter_map(|p| files::stat(p.as_bytes()).ok()).map(|s| s.size).sum()
}

/// How often the others are counted again.
const COUNT: u64 = 16 << 20;

/// A file of our own, sealed.
pub struct Own {
    no: u32,
    /// What it may come to beside the others that are there.
    pub most: u64,
    /// The length at which they are counted again.
    next: u64,
}

impl Own {
    /// Its path, and itself: nothing is on the disk before the first byte is written. `Err`: why there can be none.
    pub fn new() -> Result<(String, Own), &'static str> {
        let dir = crate::store::home().map_err(|_| "pdf-no-home")? + DIR;
        sweep();
        let tag = state().tag.unwrap_or_else(|| TAGS.into_iter().find(|&t| claim(t) == Some(true)).unwrap_or(0));
        let s = state();
        s.tag = Some(tag);
        if s.key.is_none() {
            let key = s.key.insert([0; 32]);
            if vein_ring3::sys::getrandom(key).is_err() {
                s.key = None;
                return Err("pdf-disk");
            }
        }
        let path = alloc::format!("{dir}/{tag}-{}-{}", s.win, crate::now_ms());
        if s.live.contains(&path) || s.live.try_reserve(1).is_err() {
            return Err("pdf-disk");
        }
        let most = crate::net::SPOOL_MAX.saturating_sub(others(&dir, &path));
        s.made += 1;
        s.live.push(path.clone());
        Ok((path, Own { no: s.made, most, next: COUNT }))
    }

    /// Seal, or open, the bytes that stand at `at` of the file. `false`: the key is gone and `b` is as it was, so it must not be written.
    #[must_use]
    pub fn seal(&self, at: u64, b: &mut [u8]) -> bool {
        let Some(key) = &state().key else { return false };
        let mut nonce = [0u8; 12];
        nonce[..4].copy_from_slice(&self.no.to_le_bytes());
        ChaCha20::at(key, &nonce, at).apply_keystream(b);
        true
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
        let s = state();
        s.live.retain(|p| p != path);
        if !gone && s.left.try_reserve(1).is_ok() {
            s.left.push(path.into());
            s.next = crate::now_ms() + AGAIN_MS;
        }
        say("removed", s.left.len());
    }
}

/// S54: a file of ours is never written in clear. (No test makes a key.)
#[test]
fn without_a_key_nothing_is_sealed_or_written() {
    let own = || Own { no: 1, most: 100, next: COUNT };
    let mut b = *b"%PDF-1.7";
    assert!(!own().seal(0, &mut b));
    assert_eq!(&b, b"%PDF-1.7");
    let mut v = crate::pdf::Volume::of(own());
    assert_eq!(v.append(&mut b, &mut Vec::new()), Err(una_abi::EIO));
    assert_eq!(v.len, 0);
    core::mem::forget(v); // its end would ask the kernel
}
