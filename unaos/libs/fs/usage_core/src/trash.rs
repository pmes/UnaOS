// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! INTO THE TRASH, BACK, AND EMPTY (MATRIX-VIEW-TRASH, LEDGER SR1855; MATRIX-TRASH-EMPTY, SR1858). CHARTER: Matrix — shared-core. What the file
//! window may do to a person's files: move one to the Trash, put it back, and empty the Trash. **Only the last removes anything, and
//! only a person can say so:** [`Bin::empty`] takes an [`Agreed`], which nothing but the window's own question ([`Question`]), answered
//! "Remove them", can make; it names each thing the question counted, and what is not on it is never removed.
//!
//! The Trash itself is `trash_core`'s, the ONE Trash both rings share (BP-storage-14): where a thing goes, under what name, what is
//! written down about it, what is refused, how it is emptied. [`take`] and [`put_back`] are two of its verbs over any [`TrashFs`]; a face
//! brings the volume and says which folder's Trash ([`Ctx::home`]): on UnaOS the person's home, on a host that or the root of the
//! file's volume.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use trash_core::{Ctx, TrashFs};

use crate::card::{Content, folder_of, kind_of};
use crate::held::Facts;
use crate::model::{NodeKind, Usage};
use crate::words;

/// How many steps can be taken back.
pub const UNDO: usize = 64;

/// A thing in the Trash that this window put there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// Where it was, as the window names it.
    pub path: String,
    /// The folder whose Trash it is in, and its name there.
    pub home: String,
    pub name: String,
    /// Where it is now, as the window names it, if what the window shows holds that Trash.
    pub now: Option<String>,
    /// When it went (unix seconds), and whether the Trash was made for it.
    pub when: u64,
    pub made: bool,
}

/// One thing in the Trash, whoever put it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// Where it was and where it is. `path` is empty where nobody wrote down where it was: it cannot be put back.
    pub taken: Taken,
    /// Where it is, as the face's [`crate::card::Previews`] are asked for it.
    pub at: String,
    /// One look at it.
    pub facts: Facts,
    /// Which of the bin's things it is, however a view sorts them.
    pub order: usize,
}

/// How far a thing in the Trash is counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weight {
    pub blocks: u64,
    /// Entries, itself included.
    pub items: u64,
    pub done: bool,
}

/// What emptying frees, and how sure that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frees {
    Exactly(u64),
    /// Something in it has another name outside, or a snapshot may keep some.
    AtMost(u64),
    /// There was too much to count all of it.
    AtLeast(u64),
}

/// How far the Trash is counted.
#[derive(Clone, Debug, Default)]
pub struct Weights<'a> {
    /// Bytes of a block, and the time now (unix seconds).
    pub unit: u64,
    pub now: u64,
    /// For each of [`Bin::things`], in its order.
    pub each: Vec<Option<Weight>>,
    /// Once all of it is counted.
    pub all: Option<Frees>,
    /// The counted Trashes themselves: what a folder that is put back holds.
    pub trees: Vec<&'a Usage>,
}

/// How an emptying ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Emptied {
    /// So many things are removed.
    Done(usize),
    /// Something else was in it than what was counted: nothing is removed.
    Changed,
    /// It stopped.
    Stopped { removed: usize, left: usize, why: String },
}

/// A thing as the question counted it: the folder whose Trash it is in, its name there, and what it is ([`Facts::id`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Counted {
    pub home: String,
    pub name: String,
    pub id: u64,
}

/// A PERSON SAID "REMOVE THEM" to the question that named these. Nothing else can make one, so nothing else can empty a Trash:
///
/// ```compile_fail
/// let yes = usage_core::trash::Agreed { things: Vec::new() }; // its field is private
/// ```
/// ```compile_fail
/// let yes = usage_core::trash::Agreed::default(); // it has no other way in
/// ```
/// ```compile_fail
/// let q: usage_core::trash::Question = todo!();
/// let yes = q.yes(); // only the window asks, and only the window hears the answer
/// ```
#[derive(Debug)]
pub struct Agreed {
    things: Vec<Counted>,
}

