// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the EDL's file. The kernel wrote it as the kernel; this program writes as the person, so a save can be
// refused, and what is refused is said (`words`).
//
// THE SAVE never leaves the name without a whole file behind it: the new text is written beside it first
// (`<name>.stria-new`). On UnaFS the old file is moved aside (`<name>.stria-old`), the new one takes its name, the old one
// goes; a step that fails puts the old one back. FAT renames nothing (-ENOTSUP, and the first rename says so before anything
// moved): there the file is written over, and if that stops halfway the old text is written back and `<name>.stria-new`
// keeps the edit.
//
// AFTER A POWER CUT (round 2, B2). On FAT the file beside is closed with one more line ([`MARK`]) before the file itself is
// touched, so a whole one is known from one that was cut. An open, and the next save before it writes anything, look for it
// ([`whole_beside`]): when the file is missing, or only the beginning of the marked text, or no text at all, the marked text is
// the edit; the file is written from it again ([`mend`]), and only then does `<name>.stria-new` go. On UnaFS the file is
// missing only between the two renames, and the one beside it is whole then: it is read without the mark.
//
// THE TAGS (round 2): the new file is another object, so the old one's attributes (tags, grants, the chosen opener) are set
// on it before it takes the name. One that cannot be set is counted, and the person is told (`lost_words`).

use alloc::string::String;
use alloc::vec::Vec;
use una_abi::{ENOENT, ENOTSUP};

use crate::sys::{append, attrs, read_file, rename, set_attr, unlink, write_file};

/// What the save writes beside the file, and what it moves the old file to.
pub const NEW: &str = ".stria-new";
pub const OLD: &str = ".stria-old";
/// The line that closes a whole file beside, the text's length after it. An EDL comment.
const MARK: &str = "\n* UNA SAVE WHOLE ";

fn beside(path: &str, ext: &str) -> String {
    alloc::format!("{}{}", path, ext)
}

/// The marked text beside `path`, when `path` itself does not hold a whole file.
fn whole_beside(path: &str, max: usize) -> Option<Vec<u8>> {
    let mut b = read_file(beside(path, NEW).as_bytes(), max + 64).ok()?;
    let at = b.windows(MARK.len()).rposition(|w| w == MARK.as_bytes())?;
    let len: usize = core::str::from_utf8(&b[at + MARK.len()..]).ok()?.strip_suffix('\n')?.parse().ok()?;
    if len != at {
        return None;
    }
    b.truncate(at);
    match read_file(path.as_bytes(), max) {
        // a write that was cut left the beginning of the text, or room with nothing written in it
        Ok(now) if now.len() < b.len() && b.starts_with(&now) => Some(b),
        Ok(now) if core::str::from_utf8(&now).is_err() || now.contains(&0) => Some(b),
        Err(ENOENT) => Some(b),
        _ => None,
    }
}

/// `path` written again from the whole text beside it, which then goes. A refusal leaves that one where it is.
fn mend(path: &str, whole: &[u8]) -> Result<(), i64> {
    write_file(path.as_bytes(), whole)?;
    unlink(beside(path, NEW).as_bytes());
    crate::Line::new(b":: STRIA: edit save mended path=").put(path.as_bytes()).put(b" bytes=").dec(whole.len() as i64).put(b" ::").wire();
    Ok(())
}

/// Why a save did not happen; `kept`: the file has what it had (else `<name>.stria-new` has the edit and the file is damaged).
pub struct Refused {
    pub code: i64,
    pub kept: bool,
}

fn refused(code: i64) -> Refused {
    Refused { code, kept: true }
}

/// An attribute the system writes about a file itself: it makes them again for the new one.
fn systems_own(key: &[u8]) -> bool {
    use una_abi::attr_keys::{ATTRTIMES, FACTS_MTIME};
    key == b"owner" || key == FACTS_MTIME.as_bytes() || key == ATTRTIMES.as_bytes()
}

