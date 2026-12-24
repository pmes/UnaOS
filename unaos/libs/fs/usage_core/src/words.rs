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

/// A byte count as a person reads it, and `blocks` of a unit as a size: the fit check's leaf owns them, so the export's
/// check and this view read one vocabulary (STRIAEXPORT-FIT SR1459).
pub use fit_core::{blocks, size};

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

/// USAGE-HOVER (LEDGER SR1594; R144): what kind of thing an entry is, as the card's first line says it. What a name is
/// comes from type_core's ONE table and nothing else: the noun is the MIME's own class, the format the name's own
/// extension. A name the table does not hold says so in plain words; nothing is guessed.
pub fn kind_line(name: &str, kind: crate::model::NodeKind) -> String {
    use crate::model::NodeKind;
    match kind {
        NodeKind::Dir => return String::from("Folder"),
        NodeKind::Link => return String::from("Link"),
        NodeKind::Other => return String::from("Special file"),
        NodeKind::Rest { .. } => return String::from("Several items"),
        NodeKind::File => {}
    }
    let ext = type_core::ext_of(name).map(|e| e.to_uppercase());
    match (type_core::by_extension(name), ext) {
        (Some(mime), Some(e)) => {
            let noun = match mime.split('/').next() {
                Some("image") => "Picture",
                Some("video") => "Film",
                Some("audio") => "Sound",
                Some("text") => "Text",
                _ => "File",
            };
            format!("{noun} ({e})")
        }
        (_, Some(e)) => format!("A kind of file UnaOS does not know ({e})"),
        _ => String::from("A file whose name does not say its kind"),
    }
}

/// CARD-SIZE (LEDGER SR1785): a picture's or a film's kind line with its size in pixels, as it is shown.
pub fn sized(kind_line: &str, (w, h): (u32, u32)) -> String {
    format!("{kind_line}, {w} \u{d7} {h}")
}

/// THUMB-HEIC (LEDGER SR1680): a photo's kind line when its picture is the small one its camera stored in it, which an
/// edit may have left behind.
pub fn own_small(kind_line: &str) -> String {
    format!("{kind_line}, from the photo\u{2019}s own small picture")
}

/// BROWSER-CARD-BIG (LEDGER SR1828): a folder's count; `so_far`: it is still being counted.
pub fn items(n: u64, so_far: bool) -> String {
    let s = if n == 1 { "" } else { "s" };
    if so_far { format!("{n} item{s} so far") } else { format!("{n} item{s}") }
}

/// The last line of a card opened before its folder's sizes were in: what is still being counted, or that it was given up.
pub const COUNTING: &str = "Still counting what is in it.";
pub const COUNTING_AROUND: &str = "Still counting the folder it is in.";
pub const STOPPED: &str = "There is too much here to count all of it.";

/// BROWSER-CARD-WINDOW (LEDGER SR1829): the file window's own words.
pub const LIST_KEYS: &str = "g: as pictures \u{b7} u: by size";
pub const GRID_KEYS: &str = "g: as a list \u{b7} u: by size";
pub const TRASH_KEY: &str = " \u{b7} t: Trash";
pub const HELP_KEY: &str = " \u{b7} ?: keys";
pub const NOTHING_CHOSEN: &str = "Nothing is chosen. Space chooses what the keys are on.";
/// How much is chosen, in the bar, where it is more than one thing.
pub fn chosen(n: usize) -> String {
    format!("{n} chosen")
}
pub const FAR_KEYS: &str = " \u{b7} Page Up, Page Down, Home, End";
pub const BY_SIZE_SOON: &str = "Counting this folder. It is shown by size as soon as that is done.";
/// MATRIX-TRASH-BYSIZE (LEDGER SR1857): after a line about the Trash, when the sizes shown cannot follow by themselves.
pub const COUNTING_AGAIN: &str = "The sizes are being counted again.";

/// MATRIX-VIEW-OPEN (LEDGER SR1833): the line at the foot when a file is opened: who was asked, that nobody answered, what it
/// said against it; and why nobody was asked.
pub fn asked(o: crate::card::Opener, name: &str) -> String {
    format!("Asked {} to open \u{201c}{name}\u{201d}.", o.words().0)
}
pub fn not_running(o: crate::card::Opener) -> String {
    let (who, what) = o.words();
    format!("{who} opens {what}, but it is not running here.")
}
pub fn would_not(o: crate::card::Opener, why: &str) -> String {
    format!("{} could not open it: {why}", o.words().0)
}
pub const NO_OPENER: &str = "Nothing in UnaOS opens this kind of file from here yet.";
pub const NEVER_OPENED: &str = "A device, a pipe or a socket is never opened.";
pub const LINK_NOWHERE: &str = "This link points to something that is not there.";
pub const LINK_OUTSIDE: &str = "This link points to something outside the folder this window was opened on.";

/// USAGE-HOVER (SR1594): the words when an item the view shows is no longer where the view saw it.
pub fn gone(name: &str) -> String {
    format!("\u{201c}{name}\u{201d} is no longer there: it was moved or removed after this view was made.")
}

/// USAGE-HOVER (SR1594): what a view that has been overtaken says of itself, after its place in the top bar.
pub const OUT_OF_DATE: &str = "out of date; open it again";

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
pub use fit_core::FREE_NOT_READ; // STRIAEXPORT-FIT (SR1459): the leaf's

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
