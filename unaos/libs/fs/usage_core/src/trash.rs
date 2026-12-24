// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! INTO THE TRASH AND BACK (MATRIX-VIEW-TRASH, LEDGER SR1855). CHARTER: Matrix — shared-core. What the file window may do to a
//! person's files: move one to the Trash, and put it back. **There is nothing here that removes a file**: no way to empty the
//! Trash and none to unlink, so no key of the window can destroy anything, whoever fills [`Bin`].
//!
//! The Trash itself is `trash_core`'s, the ONE Trash both rings share (BP-storage-14): where a thing goes, under what name, what is
//! written down about it, what is refused. [`take`] and [`put_back`] are its two verbs over any [`TrashFs`]; a face brings the
//! volume and says which folder's Trash ([`Ctx::home`]): on UnaOS the person's home, on a host that or the root of the file's volume.

use alloc::format;
use alloc::string::String;

use trash_core::{Ctx, TrashFs};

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

/// The Trash, as the window asks for it. Refusals are words for a person, and then nothing has changed.
pub trait Bin {
    /// Move `path` (never what a link points to) to the Trash.
    fn take(&mut self, path: &str) -> Result<Taken, String>;
    /// Move it back to where it was, over nothing that is there now.
    fn put_back(&mut self, t: &Taken) -> Result<(), String>;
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
pub const NOTHING: &str = "There is nothing to put back.";
