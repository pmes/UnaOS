// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Geode (CODEX §2, Archives), seam shared-core — the tar archive and its gzip frame, for both rings.
//!
//! SELFTAR (LEDGER SR2161). The form is the one `git archive --format=tar` writes (measured on git 2.43): POSIX.1-1988
//! ustar headers, a pax `path` / `linkpath` record where a name does not fit, an optional pax global `comment`, owner
//! root:root, one time for every member, blocks of 10,240 bytes. [`Writer`] has no clock and no owner of its own, so the
//! same members always give the same bytes. [`read`] takes an archive apart again and refuses, by name, one that is
//! damaged or names a path outside its own folder.
//!
//! [`gzip`] frames with `git_core::deflate` and `pixel_core::crc` (RFC 1952: no name, time 0, system 255 "unknown");
//! [`gunzip`] is `pixel_core::inflate::gunzip` into memory. Pure: bytes in, a value or a [`Refusal`] out.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod gzip;
mod read;
mod write;

use alloc::string::String;

pub use gzip::{gunzip, gzip};
pub use read::{Archive, Kind, Member, read};
pub use write::Writer;

const BLOCK: usize = 512;
/// The longest path a GNU long-name record may give, its NUL not counted. The longest in a crate of the tree is 135 bytes.
pub const LONG_NAME: usize = 4096;

/// Why an archive is refused, each by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A member path that is empty, absolute, holds `.`, `..`, an empty part, a NUL or a backslash.
    UnsafePath(String),
    /// A single file of 8 GiB or more (the ustar size field).
    FileTooLarge(String),
    /// The archive would pass, or passes, the room the caller gave.
    OverRoom { room: u64 },
    /// A header or a member's data runs past the end.
    Truncated,
    /// A block that is no ustar header, or whose checksum is wrong.
    BadHeader { at: usize },
    /// A member type this core does not know.
    UnknownType(u8),
    /// A pax record that does not parse.
    BadPax,
    /// A GNU long name that is empty, longer than [`LONG_NAME`], not closed by a NUL, or not followed by its member.
    BadLongName { at: usize },
    /// The archive does not end in two zero blocks.
    NoEnd,
    /// The gzip frame or its deflate stream is damaged.
    BadGzip,
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::UnsafePath(p) => write!(f, "the path {p:?} leaves the archive's folder or cannot be written"),
            Refusal::FileTooLarge(p) => write!(f, "{p} is 8 GiB or more"),
            Refusal::OverRoom { room } => write!(f, "the archive is larger than its room of {room} bytes"),
            Refusal::Truncated => f.write_str("the archive is cut short"),
            Refusal::BadHeader { at } => write!(f, "no tar header at byte {at}"),
            Refusal::UnknownType(t) => write!(f, "unknown member type {t:#04x}"),
            Refusal::BadPax => f.write_str("a pax record does not parse"),
            Refusal::BadLongName { at } => write!(f, "the long name at byte {at} is no name of a member"),
            Refusal::NoEnd => f.write_str("the archive has no end mark"),
            Refusal::BadGzip => f.write_str("the gzip stream is damaged"),
        }
    }
}

/// Is `path` a relative path that stays below its folder on every system we write to?
pub fn safe_path(path: &str) -> bool {
    !path.is_empty() && !path.contains(['\0', '\\']) && path.split('/').all(|c| !matches!(c, "" | "." | ".."))
}

/// The header checksum: every byte summed, the checksum field read as spaces.
fn checksum(h: &[u8]) -> u64 {
    h.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as u64 }).sum()
}
