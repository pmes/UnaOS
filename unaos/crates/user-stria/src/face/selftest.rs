// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the face's leg of `tests stria`, the kernel's `tests nleplan` (vplay.rs, STRIAUNITEDK SR10259)
// moved over the self-test's own edit: a copy of STRIAEDL.EDL and its reel in the person's home, driven through the doors the
// main loop calls (a key byte, a press, a move, a release), and never through the core directly. What each leg wants is the
// core's own answer, read on a clone before the act. Then the save is read back, and a short export run.
//
// Wire: `:: STRIA: face leg <name>=<0|1> ::` for each.

use alloc::string::String;
use alloc::vec::Vec;

use timeline_core::editor::{refusal_note, Acted, Aim, EditorState, NoSel, SHUTTLE_MAX};
use timeline_core::face::{self, notes, perform, At, Input, Mods, ReleaseArm};
use timeline_core::view;
use timeline_core::{Clip, EditError, GainEnv, Kind, Timeline};
use una_abi::{KEY_ESC, KEY_LEFT};

use super::{stem, Edit};
use crate::sys::{read_file, stat_size, unlink, write_file};
use crate::{Line, Play, Win};

/// Where the copy goes: this folder of the person's home (`SYS_WHOAMI`; a create is judged by its parent's owner, and a person
/// owns `/home/<name>`, not `/home`), else of the root. A machine whose root is the boot FAT takes neither (R99: no program
/// writes that volume), and the leg is then not run.
const DIR: &str = "STRIAFACE";

fn dirs() -> Vec<String> {
    let mut rec = [0u8; una_abi::WHOAMI_MAX];
    let r = crate::sys::sys(una_abi::SYS_WHOAMI, rec.as_mut_ptr() as u64, rec.len() as u64, 0, 0);
    let home = if r > 0 { una_abi::whoami_parse(&rec[..r as usize]).and_then(|w| core::str::from_utf8(w.home).ok()) } else { None };
    home.into_iter().filter(|h| h.len() > 1).chain([""]).map(|h| alloc::format!("{}/{}", h, DIR)).collect()
}
/// [`leg`]'s word when no folder took the copy.
pub const NO_FOLDER: &str = "face-no-folder";
const EDL: &str = "STRIAEDL.EDL";
const REEL: &str = "STRIAREL.WEBM";
const EXPORT: &str = "export out h264 aac";

/// What the leg found.
pub struct Found {
    pub passed: usize,
    pub of: usize,
    pub save: bool,
    pub export: bool,
}

struct Leg<'a> {
    e: Edit,
    win: &'a mut Win,
}

