// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERUSAGE (LEDGER SR1357) — where a volume's space went, and what freeing it would return.
//!
//! CHARTER: Amber Bytes — shared-core (R139: "it should help user free up space by graphically showing disk usage
//! and make the visual easy to remove outdated stuff"); the by-size view is a mode of Matrix's Finder (R140: "it
//! should integrate with the file browser and be fully interactive"); a big job checks before it starts and only a
//! person removes a kept version (R141).
//!
//! `no_std` + `alloc`, no `unsafe`. What is here:
//!
//! * [`held`] — THE WALK SEAM: [`Held`] extends matrix_core's one [`matrix_core::Volume`] with what a usage view
//!   needs (blocks actually held, kept versions, the volume's totals, what the file system charges per file).
//!   [`MemHeld`] is the fixture implementation. The UnaFS adapter is [`unafs_walk`] (feature `unafs`).
//! * [`model`] — THE USAGE MODEL: every block attributed once; the parts (files, kept versions, the Trash,
//!   snapshots, the file system's own share, the space held back for safety, free) sum to the volume.
//! * [`class`] — the colour class (by kind, from type_core) and the age band of an item.
//! * [`treemap`] — the squarified treemap geometry, exact integer tiling, hit-testing.
//! * [`candidates`] — outdated first: what could go, why, exactly how much it returns, whether it can be undone,
//!   and the removal PLAN (nothing is removed here).
//! * [`fullsave`] — R138's answer for a person's own save on a full volume.
//! * [`fit`] — R141's check before a big job: fits, or short by how much, and the options a person has.
//! * [`words`] — every sentence a person reads, in plain words and sizes.
//! * [`card`] — the hover card (AMBERHOVER): context for whatever the pointer rests on, and the preview hook.
//! * [`face`] — the interactive view: a state machine driven by input events, painted into RGBA.
//! * [`window`] — the file window: the browser and the by-size view in one, the way between them, its keys and pixels.
//! * [`grid`] — a folder as a grid of pictures (BROWSER-GRID): what a cell shows, its painter, the step to it and back.
//! * [`choose`] — what is chosen and where the keys are, one rule for every view; [`keys`] — the window's one key table and its sheet.
//! * [`name`] — a name written where its thing is, and the names refused; [`carry`] — copying and moving; [`undo`] — the window's steps back.
//! * [`fresh`] — keeping a folder on the screen true while its files change (BROWSER-FRESH).
//! * [`browse`] — the file browser's rule (FINDERTHUMBS): pictures and glyphs in its rows, its asks, its card.
//!
//! Nothing in this crate removes, writes or moves anything by itself: the answers are data a face shows and a person acts on; what the
//! window asks of the Trash is behind [`trash::Bin`], and of a thing's name a new folder, and copying and moving behind [`name::Hands`].

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod about; // MATRIX-CARD-MEDIA (SR1922): what a film's and a sound's card says beside the length
pub mod browse; // FINDERTHUMBS (SR1498): the browser's rule: what a row shows, where, what it asks and when
pub mod candidates;
pub mod card;
pub mod cells; // AMBERTHUMBS (SR1484): which cells show a picture, where, and asking for them
pub mod carry; // MATRIX-CARRY (SR1918): what was copied or cut, the plan for names that are taken, and what is said of it
pub mod choose; // KEY-TOGGLE (SR1916): what is chosen, apart from where the keys are; one rule for every view
pub mod class;
pub mod face;
pub mod fit;
pub mod fresh; // BROWSER-FRESH (SR1832): what changed since, asked of the volume, and what a view does with it
pub mod fullsave;
pub mod grid; // BROWSER-GRID (SR1831): the browser's rows as a grid of pictures, and the way between it and the list
pub mod held;
pub mod keys; // KEY-TOGGLE (SR1916): the one table of the window's keys, and the sheet drawn from it
pub mod mend; // MATRIX-TRASH-BYSIZE (SR1857): the counted tree kept true after a thing went to the Trash or came back
pub mod model;
pub mod name; // MATRIX-RENAME (SR1917): a name written in its place, and which names are refused
pub mod place; // MATRIX-TRASH-EMPTY (SR1858): the Trash as a place in the window, and the question before it is emptied
pub mod trash;
pub mod treemap;
pub mod undo; // MATRIX-RENAME (SR1917): the window's one journal of steps back
#[cfg(feature = "unafs")]
pub mod unafs_walk;
pub mod window; // BROWSER-CARD-WINDOW (SR1829): one window over the browser's list and the by-size view
pub mod words;

pub use candidates::{Candidate, CandidateKind, Plan, Returns, Undo, candidates, freed, offered, plan};
pub use about::About;
pub use card::{Ask, Preview, PreviewKind, Previews, Still};
pub use class::{Age, Class};
pub use face::{Card, Effect, Face, Input, Key, Mode, Mods, Panel, Text};
pub use fit::{FitAnswer, FitOption, Job, Need, Verdict, fit};
pub use fullsave::{SaveAnswer, full_save};
pub use held::{Blocks, Costs, Facts, Held, MemHeld, SnapReach, Totals, Version};
pub use model::{Budget, Config, Node, NodeKind, Parts, Refusal, TrashDir, Usage, Who, build};
pub use treemap::{Cell, Rect, Show, squarify};
