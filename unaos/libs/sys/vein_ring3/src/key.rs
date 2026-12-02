// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The API key file. Never in the image, never on the FAT volume in clear: the file is read ONLY when
//! SYS_STAT says it carries an inode id (`STAT_HAS_ID` — the native UnaFS backend; FAT has no ids, no
//! owner and no mode, so a key there is readable by anything that mounts the card and is refused).

use crate::sys::sys;
use una_abi::STAT_HAS_ID;
use vein_core::prefs::KeyState;

/// Read the key at `path` into `buf`. `(state, bytes)`; bytes > 0 only for [`KeyState::UnaFs`].
///
/// BUSYAPPS (LEDGER SR10236): the key is read WHOLE through the one ring-3 reader ([`crate::files::read_whole_into`]:
/// SYS_PATH_READ, the handle verbs only on `-ENOSYS`, busy asked again within `files::BUSY_BUDGET_MS`), so a key under a
/// long home path is readable too (SYS_OPEN's 40-byte name cap no longer applies). `-ENOENT` (no file) and an empty file
/// are [`KeyState::None`]; any other refusal of the stat or the read, or a file larger than `buf`, is
/// [`KeyState::Unreadable`] — never "no key configured" and never the bytes read so far (before, a stat or open refusal
/// read as `None` and a read stopped by a refusal returned its partial bytes as the key). The code goes on the wire
/// once (`:: VEIN: key unread code=<e> ::`); the bytes never do, and `buf` is wiped on a refusal.
pub fn read(path: Option<&str>, buf: &mut [u8]) -> (KeyState, usize) {
    let Some(path) = path else { return (KeyState::None, 0) };
    let st = match crate::files::stat(path.as_bytes()) {
        Ok(st) => st,
        Err(e) if e == una_abi::ENOENT => return (KeyState::None, 0),
        Err(e) => return unreadable(e),
    };
    if st.flags & STAT_HAS_ID == 0 {
        return (KeyState::OnFat, 0);
    }
    match crate::files::read_whole_into(path.as_bytes(), buf) {
        Ok(0) => (KeyState::None, 0),
        Ok(n) => (KeyState::UnaFs, n),
        Err(e) if e == una_abi::ENOENT => (KeyState::None, 0),
        Err(e) => unreadable(e),
    }
}

/// `:: VEIN: key unread code=<e> ::` and [`KeyState::Unreadable`].
fn unreadable(e: i64) -> (KeyState, usize) {
    let mut b = [0u8; 48];
    let head = b":: VEIN: key unread code=-";
    b[..head.len()].copy_from_slice(head);
    let mut n = head.len();
    let mut t = [0u8; 20];
    let (mut v, mut k) = (e.unsigned_abs(), 0);
    loop {
        t[k] = b'0' + (v % 10) as u8;
        k += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..k {
        b[n + i] = t[k - 1 - i];
    }
    n += k;
    b[n..n + 4].copy_from_slice(b" ::\n");
    n += 4;
    crate::sys::write(&b[..n]);
    (KeyState::Unreadable, 0)
}

/// RING3ABI2 M3 (rmbp-ledger B333): the key file's conventional path, `<home>/.config/unaos/vein.key`, for
/// the user this program runs as — `<home>` from `SYS_WHOAMI` (the users store's record, never a
/// `/home/<name>` literal). Written into `buf`; `None` when the program runs anonymously (no session:
/// `-ENOENT`), the kernel predates the verb, or the path does not fit. `vein.key_file` (Principia's
/// preference) still overrides it — this is only the default when the preference is unset.
pub fn default_path(buf: &mut [u8]) -> Option<&str> {
    const TAIL: &[u8] = b"/.config/unaos/vein.key";
    let mut rec = [0u8; una_abi::WHOAMI_MAX];
    let r = sys(una_abi::SYS_WHOAMI, rec.as_mut_ptr() as u64, rec.len() as u64, 0, 0);
    if r <= 0 {
        return None;
    }
    let w = una_abi::whoami_parse(&rec[..(r as usize).min(rec.len())])?;
    let home = w.home.strip_suffix(b"/").unwrap_or(w.home);
    if home.first() != Some(&b'/') {
        return None;
    }
    let n = home.len() + TAIL.len();
    let out = buf.get_mut(..n)?;
    out[..home.len()].copy_from_slice(home);
    out[home.len()..].copy_from_slice(TAIL);
    core::str::from_utf8(&buf[..n]).ok()
}