impl Leg<'_> {
    fn keys(&mut self, s: &[u8]) {
        for &b in s {
            self.e.key(b);
        }
    }
    /// The playhead at tick `t`, standing still, nothing selected when `bare`, no note.
    fn at(&mut self, t: i64, bare: bool) {
        self.e.p.set_playing(false);
        self.e.p.go(t);
        if bare {
            self.e.p.st.deselect();
        }
        self.e.f.notes = notes::NoteState::default();
    }
    fn tl(&self) -> &Timeline {
        &self.e.p.st.timeline
    }
    fn clips(&self) -> usize {
        self.tl().tracks.iter().map(|t| t.clips.len()).sum()
    }
    /// A place on the tracks as a pointer event says it.
    fn px(&self, x: f64, y: f64) -> (i32, i32) {
        let k = self.e.f.k as f64;
        ((x * k) as i32, self.win.pic_h() as i32 + (y * k) as i32)
    }
    fn press(&mut self, x: f64, y: f64) {
        let (x, y) = self.px(x, y);
        self.e.press(self.win, x, y, 0);
    }
    fn drag(&mut self, x: f64, y: f64) {
        let (x, y) = self.px(x, y);
        self.e.drag(self.win, x, y);
    }
    fn release(&mut self, x: f64, y: f64) {
        let (x, y) = self.px(x, y);
        self.e.release(self.win, x, y, 0);
    }
    fn point(&self, track: usize, tick: i64) -> (f64, f64) {
        let (x, y) = self.e.layout().point(track, tick);
        (x as f64, y as f64)
    }
    /// The file is the edit as it stands, and nothing of the save is left beside it.
    fn saved(&self) -> bool {
        let path = &self.e.p.path;
        let want = timeline_core::edl::write(self.tl(), stem(path)).unwrap_or_default();
        let gone = |x: &str| stat_size(alloc::format!("{}{}", path, x).as_bytes()).is_err();
        read_file(path.as_bytes(), crate::FILE_CAP).is_ok_and(|b| b == want.as_bytes()) && gone(super::save::NEW) && gone(super::save::OLD)
    }

    /// `?` shows every row; a letter narrows them, BackSpace widens; a letter with a verb types; `?`, a release and Return
    /// each close it.
    fn help(&mut self) -> bool {
        let all = self.e.f.table.rows().len();
        let rows = |s: &Self| s.e.f.help.rows(&s.e.f.table).len();
        self.keys(b"?");
        let shown = self.e.f.help.shown && rows(self) == all && all > 0;
        self.keys(b"z");
        let narrow = self.e.f.help.query.as_deref() == Some("z") && rows(self) < all;
        self.keys(&[0x08]);
        let wide = self.e.f.help.query.is_none() && rows(self) == all;
        self.keys(b"r");
        let typed = !self.e.f.st.roll_tool;
        self.keys(&[0x08, b'?']);
        let closed = !self.e.f.help.shown;
        self.keys(b"?");
        let (x, y) = self.point(0, 1);
        self.press(x, y);
        let held = self.e.f.help.shown;
        self.release(x, y);
        let let_go = !self.e.f.help.shown;
        self.keys(&[b'?', 0x0A]);
        shown && narrow && wide && typed && closed && held && let_go && !self.e.f.help.shown
    }

    /// A still press at tick 1 is a click there; `m` marks it.
    fn seek(&mut self) -> bool {
        self.at(8, true);
        let (x, y) = self.point(0, 1);
        self.press(x, y);
        self.release(x, y);
        let at = self.e.p.st.playhead == 1;
        self.keys(b"m");
        at && self.tl().marker_at(1).is_some() && self.tl().marker_at(0).is_none()
    }

    fn shuttle(&mut self) -> bool {
        self.at(0, false);
        self.keys(b"llll");
        let top = self.e.p.rate == SHUTTLE_MAX && self.e.p.playing;
        self.keys(b"k");
        top && !self.e.p.playing && self.e.p.rate == 1
    }

    /// A press on the ruler and a move: the playhead follows.
    fn scrub(&mut self) -> bool {
        self.at(0, false);
        let l = self.e.layout();
        let y = l.ruler_y as f64 + view::RULER_H as f64 / 2.0;
        let x = |t: i64| l.x_of(t) as f64 + 1.0;
        self.press(x(10), y);
        let first = self.e.p.st.playhead;
        self.drag(x(15), y);
        let then = self.e.p.st.playhead;
        self.release(x(15), y);
        first == 10 && then == 15 && self.e.p.st.playhead == 15
    }

    /// An envelope point the core took away: the release's arm says so and saves.
    fn envelope(&mut self) -> bool {
        self.at(3, true);
        let Some(t) = self.tl().tracks.iter().position(|t| t.kind == Kind::Audio) else { return false };
        let ed = &mut self.e.p.st;
        let Ok(env) = GainEnv::EMPTY.with(2, -600).and_then(|e| e.with(6, 0)) else { return false };
        if ed.select(t, 0).is_err() || ed.set_selected_gain_env(env).is_err() {
            return false;
        }
        let (Some(clip), Ok(env)) = (ed.selected(), env.without(2)) else { return false };
        let result = ed.set_selected_gain_env(env);
        self.e.arm(ReleaseArm::EnvDel { clip, s: 2, points: env.points().len(), result });
        self.tl().tracks[t].clips[0].gain_env.points().len() == 1 && self.saved()
    }

    /// The entry line: typing, its hint, Tab, Return, a word that is none, Escape, a space and Left while it is open.
    fn entry(&mut self) -> bool {
        self.at(5, true);
        let sel = self.e.p.st.select(0, 0).is_ok();
        let open = |s: &mut Self, w: &str| {
            s.e.f.entry.open(w);
        };
        open(self, "enter");
        let empty = self.e.f.entry.line().as_deref() == Some("_");
        self.keys(b"spl");
        let hint = face::entry_hint(&self.e.f.entry, &face::NoVocab, self.tl()).is_some_and(|h| h.contains("split"));
        self.keys(&[0x09]);
        let tab = self.e.f.entry.line().is_some_and(|l| l.starts_with("split"));
        let n = self.clips();
        self.keys(&[0x0A]);
        let ran = self.e.f.entry.text.is_none() && self.clips() > n && self.saved();
        open(self, "enter");
        self.keys(b"qz\n");
        let none = self.e.f.notes.error == Some(face::not_a_word_note("qz"));
        open(self, "enter");
        self.keys(&[b'a', b' ', b'b', KEY_LEFT]);
        let caret = self.e.f.entry.line().as_deref() == Some("a |b");
        self.keys(&[KEY_ESC]);
        let shut = !self.e.text_up();
        open(self, "enter help");
        self.keys(b"sp\n");
        let found = self.e.f.help.shown && self.e.f.help.query.as_deref() == Some("sp");
        self.keys(b"\n");
        sel && empty && hint && tab && ran && none && caret && shut && found && !self.e.f.help.shown
    }

    /// `h` lists the edits; the next key takes the list away and still runs; a count of 0 is refused.
    fn history(&mut self) -> bool {
        self.at(5, false);
        self.keys(b"h");
        let want = face::history_note(&self.e.p.st, timeline_core::editor::HISTORY_N);
        let shown = self.e.p.st.undo_depth() > 0 && self.e.f.notes.note.as_deref() == Some(want.as_str()) && face::is_history_note(&want);
        self.keys(b"l");
        let cleared = self.e.f.notes.note.as_deref().is_none_or(|n| !face::is_history_note(n)) && self.e.p.playing;
        self.e.p.set_playing(false);
        self.e.line("history 0");
        let refused = face::history_word("history 0").and_then(|r| r.err());
        shown && cleared && refused.is_some() && (self.e.f.notes.error == refused || self.e.f.notes.note == refused)
    }

    /// The timeline, the note and its tail that `w` leaves with nothing selected, by the core alone.
    fn bare(&self, w: &str) -> Option<(Timeline, String, String)> {
        let mut st = self.e.p.st.clone();
        st.verb(w)?.ok()?;
        let set: Vec<Clip> = st.set.iter().filter_map(|&(t, i)| st.timeline.tracks.get(t).and_then(|tr| tr.clips.get(i)).copied()).collect();
        let tail = notes::acted_tail(&st);
        let note = alloc::format!("{}{}", notes::audio_line(w, &st.acting()?, &set), tail);
        Some((st.timeline, note, tail))
    }

    /// A gain key's note; the next key clears it; a drag's note.
    fn notes(&mut self) -> bool {
        self.at(3, true);
        let want = self.bare("gain-");
        self.keys(b"v");
        let gain = want.is_some_and(|w| self.e.f.notes.note.as_deref() == Some(w.1.as_str())) && self.e.f.notes.error.is_none();
        self.keys(b"l");
        let cleared = self.e.f.notes.note.is_none();
        self.at(0, true);
        let ((x0, y), (x1, _)) = (self.point(0, 3), self.point(0, 5));
        self.press(x0, y);
        self.drag(x1, y);
        let (mut f, mut st) = (self.e.f.st.clone(), self.e.p.st.clone());
        let (x, py) = f.pointer.unwrap_or((0.0, 0.0));
        let at = At { layout: self.e.layout(), peaks: &self.e.f.scan, split: true, meter: None };
        let want = match face::release(&Input::Release { x, y: py, mods: Mods::Known(0) }, &mut f, &mut st, &at).map(|r| r.arm) {
            Some(ReleaseArm::Commit(d)) => {
                let (mut ns, tc) = (notes::NoteState::default(), f.tc);
                let _ = perform::commit(&mut f, &mut st, &mut ns, d, tc);
                Some((ns.note, ns.error))
            }
            _ => None,
        };
        self.release(x1, y);
        let dragged = want.is_some_and(|w| (w.0.is_some() || w.1.is_some()) && w == (self.e.f.notes.note.clone(), self.e.f.notes.error.clone()));
        gain && cleared && dragged
    }

    /// Nothing selected: `s` cuts the tracks the core names, `]` asks for a selection, `v` takes the clip under the playhead.
    fn nosel(&mut self) -> bool {
        self.at(7, true);
        let (want, n) = (self.e.p.st.cut_tracks().ok(), self.clips());
        self.keys(b"s");
        let acted = match self.e.p.st.acted() {
            Some(Acted::Cut { tracks, skipped }) if skipped.is_empty() => Some(tracks.clone()),
            _ => None,
        };
        let cut = want.is_some_and(|w| !w.is_empty() && self.clips() == n + w.len() && acted == Some(w));
        self.at(7, true);
        let before = self.tl().clone();
        self.keys(b"]");
        let need = *self.tl() == before && self.e.f.notes.error == Some(refusal_note("]", &EditError::NoClip));
        self.at(7, true);
        let want = self.bare("gain-");
        self.keys(b"v");
        let took = want.is_some_and(|w| !w.2.is_empty() && self.e.f.notes.note == Some(w.1) && *self.tl() == w.0);
        cut && need && took && self.e.p.st.selection.is_none()
    }

    /// A press on the snap badge, and its word after the release.
    fn badge(&mut self) -> bool {
        self.e.f.st.snap_off = true;
        let (x0, y0, x1, y1) = view::snap_badge_rect(&self.e.layout());
        let (x, y) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
        self.press(x, y);
        let waits = self.e.f.st.snap_off;
        self.release(x, y);
        waits && !self.e.f.st.snap_off
    }

    /// Two pictures over one tick, the lower muted, nothing selected: `Q` takes the track the core names.
    fn mute(&mut self) -> bool {
        let mut t = Timeline::new(30);
        t.tb = self.tl().tb;
        let a = t.add_source("STRIAREL", 60);
        for _ in 0..2 {
            t.add_track(Kind::Video);
        }
        for tr in t.tracks.iter_mut() {
            tr.clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        }
        t.tracks[0].muted = true;
        self.e.p.st = EditorState::new(t);
        self.e.p.edited();
        self.at(10, true);
        let want = self.e.p.st.acting_clip(NoSel::Track(Aim::Either)).ok();
        self.keys(b"Q");
        want.is_some_and(|w| w.0 == 1) && self.tl().tracks.iter().all(|t| t.muted)
    }
}

