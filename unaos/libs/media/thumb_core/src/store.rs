// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! WHERE MADE THUMBNAILS ARE KEPT (THUMB-STORE-TRAIT, LEDGER SR1787; Peter: "creating and keeping thumbnails up to date
//! is something all OSes struggle with"). CHARTER: Matrix — shared-core. [`Store`] is what a face's service keeps its
//! pictures in: [`crate::Cache`] (memory only) today, UnaFS's own once it has the verbs.
//!
//! **Fresh is one lookup.** A picture is kept for WHAT was in the file ([`Identity`]) and HOW it was made ([`Class`]),
//! never for a path: a changed file has another identity, so its old picture cannot be answered, and nothing is ever
//! scanned to find the stale ones. A renamed file has the same identity and keeps its picture.
//!
//! What fills an identity: a volume that numbers its contents (UnaFS: the inode, and a number stamped whenever the
//! contents change) says exactly this. A host's best is its inode and ctime; that moves on a rename too, so a file renamed on
//! a host is made again.

use crate::{Caps, Thumb};

/// The version of the rule that makes the pictures: raised when the same file and box would show another picture, so
/// every older one is a miss. 2: a PQ or HLG photo is brought into the screen's range (HEIF-HDR-TONE, LEDGER SR1830). 3: so is
/// one whose coded picture alone says it, or wide colours (HEIF-STREAM-COLOUR, SR1834).
pub const RULE: u32 = 3;
/// A film's own, for it is made by a rule of its own ([`crate::poster`]): a change of that costs no photo its picture. 4: one that
/// begins dark shows a later picture (FILMS, LEDGER SR1860).
pub const FILM_RULE: u32 = 4;

/// A file's contents, as its volume names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Identity {
    /// The volume, and the file on it whatever it is called (its inode).
    pub volume: u64,
    pub object: u64,
    pub len: u64,
    pub mtime_ns: i128,
    /// THUMB-CACHE (LEDGER SR1611): a number the volume moves on every write and a program cannot set back (a host's
    /// ctime; UnaFS's own once its version API stands). Length and modification time alone called a file rewritten to
    /// the same length with its old date restored the same picture.
    pub change: i128,
}

/// The size class of a picture: the box it was made for, by which version of the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Class {
    pub box_w: u32,
    pub box_h: u32,
    pub rule: u32,
}

impl Caps {
    /// The class of what is made within these caps, of anything but a film.
    pub fn class(&self) -> Class {
        Class { box_w: self.box_w, box_h: self.box_h, rule: RULE }
    }
    /// The class of what is made of a `kind` within them.
    pub fn class_of(&self, kind: crate::Kind) -> Class {
        Class { rule: if kind == crate::Kind::Film { FILM_RULE } else { RULE }, ..self.class() }
    }
}

/// Where made thumbnails are kept. It may lose any of them at any time; it may never answer one for another identity
/// or class than it was put for.
pub trait Store {
    fn get(&mut self, id: &Identity, class: Class) -> Option<Thumb>;
    /// Keep `t`, in place of whatever is kept in this class for the same file with other contents.
    fn put(&mut self, id: &Identity, class: Class, t: Thumb);
    /// Something is kept for `id`.
    fn holds(&self, id: &Identity) -> bool;
    /// Let go of all that is kept for `id` (the file is gone).
    fn forget(&mut self, id: &Identity);
    /// The bytes of pictures it may hold in memory from now on.
    fn set_cap(&mut self, cap: usize);
    /// The bytes it holds in memory, and its cap.
    fn used(&self) -> (usize, usize);
}
