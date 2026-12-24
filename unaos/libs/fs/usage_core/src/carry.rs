// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! COPIED AND CUT THINGS, CARRIED TO ANOTHER FOLDER (MATRIX-CARRY, LEDGER SR1918; Peter, R140: "should integrate with the file browser and be fully
//! interactive"). CHARTER: Matrix — shared-core. What a face is asked for ([`Give`]) and what it says of it ([`Carrying`]), the plan for names that are
//! taken ([`plan`]) and the one question about them ([`Asks`]), and the lines at the foot. The bytes are moved by the face
//! ([`crate::name::Hands::carry`]), over nothing, and by nobody waited for.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::mend::Part;
use crate::name::nth;
use crate::words;

/// What is written beside a thing that is still being copied begins with this; it has its own name once it is whole.
pub const HALF: &str = ".matrix-copy-";

/// One thing to go to `folder` and be called `name` there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Give {
    pub from: String,
    /// What it was when it was chosen ([`crate::Facts::id`]): another thing in its place is not carried.
    pub id: u64,
    pub folder: String,
    pub name: String,
    /// Moved, not copied.
    pub cut: bool,
}

/// One thing that is there, whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub from: String,
    pub to: String,
    pub id: u64,
    /// It is the thing itself, by a rename; else a copy, and the original is where it was.
    pub itself: bool,
    /// It was to be moved and is a copy, for it went to another disk: the original is still to be dealt with.
    pub leaves: bool,
    pub bytes: u64,
    /// Counted, where it is a copy: for the by-size view.
    pub part: Option<Part>,
}

/// How a lot ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ended {
    pub went: Vec<Went>,
    /// Those that did not, and why, in words.
    pub not: Vec<(String, String)>,
    /// So many were not begun, for a person stopped it.
    pub stopped: Option<usize>,
    /// Devices, pipes and sockets in what was copied, which are never copied.
    pub special: u64,
}

/// How far a lot is.
#[derive(Clone, Debug, PartialEq)]
pub enum Carrying {
    /// It is being counted.
    Counting { things: u64, bytes: u64 },
    Going { things: u64, of: u64, bytes: u64, of_bytes: u64 },
    Ended(Ended),
}

/// What a person cut or copied in this window, by path and number. A face that has a clipboard puts the paths there as text, and by that text
/// knows at Ctrl+V whether it is still what the person means ([`crate::window::Window::held_no_more`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub cut: bool,
    pub things: Vec<(String, u64)>,
}

/// A thing on its way, and what the plan has to know of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub from: String,
    pub id: u64,
    pub dir: bool,
    /// It is copied into the folder it is in: it has the next free number without a question.
    pub beside: bool,
}

/// THE ONE QUESTION for a lot: what of the things whose name is taken. Nothing has been done yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
    pub words: String,
    /// "Skip" is the one chosen, else "Keep both".
    pub skip: bool,
    /// Each with whether its name was taken; those have the next free one already.
    pub gives: Vec<(Give, bool)>,
}

impl Asks {
    /// The answer.
    pub fn answered(self) -> Vec<Give> {
        let skip = self.skip;
        self.gives.into_iter().filter(|g| !(skip && g.1)).map(|g| g.0).collect()
    }
}

/// Every thing's name in `folder`: its own, or where that is taken there or by another of the lot, the next free number.
pub fn plan(what: Vec<Plan>, folder: &str, cut: bool, taken: &mut dyn FnMut(&str) -> bool) -> Asks {
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut free = |name: &str| !used.contains(name) && !taken(name) && used.insert(name.into());
    let gives: Vec<(Give, bool)> = what
        .into_iter()
        .map(|p| {
            let own = words::name_of(&p.from);
            let n = (1..).find(|&n| free(&nth(own, p.dir, n))).unwrap_or(1);
            let g = Give { name: nth(own, p.dir, n), id: p.id, folder: folder.into(), cut, from: p.from };
            (g, n > 1 && !p.beside)
        })
        .collect();
    let (n, of) = (gives.iter().filter(|g| g.1).count(), gives.len());
    let words = match gives.iter().find(|g| g.1) {
        None => String::new(),
        Some((g, _)) if of == 1 => format!("Something else is called \u{201c}{}\u{201d} here.", words::name_of(&g.from)),
        Some(_) if n == 1 => format!("1 of these {of} things has a name that is taken here."),
        Some(_) => format!("{n} of these {of} things have a name that is taken here."),
    };
    Asks { words, skip: false, gives }
}

/// The question's two answers.
pub const KEEP: &str = "Keep both";
pub const SKIP: &str = "Skip";