/// The leg, over a copy of the edit in `from`. `Err`: it did not run, and why.
pub fn leg(win: &mut Win, from: &str) -> Result<Found, &'static str> {
    let read = |n: &str| read_file(alloc::format!("{}/{}", from, n).as_bytes(), crate::FILE_CAP).map_err(|_| "face-read");
    let (edl, reel) = (read(EDL)?, read(REEL)?);
    let put = |d: &str, n: &str, data: &[u8]| match write_file(alloc::format!("{}/{}", d, n).as_bytes(), data) {
        Ok(()) => true,
        Err(e) => {
            Line::new(b":: STRIA: face copy dir=").put(d.as_bytes()).put(b" file=").put(n.as_bytes()).put(b" refused=").dec(e).put(b" ::").wire();
            false
        }
    };
    let dir = dirs().into_iter().find(|d| put(d, EDL, &edl) && put(d, REEL, &reel)).ok_or(NO_FOLDER)?;
    drop((edl, reel));
    let path = alloc::format!("{}/{}", dir, EDL);
    let mut out = Found { passed: 0, of: 0, save: false, export: false };
    if let Ok(p) = crate::open_edl(win, &path, None, None) {
        let mut l = Leg { e: Edit::new(p), win };
        l.e.p.set_playing(false);
        l.e.settle(l.win);
        let mut say = |name: &str, ok: bool| {
            out.of += 1;
            out.passed += ok as usize;
            Line::new(b":: STRIA: face leg ").put(name.as_bytes()).put(b"=").dec(ok as i64).put(b" ::").wire();
        };
        say("help", l.help());
        say("seek", l.seek());
        say("shuttle", l.shuttle());
        say("scrub", l.scrub());
        say("envelope", l.envelope());
        say("entry", l.entry());
        say("history", l.history());
        say("notes", l.notes());
        say("nosel", l.nosel());
        say("badge", l.badge());
        l.e.paint(l.win);
        out.save = l.saved();
        let movie = alloc::format!("{}/out/movie.mp4", dir);
        out.export = crate::export::run(&mut l.e, l.win, EXPORT).ok && stat_size(movie.as_bytes()).is_ok_and(|n| n > 0);
        out.of += 1;
        let mute = l.mute();
        out.passed += mute as usize;
        Line::new(b":: STRIA: face leg mute=").dec(mute as i64).put(b" ::").wire();
        l.e.p.audio_stop();
        unlink(movie.as_bytes());
    }
    for n in [EDL, REEL] {
        unlink(alloc::format!("{}/{}", dir, n).as_bytes());
    }
    Ok(out)
}
