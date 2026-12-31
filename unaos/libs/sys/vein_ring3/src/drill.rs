// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SAFESAVE: what `tests safesave` asks a program for: `<program> savedrill <file> <bytes>` makes the program's own save of a
//! known text and ends. It works on a file named [`LEAF`] and no other, so nobody's document can be named to it by mistake.

use alloc::string::String;
use alloc::vec::Vec;

pub const LEAF: &str = "SAVEDRIL.TXT";

/// The file and the text, when this run is one. The text is the kernel's (`safesavewit.rs`): lines of `A`..`R`.
pub fn asked() -> Option<(String, Vec<u8>)> {
    word("savedrill")
}

/// The same for an append (`appenddrill`).
pub fn append_asked() -> Option<(String, Vec<u8>)> {
    word("appenddrill")
}

fn word(verb: &str) -> Option<(String, Vec<u8>)> {
    let a = una_abi::args()?;
    let w = |i| a.get(i).and_then(|b| core::str::from_utf8(b).ok());
    let (path, n) = (w(2)?, w(3)?.parse::<usize>().ok()?);
    if w(1)? != verb || path.rsplit('/').next() != Some(LEAF) {
        return None;
    }
    Some((String::from(path), (0..n).map(|i| if i % 19 == 18 { b'\n' } else { b'A' + (i % 19) as u8 }).collect()))
}

/// The program ends: 0 = it says "saved", else the errno it said that with.
pub fn end(code: i64) -> ! {
    crate::sys::sys(una_abi::SYS_EXIT, code.unsigned_abs(), 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}
