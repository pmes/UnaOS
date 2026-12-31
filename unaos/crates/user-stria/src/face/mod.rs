// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the editor's face on UnaOS, moved out of the kernel's vplay.rs. The words, the input order, the
// press and release roads, the notes and every painter are timeline_core's (`face`, `view`: the host face runs the same);
// what is here is what a platform owes them: the band's place in the window, the pass, the save, the sound and the seeks.
// The kernel kept this in statics under locks, for a router and a pass on two tasks; this program has one thread, so it is
// one value beside the player it edits.
//
//   keys.rs       a key and an accepted line: the input walk, the routes, the word road
//   drag.rs       a press, a move and a release on the tracks
//   notes.rs      the line each word leaves
//   band.rs       the tracks painted under the picture
//   help.rs       the keys help over them
//   transport.rs  the shuttle, the ruler scrub, Escape
//   meters.rs     each audio track's level
//   scan.rs       the clips' first pictures and the waveforms, made between pictures
//   save.rs       the file: a failed save keeps the old one
//   selftest.rs   the face's leg of `tests stria`
//
// Wire: `:: STRIA: edit <what> … ::`, `:: STRIA: face <what> … ::`.

pub mod band;
pub mod drag;
pub mod help;
pub mod keys;
pub mod meters;
pub mod notes;
pub mod scan;
pub mod selftest;
pub mod transport;

use alloc::string::String;

use timeline_core::face::{EntryState, HelpState, HelpTable, NoteState, State, WordState};
use timeline_core::view::{self, Layout, Role};

use crate::edl::play::Player;
use crate::{bar, Line, Win};
use vein_ring3::save::{save, save_sentence, Save};

/// The tracks are painted at most this often while the playhead runs (ms), and at four times what a paint takes.
const PAINT_MS: u64 = 40;

/// The face's own state: timeline_core's, and what the band needs of this window.
pub struct Face {
    pub st: State,
    pub help: HelpState,
    table: HelpTable,
    pub entry: EntryState,
    pub notes: NoteState,
    words: WordState,
    pub scan: scan::Scan,
    /// The band's canvas, in pixels before the magnification `k`.
    w: u32,
    h: u32,
    k: usize,
    pub dirty: bool,
    /// When the band was last painted and what it took (ms).
    painted: u64,
    took: u64,
    was_playing: bool,
    /// The left button went down on the band: its moves and its release are the band's.
    pub held: bool,
    /// A live drag's line (timeline_core's words, ` ..` after them).
    live: Option<String>,
    /// The word a press answered: it runs after the release.
    verb: Option<&'static str>,
    /// The edit played when a ruler scrub began: it plays on after it.
    resume: bool,
    /// The layers under the playhead the stack badges last said.
    stack: u32,
    /// The export the entry line asked for (main.rs runs it).
    pub export: Option<String>,
}

/// An edit that is open: the player and its face.
pub struct Edit {
    pub p: Player,
    pub f: Face,
}

impl Edit {
    pub fn new(mut p: Player) -> Edit {
        p.meters = Some(meters::Meters::default());
        let f = Face {
            st: State::default(),
            help: HelpState::default(),
            table: keys::table(),
            entry: EntryState::default(),
            notes: NoteState::default(),
            words: WordState::default(),
            scan: scan::Scan::default(),
            w: 0,
            h: 0,
            k: 1,
            dirty: true,
            painted: 0,
            took: 0,
            was_playing: false,
            held: false,
            live: None,
            verb: None,
            resume: false,
            stack: 0,
            export: None,
        };
        Edit { p, f }
    }

    /// The tracks as they lie now.
    pub fn layout(&self) -> Layout {
        timeline_core::face::picks::lay(Role::Tracks, self.f.w, self.f.h, &self.p.st, &self.f.st)
    }

