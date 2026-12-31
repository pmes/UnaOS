// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The writer. The caller adds members in the order they shall stand; folders are members it adds (git archive names
//! every folder before what is in it).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{BLOCK, Refusal, checksum, safe_path};

/// git archive's record: twenty blocks.
const RECORD: usize = BLOCK * 20;
const SIZE_MAX: u64 = 0o77777777777;

/// Builds an archive member by member; [`Writer::finish`] closes it.
pub struct Writer {
    out: Vec<u8>,
    mtime: u64,
    room: u64,
}

/// The header of one block, before its name.
struct Head<'a> {
    kind: u8,
    mode: u32,
    size: u64,
    link: &'a [u8],
}

fn octal(field: &mut [u8], mut v: u64) {
    // Digits up to the last byte, which stays NUL.
    let n = field.len() - 1;
    for b in field[..n].iter_mut().rev() {
        *b = b'0' + (v & 7) as u8;
        v >>= 3;
    }
}

/// A pax record: its length counts itself.
fn record(out: &mut Vec<u8>, key: &str, value: &str) {
    let rest = key.len() + value.len() + 3;
    let mut len = rest + 1;
    while len != rest + len.to_string().len() {
        len = rest + len.to_string().len();
    }
    out.extend_from_slice(alloc::format!("{len} {key}={value}\n").as_bytes());
}

/// Where git splits a long path into the prefix and name fields: at the last `/` in the first 155 bytes.
fn split(path: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut i = path.len();
    if i > 1 && path[i - 1] == b'/' {
        i -= 1;
    }
    i = i.min(155);
    loop {
        i -= 1;
        if i == 0 {
            return None;
        }
        if path[i] == b'/' {
            let (p, n) = (&path[..i], &path[i + 1..]);
            return (n.len() <= 100).then_some((p, n));
        }
    }
}

impl Writer {
    /// An archive whose members all carry `mtime` (Unix seconds) and that may not pass `room` bytes.
    pub fn new(mtime: u64, room: u64) -> Self {
        Self { out: Vec::new(), mtime, room }
    }

    /// The pax global header git archive opens with: `comment=<commit>`.
    pub fn comment(&mut self, text: &str) -> Result<(), Refusal> {
        let mut body = Vec::new();
        record(&mut body, "comment", text);
        self.member(b"", b"pax_global_header", Head { kind: b'g', mode: 0o666, size: body.len() as u64, link: b"" }, &body)
    }

    /// A folder, by its path without a closing `/`.
    pub fn folder(&mut self, path: &str) -> Result<(), Refusal> {
        self.check(path, 0)?;
        self.named(&alloc::format!("{path}/"), Head { kind: b'5', mode: 0o775, size: 0, link: b"" }, "", b"", None)
    }

    /// A regular file. `id` names the header block of a path that needs a pax record (git writes the blob's id there).
    pub fn file(&mut self, path: &str, data: &[u8], executable: bool, id: &str) -> Result<(), Refusal> {
        self.check(path, data.len() as u64)?;
        let mode = if executable { 0o775 } else { 0o664 };
        self.named(path, Head { kind: b'0', mode, size: data.len() as u64, link: b"" }, id, data, None)
    }

    /// A symbolic link to `target`.
    pub fn link(&mut self, path: &str, target: &str, id: &str) -> Result<(), Refusal> {
        self.check(path, 0)?;
        if target.is_empty() || target.contains('\0') {
            return Err(Refusal::UnsafePath(target.into()));
        }
        let (short, long) = match target.len() {
            0..=100 => (target.to_string(), None),
            _ => (alloc::format!("see {id}.paxheader"), Some(target)),
        };
        self.named(path, Head { kind: b'2', mode: 0o777, size: 0, link: short.as_bytes() }, id, b"", long)
    }

    fn check(&self, path: &str, size: u64) -> Result<(), Refusal> {
        if !safe_path(path) {
            return Err(Refusal::UnsafePath(path.into()));
        }
        if size > SIZE_MAX {
            return Err(Refusal::FileTooLarge(path.into()));
        }
        Ok(())
    }

    fn named(&mut self, path: &str, head: Head, id: &str, data: &[u8], long_link: Option<&str>) -> Result<(), Refusal> {
        let p = path.as_bytes();
        let mut pax = Vec::new();
        let short;
        let (prefix, name): (&[u8], &[u8]) = if p.len() <= 100 {
            (b"", p)
        } else if let Some(s) = split(p) {
            s
        } else {
            record(&mut pax, "path", path);
            short = alloc::format!("{id}.data");
            (b"", short.as_bytes())
        };
        if let Some(l) = long_link {
            record(&mut pax, "linkpath", l);
        }
        if !pax.is_empty() {
            let own: String = alloc::format!("{id}.paxheader");
            self.member(b"", own.as_bytes(), Head { kind: b'x', mode: 0o666, size: pax.len() as u64, link: b"" }, &pax)?;
        }
        self.member(prefix, name, head, data)
    }

    fn member(&mut self, prefix: &[u8], name: &[u8], head: Head, data: &[u8]) -> Result<(), Refusal> {
        let mut h = [0u8; BLOCK];
        h[..name.len()].copy_from_slice(name);
        octal(&mut h[100..108], head.mode as u64);
        octal(&mut h[108..116], 0);
        octal(&mut h[116..124], 0);
        octal(&mut h[124..136], head.size);
        octal(&mut h[136..148], self.mtime);
        h[156] = head.kind;
        h[157..157 + head.link.len()].copy_from_slice(head.link);
        h[257..265].copy_from_slice(b"ustar\x0000");
        h[265..269].copy_from_slice(b"root");
        h[297..301].copy_from_slice(b"root");
        octal(&mut h[329..337], 0);
        octal(&mut h[337..345], 0);
        h[345..345 + prefix.len()].copy_from_slice(prefix);
        let sum = checksum(&h);
        octal(&mut h[148..156], sum);

        let pad = data.len().next_multiple_of(BLOCK) - data.len();
        // Room for the end mark too: what is accepted here can always be finished.
        if (self.out.len() + BLOCK + data.len() + pad + 2 * BLOCK).next_multiple_of(RECORD) as u64 > self.room {
            return Err(Refusal::OverRoom { room: self.room });
        }
        self.out.extend_from_slice(&h);
        self.out.extend_from_slice(data);
        self.out.resize(self.out.len() + pad, 0);
        Ok(())
    }

    /// The archive: the members, two zero blocks at least, filled to a whole record.
    pub fn finish(mut self) -> Vec<u8> {
        let end = (self.out.len() + 2 * BLOCK).next_multiple_of(RECORD);
        self.out.resize(end, 0);
        self.out
    }
}
