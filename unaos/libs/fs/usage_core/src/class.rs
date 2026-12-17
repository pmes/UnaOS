// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The colour CLASS of an item and its AGE band. CHARTER: Amber Bytes — shared-core (R139). The kind comes from
//! type_core's one extension table (`type_core::by_extension`), never a second table; the age is measured against
//! a `now` the caller gives (this crate has no clock). The face maps a class to a palette_core token.

use matrix_core::Kind;

/// What an item is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Folder,
    /// Pictures, films, sound.
    Media,
    /// Text, PDF, office documents.
    Documents,
    /// Programs and the system's own folders.
    System,
    Other,
    /// Kept versions (the previous contents of a person's files).
    Versions,
    Trash,
    Snapshot,
    /// The file system's own share.
    Overhead,
    /// Held back for safety (the file system's reserve).
    Reserve,
    Free,
    /// Small items merged into one cell, and "everything else" past the view's budget.
    Smaller,
}

/// How long ago an item changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Age {
    Week,
    Month,
    Year,
    Older,
    Unknown,
}

const DAY: u64 = 86_400;

impl Age {
    /// The band of `mtime` at `now` (both unix seconds; `mtime` 0 or in the future of `now` is Unknown / Week).
    pub fn of(mtime: u64, now: u64) -> Age {
        if mtime == 0 {
            return Age::Unknown;
        }
        let d = now.saturating_sub(mtime) / DAY;
        if d <= 7 {
            Age::Week
        } else if d <= 31 {
            Age::Month
        } else if d <= 365 {
            Age::Year
        } else {
            Age::Older
        }
    }
}

/// The class of an entry named `name` at `path` of kind `kind`.
pub fn class_of(path: &str, name: &str, kind: Kind) -> Class {
    if kind == Kind::Dir {
        return if is_system_path(path) { Class::System } else { Class::Folder };
    }
    if is_system_path(path) {
        return Class::System;
    }
    match type_core::by_extension(name) {
        Some(m) if m.starts_with("image/") || m.starts_with("video/") || m.starts_with("audio/") => Class::Media,
        Some(m)
            if m.starts_with("text/")
                || m == "application/pdf"
                || m == "application/json"
                || m.contains("document")
                || m.contains("msword")
                || m.contains("spreadsheet")
                || m.contains("presentation")
                || m.contains("opendocument")
                || m == "application/rtf"
                || m == "application/epub+zip" =>
        {
            Class::Documents
        }
        Some(m) if m.contains("executable") || m.contains("x-elf") || m.contains("x-sharedlib") => Class::System,
        _ => Class::Other,
    }
}

/// The system's own folders (BP-storage: `/apps`, `/lib`, `/system`, `/boot`, `/var`).
fn is_system_path(path: &str) -> bool {
    ["/apps", "/lib", "/system", "/boot", "/var"]
        .iter()
        .any(|p| path == *p || (path.starts_with(p) && path.as_bytes().get(p.len()) == Some(&b'/')))
}
