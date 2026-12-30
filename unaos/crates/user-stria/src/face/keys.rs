// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): a key and an accepted line, moved from the kernel's vplay.rs (`face_walk`, `face_history`, `face_rest`,
// `edit_key`, `edit_line`, `edit_route`, `edit_word_road`). The kernel's own arms for the face's words (snap, fit, zoom, the
// roll tool, the history, `help <q>`) go: timeline_core's one word road (`face::word_road`, STRIAWORDROAD SR1345) performs
// them for both faces.

use alloc::string::String;
use timeline_core::face::{self, perform, Entered, Event, Faced, HelpAct, HelpTable, Input, KeyIn, Keymap, NoVocab, NoteFacts, Note, Picked, Plat, PreviewAt, Road, Route, Said, Surfaces, Worded, REDO_SEP};
use timeline_core::view::Role;
use una_abi::KEY_ESC;

use super::Edit;
use crate::{Line, Play};

// The one key table names the named keys by timeline_core `keys::NAMED`'s ring bytes; timeline_core links no una_abi, so
// every byte una_abi defines for one of them is tied here at compile time.
const _: () = {
    use timeline_core::keys::{Named, NAMED};
    let want: [(Named, u8); 7] = [
        (Named::Left, una_abi::KEY_LEFT),
        (Named::Right, una_abi::KEY_RIGHT),
        (Named::Up, una_abi::KEY_UP),
        (Named::Down, una_abi::KEY_DOWN),
        (Named::Escape, una_abi::KEY_ESC),
        (Named::PageUp, una_abi::KEY_PGUP),
        (Named::PageDown, una_abi::KEY_PGDN),
    ];
    let mut i = 0;
    while i < want.len() {
        let mut j = 0;
        let mut hit = false;
        while j < NAMED.len() {
            if NAMED[j].0 as u8 == want[i].0 as u8 {
                assert!(matches!(NAMED[j].3, Some(b) if b == want[i].1), "keys::NAMED's ring byte differs from una_abi's");
                hit = true;
            }
            j += 1;
        }
        assert!(hit, "a named key una_abi defines is missing from keys::NAMED");
        i += 1;
    }
};

/// Whether byte `b` reaches a program on UnaOS: the keyboard fold's output (the kernel's `hid_key_ascii`): the printable
/// characters, the control bytes, Delete and the bytes una_abi names above them.
fn arrives(b: u8) -> bool {
    matches!(b, 0x01..=0x7F | una_abi::KEY_CTRL_DIGIT..=una_abi::KEY_PGDN)
}

/// The help's rows on this face, and the keys they name.
pub fn table() -> HelpTable {
    HelpTable::ring(&arrives)
}

/// What a key was for.
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Took {
    Face,
    /// The transport's: Space, Left and Right (the kernel's `key_route`); a line taking text has them first.
    Transport,
    /// Escape with nothing to end.
    Quit,
}

/// What the input walk left for the caller.
pub(super) enum AfterWalk {
    /// Answered.
    Done,
    /// The band's roads: a key's word, a press, a release.
    Band,
    /// An accepted entry line, or a history pick, for the word road.
    Line(String),
}

/// The document's facts a line may ask.
struct ReelNoteFacts {
    path: String,
    canvas: (u32, u32),
}
impl NoteFacts for ReelNoteFacts {
    fn doc_path(&self) -> Option<String> {
        Some(self.path.clone())
    }
    fn doc_name(&self) -> Option<String> {
        Some(String::from(super::name(&self.path)))
    }
    fn canvas(&self) -> Option<(Role, u32, u32)> {
        Some((Role::Tracks, self.canvas.0, self.canvas.1))
    }
}

impl Edit {
    /// A line is taking text: the help shows or the entry line is open.
    pub fn text_up(&self) -> bool {
        self.f.help.shown || self.f.entry.text.is_some()
    }

    /// A key byte.
    pub fn key(&mut self, b: u8) -> Took {
        if matches!(b, b' ' | una_abi::KEY_LEFT | una_abi::KEY_RIGHT) && !self.text_up() {
            return Took::Transport;
        }
        let esc = b == KEY_ESC && !self.text_up();
        match self.walk(Input::Key(KeyIn::Ring(b))) {
            AfterWalk::Done => {}
            AfterWalk::Line(l) => self.line(&l),
            AfterWalk::Band if esc => {
                if !self.cancel() {
                    return Took::Quit;
                }
            }
            AfterWalk::Band => {
                if let Some(w) = face::word(&Input::Key(KeyIn::Ring(b)), &Keymap::default(), face::KEYS) {
                    self.route(w);
                }
            }
        }
        Took::Face
    }

    /// Home and End, which reach a program as actions, not bytes: the caret's in an open line, else the playhead's.
    pub fn home_end(&mut self, end: bool) {
        let name = if end { "End" } else { "Home" };
        match self.walk(Input::Key(KeyIn::Host { name, text: false })) {
            AfterWalk::Band => self.word(if end { "end" } else { "home" }, false),
            AfterWalk::Line(l) => self.line(&l),
            AfterWalk::Done => {}
        }
    }

