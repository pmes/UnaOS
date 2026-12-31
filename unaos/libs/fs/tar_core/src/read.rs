// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The reader: every member of an archive held in memory, in order, its data borrowed.
//!
//! Two forms are read: POSIX ustar with pax records, which git writes, and GNU's, which cargo writes (SELFTAR-GNU, LEDGER
//! SR2192). Of GNU's own members only the long name (`L`) is known: a census of the 484 crates in the tree's cache found
//! 30,244 GNU headers, 383 long names and nothing else. Every other type is refused by its letter. An archive is not
//! trusted: what is wrong with it is an ordinary refusal, and nothing is allocated for a size it only claims.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{BLOCK, LONG_NAME, Refusal, checksum, safe_path};

/// What a member is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    Link,
}

/// One member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    /// The path, without a folder's closing `/`.
    pub path: String,
    pub kind: Kind,
    /// The owner's execute bit.
    pub executable: bool,
    pub mtime: u64,
    /// A file's bytes.
    pub data: &'a [u8],
    /// A link's target.
    pub target: String,
}

/// An archive taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archive<'a> {
    /// The pax global `comment` (git archive's commit id).
    pub comment: Option<String>,
    pub members: Vec<Member<'a>>,
}

fn text(field: &[u8]) -> Result<String, Refusal> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..end]).map(ToString::to_string).map_err(|_| Refusal::UnsafePath(String::from_utf8_lossy(&field[..end]).into_owned()))
}

/// An octal field, closed by a NUL or a space.
fn octal(field: &[u8]) -> Option<u64> {
    let end = field.iter().position(|b| matches!(b, 0 | b' ')).unwrap_or(field.len());
    let digits = &field[..end];
    if digits.is_empty() || !digits.iter().all(|b| (b'0'..=b'7').contains(b)) {
        return None;
    }
    digits.iter().try_fold(0u64, |v, b| v.checked_mul(8)?.checked_add((b - b'0') as u64))
}

/// The `key=value` records of a pax header.
fn records(mut d: &[u8]) -> Result<Vec<(String, String)>, Refusal> {
    let mut v = Vec::new();
    while !d.is_empty() {
        let sp = d.iter().position(|&b| b == b' ').ok_or(Refusal::BadPax)?;
        let len: usize = core::str::from_utf8(&d[..sp]).ok().and_then(|s| s.parse().ok()).ok_or(Refusal::BadPax)?;
        let rec = d.get(sp + 1..len).and_then(|r| r.strip_suffix(b"\n")).ok_or(Refusal::BadPax)?;
        let (k, val) = core::str::from_utf8(rec).ok().and_then(|s| s.split_once('=')).ok_or(Refusal::BadPax)?;
        v.push((k.to_string(), val.to_string()));
        d = &d[len..];
    }
    Ok(v)
}

/// Take an archive apart; the first thing wrong with it refuses it.
pub fn read(b: &[u8]) -> Result<Archive<'_>, Refusal> {
    let mut a = Archive::default();
    let mut at = 0;
    let mut pax: Vec<(String, String)> = Vec::new();
    let mut long: Option<(usize, String)> = None;
    loop {
        // A long name belongs to the very next header, which is a member's.
        let named = long.take();
        let lone = |r: Refusal| named.as_ref().map_or(r, |(at, _)| Refusal::BadLongName { at: *at });
        let h = b.get(at..at + BLOCK).ok_or_else(|| lone(if at >= b.len() { Refusal::NoEnd } else { Refusal::Truncated }))?;
        if h.iter().all(|&x| x == 0) {
            let zero = b[at..].iter().all(|&x| x == 0);
            return if zero && b.len() - at >= 2 * BLOCK && pax.is_empty() && named.is_none() { Ok(a) } else { Err(lone(Refusal::NoEnd)) };
        }
        let bad = Refusal::BadHeader { at };
        let gnu = &h[257..265] == b"ustar  \0";
        if !(gnu || &h[257..263] == b"ustar\0") || octal(&h[148..156]) != Some(checksum(h)) {
            return Err(bad);
        }
        let (Some(size), Some(mode), Some(mtime)) = (octal(&h[124..136]), octal(&h[100..108]), octal(&h[136..148])) else {
            return Err(bad);
        };
        let kind = h[156];
        let size = usize::try_from(size).map_err(|_| Refusal::Truncated)?;
        let start = at + BLOCK;
        let data = start.checked_add(size).and_then(|end| b.get(start..end)).ok_or(Refusal::Truncated)?;
        at = start + size.next_multiple_of(BLOCK);
        if named.is_some() && !matches!(kind, 0 | b'0' | b'2' | b'5') {
            return Err(lone(Refusal::UnknownType(kind)));
        }
        let kind = match kind {
            b'L' if gnu => {
                let name = data.strip_suffix(b"\0").filter(|n| (1..=LONG_NAME).contains(&n.len()) && !n.contains(&0));
                let bad = Refusal::BadLongName { at: start - BLOCK };
                long = Some((start - BLOCK, core::str::from_utf8(name.ok_or(bad.clone())?).map_err(|_| bad)?.to_string()));
                continue;
            }
            b'g' => {
                for (k, v) in records(data)? {
                    if k == "comment" {
                        a.comment = Some(v);
                    }
                }
                continue;
            }
            b'x' => {
                pax = records(data)?;
                continue;
            }
            b'0' | 0 => Kind::File,
            b'5' => Kind::Folder,
            b'2' => Kind::Link,
            t => return Err(Refusal::UnknownType(t)),
        };
        let (mut path, mut target) = (text(&h[..100])?, text(&h[157..257])?);
        // GNU keeps times and sparse maps where POSIX keeps the front of a path.
        let prefix = if gnu { String::new() } else { text(&h[345..500])? };
        if !prefix.is_empty() {
            path = alloc::format!("{prefix}/{path}");
        }
        if let Some((_, name)) = named {
            path = name;
        }
        for (k, v) in pax.drain(..) {
            match k.as_str() {
                "path" => path = v,
                "linkpath" => target = v,
                _ => {}
            }
        }
        if kind == Kind::Folder {
            path = path.strip_suffix('/').unwrap_or(&path).to_string();
        }
        if !safe_path(&path) {
            return Err(Refusal::UnsafePath(path));
        }
        a.members.push(Member { path, kind, executable: mode & 0o100 != 0, mtime, data: if kind == Kind::File { data } else { &[] }, target });
    }
}