impl Agreed {
    pub fn things(&self) -> &[Counted] {
        &self.things
    }
}

/// THE QUESTION before anything is removed. "Keep them" is chosen until a person chooses otherwise.
#[derive(Debug)]
pub struct Question {
    pub words: String,
    /// "Remove them" is the one chosen.
    pub remove: bool,
    things: Vec<Counted>,
}

impl Question {
    pub(crate) fn of(things: &[Thing], frees: Frees, unit: u64) -> Question {
        let n = things.len();
        let x = |b| words::blocks(b, unit);
        let frees = match frees {
            Frees::Exactly(b) => format!("frees {}", x(b)),
            Frees::AtMost(b) => format!("frees at most {}", x(b)),
            Frees::AtLeast(b) => format!("frees at least {}", x(b)),
        };
        Question {
            words: format!("Remove the {n} thing{} in the Trash for good? This {frees} and cannot be undone.", if n == 1 { "" } else { "s" }),
            remove: false,
            things: things.iter().map(|t| Counted { home: t.taken.home.clone(), name: t.taken.name.clone(), id: t.facts.id }).collect(),
        }
    }
    pub(crate) fn yes(self) -> Agreed {
        Agreed { things: self.things }
    }
}

const NOT_HERE: &str = "this face cannot show its Trash yet";

/// The Trash, as the window asks for it. Refusals are words for a person, and then nothing has changed.
pub trait Bin {
    /// Move `path` (never what a link points to) to the Trash.
    fn take(&mut self, path: &str) -> Result<Taken, String>;
    /// Move them there in this order, up to the first that cannot go: those that went, and why that one did not. A face whose Trash has
    /// notes to read for each does it for all of them at once.
    fn take_all(&mut self, paths: &[String]) -> (Vec<Taken>, Option<String>) {
        let mut v = Vec::new();
        for p in paths {
            match self.take(p) {
                Ok(t) => v.push(t),
                Err(why) => return (v, Some(why)),
            }
        }
        (v, None)
    }
    /// Move it back to where it was, over nothing that is there now.
    fn put_back(&mut self, t: &Taken) -> Result<(), String>;
    /// Move them back in this order, each where it can: for each, why it could not. As [`Bin::take_all`], one look at the notes for all.
    fn put_all(&mut self, things: &[Taken]) -> Vec<Option<String>> {
        things.iter().map(|t| self.put_back(t).err()).collect()
    }
    /// What is in it. It is counted from now on ([`Bin::sizes`]).
    fn things(&mut self) -> Result<Vec<Thing>, String> {
        Err(NOT_HERE.into())
    }
    /// How far what [`Bin::things`] answered last is counted; asked once a frame, never waited for.
    fn sizes(&mut self) -> Weights<'_> {
        Weights::default()
    }
    /// Remove for good what was agreed to, and nothing else: begun here, its end is [`Bin::emptied`]. If the Trash does not hold just
    /// that any more, nothing is removed ([`Emptied::Changed`]).
    fn empty(&mut self, _yes: Agreed) -> Result<(), String> {
        Err(NOT_HERE.into())
    }
    /// How many lines of its notes nobody can read. Emptying keeps them.
    fn unread(&mut self) -> usize {
        0
    }
    /// How it ended, once; asked once a frame.
    fn emptied(&mut self) -> Option<Emptied> {
        None
    }
}

