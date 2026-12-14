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

/// Pixels per character when no text measure is given (the "by character count" rule of [`fit_parts`]).
pub const CHAR_PX: i32 = 6;

/// `s` with only `keep` of its characters, the cut in the MIDDLE: "holiday-2019.mp4" kept 9 -> "holid\u{2026}.mp4".
pub fn shorten_middle(s: &str, keep: usize) -> String {
    let n = s.chars().count();
    if keep >= n {
        return String::from(s);
    }
    let head = keep.div_ceil(2);
    let tail = keep / 2;
    let mut out: String = s.chars().take(head).collect();
    out.push('\u{2026}');
    out.extend(s.chars().skip(n - tail));
    out
}

/// Characters a row's first shortenable part (its NAME) keeps while the row's other words give way.
pub const NAME_FLOOR: usize = 10;

/// A row made of parts joined by `sep`, fitted into `max` pixels as `measure` measures text. A part marked
/// `fixed` (a size the person acts on) is NEVER shortened; the others are shortened in the MIDDLE, each only as far
/// as the row needs, in this order: the first one (the name) down to [`NAME_FLOOR`] characters, then the later ones
/// (why, whether it can be undone), then the name below its floor. The row's end and every size stay whole. A row
/// that cannot fit even with every shortenable part down to an ellipsis is returned at that length (sizes intact).
pub fn fit_parts(parts: &[(String, bool)], sep: &str, max: i32, measure: &mut dyn FnMut(&str) -> i32) -> String {
    let mut cur: alloc::vec::Vec<String> = parts.iter().map(|(t, _)| t.clone()).collect();
    if measure(&cur.join(sep)) <= max {
        return cur.join(sep);
    }
    let soft: alloc::vec::Vec<usize> = (0..parts.len()).filter(|&i| !parts[i].1).collect();
    let mut steps: alloc::vec::Vec<(usize, usize)> = alloc::vec::Vec::new(); // (part, the fewest characters it may keep)
    if let Some(&name) = soft.first() {
        steps.push((name, NAME_FLOOR));
    }
    for &i in soft.iter().skip(1) {
        steps.push((i, 0));
    }
    if let Some(&name) = soft.first() {
        steps.push((name, 0));
    }
    for (i, floor) in steps {
        let text = &parts[i].0;
        let now = cur[i].chars().count().min(text.chars().count());
        if now <= floor {
            continue;
        }
        // The most characters part i can keep, not below `floor`, with the row inside `max` (binary search).
        let (mut lo, mut hi) = (floor, now);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            cur[i] = shorten_middle(text, mid);
            if measure(&cur.join(sep)) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        cur[i] = shorten_middle(text, lo);
        if measure(&cur.join(sep)) <= max {
            break;
        }
    }
    cur.join(sep)
}

/// `s` cut at its END to `chars` characters with an ellipsis (a text file's own line, never a size).
pub fn shorten_end(s: &str, chars: usize) -> String {
    if s.chars().count() <= chars {
        return String::from(s);
    }
    let mut out: String = s.chars().take(chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// A share as a person reads it: "37%"; a share that rounds to nothing but is not nothing is "under 1%"; exactly
/// nothing is "0%" (AMBERTRUE SR1381: "0% of the disk" for a file that holds space was not true).
pub fn share(part: u64, of: u64) -> String {
    if part == 0 || of == 0 {
        return String::from("0%");
    }
    let p = (part as u128 * 100 + of as u128 / 2) / of as u128;
    if p == 0 { String::from("under 1%") } else { format!("{p}%") }
}
