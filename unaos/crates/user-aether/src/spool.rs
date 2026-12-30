// CHARTER: Aether — the kernel PDF face's files (PDFRANGES, LEDGER SR10656)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Where a PDF off the network lies while it is open: one that is too long to hold (`net::BODY_MAX`). It is somebody's bank
// statement as often as not, so:
//
// * WHERE. `<home>/.cache/aether/open/<tag>-<count>`. Both are numbers of ours: nothing of the address or of the answer's fields is in
//   the name. The home's owner row keeps other people out. Quarry's "recent" list is written by its own opener alone, and
//   thumbnails are drawn of the files in a folder window that is open, so neither comes here by itself.
// * SEALED. What is written is ChaCha20 under a key of 32 random bytes that this process made and only its memory has. Whatever way
//   the program ends, what may still be on the disk (UnaFS does not wipe what it frees) can be read by nobody, Aether included.
// * GONE. With its page: the tab closed, another page loaded, a load that failed (`Volume`'s Drop). With the program: every road
//   that ends it here goes through `main::quit` or the panic handler, and both call [`remove_all`]. The kernel's own ends (Log Out, which
//   does not ask a program first, a fault, the power) leave a sealed file, and the next start of any Aether takes it ([`sweep`]).
// * WHOSE. Two Aethers can run. Each has a bus tag to itself ([`TAGS`]: a registration lives exactly as long as its program), and its
//   files are named by it. A tag that can be had belongs to nobody alive, so its files are swept, whatever their age; the files of
//   one that cannot are another Aether's open pages.
// * HOW MUCH. `net::SPOOL_MAX` for all files there together ([`others`]), every tab's and every Aether's.
//
// How full the disk is no program can ask (QUEUE SPOOLFREE). UnaFS itself refuses data at its reserve (2 % of the volume, 16 MiB
// at most); a load that meets that ends, and what it wrote is removed at once.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use crypto_core::chacha20::ChaCha20;
use vein_ring3::files;

const DIR: &str = "/.cache/aether/open";
/// As many as one program may register: one of its own, and those of dead ones it swept. No other program uses these.
const TAGS: RangeInclusive<u8> = 224..=231;
const _: () = assert!(231 - 224 < una_abi::BUS_REG_MAX_PER_ROW && 224 > una_abi::BUS_VERB_HOLOCRON_LAST);
/// A folder's list: some thousands of names.
const LIST_MAX: usize = 64 << 10;

struct Spool {
    /// Ours, once it is ours.
    tag: Option<u8>,
    key: Option<[u8; 32]>,
    made: u32,
    /// The files that are there now.
    live: Vec<String>,
}

static mut SPOOL: Spool = Spool { tag: None, key: None, made: 0, live: Vec::new() };

fn state() -> &'static mut Spool {
    // SAFETY: AETHER.ELF is single-threaded, and no borrow of it is held across a call that takes another.
    unsafe { &mut *core::ptr::addr_of_mut!(SPOOL) }
}

/// The tag is ours now, or was: no living program has it. A kernel without the registry (UNAOS_BUSREG off; both PC images have
/// it) refuses the verb itself: there is one Aether then, as far as anybody can tell.
fn claim(tag: u8) -> bool {
    use una_abi::{EACCES, EAGAIN, EEXIST, EIO, ENOSPC};
    let ok = !matches!(vein_ring3::bus::ask(una_abi::BUS_VERB_REGISTER, &[tag], &mut []), Err(EACCES | EAGAIN | EEXIST | EIO | ENOSPC));
    if ok {
        state().tag.get_or_insert(tag);
    }
    ok
}

fn names(dir: &str) -> Vec<String> {
    let list = files::list_whole(dir.as_bytes(), LIST_MAX).unwrap_or_default();
    list.split(|&b| b == b'\n').filter_map(|n| core::str::from_utf8(n).ok()).filter(|n| !n.is_empty()).map(|n| alloc::format!("{dir}/{n}")).collect()
}

fn remove(path: &str) -> bool {
    matches!(files::unlink_waiting(path.as_bytes()), 0 | una_abi::ENOENT)
}

/// Remove what no living Aether has open: at the start, and before a file is made.
pub fn sweep() {
    let Ok(home) = crate::store::home() else { return };
    for path in names(&(home + DIR)) {
        let tag = path.rsplit('/').next().and_then(|n| n.split('-').next()?.parse::<u8>().ok()).filter(|t| TAGS.contains(t));
        // A name that is not one of ours is not a file somebody has open.
        if tag.is_none_or(claim) && !state().live.contains(&path) {
            remove(&path);
        }
    }
}

/// The program ends: every file of this one is removed first.
pub fn remove_all() {
    // Not taken out of the list: this is asked in a panic too.
    for path in &state().live {
        remove(path);
    }
}

/// A file of our own, sealed.
pub struct Own {
    no: u32,
    /// What it may come to beside the others that are there.
    pub most: u64,
}

impl Own {
    /// Its path, and itself: nothing is on the disk before the first byte is written. `Err`: why there can be none.
    pub fn new() -> Result<(String, Own), &'static str> {
        let dir = crate::store::home().map_err(|_| "pdf-no-home")? + DIR;
        sweep();
        let tag = state().tag.or_else(|| TAGS.into_iter().find(|&t| claim(t))).ok_or("pdf-disk")?;
        let s = state();
        if s.key.is_none() {
            let mut key = [0u8; 32];
            vein_ring3::sys::getrandom(&mut key).map_err(|_| "pdf-disk")?;
            s.key = Some(key);
        }
        let others: u64 = names(&dir).iter().filter_map(|p| files::stat(p.as_bytes()).ok()).map(|s| s.size).sum();
        s.live.try_reserve(1).map_err(|_| "pdf-disk")?;
        s.made += 1;
        let path = alloc::format!("{dir}/{tag}-{}", s.made);
        s.live.push(path.clone());
        Ok((path, Own { no: s.made, most: crate::net::SPOOL_MAX.saturating_sub(others) }))
    }

    /// Seal, or open, the bytes that stand at `at` of the file.
    pub fn seal(&self, at: u64, b: &mut [u8]) {
        let Some(key) = &state().key else { return };
        let mut nonce = [0u8; 12];
        nonce[..4].copy_from_slice(&self.no.to_le_bytes());
        ChaCha20::at(key, &nonce, at).apply_keystream(b);
    }

    /// Its page is gone.
    pub fn close(&self, path: &str) {
        // One the disk would not let go is swept before the next is made, or at the next start.
        remove(path);
        state().live.retain(|p| p != path);
    }
}