/// The lines at the foot.
pub fn things(n: usize) -> String {
    if n == 1 { String::from("1 thing") } else { format!("{n} things") }
}
pub fn held(h: &Held) -> String {
    let what = match &h.things[..] {
        [(p, _)] => format!("\u{201c}{}\u{201d} is", words::name_of(p)),
        v => format!("{} are", things(v.len())),
    };
    if h.cut { format!("{what} to be moved. Ctrl+V in another folder moves.") } else { format!("{what} to be copied. Ctrl+V in any folder copies.") }
}
pub const HOLDS_NOTHING: &str = "Nothing was copied or cut in this window yet. Ctrl+C copies what is chosen, Ctrl+X cuts it.";
pub const OTHERS: &str = "The clipboard no longer holds these files.";
pub const STILL: &str = "Something is still being copied. Esc stops that.";
pub const STOPPING: &str = "Stopping. What is not whole is taken away again.";
pub const HERE_ALREADY: &str = "It is here already.";
pub const NOTHING_DONE: &str = "Nothing was copied or moved.";
pub fn into_itself(path: &str) -> String {
    format!("\u{201c}{}\u{201d} cannot go into itself.", words::name_of(path))
}
pub const INTO_TRASH: &str = "Nothing is copied into the Trash. Delete moves things there.";
pub fn no_room(needs: u64, free: u64) -> String {
    format!("it needs {}, and {} are free there", words::size(needs), words::size(free))
}

/// How far it is.
pub fn so_far(c: &Carrying) -> String {
    match c {
        Carrying::Counting { things: n, bytes } => format!("Counting what is to go: {} so far, {}. Esc stops it.", things(*n as usize), words::size(*bytes)),
        Carrying::Going { things, of, bytes, of_bytes } => format!("Copying: {things} of {of} things, {} of {}. Esc stops it.", words::size(*bytes), words::size(*of_bytes)),
        Carrying::Ended(_) => String::new(),
    }
}

/// How it ended: what went, what did not and why, what was left out. `trash`: so many originals on another disk went to its Trash, and what that holds.
pub fn ended(e: &Ended, folder: &str, back: bool, trash: Option<(usize, u64)>) -> String {
    let moved = e.went.iter().filter(|w| w.itself || w.leaves).count();
    let copied = e.went.len() - moved;
    let to = if folder.is_empty() { String::from("this folder") } else { format!("\u{201c}{}\u{201d}", words::name_of(folder)) };
    let mut s = Vec::new();
    let one = |did: &str| match &e.went[..] {
        [w] => Some(format!("\u{201c}{}\u{201d} is {did}", words::name_of(&w.to))),
        _ => None,
    };
    let say = |n: usize, did: &str| one(did).unwrap_or_else(|| format!("{} {} {did}", things(n), if n == 1 { "is" } else { "are" }));
    if back && moved > 0 {
        s.push(say(moved, "back where it was").replace("things are back where it was", "things are back where they were") + ".");
    } else {
        if moved > 0 {
            s.push(say(moved, "moved") + &format!(" to {to}."));
        }
        if copied > 0 {
            s.push(say(copied, "copied") + &format!(" to {to}."));
        }
    }
    if let Some((n, bytes)) = trash {
        let what = if n == 1 { "The original is" } else { "The originals are" };
        s.push(format!("{what} in the Trash of the other disk: {} are free there once that is emptied.", words::size(bytes)));
    }
    if let Some((name, why)) = e.not.first() {
        s.push(format!("\u{201c}{}\u{201d} did not go: {why}.", words::name_of(name)));
        match e.not.len() - 1 {
            0 => {}
            1 => s.push("1 more did not either.".into()),
            n => s.push(format!("{n} more did not either.")),
        }
    }
    if e.special > 0 {
        s.push(format!("{} that are devices, pipes or sockets were left out.", things(e.special as usize)));
    }
    if let Some(n) = e.stopped {
        s.push(if n == 0 { "Stopped.".into() } else { format!("Stopped: {} not begun or not whole, and nothing of {} left behind.", things(n), if n == 1 { "it" } else { "them" }) });
    }
    if s.is_empty() {
        s.push(NOTHING_DONE.into());
    } else if !e.went.is_empty() && !back && e.not.is_empty() && e.stopped.is_none() && trash.is_none() {
        s.push("Ctrl+Z takes that back.".into());
    }
    s.join(" ")
}
pub const FROM_TRASH: &str = "What is in the Trash is put back from there: t shows it, Enter puts it back.";
pub const ALL_GONE: &str = "What was chosen is no longer there.";
/// A copy is on the other disk, and the original could not go to its own disk's Trash.
pub fn stays_too(path: &str, why: &str) -> String {
    format!("\u{201c}{}\u{201d} is still where it was as well: {why}.", words::name_of(path))
}
/// So many copies went to the Trash; so many were something else by then.
pub fn copies_back(n: usize, others: usize) -> String {
    let went = match n {
        0 => String::new(),
        1 => String::from("The copy is in the Trash."),
        n => format!("The {n} copies are in the Trash."),
    };
    match others {
        0 => went,
        k => format!("{went}{}{} left alone: something else has {} place now, or nothing.", if went.is_empty() { "" } else { " " }, if k == 1 { "1 copy is".into() } else { format!("{k} copies are") }, if k == 1 { "its" } else { "their" }),
    }
}
