// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EVERY SENTENCE A PERSON READS. CHARTER: Amber Bytes — shared-core (R139, R141 "be helpful!").
//!
//! Plain words and sizes only: what is needed, what is free, what would help. A person never reads "blocks",
//! "inode", "reserve" or "overhead": a block count becomes a size (`blocks x unit`), the reserve is "held back for
//! safety", the overhead "the file system's own share". Sizes are decimal (1 KB = 1000 bytes), as a file list shows
//! them. The tests pin these strings.

use alloc::format;
use alloc::string::String;

use crate::class::Class;

/// A byte count as a person reads it: "512 bytes", "12 KB", "4.5 MB", "700 MB", "1 GB", "2.1 GB" (one decimal
/// under ten, none when it is 0).
pub fn size(bytes: u64) -> String {
    const K: u64 = 1000;
    if bytes < K {
        return if bytes == 1 { String::from("1 byte") } else { format!("{bytes} bytes") };
    }
    let units = [("KB", K), ("MB", K * K), ("GB", K * K * K), ("TB", K * K * K * K)];
    let mut pick = units[0];
    for u in units {
        if bytes >= u.1 {
            pick = u;
        }
    }
    let (name, div) = pick;
    // tenths, rounded half up
    let tenths = (bytes as u128 * 10 + div as u128 / 2) / div as u128;
    if name == "KB" || tenths >= 100 || tenths % 10 == 0 {
        let whole = (tenths + 5) / 10;
        format!("{whole} {name}")
    } else {
        format!("{}.{} {name}", tenths / 10, tenths % 10)
    }
}

/// `blocks` of `unit` bytes, as a size.
pub fn blocks(n: u64, unit: u64) -> String {
    size(n.saturating_mul(unit))
}

/// How long ago `then` was, at `now` (unix seconds): "today", "1 day", "12 days", "3 months", "2 years".
pub fn age(then: u64, now: u64) -> String {
    if then == 0 {
        return String::from("an unknown time");
    }
    let d = now.saturating_sub(then) / 86_400;
    match d {
        0 => String::from("today"),
        1 => String::from("1 day"),
        2..=60 => format!("{d} days"),
        61..=730 => format!("{} months", d / 30),
        _ => format!("{} years", d / 365),
    }
}

/// "today", "3 days ago", "2 years ago".
pub fn ago(then: u64, now: u64) -> String {
    let a = age(then, now);
    if a == "today" || then == 0 { a } else { format!("{a} ago") }
}

/// The label of a part of the volume.
pub fn part(c: Class) -> &'static str {
    match c {
        Class::Folder => "Folder",
        Class::Media => "Pictures, films and sound",
        Class::Documents => "Documents",
        Class::System => "System",
        Class::Other => "Other files",
        Class::Versions => "Kept versions",
        Class::Trash => "Trash",
        Class::Snapshot => "Snapshots",
        Class::Overhead => "The file system's own share",
        Class::Reserve => "Held back for safety",
        Class::Free => "Free",
        Class::Smaller => "Smaller items",
    }
}

/// "Smaller items (12)".
pub fn smaller(count: u64) -> String {
    format!("Smaller items ({count})")
}

/// "Everything else (40 items)".
pub fn rest(count: u64) -> String {
    if count == 1 { String::from("Everything else (1 item)") } else { format!("Everything else ({count} items)") }
}

/// The words when the platform could not read the volume's free space.
pub const FREE_NOT_READ: &str = "This computer's free space was not read.";

/// The note a job that is not a person's own action reads instead of an offer to remove kept versions (R141).
pub fn versions_not_offered(held: &str) -> String {
    format!("Kept versions hold {held}; a person can free them.")
}

/// The last name of a path.
pub fn name_of(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}