    /// The band takes the rows its tracks need, at most half of what is above the bar; the picture has the rest.
    pub fn settle(&mut self, win: &mut Win) {
        let area = win.pic_h() + win.band;
        let f = &mut self.f;
        let k = (win.s100 / 100).max(1) as usize;
        let row = view::ROW_LADDER[f.st.row_step.min(view::ROW_LADDER.len() - 1)] as usize;
        let h = (view::RULER_H as usize + self.p.st.timeline.tracks.len() * row).min(area / 2 / k);
        let w = (win.w / k) as u32;
        if (w, h as u32, k) == (f.w, f.h, f.k) && win.band == h * k {
            return;
        }
        let wide = f.w != w;
        (f.w, f.h, f.k, f.dirty) = (w, h as u32, k, true);
        if wide {
            let _ = timeline_core::face::words::refit(&mut f.st, &mut self.p.st, &mut f.notes, w);
        }
        if win.band != h * k {
            win.band = h * k;
            self.p.resized((win.w as u32, win.pic_h() as u32));
        }
    }

    /// One pass: the player's, the band when it changed or the playhead ran, a slice of the scans. `true` = the window's
    /// picture changed.
    pub fn pass(&mut self, now: u64, win: &mut Win) -> bool {
        self.settle(win);
        if self.p.busy() && !self.f.scan.may_stay(&self.p) {
            self.f.scan.drop_picture(); // its decoder's room is the player's
        }
        let shown = self.p.tick(now, win);
        let f = &mut self.f;
        if f.was_playing != self.p.playing {
            (f.was_playing, f.dirty) = (self.p.playing, true);
        }
        let ran = self.p.playing && now.saturating_sub(f.painted) >= PAINT_MS.max(4 * f.took);
        if ran {
            if let Some(m) = self.p.meters.as_mut() {
                m.step(self.p.st.timeline.fps());
            }
        }
        if f.dirty || ran {
            f.dirty = false;
            self.paint(win);
            self.f.painted = now;
            self.f.took = crate::sys::now_ms().saturating_sub(now);
        }
        let l = self.layout();
        self.f.dirty |= self.f.scan.slice(&mut self.p, &l, shown);
        shown
    }

    /// THE save of the edit (every key and drag that changed it): timeline_core's one writer, titled by the file's stem. What
    /// it could not write stands on the band's line. `true`: saved.
    fn save(&mut self) -> bool {
        let path = self.p.path.clone();
        let r = match timeline_core::edl::write(&self.p.st.timeline, stem(&path)) {
            Ok(text) => match save(&path, text.as_bytes()) {
                Save::Saved { tags_lost: false } => Ok(None),
                r => save_sentence(r, name(&path)).map(Some),
            },
            Err(e) => {
                Line::new(b":: STRIA: edl write refused (").put(alloc::format!("{:?}", e).as_bytes()).put(b") ::").wire();
                Err(alloc::string::String::from(crate::budget::words::unwritten(&e)))
            },
        };
        let ok = r.is_ok();
        let (word, say) = match r {
            Ok(lost) => (&b"tags-lost"[..], lost),
            Err(why) => (&b"refused"[..], Some(why)),
        };
        if let Some(say) = say {
            Line::new(b":: STRIA: edit save ").put(word).put(b" ").put(say.as_bytes()).put(b" ::").wire();
            self.f.notes.error = Some(say);
        }
        ok
    }
}

/// The file's own name.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The EDL's stem: its `TITLE:`.
pub fn stem(path: &str) -> &str {
    let leaf = name(path);
    if crate::is_edl(leaf) { &leaf[..leaf.len() - 4] } else { leaf }
}

impl crate::Play for Edit {
    fn pos(&self) -> bar::Pos {
        self.p.pos()
    }
    fn set_playing(&mut self, on: bool) {
        self.p.set_playing(on);
        self.f.dirty = true;
    }
    fn seek(&mut self, ms: u64) {
        self.p.seek(ms);
        self.f.dirty = true;
    }
    fn set_gain(&mut self, g: i32) {
        self.p.set_gain(g);
    }
}
