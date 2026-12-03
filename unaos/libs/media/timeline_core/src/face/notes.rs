// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The message row's text and its storage (FACECORE 4c-iv .. 4c-vi, STRIAFACENOTES, LEDGER SR1319 .. SR1322).
//!
//! CHARTER: Stria — shared-core. A note is what the editor SAYS about what just happened; both Stria faces say it through
//! this module (the host face `stria::nle_face`, the kernel Player's EDL band). THE ONE SHAPE: a fn takes the outcome or
//! the word, the states it reads and the face's facts ([`NoteFacts`]), and answers the text; the outcomes themselves
//! carry no text. A word road's text is a [`Said`]; which stored line the face writes it to is the face's road.

use alloc::string::String;

use crate::editor::EditorState;
use crate::view::TcUnit;
use crate::{Clip, Timeline};

/// What a word road says: a success line (the face's note) or a refusal (the face's error line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Note(String),
    Error(String),
}

/// The platform facts a note may name, asked of the face that paints it. Every method has a default: a face that knows
/// nothing of the platform (the kernel Player's band today) implements none of them ([`NoFacts`]).
///
/// THE OMISSION RULE (the one rule every note fn follows when a fact is absent): a clause that names a fact the face
/// lacks is DROPPED from the sentence and the rest is said as it would be; where the whole answer IS the fact, the face's
/// absent-fact wording answers (`info: <reel>: no media summary`, `doc-info: untitled, no path`, `untitled` /
/// `never saved` for a document with no path). A note fn never answers an empty string where the host says something,
/// and never panics for a missing fact.
pub trait NoteFacts {
    /// Clip `c`'s media summary as the reel line words it after `<reel>: ` (the host: `nle::Sources::summary`, a sequence
    /// reel's `summary_in`, then its hole counts); `None`: nothing to say about the media.
    fn reel_summary(&self, _ed: &EditorState, _c: &Clip) -> Option<String> {
        None
    }
    /// The document's path, as the face writes it; `None`: never saved.
    fn doc_path(&self) -> Option<String> {
        None
    }
    /// The document's name (the path's last component); `None`: no path.
    fn doc_name(&self) -> Option<String> {
        None
    }
    /// The timeline as last saved (the face's clean state); `None`: the face keeps no saved state.
    fn saved(&self) -> Option<&Timeline> {
        None
    }
    /// The face's timecode unit for note ticks (`view::tc_readout`); `None`: the plain tick rule.
    fn tc(&self) -> Option<TcUnit> {
        None
    }
}

/// The face with no platform facts (the kernel Player's band today): every [`NoteFacts`] default.
pub struct NoFacts;

impl NoteFacts for NoFacts {}
