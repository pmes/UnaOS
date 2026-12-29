// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the line a word leaves on the band, moved from the kernel's vplay.rs (`edit_dur_note`, `edit_track_note`,
// `edit_audio_note`, `edit_pan_note`, `edit_lock_note`, `edit_label_note`, `laid_note`, `acted_tail_note`), in its order: a
// later one stands. Every sentence is timeline_core's. The kernel's size and opacity lines went to the serial wire alone.

use alloc::string::String;
use alloc::vec::Vec;
use timeline_core::editor::{edit_note, gain_step_word, pan_note_word, Acted, EditorState};
use timeline_core::face::notes;
use timeline_core::face::NoteState;

/// After `w` was done on `ed` (`changed`: the timeline moved; `gone`: what a `track-` word took, read before it).
pub fn acted(n: &mut NoteState, ed: &EditorState, w: &str, changed: bool, gone: Option<String>) {
    if changed {
        if w == "dur-" || w == "dur+" {
            n.set(notes::transition_note(ed));
        }
        if w.starts_with("track") && gone.is_some() {
            n.set(gone);
        }
        if gain_step_word(w) {
            gain(n, ed, w);
        }
    }
    if pan_note_word(w) {
        n.set(Some(ed.pan_note()));
    }
    if changed {
        if w == "track-lock" {
            (n.error, n.note) = (None, Some(ed.timeline.locked_line()));
        }
        if let Some(label) = ed.label_note(w) {
            (n.error, n.note) = (None, Some(label));
        }
    }
    if changed || w == "target" {
        if let Some(line) = edit_note(ed, w) {
            n.set(Some(line));
        }
    }
    let tail = notes::acted_tail(ed);
    if !tail.is_empty() {
        let base = n.note.take().unwrap_or_else(|| String::from(w));
        n.set(Some(alloc::format!("{}{}", base, tail)));
    }
}

/// A gain word: the clip it moved and the selection's range.
fn gain(n: &mut NoteState, ed: &EditorState, w: &str) {
    let Some(c) = ed.acting() else { return };
    if ed.selection.is_none() && !matches!(ed.acted(), Some(Acted::Clip { .. })) {
        return;
    }
    let set: Vec<timeline_core::Clip> = ed.set.iter().filter_map(|&(t, i)| ed.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect();
    let word = w.split_ascii_whitespace().next().unwrap_or(w);
    (n.error, n.note) = (None, Some(notes::audio_line(word, &c, &set)));
}