/// `trash_core`'s Trash of `cx.home` takes the thing at `at`, which the window calls `path`.
pub fn take(fs: &mut impl TrashFs, cx: &Ctx, at: &str, path: &str) -> Result<Taken, String> {
    // A new Trash has no record yet, and a file of that very name would be taken for it.
    if trash_core::leaf(at).eq_ignore_ascii_case(trash_core::INDEX) {
        return Err(String::from("the Trash keeps its own notes under this name"));
    }
    let dir = trash_core::trash_dir(cx.home);
    let made = fs.stat(&dir).is_none();
    let name = trash_core::trash(fs, cx, at).map_err(|why| said(&why))?;
    // A window that names things by their absolute paths names the Trash so too.
    let now = (at == path).then(|| trash_core::join(&dir, &name));
    Ok(Taken { path: path.into(), home: cx.home.into(), name, now, when: cx.now, made })
}

/// `trash_core` puts it back.
pub fn put_back(fs: &mut impl TrashFs, t: &Taken) -> Result<(), String> {
    trash_core::restore(fs, &t.home, &t.name).map(|_| ()).map_err(|why| said(&why))
}

/// trash_core's refusal, for a person.
fn said(why: &str) -> String {
    let is = |s: &str| why == s;
    String::from(if why.ends_with(" already exists") {
        "something else has its name there now"
    } else if why.starts_with("the original folder ") {
        "the folder it was in is gone"
    } else if is("not-in-trash") || is("trashed object moved") {
        "it is no longer in the Trash"
    } else if is("already in the trash") {
        "it is in the Trash already"
    } else if is("bad-name") {
        "its name has a tab or a line break in it, which the Trash cannot write down"
    } else if is("too-many-collisions") {
        "the Trash has too many things of this name"
    } else if why.starts_with("no such path") {
        "it is no longer there"
    } else {
        return why.into();
    })
}

/// The lines at the foot of the window.
pub fn taken(t: &[Taken]) -> String {
    match t {
        [one] => format!("\u{201c}{}\u{201d} is in the Trash. Ctrl+Z puts it back.", words::name_of(&one.path)),
        t => format!("{} things are in the Trash. Ctrl+Z puts them back.", t.len()),
    }
}
pub fn not_taken(path: &str, why: &str) -> String {
    format!("\u{201c}{}\u{201d} stays where it is: {why}.", words::name_of(path))
}
pub fn back(t: &[Taken]) -> String {
    match t {
        [one] => format!("\u{201c}{}\u{201d} is back.", words::name_of(&one.path)),
        t => format!("{} things are back.", t.len()),
    }
}
pub fn not_back(t: &Taken, why: &str) -> String {
    format!("\u{201c}{}\u{201d} is not put back: {why}. Its Trash is {}.", words::name_of(&t.path), trash_core::trash_dir(&t.home))
}
/// Some went (or came back), some did not: what is known of the first that did not, and how many more there are.
pub fn partly(done: &str, not: &str, more: usize) -> String {
    let more = match more {
        0 => String::new(),
        1 => String::from(" 1 more thing stays as well."),
        n => format!(" {n} more things stay as well."),
    };
    if done.is_empty() { format!("{not}{more}") } else { format!("{done} {not}{more}") }
}
pub const NOTHING: &str = "There is nothing to put back.";
pub const BUSY: &str = "the Trash is being emptied";