/// `from`'s attributes set on `to`. How many were not; `None`: they could not be read (a volume with none has none to lose).
fn carry(from: &[u8], to: &[u8]) -> Option<usize> {
    let rows = match attrs(from) {
        Ok(r) => r,
        Err(ENOENT | ENOTSUP) => return Some(0),
        Err(_) => return None,
    };
    let (mut rest, mut lost) = (&rows[..], 0);
    while rest.len() >= 2 {
        let k = u16::from_le_bytes([rest[0], rest[1]]) as usize;
        let (Some(key), Some(wire)) = (rest.get(2..2 + k), rest.get(2 + k..)) else { return None };
        let Ok((_, _, used)) = una_abi::attr_wire_parse(wire) else { return None };
        if !systems_own(key) && set_attr(to, key, &wire[..used]) < 0 {
            lost += 1;
        }
        rest = &wire[used..];
    }
    Some(lost)
}

/// `path` gets `data`, or keeps what it had. `Ok`: what [`carry`] answered.
pub fn save(path: &str, data: &[u8]) -> Result<Option<usize>, Refused> {
    if let Some(w) = whole_beside(path, crate::FILE_CAP) {
        mend(path, &w).map_err(|code| Refused { code, kept: false })?; // the only whole copy is not written over
    }
    let (new, old) = (beside(path, NEW), beside(path, OLD));
    let (p, n, o) = (path.as_bytes(), new.as_bytes(), old.as_bytes());
    if let Err(e) = write_file(n, data) {
        unlink(n);
        return Err(refused(e));
    }
    unlink(o); // one a cut-off save left; a missing one is the rule
    let aside = rename(p, o);
    if aside == ENOTSUP {
        return over(p, n, data).map(|()| Some(0));
    }
    if aside < 0 && aside != ENOENT {
        unlink(n);
        return Err(refused(aside));
    }
    let carried = if aside < 0 { Some(0) } else { carry(o, n) };
    let r = rename(n, p);
    if r < 0 {
        if aside < 0 || rename(o, p) >= 0 {
            unlink(n);
            return Err(refused(r));
        }
        return Err(Refused { code: r, kept: false });
    }
    unlink(o);
    Ok(carried)
}

/// The volume that renames nothing: the file written over.
fn over(p: &[u8], n: &[u8], data: &[u8]) -> Result<(), Refused> {
    let was = match read_file(p, crate::FILE_CAP) {
        Ok(b) => Some(b),
        Err(ENOENT) => None,
        Err(e) => {
            unlink(n);
            return Err(refused(e));
        }
    };
    // the file beside is whole: say so in it, before the file is touched
    if let Err(e) = append(n, data.len() as u64, alloc::format!("{}{}\n", MARK, data.len()).as_bytes()) {
        unlink(n);
        return Err(refused(e));
    }
    if let Err(e) = write_file(p, data) {
        let kept = was.is_some_and(|b| write_file(p, &b).is_ok());
        if kept {
            unlink(n);
        }
        return Err(Refused { code: e, kept });
    }
    unlink(n);
    Ok(())
}

/// The EDL at `path`, or the one a cut-off save left beside it.
pub fn read(path: &str, max: usize) -> Result<Vec<u8>, i64> {
    if let Some(w) = whole_beside(path, max) {
        let _ = mend(path, &w); // refused: the next save tries it again
        return Ok(w);
    }
    match read_file(path.as_bytes(), max) {
        Err(ENOENT) => read_file(beside(path, NEW).as_bytes(), max).map_err(|_| ENOENT),
        r => r,
    }
}

/// A write's refusal, in words.
pub fn why(code: i64) -> String {
    match code {
        una_abi::EACCES | una_abi::EPERM => String::from("you may not write there"),
        una_abi::ENOSPC => String::from("the disk is full"),
        c => alloc::format!("code {}", c),
    }
}

/// A save that happened and left attributes behind, for the person.
pub fn lost_words(name: &str, carried: Option<usize>) -> Option<String> {
    match carried {
        Some(0) => None,
        Some(1) => Some(alloc::format!("Saved, but one of the tags on {} was lost.", name)),
        Some(n) => Some(alloc::format!("Saved, but {} of the tags on {} were lost.", n, name)),
        None => Some(alloc::format!("Saved, but the tags on {} were lost.", name)),
    }
}

/// A save that did not happen, for the person.
pub fn words(name: &str, r: &Refused) -> String {
    let why = why(r.code);
    if r.kept {
        alloc::format!("Not saved: {} ({}). The file is as it was.", name, why)
    } else {
        alloc::format!("Not saved: {} ({}). The edit is in {}{}.", name, why, name, NEW)
    }
}