    /// THE input walk: timeline_core's one input order (`face::dispatch`), each row answered. This face has one surface: no
    /// source monitor, bin, split preview or picture drags, so their rows answer nothing.
    pub(super) fn walk(&mut self, input: Input) -> AfterWalk {
        let ev = Event { input: Some(input), from: Surfaces::default() };
        let mut next = AfterWalk::Done;
        face::dispatch(&ev, |road| match road {
            Road::Leave | Road::StaleGrab | Road::SourceScrub | Road::SourceRuler | Road::SourceDrag | Road::XformSplit | Road::Bin | Road::PreviewMeter | Road::Crop | Road::Xform | Road::PreviewHistory | Road::Takes => None,
            Road::HistoryPick => self.history(&ev, &mut next),
            Road::Rest => {
                let f = &mut self.f;
                let had = (f.notes.note.is_some(), f.notes.error.is_some());
                f.notes.clear_on(ev.input.as_ref(), &mut f.st);
                // a refusal stands until the next key or press (the kernel's stood for one paint)
                if ev.input.as_ref().is_some_and(face::notes::acting) {
                    f.notes.error = None;
                }
                f.dirty |= had != (f.notes.note.is_some(), f.notes.error.is_some());
                self.rest(&ev, &mut next)
            }
            Road::Band => {
                next = AfterWalk::Band;
                Some(true)
            }
        });
        next
    }

    /// The history note's row: a key or a press clears it and goes on; an entry picked runs its `undo <k>` / `redo <q>`.
    fn history(&mut self, ev: &Event, next: &mut AfterWalk) -> Option<bool> {
        let l = self.layout();
        let text = self.f.notes.note.clone();
        let mut none = |_: &timeline_core::editor::EditorState| None;
        let at = PreviewAt { help: self.f.help.shown, labels: true, split: false, face: l, preview: l, role: Role::Tracks, master: false, still: None, picture: &mut none };
        let note = Note { text: text.as_deref(), shown: true, sep: REDO_SEP, hit: None };
        let picked = face::history(ev, &mut self.f.st, &self.p.st, &at, &note)?;
        if picked == Picked::Off {
            return Some(false);
        }
        self.f.notes.clear();
        self.f.dirty = true;
        *next = match picked {
            Picked::Undo(k) => AfterWalk::Line(alloc::format!("undo {}", k)),
            Picked::Redo(q) => AfterWalk::Line(alloc::format!("redo {}", q)),
            _ => return None,
        };
        Some(true)
    }

    /// The typing roads: the help's, then the entry line's.
    fn rest(&mut self, ev: &Event, next: &mut AfterWalk) -> Option<bool> {
        let f = &mut self.f;
        if let Some(act) = face::help_input(ev, &mut f.st, &mut f.help, &f.table) {
            match act {
                HelpAct::Taken(r) => f.dirty |= r,
                HelpAct::Refused(note) => (f.notes.error, f.dirty) = (Some(note), true),
            }
            return Some(true);
        }
        match face::entry_input(ev, &mut f.entry, &NoVocab, &self.p.st.timeline)? {
            Entered::Taken(r) => f.dirty |= r,
            Entered::Accept(line) => (*next, f.dirty) = (AfterWalk::Line(line), true),
            Entered::Cancelled => f.dirty = true,
        }
        Some(true)
    }

    /// A key's word on its road.
    fn route(&mut self, w: &'static str) {
        match face::route(w, self.f.help.shown) {
            None => {}
            Some(Route::Dismiss) => {
                self.f.help.hide();
                self.f.dirty = true;
            }
            Some(Route::Entry(_)) => {
                self.f.entry.open(w);
                self.f.dirty = true;
            }
            Some(Route::Shuttle(v)) => self.shuttle(v),
            Some(Route::Stop) => self.shuttle("stop"),
            Some(Route::Cancel) => {
                self.cancel();
            }
            Some(Route::Verb(v) | Route::Editor(v)) => self.word(v, false),
        }
    }

    /// An accepted entry line.
    pub fn line(&mut self, w: &str) {
        Line::new(b":: STRIA: face line ").put(w.as_bytes()).put(b" ::").wire();
        self.word(w, true);
    }

    /// THE word road: timeline_core's (`face::word_road`), then what it leaves to the editor or to this platform. `line`: a
    /// typed line, whose refusal as no word is said.
    pub fn word(&mut self, w: &str, line: bool) {
        let layout = self.layout();
        let facts = ReelNoteFacts { path: self.p.path.clone(), canvas: (self.f.w, self.f.h) };
        let f = &mut self.f;
        f.dirty = true;
        let faced = Faced { ed: &mut self.p.st, st: &mut f.st, help: &mut f.help, table: &f.table, entry: &mut f.entry, notes: &mut f.notes, layout, facts: &facts, vocab: &NoVocab, words: &mut f.words };
        match face::word_road(w, faced) {
            Worded::Editor => self.editor(w),
            Worded::Done(plan) => self.done(plan, w),
            Worded::Platform(p) => self.platform(p, w),
            Worded::NotAWord if line => self.f.notes.error = Some(face::not_a_word_note(w)),
            Worded::NotAWord => {}
        }
    }

