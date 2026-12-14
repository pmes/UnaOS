// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's EDIT words whose refusals are composed text (STRIAHOSTROADS E, LEDGER SR1354): `in` / `out` and the
//! title fields' entry-line words, for both Stria faces.
//!
//! CHARTER: Stria — shared-core. The face words that edit or open the entry line on the editor's state and say their own
//! refusal: `in` / `out [<timecode|frames>]` (the in / out marks, one commit through `EditorState::set_marks`) and
//! `title-ink-edit` / `title-size-edit` / `retitle-edit` (the entry line seeded with the selected title's field). A child of
//! [`super`] (the face core both Stria faces run: the host `stria::nle_face` and the UnaOS face, STRIA.ELF; the kernel
//! Player until STRIAHOME lands). Each arm is the host face's (handlers/stria/src/nle_face.rs at 672feab4d), moved with its
//! text: these are not `EditorState::verb` words because their refusals (`in: tick 5 is not before the out mark 3`, a
//! timecode's own message with the usage tail) are text an `EditError` cannot carry (the seat's Q4).

use alloc::format;
use alloc::string::String;

use super::notes;
use super::words::Faced;
use crate::editor::{mark_toggle, refusal_note, Edge};

/// `in 00:00:01:00` -> `("in", Some("00:00:01:00"))`; `in` -> `("in", None)`; any other word unchanged with no argument.
pub fn mark_arg(v: &str) -> (&str, Option<&str>) {
    match v.split_once(' ') {
        Some((w @ ("in" | "out"), a)) => (w, Some(a.trim())),
        _ => (v, None),
    }
}

/// STRIAMARKS / NLE5DRANGESAVE (SR723) / STRIADROPFRAMEFACE (SR9078) / STRIASOURCEMEMORY (SR9129) / STRIAMARKKEYSTOGGLE
/// (SR9163): `in` / `out` set the timeline's mark at the playhead (or at a typed timecode), the same tick again clears it
/// (bare form only), an in at or after the out (an out at or before the in) refused by name; with a source loaded they are
/// the source's `mark in` / `mark out`. `None`: not this word. The caller has armed the word (the undo step's name).
pub fn marks(w: &str, f: &mut Faced) -> Option<()> {
    let (v, arg) = mark_arg(w);
    let is_in = match v {
        "in" => true,
        "out" => false,
        _ => return None,
    };
    let ed = &mut *f.ed;
    if ed.source.is_some() {
        let word = if v == "in" { "mark in" } else { "mark out" }; // STRIAMARKWORDTOGGLE (SR9807): through the editor's own mark word
        if let Some(Err(e)) = ed.verb(word) {
            f.notes.error = Some(format!("{v}: {e}"));
        }
        return Some(());
    }
    let ph = match arg.map(|a| crate::edl::tc_entry(a, &ed.timeline)) {
        None => ed.playhead,
        Some(Ok(t)) => t,
        Some(Err(m)) => {
            f.notes.error = Some(format!("{v}: {m}{}", notes::usage_tail(super::vocab::entry_usage(f.vocab, v).as_deref()))); // STRIAENTRYUSAGE (SR9210): the usage tail
            return Some(());
        }
    };
    let (a, b) = ed.timeline.marks;
    let (mine, other) = if is_in { (a, b) } else { (b, a) };
    let set = if mark_toggle(if is_in { (mine, other) } else { (other, mine) }, if is_in { Edge::In } else { Edge::Out }, ph).is_some() && arg.is_none() {
        None
    } else {
        match other {
            Some(o) if is_in && ph >= o => {
                f.notes.error = Some(format!("in: tick {ph} is not before the out mark {o}"));
                return Some(());
            }
            Some(o) if !is_in && ph <= o => {
                f.notes.error = Some(format!("out: tick {ph} is not after the in mark {o}"));
                return Some(());
            }
            _ => Some(ph),
        }
    };
    if let Err(e) = ed.set_marks(if is_in { (set, other) } else { (other, set) }) {
        f.notes.error = Some(refusal_note(v, &e)); // STRIAKBANDREFUSAL (SR9156): the refusal text is the core's refusal_note
    }
    Some(())
}

/// STRIATITLEINKFIELD (SR9976) / STRIATITLESIZEFIELD (SR9940) / STRIARETITLEEDIT: `title-ink-edit` / `title-size-edit` open
/// the entry line on the selected title's ink / size (`title-style ink=..` / `title-style size=..`), `retitle-edit` on its
/// text (`retitle ..`); a selection that is no title refuses by name. `None`: not this word.
pub fn entry_edit(w: &str, f: &mut Faced) -> Option<()> {
    match w {
        "title-ink-edit" | "title-size-edit" => {
            let (line, refusal): (fn(crate::TitleStyle) -> String, &str) = if w == "title-size-edit" { (notes::title_size_line, notes::TITLE_SIZE_EDIT_REFUSAL) } else { (notes::title_ink_line, notes::TITLE_INK_EDIT_REFUSAL) };
            match f.ed.selected_title_style() {
                Ok(s) => {
                    f.notes.error = None;
                    f.entry.open(&format!("enter {}", line(s)));
                }
                Err(_) => f.notes.error = Some(String::from(refusal)),
            }
        }
        "retitle-edit" => {
            let ed = &*f.ed;
            let text = ed.selected_title_style().ok().and_then(|_| ed.selected()).and_then(|c| ed.timeline.source(c.src)).and_then(|s| s.title.clone());
            match text {
                Some(t) => {
                    f.notes.error = None;
                    f.entry.open(&format!("enter {}", notes::retitle_line(&t)));
                }
                None => f.notes.error = Some(String::from(notes::RETITLE_EDIT_REFUSAL)),
            }
        }
        _ => return None,
    }
    Some(())
}
