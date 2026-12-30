// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The reader: every member of an archive held in memory, in order, its data borrowed.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{BLOCK, Refusal, checksum, safe_path};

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
    loop {
        let h = b.get(at..at + BLOCK).ok_or(if at >= b.len() { Refusal::NoEnd } else { Refusal::Truncated })?;
        if h.iter().all(|&x| x == 0) {
            let zero = b[at..].iter().all(|&x| x == 0);
            return if zero && b.len() - at >= 2 * BLOCK && pax.is_empty() { Ok(a) } else { Err(Refusal::NoEnd) };
        }
        let bad = Refusal::BadHeader { at };
        if &h[257..263] != b"ustar\0" || octal(&h[148..156]) != Some(checksum(h)) {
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
        let kind = match kind {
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
        let prefix = text(&h[345..500])?;
        if !prefix.is_empty() {
            path = alloc::format!("{prefix}/{path}");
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