    /// A plan carried out: the save, then the picture the edit left, or the seek.
    pub(super) fn done(&mut self, plan: perform::Plan, what: &str) {
        self.f.dirty |= plan.repaint;
        if plan.save {
            let saved = self.save();
            self.p.edited();
            let tl = &self.p.st.timeline;
            let clips: usize = tl.tracks.iter().map(|t| t.clips.len()).sum();
            let mut l = Line::new(b":: STRIA: edit ");
            l.put(what.as_bytes()).put(b" at=").dec(self.p.st.playhead).put(b" clips=").dec(clips as i64).put(b" undo=").dec(self.p.st.undo_depth() as i64);
            l.put(b" saved=").put(if saved { b"ok" as &[u8] } else { b"refused" }).put(b" ::").wire();
        } else if let Some(t) = plan.seek {
            self.p.go(t);
        }
    }

    /// An editor word: `EditorState::verb` (or the count undo), its notes, its plan.
    fn editor(&mut self, w: &str) {
        let ed = &mut self.p.st;
        let at = ed.playhead;
        let before = ed.timeline.clone();
        let gone = ed.track_minus_target(w).and_then(|r| r.ok()).and_then(|t| ed.timeline.track_removed_note(t));
        let r = match ed.undo_jump_word(w) {
            Some(line) => {
                self.f.notes.set(Some(line));
                Some(Ok(()))
            }
            None => ed.verb(w),
        };
        let changed = ed.timeline != before;
        let plan = perform::verb(&r, ed, at, changed);
        match r {
            Some(Ok(())) => super::notes::acted(&mut self.f.notes, ed, w, changed, gone),
            Some(Err(why)) => self.f.notes.error = Some(timeline_core::editor::refusal_note(w, &why)),
            None => self.f.notes.error = Some(face::not_a_word_note(w)),
        }
        self.done(plan, w);
    }

    /// The next rate for the selected clip's image sequence (`seq::rerate`, the ladder both faces step through).
    fn seqrate(&mut self, w: &str) {
        use timeline_core::EditError;
        let ed = &mut self.p.st;
        let at = ed.playhead;
        let r = match ed.selected() {
            None => Err(EditError::NoClip),
            Some(c) => match (ed.timeline.source(c.src).cloned(), self.p.reels.seq(c.src)) {
                (None, _) => Err(EditError::NoSource),
                (Some(s), None) => {
                    self.f.notes.error = Some(alloc::format!("Reel {} is not made of numbered pictures.", s.reel));
                    return;
                }
                (Some(s), Some(q)) => match timeline_core::seq::rerate(timeline_core::seq::source_rate(&s), None, q.files(), ed.timeline.tb) {
                    Ok(Some((rate, dur))) => ed.set_seq_rate(c.src, rate, dur),
                    Ok(None) => Ok(()),
                    Err(()) => {
                        self.f.notes.error = Some(alloc::format!("The frame rate of reel {} does not fit this edit.", s.reel));
                        return;
                    }
                },
            },
        };
        let r = Some(r);
        let plan = perform::verb(&r, ed, at, matches!(r, Some(Ok(()))));
        match &r {
            Some(Err(why)) => self.f.notes.error = Some(timeline_core::editor::refusal_note(w, why)),
            _ => super::notes::acted(&mut self.f.notes, ed, w, true, None),
        }
        self.done(plan, w);
    }

    /// The words timeline_core leaves to the platform.
    fn platform(&mut self, p: Plat, w: &str) {
        match p {
            Plat::Play => {
                let on = !self.p.playing;
                self.p.set_playing(on);
            }
            Plat::Shuttle(v) => self.shuttle(v),
            Plat::Stop => self.shuttle("stop"),
            Plat::Cancel => {
                if !self.cancel() {
                    self.f.notes.set(Some(face::notes::nothing_to_cancel_note()));
                }
            }
            Plat::Meters => {
                if let Some(m) = self.p.meters.as_mut() {
                    m.hold.clear();
                }
            }
            Plat::InfoLine => {
                let facts = ReelNoteFacts { path: self.p.path.clone(), canvas: (self.f.w, self.f.h) };
                match face::info::info_said(&self.p.st, w, &facts) {
                    Some(Said::Note(n)) => self.f.notes.set(Some(n)),
                    Some(Said::Error(e)) => self.f.notes.error = Some(e),
                    None => self.f.notes.error = Some(face::not_a_word_note(w)),
                }
            }
            Plat::Document if w.trim() == "save" => {
                if self.save() {
                    self.f.notes.set(Some(alloc::format!("save: {}", super::name(&self.p.path))));
                }
            }
            Plat::Export => self.f.export = Some(String::from(w)),
            Plat::SeqRate if w.trim() == "seqrate" => self.seqrate(w),
            Plat::Loop | Plat::SeqRate | Plat::Open | Plat::Document | Plat::Sequence | Plat::Measure | Plat::Proxy | Plat::Still | Plat::Bin => self.f.notes.error = Some(face::not_here_note(w)),
        }
    }
}