/// MATRIX-TRASH-EMPTY (LEDGER SR1858): the Trash as a place in the window.
pub const EMPTY: &str = "The Trash is empty.";
pub const COUNTING: &str = "Counting what is in the Trash. Then it asks.";
pub const ALREADY: &str = "It is in the Trash already. Enter puts it back; e empties the Trash.";
pub const NOWHERE: &str = "Nobody wrote down where this was, so it cannot be put back from here.";
/// The same of `n` of those that were to go back.
pub fn nowhere(n: usize) -> String {
    if n == 1 { String::from(NOWHERE) } else { format!("Nobody wrote down where {n} of them were, so those cannot be put back from here.") }
}
pub const EMPTYING: &str = "The Trash is being emptied.";
pub const KEEP: &str = "Keep them";
pub const REMOVE: &str = "Remove them";
pub fn emptied(e: &Emptied) -> String {
    match e {
        Emptied::Done(1) => String::from("1 thing is removed for good."),
        Emptied::Done(n) => format!("{n} things are removed for good."),
        Emptied::Changed => String::from("Something else is in the Trash now. Nothing was removed."),
        Emptied::Stopped { removed, left, why } => {
            let s = |n: usize| if n == 1 { "1 thing".into() } else { format!("{n} things") };
            format!("Not all of it could be removed: {why}. {} removed, {} still in the Trash.", s(*removed), s(*left))
        }
    }
}
/// After it was emptied: what of its notes is still there. Nothing for none.
pub fn kept(unread: usize) -> String {
    match unread {
        0 => String::new(),
        1 => String::from(" 1 line of its notes could not be read and is kept."),
        n => format!(" {n} lines of its notes could not be read and are kept."),
    }
}
/// Back from the Trash's own place, where the person stays: it says where it is.
pub fn back_in(t: &Taken) -> String {
    let folder = folder_of(&t.path);
    let to = if folder.is_empty() { String::from("this folder") } else { format!("\u{201c}{folder}\u{201d}") };
    format!("\u{201c}{}\u{201d} is back in {to}.", words::name_of(&t.path))
}

impl Thing {
    /// Its name as it was, else as it is in the Trash.
    pub fn name(&self) -> &str {
        words::name_of(if self.taken.path.is_empty() { &self.taken.name } else { &self.taken.path })
    }
    /// The folder it was in.
    pub fn from(&self) -> String {
        match folder_of(&self.taken.path) {
            _ if self.taken.path.is_empty() => String::from("not written down"),
            "" => String::from("this folder"),
            f => f.into(),
        }
    }
    /// When it went.
    pub fn when(&self, now: u64) -> String {
        if self.taken.when == 0 { String::new() } else { words::ago(self.taken.when, now) }
    }
    /// How big it is, as far as it is counted.
    pub fn size(&self, w: Option<Weight>, unit: u64) -> String {
        match w {
            Some(w) if w.done => words::blocks(w.blocks, unit),
            Some(w) => format!("{} so far", words::blocks(w.blocks, unit)),
            None => String::from("\u{2026}"),
        }
    }
    /// The card of a thing that has just gone.
    pub(crate) fn unknown(at: &str) -> Content {
        Content { title: words::name_of(at).into(), facts: Vec::new(), kind: None, path: None }
    }
    /// What its card says ([`crate::card`]).
    pub fn content(&self, w: Option<Weight>, unit: u64, now: u64) -> Content {
        let kind = match self.facts.kind {
            matrix_core::Kind::Dir => NodeKind::Dir,
            matrix_core::Kind::File => NodeKind::File,
            matrix_core::Kind::Symlink => NodeKind::Link,
            matrix_core::Kind::Other => NodeKind::Other,
        };
        let name = self.name();
        let known = !self.taken.path.is_empty();
        let mut facts = alloc::vec![words::kind_line(name, kind), if known { format!("Was in {}", self.from()) } else { String::from("Nobody wrote down where it was.") }];
        let holds = w.filter(|_| kind == NodeKind::Dir).map(|w| format!(" \u{b7} {}", words::items(w.items.saturating_sub(1), !w.done)));
        facts.push(self.size(w, unit) + &holds.unwrap_or_default());
        if self.facts.mtime > 0 && kind != NodeKind::Dir {
            facts.push(format!("Changed {}", words::ago(self.facts.mtime, now)));
        }
        if self.taken.when > 0 {
            facts.push(format!("Moved to the Trash {}", self.when(now)));
        }
        facts.push(String::from(if known { "Enter puts it back." } else { "It cannot be put back from here." }));
        let preview = if kind == NodeKind::File { kind_of(name) } else { None };
        Content { title: name.into(), facts, kind: preview, path: preview.map(|_| self.at.clone()) }
    }
}
