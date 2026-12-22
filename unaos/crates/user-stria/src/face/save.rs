// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the EDL's file. The kernel wrote it as the kernel; this program writes as the person, so a save can be
// refused, and what is refused is said (`words`).
//
// THE SAVE never leaves the name without a whole file behind it: the new text is written beside it first (`<name>.new`).
// On UnaFS the old file is moved aside (`<name>.old`), the new one takes its name, the old one goes; a step that fails puts
// the old one back. FAT renames nothing (-ENOTSUP, and the first rename says so before anything moved): there the file is
// written over, and if that stops halfway the old text is written back and `<name>.new` keeps the edit. An open whose
// file is missing reads `<name>.new`.

use alloc::string::String;
use alloc::vec::Vec;
use una_abi::{ENOENT, ENOTSUP};

use crate::sys::{read_file, rename, unlink, write_file};

fn beside(path: &str, ext: &str) -> String {
    alloc::format!("{}{}", path, ext)
}

/// Why a save did not happen; `kept`: the file has what it had (else `<name>.new` has the edit and the file is damaged).
pub struct Refused {
    pub code: i64,
    pub kept: bool,
}

fn refused(code: i64) -> Refused {
    Refused { code, kept: true }
}

/// `path` gets `data`, or keeps what it had.
pub fn save(path: &str, data: &[u8]) -> Result<(), Refused> {
    let (new, old) = (beside(path, ".new"), beside(path, ".old"));
    let (p, n, o) = (path.as_bytes(), new.as_bytes(), old.as_bytes());
    if let Err(e) = write_file(n, data) {
        unlink(n);
        return Err(refused(e));
    }
    unlink(o); // one a cut-off save left; a missing one is the rule
    let aside = rename(p, o);
    if aside == ENOTSUP {
        return over(p, n, data);
    }
    if aside < 0 && aside != ENOENT {
        unlink(n);
        return Err(refused(aside));
    }
    let r = rename(n, p);
    if r < 0 {
        if aside < 0 || rename(o, p) >= 0 {
            unlink(n);
            return Err(refused(r));
        }
        return Err(Refused { code: r, kept: false });
    }
    unlink(o);
    Ok(())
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
    match read_file(path.as_bytes(), max) {
        Err(ENOENT) => read_file(beside(path, ".new").as_bytes(), max).map_err(|_| ENOENT),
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

/// A save that did not happen, for the person.
pub fn words(name: &str, r: &Refused) -> String {
    let why = why(r.code);
    if r.kept {
        alloc::format!("Not saved: {} ({}). The file is as it was.", name, why)
    } else {
        alloc::format!("Not saved: {} ({}). The edit is in {}.new.", name, why, name)
    }
}
