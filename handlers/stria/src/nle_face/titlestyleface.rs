// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 9711-10754,
//! the blocks STRIATITLESTYLEFACE to STRIAPACETAIL, moved whole.

use super::*;

// ---- STRIATITLESTYLEFACE (LEDGER SR9077): the title step words' note on the message row (named tail block) ----
// The four title step words (timeline_core `editor::TITLE_STEP_WORDS`, the transport's Title - / Title + / Align / Ink
// buttons) reach timeline_core's ONE verb dispatch through `Face::verb`'s fall-through; after an Ok step the message row reads
// `title style: <size> <align> <RRGGBB>` from `note`, right after `last_error` in `message_text`. The next input clears it.

impl Face {
    /// STRIATITLESTYLEFACE: after an Ok word `v`, a title step word's note (`title style: 15 centre FFFFFF`); any other word
    /// leaves the note alone (STRIATITLEINKFIELDNOTE (SR10000): a typed `title-style [<pairs>]` writes the same note).
    pub(super) fn title_style_note(&mut self, v: &str) {
        if !timeline_core::editor::TITLE_STEP_WORDS.contains(&v) && !title_style_typed(v) { // STRIATITLEINKFIELDNOTE (SR10000): a typed `title-style` notes too (file tail)
            return;
        }
        if let Ok(s) = self.state.selected_title_style() {
            self.notes.set(Some(timeline_core::editor::title_style_line(s))); // STRIATITLESTYLEHOVER (SR9910): the one style line (timeline_core editor.rs tail)
        }
    }
}
// ---- STRIAXFORMHANDLES (LEDGER SR9068): the placed clip's corner handles on the preview picture (named tail block) ----
// NLE-XFORM-DRAG-HANDLES on the face: `paint_role`'s paint line hands [`Face::xform_handles`] to timeline_core's
// `view::paint_xform_handles`: the live placement drag (its dragged rect), else `view::XformDrag::rest` over the painted
// state, the layout the press reads and the preview still's size; nothing on the tracks Surface or under the help. A
// rest rect exists only for a placed, selected video clip shown at the playhead, so every other paint is byte-identical.
// NLE-XFORM-DRAG-SNAP's off switch: `xform_drag_on`'s press reads Alt (`bandy::MOD_ALT`) as the body press does.

impl Face {
    /// STRIAXFORMHANDLES (SR9068): the rect whose corners carry handles on `role`'s paint of `st` over layout `l`.
    pub(super) fn xform_handles(&self, st: &EditorState, l: Layout, role: Role) -> Option<view::XformDrag> {
        if role == Role::Tracks || self.help.shown {
            return None;
        }
        if let Some(d) = self.core.xform_drag {
            return Some(d);
        }
        let s = self.still.as_ref()?;
        view::XformDrag::rest(st, l, s.width, s.height)
    }
}
// ---- STRIADROPFRAMEFACE (LEDGER SR9078): typed timecode entry on the face — `in` / `out <tc>` and `goto <tc>` (named tail block) ----
// `in` / `out <timecode|frames>` set that mark at the typed tick (`Face::mark_verb`'s three folds; a typed timecode always
// sets, only the bare word toggles off) and `goto <timecode|frames>` seeks the playhead through `EditorState::seek` (a view
// word: no commit, no undo step, not dirty). The text is read by `timeline_core::edl::tc_entry` (THE typed reader: drop-frame
// `;` on a 29.97 / 59.94 base, a dropped number refused by name); a refusal is `last_error`, nothing moves. A bare `goto`
// names its usage. Stria-view: the `goto` button, and `--do goto=<tc>` (the rest of the token verbatim, colons and all).



impl Face {
}

#[cfg(test)]
mod striadropframeface_tests {
    use super::*;

    /// `mark_arg` splits only `in` / `out` with an argument; every other word passes through whole.
    #[test]
    fn striadropframeface_mark_arg_splits_only_marks() {
        assert_eq!(mark_arg("in 00:01:00;02"), ("in", Some("00:01:00;02")));
        assert_eq!(mark_arg("out  1800"), ("out", Some("1800")));
        assert_eq!(mark_arg("in"), ("in", None));
        assert_eq!(mark_arg("kind W007"), ("kind W007", None));
        assert_eq!(mark_arg("tc frames"), ("tc frames", None));
    }
}

// ---- STRIASOURCEPLAY (LEDGER SR9080): the loaded source plays through the one play road; its ruler strip (named tail block) ----
// While a source is loaded the transport (play / Space, J K L, stop) drives the SOURCE playhead: [`Face::source_tick`] runs
// [`Face::tick`]'s own body ONCE over an editor holding timeline_core's `EditorState::source_reel` (the whole reel at tick 0,
// so a reel tick is a source tick) seeked to the source playhead, then swaps the editor back and keeps where it got as the
// source playhead. `play_tick`, `render` through `PlaySink`, the meters, the device and the end stop are the same code: a
// second playhead, never a second play road; the timeline playhead stays. The paint keys a played still on
// `EditorState::shown_tick`. A strip [`SRC_RULER_H`] px at the foot of the preview band shows the reel (its in / out range,
// the marks, the source playhead) ONLY while a source is loaded, and a press on it seeks the source (the one-Surface face
// and the split preview Surface, whose other pointer messages stay not taken). Unloaded: nothing painted, nothing taken.

/// The source ruler strip's height (px), at the foot of the preview band; its rows on a layout are `src_ruler_band`'s.
/// STRIAFACEBIN (LEDGER SR1309): both declared in timeline_core::face (the source monitor's pointer roads).
pub use timeline_core::face::SRC_RULER_H;
pub(super) use timeline_core::face::src_ruler_band;

/// The strip over `px` while `st` has a source loaded: the reel across the width (RULER), its marked range (in or 0 .. out
/// or the duration, only when a mark is set) in TICK, each set mark a 1 px GUIDE line, the source playhead a 1 px PLAYHEAD
/// line. Nothing loaded (or no band): `px` unchanged.
pub(super) fn paint_source_ruler(px: Vec<u8>, l: Layout, order: PixelOrder, st: &EditorState) -> Vec<u8> {
    let Some(m) = st.source.as_ref() else { return px };
    let Some(dur) = st.timeline.source(m.src).map(|s| s.duration.max(1)) else { return px };
    let Some((y0, y1)) = src_ruler_band(l) else { return px };
    let x_of = |t: i64| t.clamp(0, dur) * l.w as i64 / dur;
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    c.rect(0, y0, l.w as i64, y1, view::RULER);
    if m.marks != (None, None) {
        c.rect(x_of(m.marks.0.unwrap_or(0)), y0, x_of(m.marks.1.unwrap_or(dur)), y1, view::TICK);
    }
    for t in [m.marks.0, m.marks.1].into_iter().flatten() {
        let x = x_of(t).min(l.w as i64 - 1);
        c.rect(x, y0, x + 1, y1, view::GUIDE);
    }
    let x = x_of(m.at);
    c.rect(x, y0, x + 1, y1, view::PLAYHEAD);
    c.px
}

impl Face {
    /// One playback tick of the loaded source: [`Face::tick`]'s body over an editor holding the reel at the source
    /// playhead (no source loaded in it, so it does not come back here), the hover dwell kept as it was; the editor is
    /// swapped back and the source playhead set to where the tick left the reel. `None` when nothing is loaded.
    pub(super) fn source_tick(&mut self) -> Option<bool> {
        let hover = self.core.hover_ticks;
        let (r, got) = self.on_source_reel(|f| f.tick())?; // STRIASOURCESCRUB (SR9114): the one reel swap (file tail)
        self.core.hover_ticks = hover;
        let _ = self.state.source_seek(got);
        Some(r)
    }
    /// A press (a `BrowserButton` down, or a `BrowserClick` while the surface sends no buttons) on the source ruler strip
    /// seeks the source to the tick under it and is taken: on the one-Surface face (Role::Whole) or on the split preview
    /// Surface (Role::Preview). `None` for anything else, with nothing loaded, or while the help shows.
    pub(super) fn source_ruler_input(&mut self, msg: &SMessage) -> Option<bool> {
        let (ev, at) = (self.event(msg), self.source_at());
        let s = timeline_core::face::source_ruler(&ev, &mut self.core, &mut self.state, &at)?; // STRIAFACEBIN (LEDGER SR1309): the strip press is timeline_core::face's
        if let Some(e) = s.refused {
            self.notes.error = Some(format!("source: {e}"));
        }
        self.sourced(&s); // STRIASOURCESCRUB (SR9114): the press sounds its frame through the one scrub burst
        Some(s.repaint)
    }
}

#[cfg(test)]
mod striasourceplay_tests {
    use super::*;

    fn plain(w: u32, h: u32) -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (w, h), PixelOrder::Rgba, false)
    }

    /// With B loaded, play steps the SOURCE playhead through the one play road (one render a tick, the paint shows that
    /// render, equal to the stopped preview of the same source tick); the timeline playhead, the document and undo stay.
    #[test]
    fn striasourceplay_play_steps_the_source_not_the_timeline() {
        let mut f = plain(320, 160);
        f.state.seek(4);
        let tl0 = f.state.timeline.clone();
        assert!(f.verb("source B") && f.verb("play"));
        assert!(f.playing);
        for _ in 0..3 {
            assert!(f.tick());
        }
        assert_eq!(f.state.source.as_ref().map(|m| m.at), Some(2), "three ticks show 0, 1, 2");
        assert_eq!(f.played().renders, 3);
        f.paint();
        let played = f.still().cloned();
        assert!(played.is_some());
        let want = preview(&f.state.source_view().unwrap(), &f.sources, 0).unwrap();
        assert_eq!(played, want, "the played render is B's frame 2");
        assert_eq!((f.state.playhead, &f.state.timeline, f.state.undo_depth(), f.dirty()), (4, &tl0, 0, false));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert!(f.verb("play"));
        assert!(!f.tick(), "paused: nothing moves");
        assert_eq!(f.state.source.as_ref().map(|m| m.at), Some(2));
    }

    /// Play stops at the reel's last tick and the source playhead stays on it; unloaded, play is the timeline's again.
    #[test]
    fn striasourceplay_play_stops_at_the_reels_end() {
        let mut f = plain(320, 160);
        assert!(f.verb("source B"));
        assert_eq!(f.state.source_seek(47), Ok(()));
        assert!(f.verb("play"));
        for _ in 0..8 {
            f.tick();
        }
        assert!(!f.playing, "the reel's end stops play");
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.state.playhead), (Some(49), 0));
        assert!(f.verb("unload") && f.verb("play"));
        assert!(f.tick());
        assert!(f.state.playhead > 0 || f.played().renders > 0, "the timeline plays");
    }

    /// The strip paints only while a source is loaded, only on its rows; after unload the canvas is byte-identical.
    #[test]
    fn striasourceplay_ruler_paints_only_while_loaded() {
        let mut f = plain(320, 160);
        let off = f.paint();
        let l = f.layout_for(Role::Whole).with_message(false);
        let (y0, y1) = src_ruler_band(l).expect("a band");
        assert!(f.verb("source A") && f.verb("src-next") && f.verb("src-in"));
        assert_eq!(f.state.source_seek(40), Ok(()));
        assert!(f.verb("src-out"));
        let on = f.paint();
        let row = |y: i64| y as usize * 320 * 4;
        assert_eq!(on[row(y1)..], off[row(y1)..], "nothing under the strip");
        let px = |x: usize| &on[row(y0) + x * 4..row(y0) + x * 4 + 4];
        assert_eq!(px(319), view::RULER, "past out: the reel");
        assert_eq!(px(100), view::TICK, "inside in..out: the range");
        assert_eq!(px(40 * 320 / 50), PLAYHEAD, "the source playhead");
        assert!(f.verb("unload"));
        assert_eq!(f.paint(), off, "unloaded: byte-identical");
    }

    /// A press on the strip seeks the source (one Surface and the split preview Surface); above the strip, or with nothing
    /// loaded, the press is not the strip's.
    #[test]
    fn striasourceplay_ruler_press_seeks_the_source() {
        let mut f = plain(320, 160);
        let l = f.layout_for(Role::Whole).with_message(false);
        let (y0, _) = src_ruler_band(l).unwrap();
        let press = |x: f64, y: f64, s: u32| SMessage::BrowserButton { down: true, x, y, mods: 0, surface: s };
        assert_eq!(f.source_ruler_input(&press(160.0, y0 as f64 + 1.0, 0)), None, "nothing loaded");
        assert!(f.verb("source B"));
        assert!(f.on(&press(160.0, y0 as f64 + 1.0, 0)));
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.state.playhead), (Some(25), 0));
        assert_eq!(f.source_ruler_input(&press(160.0, y0 as f64 - 1.0, 0)), None, "above the strip");
        let mut s = plain(320, 160).on_surfaces(0, 1);
        assert!(s.verb("source B"));
        let lp = s.layout_for(Role::Preview).with_message(false);
        let (p0, _) = src_ruler_band(lp).unwrap();
        assert!(s.on(&press(80.0, p0 as f64 + 1.0, 0)));
        assert_eq!(s.state.source.as_ref().map(|m| m.at), Some(12));
        assert!(s.on(&press(80.0, 2.0, 0)), "a press on the preview body (off the ruler) is taken"); // seat ruling: SR9081 (later) wins the preview body: with a source loaded a body press starts the source drag; the ruler stays SR9080's (above)
        assert_eq!(s.dragging().map(|d| d.kind), Some(DragKind::Source), "the body press began the source drag (SR9081)");
    }

    /// The six Alt chords (GTK's BrowserKey spelling) drive the source words; their one-char text is not taken by them.
    #[test]
    fn striasourceplay_alt_chords_drive_the_source_words() {
        let mut f = plain(320, 160);
        let key = |f: &mut Face, k: &str| assert!(f.on(&SMessage::BrowserKey(k.into())), "{k}");
        assert!(f.state.select(0, 1).is_ok());
        f.state.seek(13);
        key(&mut f, "Alt+s");
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.at)), Some((timeline_core::SourceId(1), 3)), "match frame");
        for k in ["Alt+Shift+Right", "Alt+i", "Alt+Shift+Right", "Alt+Shift+Right", "Alt+o", "Alt+Shift+Left"] { // seat ruling: SR959 (earlier) keeps Alt+Left/Right for pan; SR9080's source step is Alt+Shift+Left/Right
            key(&mut f, k);
        }
        assert_eq!(f.state.source.as_ref().map(|m| (m.at, m.marks)), Some((5, (Some(4), Some(6)))));
        key(&mut f, "Alt+u");
        assert_eq!(f.state.source, None);
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, true)); // STRIASOURCEMARKSDOC (SR9180): the reel's marks are the document's
    }
}
// ---- STRIAKDUR (LEDGER SR9089): dur- / dur+ on the host: buttons, _ / * and the length note (named tail block) ----
// timeline_core's `dur-` / `dur+` (SR9057's `transition_step_verb`: the selected clip's head transition, else its fade to
// black, else the selected transition) are VERBS words (stria-view's `Trans -` / `Trans +`) and KEYS `_` / `*` (the bytes
// the kernel Player binds). A step that commits sets SR991's note from [`Face::transition_note`] (the step selected the
// transition); a refusal is `last_error` `dur+: <e>` as before.

impl Face {
    /// `dur-` / `dur+` through THE dispatch, then the note on success; `None` for any other word.
    pub(super) fn transition_step_note(&mut self, v: &str) -> Option<bool> {
        if v != "dur-" && v != "dur+" {
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => self.notes.set(timeline_core::face::notes::transition_note(&self.state)), // STRIAFACENOTES (SR1321): timeline_core::face's text
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIAGAINENVCURVE (LEDGER SR9083): the envelope curve word and its note (named tail block) ----
// `env-curve [linear|equal]` rides timeline_core's ONE verb dispatch (one commit). After it the NOTE reads
// `env curve: linear|equal-power, <n> points`; a refusal stays `<the word as typed>: <EditError>` on `last_error`.
impl Face {
    /// The env-curve word and its note; `None` for any other word.
    pub(super) fn env_curve_face_verb(&mut self, v: &str) -> Option<bool> {
        v.split_ascii_whitespace().next().filter(|w| *w == "env-curve")?;
        match self.state.verb(v) {
            Some(Ok(())) => {
                self.notes.set(self.state.acting().map(|c| { // STRIANOSEL (SR1338): the clip a nothing-selected word acted on too
                    let name = if c.gain_env.curve() == timeline_core::Curve::EqualPower { "equal-power" } else { "linear" };
                    format!("env curve: {name}, {} points", c.gain_env.points().len())
                }));
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            None => return None,
        }
        Some(true)
    }
}

// ---- STRIASOURCEDRAG (LEDGER SR9081): the loaded source's preview dragged onto a track (named tail block) ----
// While a source is loaded (SR9045's `EditorState::source`), a press on the preview begins THE drag model's source drag
// (`Drag::begin_source`): one Surface, a press in the band above the ruler; split, a press on the PREVIEW Surface, its moves
// and its release (the platform's implicit grab keeps them there) taken before `takes` and translated into the tracks
// Surface's pixels by the `on_surfaces` cut (the preview band directly above the tracks, same x). The existing `press` /
// `hover` / `release` bodies then run: the drag's preview state shows the clip laid at the drop, and the release's
// `Drag::finish` is ONE `EditorState::drop_source` (Overwrite; Shift at the press: Insert; off the tracks: nothing).
// `pointer` keeps the raw Surface pixels. Nothing loaded: every path is as before.

impl Face {
    /// Split: the preview Surface's press (a source loaded) begins the source drag, and while one lives its moves and
    /// release follow it, in tracks pixels; `None` for every other message (the existing road).
    pub(super) fn source_drag_input(&mut self, msg: &SMessage) -> Option<bool> {
        use timeline_core::face::{Input, SourceDragged};
        let ev = self.event(msg);
        let dy = self.split.map_or(0.0, |s| s.preview_canvas.1 as f64);
        let pt = match ev.input { Some(Input::Press { x, y, .. } | Input::Move { x, y } | Input::Release { x, y, .. }) => Some((x, y - dy)), _ => None }; // the tracks point the release's click reads its meter at
        let hc = self.hover_key(); // STRIAXFORMHOVER (SR9107): the preview highlight before the move, as `hover` reads it
        let at = timeline_core::face::At { layout: self.layout(), peaks: &self.peaks, split: self.split.is_some(), meter: pt.and_then(|(x, y)| self.meter_clip_at(x, y)) };
        match timeline_core::face::source_drag(&ev, &mut self.core, &mut self.state, &at, dy)? { // STRIAFACEBIN (LEDGER SR1309): the split preview's source drag is timeline_core::face's; its move and release are the drag road's
            SourceDragged::Began => Some(true),
            SourceDragged::Moved(m) => Some(self.moved(hc, m)),
            SourceDragged::Released(r) => Some(self.released(r)),
        }
    }
}

#[cfg(test)]
mod striasourcedrag_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    /// The synth fixture with B loaded for video and audio, marked 1..3.
    fn loaded() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.state.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        f.state.source.as_mut().unwrap().marks = (Some(1), Some(3));
        f
    }

    fn laid(tl: &Timeline, at: i64, mode: Mode) -> Timeline {
        let c = Clip::new(SourceId(1), 1, 3, at);
        tl.place(0, c, mode).unwrap().place(1, c, mode).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// One Surface: a press in the preview band dragged onto V1 at tick 15 overwrites B 1..3 there on V1 and A1 at the
    /// release, in one undo step; nothing is committed while the pointer moves.
    #[test]
    fn striasourcedrag_preview_band_drop_overwrites() {
        let mut f = loaded();
        let tl0 = f.state.timeline.clone();
        let l = f.layout();
        assert!(10 < l.ruler_y, "the press is in the preview band");
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        let (x, y) = l.point(0, 15);
        assert!(f.on(&SMessage::BrowserMouseMove(x, y, 0)));
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0));
        assert!(f.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, laid(&tl0, 15, Mode::Overwrite));
        assert_eq!((f.state.undo_depth(), f.dragging().is_none()), (1, true));
    }

    /// Shift at the press is Insert; with nothing loaded a press in the preview band begins no drag, as before.
    #[test]
    fn striasourcedrag_shift_inserts_and_unloaded_is_unchanged() {
        let mut f = loaded();
        let tl0 = f.state.timeline.clone();
        let l = f.layout();
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_SHIFT | bandy::MOD_ALT, surface: 0 }));
        let (x, y) = l.point(1, 15);
        f.on(&SMessage::BrowserMouseMove(x, y, 0));
        assert!(f.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }));
        assert_eq!(f.state.timeline, laid(&tl0, 15, Mode::Insert));
        assert!(f.verb("unload"));
        f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: 0, surface: 0 });
        assert!(f.dragging().is_none(), "no source loaded: no drag");
    }

    /// Split: the preview Surface's press, move and release (its implicit grab) drop onto the tracks Surface below it;
    /// with nothing loaded the preview Surface's press is dropped, as before.
    #[test]
    fn striasourcedrag_split_preview_surface_drop() {
        let mut f = loaded().on_surfaces(0, 1);
        let tl0 = f.state.timeline.clone();
        let ph = f.split().unwrap().preview_canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 15);
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        assert!(f.on(&SMessage::BrowserMouseMove(x, yt + ph, 0)));
        assert_eq!(f.pointer(), Some((x, yt + ph)), "the raw Surface pixels");
        assert!(f.on(&SMessage::BrowserButton { down: false, x, y: yt + ph, mods: 0, surface: 0 }));
        assert_eq!(f.state.timeline, laid(&tl0, 15, Mode::Overwrite));
        assert_eq!(f.state.undo_depth(), 1);
        assert!(f.verb("unload"));
        assert!(!f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: 0, surface: 0 }));
        assert!(f.dragging().is_none());
    }
}

// ---- STRIAPANAUTOWRITE (LEDGER SR9084): the pan reading at the playhead (named tail block) ----
// The pan words' and the pan drag's note read the pan the selected clip SHOWS at the playhead (`Clip::pan_at`: its curve
// when keyed, else its static pan) through SR897's [`pan_line`], with ` keys <n>` after it on a keyed clip.
// ---- STRIAEXPORTRANGE (LEDGER SR9075): export marker / export markers as export-queue entries (named tail block) ----
// `export marker [<dir>] [fmt] [audio]` exports the range of the marker at or before the playhead (SR9052's
// `Timeline::marker_before`; its range `at..min(at + len, end)`) and `export markers [..]` every ranged marker in tick
// order, each as ONE `export_or_queue` call (SR881's road: idle starts at once, running queues with the snapshot), so
// export-skip / export-clear / export-list / Esc / the waiting note / the witness `queued` all apply unchanged. An entry
// is named by its marker through its directory `<dir>/<safe name>` (`export_safe_name`): export-list reads `M1 png ticks
// 12..20`, the result line ends `-> <dir>/M1`. The dir / format grammar is `export`'s own, lifted once into
// `Face::export_args` (the `export` verb calls it). Face words: no commit, no undo step, no dirty document. Refusals are
// `last_error` and queue nothing (`export markers` is all-or-nothing against `EXPORT_QUEUE_MAX`); the success is the note.
// Owed: NLE-EXPORT-RANGE-QUEUE-NAME (the result line is named by the dir, no `M1:` prefix), NLE-EXPORT-RANGE-QUEUE-KERNEL.
/// STRIAEXPORTRANGE (SR9075): a marker's name as one directory component: every char outside `[A-Za-z0-9_-]` becomes
/// `_` (an empty name is `_`), so no name climbs out of the export directory.
fn export_safe_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() { "_".to_string() } else { s }
}
impl Face {
    /// STRIAEXPORTWORDS (SR1419): the directory of a parsed choice (`Choice::dir`, the face's directory word): none = the default
    /// directory `<document's dir>/<stem>-export`. Refused: no directory and no document path.
    pub(super) fn export_dir(&self, dir: Option<&str>) -> Result<std::path::PathBuf, String> {
        match (dir, &self.doc_path) {
            (Some(d), _) => Ok(std::path::PathBuf::from(d)),
            (None, Some(p)) => Ok(p.with_file_name(format!("{}-export", p.file_stem().and_then(|s| s.to_str()).unwrap_or("untitled")))),
            (None, None) => Err("no directory (no document path)".into()),
        }
    }
    /// STRIAEXPORTWORDS (SR1419): the range a choice exports: `range IN..OUT` its ticks or timecodes (the CLI's `--range` rule,
    /// [`export_core::words::range_ticks`]), else `--all` the whole timeline, else the marked range.
    pub(super) fn choice_range(&self, c: &export_core::words::Choice) -> Result<Option<std::ops::Range<i64>>, String> {
        match (&c.range, c.all) {
            (Some(r), _) => export_core::words::range_ticks(r, self.state.timeline.fps()).map(|(a, b)| Some(a..b)).map_err(|e| format!("range {r}: {e}")),
            (None, true) => Ok(None),
            (None, false) => Ok(self.export_range()),
        }
    }
    /// The ranged markers' entries in tick order, `(name, safe name, at..min(at + len, end))`, and how many ranged markers
    /// lie past the timeline's end (an empty range: skipped).
    pub(super) fn export_marker_ranges(&self) -> (Vec<(String, String, std::ops::Range<i64>)>, usize) {
        let end = self.state.timeline.end();
        let (mut v, mut past) = (Vec::new(), 0);
        for m in self.state.timeline.markers.iter().filter(|m| m.len > 0) {
            let r = m.at..(m.at + m.len).min(end);
            if r.is_empty() {
                past += 1;
            } else {
                v.push((m.name.clone(), export_safe_name(&m.name), r));
            }
        }
        (v, past)
    }
    /// The `export marker` / `export markers` words (before `export` takes them); `None` for any other word.
    pub(super) fn export_marker_verb(&mut self, v: &str) -> Option<bool> {
        let mut words = v.split_whitespace();
        if words.next() != Some("export") {
            return None;
        }
        let all = match words.next() {
            Some("marker") => false,
            Some("markers") => true,
            _ => return None,
        };
        let word = if all { "export markers" } else { "export marker" };
        let args: Vec<&str> = words.collect(); // STRIAEXPORTWORDS (SR1419): read by THE parse below
        let ph = self.state.playhead;
        let (list, past) = if all {
            let (list, past) = self.export_marker_ranges();
            if list.is_empty() {
                self.notes.error = Some(format!("{word}: no ranged marker"));
                return Some(true);
            }
            if let Some((_, safe, _)) = list.iter().enumerate().find(|(i, e)| list[..*i].iter().any(|p| p.1 == e.1)).map(|(_, e)| e) {
                self.notes.error = Some(format!("{word}: two markers named {safe}"));
                return Some(true);
            }
            (list, past)
        } else {
            let end = self.state.timeline.end();
            let Some(m) = self.state.timeline.marker_before(ph).cloned() else {
                self.notes.error = Some(format!("{word}: no marker at or before {}", self.marker_tc(ph)));
                return Some(true);
            };
            let r = m.at..(m.at + m.len).min(end);
            if m.len == 0 {
                self.notes.error = Some(format!("{word}: {} is a point marker (no range)", m.name));
                return Some(true);
            }
            if r.is_empty() {
                self.notes.error = Some(format!("{word}: {}'s range {}..{} is past the timeline's end {end}", m.name, m.at, m.at + m.len));
                return Some(true);
            }
            (vec![(m.name.clone(), export_safe_name(&m.name), r)], 0)
        };
        let room = EXPORT_QUEUE_MAX.saturating_sub(self.export_queue.len()) + usize::from(self.export.is_none());
        if list.len() > room {
            let (d, t) = self.export_progress().unwrap_or((0, 0));
            self.notes.error = Some(if all { format!("{word}: {} ranges, room for {room}", list.len()) } else { format!("{word}: busy ({d}/{t})") });
            return Some(true);
        }
        let c = match export_core::words::parse(&args, self.presets, Road::Face, None) { // STRIAEXPORTWORDS (SR1419): THE table's one parse (no picked preset: a marker export's words are its own)
            Ok(c) => c,
            Err(e) => {
                self.notes.error = Some(format!("{word}: {e}"));
                return Some(true);
            }
        };
        let base = match self.export_dir(c.dir.as_deref()) {
            Ok(d) => d,
            Err(e) => {
                self.notes.error = Some(format!("{word}: {e}"));
                return Some(true);
            }
        };
        let mut started = None;
        for (i, (name, safe, r)) in list.iter().enumerate() {
            let dir = base.join(safe);
            let idle = self.export.is_none();
            if let Err(e) = self.export_or_queue(&dir, c.video, Some(r.clone()), c.audio, (c.h264.clone(), c.scale), ExportPlan::of(&c)) {
                self.notes.error = Some(if all { format!("{word}: {safe}: {e} ({i} queued before it)") } else { format!("{word}: {e}") });
                return Some(true);
            }
            self.tag_marker(idle, name); if idle { // STRIAEXPORTNAMES (SR9124): the entry carries the marker's real name (file tail)
                started = Some(dir); self.mark_named(&Ok(())); // STRIAEXPORTRANGEBAND (SR9099): a lone marker entry started idle is named on the running row (file tail)
            }
        }
        if self.notes.error.as_deref().is_some_and(|l| l.starts_with("export: queued")) {
            self.notes.error = None; // SR881's `export: queued (<n> waiting)`: the note below says it
        }
        let n = self.export_queue.len();
        self.notes.set(Some(if all {
            let names: Vec<&str> = list.iter().map(|e| e.0.as_str()).collect();
            let skipped = if past > 0 { format!(", {past} past the end skipped") } else { String::new() };
            format!("{word}: {} entries ({}){skipped}", list.len(), names.join(", "))
        } else {
            let (name, _, r) = &list[0];
            match &started {
                Some(d) => format!("{word}: {name} ticks {}..{} started -> {}", r.start, r.end, d.display()),
                None => format!("{word}: {name} ticks {}..{} queued ({n} waiting)", r.start, r.end),
            }
        }));
        Some(true)
    }
}
// ---- STRIAPROXYWATCH (LEDGER SR9079): one sources generation; a reload releases and re-takes the shared sources, a job's result from before it is dropped (named tail block) ----
// SR9026's reload (`watch_sources`) reopens a reel through `Arc::get_mut` on the face's `Arc<Sources>`, so it runs only while
// no other clone lives. Two holes: SR997's decode worker held a clone for the face's whole life (a served face never
// reloaded), and a job whose thread had ended but was not yet joined let the reload through and then landed a result made
// from the OLD media (a proxy attached onto the new media, a head or a peak table cached for it). RULES:
// * GENERATION: `Face.sources_gen` moves once per reel reloaded; `Face.reloaded` keeps each source's last reload generation.
//   A job records `sources_gen` when it takes its clone; its result is STALE when its source (or, for a reader over the
//   whole timeline, any source: `None`) reloaded at a later generation (`stale_in`, the one rule; `Face::sources_stale`).
// * WORKER: `Bg` keeps no lifelong clone. `wave_fill` (every paint, before `Thumbs::fill`) parks a lease (`bg_lease`: the
//   clone and the generation) on it; each `BgJob` carries its own clone of the lease, dropped by the worker before its
//   result is sent; `watch_sources` and the sequence sites (seq_import / seq_relink / seq_follow, SR9925) release the lease (`bg_release`) before their `Arc::get_mut`. A job in flight still holds
//   its clone, so the reload waits (the note) and the next acting input retries: it never blocks. `drain_bg` drops a stale
//   head or table with its placeholder, so the face asks again at the reload's generation.
// * PROXY: `finish_proxy` asks `proxy_stale` first: a stale job attaches nothing; not cancelled, its reel goes to the front of
//   SR915's `proxy_queue` (`proxy: <reel>: built before the reel reloaded; rebuilds`, then SR882's one `proxy_start`).
// No lock: the generation is the face thread's own field, read at the clone and at the landing on that thread. Owed:
// NLE-PROXY-WATCH-WORKER-SCAN (the normalize and loudness scans record `sources_gen` at their clone and their ticks drop a
// stale result through `sources_stale`), NLE-PROXY-WATCH-EXPORT (an export started before a reload finishes on the old media),
// NLE-PROXY-WATCH-CACHE (a reloaded source's heads and table cached BEFORE the reload stay until evicted).

/// STRIAPROXYWATCH (LEDGER SR9079): a result taken at generation `sgen` is stale when `src` (any source: `None`) reloaded later.
pub(super) fn stale_in(reloaded: &[(timeline_core::SourceId, u64)], src: Option<timeline_core::SourceId>, sgen: u64) -> bool {
    reloaded.iter().any(|(s, g)| *g > sgen && src.is_none_or(|x| x == *s))
}

impl Face {
    /// STRIAPROXYWATCH (LEDGER SR9079): a job's result taken at `sgen` is stale ([`stale_in`] over this face's reloads).
    pub(super) fn sources_stale(&self, src: Option<timeline_core::SourceId>, sgen: u64) -> bool {
        stale_in(&self.reloaded, src, sgen)
    }
    /// STRIAPROXYWATCH (LEDGER SR9079): park the sources' clone and generation on the decode worker (none: nothing).
    pub(super) fn bg_lease(&mut self) {
        if self.peaks.thumbs.bg.is_some() {
            let lease = (Arc::clone(&self.sources), self.sources_gen);
            if let Some(bg) = self.peaks.thumbs.bg.as_mut() {
                bg.lease = Some(lease);
            }
        }
    }
    /// STRIAPROXYWATCH (LEDGER SR9079): drop the decode worker's parked clone (the reload's `Arc::get_mut` needs it gone).
    pub(super) fn bg_release(&mut self) {
        if let Some(bg) = self.peaks.thumbs.bg.as_mut() {
            bg.lease = None;
        }
    }
    /// STRIAPROXYWATCH (LEDGER SR9079): a proxy job cloned before its reel reloaded: joined and discarded (true); not
    /// cancelled, its reel rebuilds first on SR915's queue. A current job: false (`finish_proxy` attaches it).
    pub(super) fn proxy_stale(&mut self, j: &mut ProxyJob) -> bool {
        if !self.sources_stale(Some(j.src), j.sgen) {
            return false;
        }
        let _ = j.handle.take().map(|h| h.join());
        if j.cancel.load(Relaxed) {
            self.notes.error = Some(format!("proxy: {}: cancelled (the reel reloaded)", j.reel));
        } else {
            self.notes.error = Some(format!("proxy: {}: built before the reel reloaded; rebuilds", j.reel));
            self.proxy_queue.insert(0, (j.src, j.reel.clone()));
        }
        self.proxy_next();
        true
    }
}
// ---- STRIASTACKTOOL (LEDGER SR9093): the message row names the layer count under the playhead (named tail block) ----
// NLE-STACK-FACE. When the playhead's video step carries a stack ([`timeline_core::schedule::Step::layers`] above two),
// `message_text` reads `stack: <n> layers` after `last_error`, the note and the export job line, before the reel line.
// View-only: no commit, no dirty, no undo; two layers or fewer (or a timeline that does not schedule) say nothing, so every
// golden and every message line is unchanged. One one-tick `schedule::schedule` per call (owed NLE-STACK-FACE-CACHE).

impl Face {
    /// STRIASTACKTOOL: `stack: <n> layers` when the step at the playhead shows more than two video layers, else `None`.
    pub fn stack_note(&self) -> Option<String> {
        let ph = self.state.playhead;
        timeline_core::face::stack_note(ph, || self.stack_paint.unwrap_or_else(|| timeline_core::schedule::stack_step(&self.state.timeline, ph, &*self.sources))) // STRIAFACEHISTORY (LEDGER SR1318): the rule is timeline_core::face's stack_note; STRIASTACKINDEX (SR9173): a stack the real index refuses is named; STRIAKSTACKPAINT (SR9143): the paint's one step (file tail)
    }
}

// ---- STRIAGAINENVDRAG (LEDGER SR9082): the envelope drag's press and its note (named tail block) ----
// A press with no Shift / Ctrl / Cmd on the selected audio clip's painted envelope begins timeline_core's envelope drag
// (`Drag::begin_gain_env` through `Drag::begin_grab`, STRIAKGAINENV SR9111, before `begin_with`); the release's generic `Drag::finish` is its ONE
// `set_selected_gain_env`, `Drag::shown` its preview. After the commit the NOTE reads `env: <db_words> at <tick>, <n> points`
// (the landed point's offset and timeline tick, the point count); a refusal stays `drag: <EditError>` on `last_error`.
// ---- STRIANORMALIZELUFSMORE (LEDGER SR9086): Esc cancels the clip measure, its progress line, and normalize over a selection in one undo step (named tail block) ----
// The `normalize lufs` scan now carries SR903's `LoudnessWatch` (one per clip, all sharing ONE cancel flag): Esc's
// `cancel` sets the flag (`RenderSink::stop` reads it before the next step's decode), the join names it `cancelled` by
// the job's own flag (the timeline unmoved), and `serve`'s clock puts `normalize: measuring <done>/<total>` on the
// message row while it runs. Two or more selected AUDIO clips (`EditorState.set`; video clips skipped) are each
// measured alone (`loudness_clip`, or SR878's exact peak through `peak_mix` for the dBFS word), each gain by THE rule
// (`normalize_lufs_gain_cdb` / `normalize_gain_cdb`), and all set by timeline_core's `EditorState::set_gains`: one
// commit, one undo step; a silent clip keeps its gain. The peak scan is watched too since SR9120 (`peak_mix_watched`).

/// STRIANORMALIZELUFSMORE (SR9086): what a normalize scan measures: every clip of the run (re-checked at the join) and,
/// for a served measure, one SR903 watch per clip sharing ONE cancel flag (SR9120: a served peak scan too).
pub(super) struct LufsRun {
    cancel: Arc<AtomicBool>,
    pub(super) watches: Vec<crate::nle::LoudnessWatch>,
    pub(super) clips: Vec<((usize, usize), Clip)>,
    pub(super) total: u64,
    shown: String,
}

impl LufsRun {
    /// A run over `clips`; `watched` gives each clip a watch over its own ticks (clip_alone's range).
    pub(super) fn new(clips: &[((usize, usize), Clip)], watched: bool) -> LufsRun {
        let cancel = Arc::new(AtomicBool::new(false));
        let watches = if watched { clips.iter().map(|(_, c)| crate::nle::LoudnessWatch { start: c.at, done: Arc::new(AtomicU64::new(0)), cancel: Arc::clone(&cancel) }).collect() } else { Vec::new() };
        let total = clips.iter().map(|(_, c)| (c.end() - c.at).max(0) as u64).sum();
        LufsRun { cancel, watches, clips: clips.to_vec(), total, shown: String::new() }
    }
    /// True once Esc (or `cancel`) asked the run to stop.
    pub(super) fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
    /// The ticks measured so far over every clip (each clamped to its clip's ticks).
    pub(super) fn done(&self) -> u64 {
        self.watches.iter().zip(&self.clips).map(|(w, (_, c))| w.done.load(Relaxed).min((c.end() - c.at).max(0) as u64)).sum()
    }
    /// True when every clip of the run still stands where it was measured.
    fn stands(&self, tl: &Timeline) -> bool {
        self.clips.iter().all(|&((t, i), c)| tl.tracks.get(t).and_then(|tr| tr.clips.get(i)) == Some(&c))
    }
}

/// STRIANORMALIZELUFSMORE (SR9086): `normalize: measuring <ticks done>/<total>` (done clamped to the total).
pub fn normalize_progress_line(done: u64, total: u64) -> String {
    format!("normalize: {NORMALIZE_SCANNING} {}/{total}", done.min(total))
}

impl Face {
    /// Esc's arm for a running loudness or peak measure: set its cancel flag; false when no watched run is running.
    pub fn cancel_normalize(&mut self) -> bool {
        let Some(run) = self.scan.job.as_ref().and_then(|j| j.lufs.as_ref()).filter(|r| !r.watches.is_empty()) else { return false };
        run.cancel.store(true, Relaxed);
        true
    }
    /// The running loudness measure's count on the message row ([`normalize_progress_line`]); true (a repaint) only
    /// when the line moved since the last one put up. A cancelled run shows nothing more until its join.
    pub fn normalize_progress(&mut self) -> bool {
        let Some(run) = self.scan.job.as_mut().and_then(|j| j.lufs.as_mut()).filter(|r| !r.watches.is_empty()) else { return false };
        if run.cancelled() {
            return false;
        }
        let line = run.line(); // STRIANORMALIZEGATE (SR9146): the gate's second pass counts as pass 2 of 2 (file tail)
        if line == run.shown {
            return false;
        }
        run.shown = line.clone();
        self.track_gain_note(Some(line)); // STRIAFACENOTEJOBS (SR10033): a progress line is the face note (file tail)
        true
    }
    /// The selected audio clips (`EditorState.set`, video clips skipped) when there are two or more; else `None`.
    fn normalize_set(&self) -> Option<Vec<((usize, usize), Clip)>> {
        let tl = &self.state.timeline;
        let clips: Vec<((usize, usize), Clip)> = self.state.set.iter().filter(|&&(t, _)| tl.tracks.get(t).map(|tr| tr.kind) == Some(Kind::Audio)).filter_map(|&(t, i)| Some(((t, i), *tl.tracks.get(t)?.clips.get(i)?))).collect();
        (clips.len() >= 2).then_some(clips)
    }
    /// `normalize lufs` over a selection: `None` unless two or more audio clips are selected; else measured here
    /// (unserved) or on one thread clip by clip (served: `measuring`, `busy` while a scan runs).
    pub(super) fn normalize_lufs_many(&mut self, target: i32) -> Option<Result<String, String>> {
        let clips = self.normalize_set()?;
        if !self.scan.thread { let _ = self.scan_see("normalize", self.sources_gen, &[]); // STRIAWITNESSWAIT (SR9222): a synchronous measure reads at the current generation: a fresh verdict (file tail)
            let mut rs = Vec::with_capacity(clips.len());
            for &((t, i), _) in &clips {
                match normalize_lufs_read(&self.state.timeline, t, i, &self.sources, None, target) { // STRIANORMALIZEPEAKCANCEL (SR9120): a second pass near the gate (file tail)
                    Ok(r) => rs.push(r),
                    Err(e) => return Some(Err(e.to_string())),
                }
            }
            let run = LufsRun::new(&clips, false);
            return Some(self.normalize_lufs_many_finish(Some(&run), rs, target));
        }
        if self.scan.job.is_some() {
            return Some(Err("busy".to_string()));
        }
        let (track, index) = self.state.selection?;
        let c = self.state.selected()?;
        let run = LufsRun::new(&clips, true);
        let (tl, sources, ws) = (self.state.timeline.clone(), self.sources.clone(), run.watches.clone());
        let at: Vec<(usize, usize)> = clips.iter().map(|&(p, _)| p).collect();
        let handle = std::thread::spawn(move || -> Result<Option<NormalizeRead>, String> {
            let mut rs = Vec::with_capacity(at.len());
            for (&(t, i), w) in at.iter().zip(ws) {
                if w.cancel.load(Relaxed) {
                    rs.push(None);
                    continue;
                }
                rs.push(normalize_lufs_read(&tl, t, i, &sources, Some(w), target).map_err(|e| e.to_string())?); // STRIANORMALIZEPEAKCANCEL (SR9120): a second pass near the gate (file tail)
            }
            Ok(Some(NormalizeRead::LufsMany(rs)))
        });
        self.scan.job = Some(NormalizeJob { track, index, clip: c, target, os: 0, lufs: Some(run), handle, sgen: self.sources_gen });
        Some(Ok(NORMALIZE_SCANNING.to_string())) // STRIAFACENOTEJOBS (SR10033): `measuring` is a progress line, the face note
    }
    /// The dBFS `normalize` over a selection (NLE-NORMALIZE-PEAK-MULTI): `None` unless two or more audio clips are
    /// selected; each clip's own exact peak at the mix's rate (SR9035's `peak_mix`, `os` SR963's oversampling).
    pub(super) fn normalize_peak_many(&mut self, target: i32, os: u32) -> Option<Result<String, String>> {
        let clips = self.normalize_set()?;
        let tb = self.state.timeline.tb;
        let spans: Vec<(timeline_core::SourceId, std::ops::Range<i64>)> = clips.iter().map(|(_, c)| (c.src, crate::nle::played_ns(tb, c))).collect(); // STRIANORMALIZERATE (SR10136): each clip over the span the mix plays (nle.rs tail)
        if !self.scan.thread { let _ = self.scan_see("normalize", self.sources_gen, &[]); // STRIAWITNESSWAIT (SR9222): a synchronous measure reads at the current generation: a fresh verdict (file tail)
            let mut ps = Vec::with_capacity(spans.len());
            for (src, ns) in &spans {
                match crate::nle::peak_mix(&self.sources, *src, ns.clone(), os) {
                    Ok(p) => ps.push(p),
                    Err(e) => return Some(Err(e.to_string())),
                }
            }
            let run = LufsRun::new(&clips, false);
            return Some(self.normalize_peak_many_finish(Some(&run), ps, target, os));
        }
        if self.scan.job.is_some() {
            return Some(Err("busy".to_string()));
        }
        let (track, index) = self.state.selection?;
        let c = self.state.selected()?;
        let sources = self.sources.clone(); let run = LufsRun::new(&clips, true); let ws = run.watches.clone(); let ticks: Vec<u64> = clips.iter().map(|(_, c)| (c.end() - c.at).max(0) as u64).collect(); // STRIANORMALIZEPEAKCANCEL (SR9120): the selection's peak scan is a watched run (file tail)
        let handle = std::thread::spawn(move || -> Result<Option<NormalizeRead>, String> {
            let mut ps = Vec::with_capacity(spans.len());
            for ((src, ns), (w, span)) in spans.into_iter().zip(ws.into_iter().zip(ticks)) { if w.cancel.load(Relaxed) { ps.push(None); continue; } // STRIANORMALIZEPEAKCANCEL (SR9120): a cancelled run measures no more clips (file tail)
                ps.push(crate::nle::peak_mix_watched(&sources, src, ns, os, Some((&w, span))).map_err(|e| e.to_string())?); // STRIANORMALIZEPEAKCANCEL (SR9120): watched (file tail)
            }
            Ok(Some(NormalizeRead::PeakMany(ps)))
        });
        self.scan.job = Some(NormalizeJob { track, index, clip: c, target, os, lufs: Some(run), handle, sgen: self.sources_gen }); // STRIANORMALIZEPEAKCANCEL (SR9120): the watched run rides the job (file tail)
        Some(Ok(NORMALIZE_SCANNING.to_string()))
    }
    /// A selection's loudness readings (the run's order) to gains by [`normalize_lufs_gain_cdb`], set in one commit.
    pub(super) fn normalize_lufs_many_finish(&mut self, run: Option<&LufsRun>, rs: Vec<Option<crate::nle::LoudnessReading>>, target: i32) -> Result<String, String> {
        let gains = rs.into_iter().map(|r| r.and_then(|r| normalize_lufs_gain_cdb(&r, target))).collect();
        self.normalize_set_finish(run, gains, "lufs")
    }
    /// A selection's peaks (the run's order) to gains by [`normalize_gain_cdb`], set in one commit.
    pub(super) fn normalize_peak_many_finish(&mut self, run: Option<&LufsRun>, ps: Vec<Option<f32>>, target: i32, os: u32) -> Result<String, String> {
        let gains = ps.into_iter().map(|p| p.and_then(|p| normalize_gain_cdb(p, target)).map(|g| (g, false))).collect();
        self.normalize_set_finish(run, gains, if os > 1 { "true peak" } else { "peak" })
    }
    /// Set each measurable clip's gain through `EditorState::set_gains` (ONE commit, one undo step; a silent clip
    /// keeps its gain) and the line `<what> <n> clips -> gains <g1>, <g2>, ...[ (<k> true-peak bound)][ (<s> silent)]`;
    /// `the selection moved` when any clip of the run no longer stands, `silent clip` when none is measurable.
    fn normalize_set_finish(&mut self, run: Option<&LufsRun>, gains: Vec<Option<(i32, bool)>>, what: &str) -> Result<String, String> {
        let run = run.ok_or_else(|| "scan failed".to_string())?;
        if !run.stands(&self.state.timeline) {
            return Err("the selection moved".to_string());
        }
        let set: Vec<((usize, usize), i32)> = run.clips.iter().zip(&gains).filter_map(|(&(p, _), g)| (*g).map(|(cdb, _)| (p, cdb))).collect();
        if set.is_empty() {
            return Err("silent clip".to_string());
        }
        self.state.set_gains(&set).map_err(|e| e.to_string())?;
        let bound = gains.iter().flatten().filter(|g| g.1).count();
        let silent = gains.len() - set.len();
        let words: Vec<String> = set.iter().map(|&(_, g)| db_words(g)).collect();
        let mut line = format!("{what} {} clips -> gains {}", gains.len(), words.join(", "));
        if bound > 0 {
            line.push_str(&format!(" ({bound} true-peak bound)"));
        }
        if silent > 0 {
            line.push_str(&format!(" ({silent} silent)"));
        }
        Ok(line)
    }
}

// ---- STRIAPACETAIL (LEDGER SR9087): NLEPLAY-SYNC-PACE-TAIL + NLEPLAY-PACE-STILLMEM, the paced queue at the end, across a rate change, held small (named tail block) ----
// At the timeline's end the render cursor stops while the presented playhead is still behind: a DRAIN tick (no render, no
// push, no flush) feeds the parent's AudioClock (`sync_mark`) and re-enters the parent's `pace` with the queue's last entry
// handed back as `pending`, so the ONE decide loop shows the head the clock reached; the queue empty, play stops at the end as
// before; more than 2 * PACE_HOLD drain ticks (a stalled device) stop as before. A shuttle or reverse tick clears the queue; a
// forward shuttle with stills queued starts one frame after the presented tick (the ring flushed by `play_tick`'s jump test).
// Stills left in the queue after a tick are sampled down to the preview's letterboxed box (never up), which paints the same
// bytes; `Face::still_is_sampled` says when the shown still is one of them. Wire: `[STRIA] :: nle play pace tail ticks= left=`.
// FOLD RULE: a full-size reader of `Face::still()` (SR830's frame export) re-renders through `preview` at the playhead when
// `still_is_sampled()` is true. Owed: NLEPLAY-PACE-GAP (a gap tick's `NoSize` render clears the queue mid-run).

/// STRIAPACETAIL (SR9087): `s` at the size `view::Canvas::blit_fit` paints it at in a `bw` x `bh` box (`SizePolicy::
/// Letterbox`'s placed rect); `None` when nothing is sized or the placed rect is not smaller than `s` (a sampled still is
/// never sampled twice). RESAMPLE-AREA (LEDGER SR1413): the preview's fit, `view::fit_area` (area up to its live bound,
/// nearest above; was nearest always).
fn pace_small(s: &Still, bw: u32, bh: u32) -> Option<Still> {
    view::fit_area(s, bw, bh)
}

impl Face {
    /// STRIAPACETAIL (SR9087): a forward tick that hit the timeline's end at render cursor `at`: while stills are queued and the
    /// clock lives, the parent's `pace` shows the head the clock reached (or holds); true when this was a drain tick. False
    /// (play stops as before) when the queue is empty, the clock is gone or the drain ran past 2 * PACE_HOLD ticks.
    pub(super) fn pace_tail(&mut self, at: i64) -> bool {
        let pace = &self.play.pace;
        if pace.queue.is_empty() || pace.tail >= 2 * PACE_HOLD {
            if pace.tail > 0 {
                log::info!("[STRIA] :: nle play pace tail ticks={} left={}", pace.tail, pace.queue.len());
            }
            return false;
        }
        self.sync_mark(at);
        if self.play.sync.clock.is_none() {
            return false;
        }
        self.play.pace.tail += 1;
        let Some((t, e, s)) = self.play.pace.queue.pop_back() else { return false };
        self.play.pace.next = Some(t);
        (self.play.shown, self.play.pending) = (Some(t), Some((t, s)));
        self.pace(e);
        true
    }
    /// STRIAPACETAIL (SR9087): at the top of a played tick at a rate other than 1x: the pace queue and the presented tick are
    /// dropped; a forward shuttle with stills still queued first moves the playhead to one frame after the presented tick and
    /// forgets `shown`, so the run starts from what was seen and `play_tick` flushes the ring (its render cursor is ahead).
    pub(super) fn pace_clear(&mut self) {
        let (queued, on) = (!self.play.pace.queue.is_empty(), self.play.pace.on);
        if self.rate == 1 || (!queued && on.is_none()) {
            return;
        }
        if let Some((t, e)) = on {
            if self.rate > 1 && queued && self.play.shown == Some(t) {
                self.state.seek(e);
                self.play.shown = None;
            }
        }
        let pace = &mut self.play.pace;
        pace.queue.clear();
        (pace.next, pace.on, pace.fresh) = (None, None, true);
    }
    /// STRIAPACETAIL (SR9087): after a rendered forward tick's `pace`: the drain count restarts, and every still left in the
    /// queue is sampled down to the preview's box (`pace_small`), its tick and size kept for `still_is_sampled`.
    pub(super) fn pace_queued(&mut self) {
        let shown = self.play.shown;
        let pace = &mut self.play.pace;
        pace.tail = 0;
        let (small, queue) = (&mut pace.small, &pace.queue);
        small.retain(|&(t, _, _)| Some(t) == shown || queue.iter().any(|q| q.0 == t));
        if pace.queue.is_empty() {
            return;
        }
        let role = if self.split.is_some() { Role::Preview } else { Role::Whole };
        let l = self.layout_for(role).with_message(self.labels.is_some());
        let pace = &mut self.play.pace;
        for q in pace.queue.iter_mut() {
            if let Some(s) = q.2.as_ref().and_then(|s| pace_small(s, l.w, l.preview_h)) {
                pace.small.push((q.0, s.width, s.height));
                q.2 = Some(s);
            }
        }
    }
    /// STRIAPACETAIL (SR9087): true when the still the face shows ([`Face::still`]) is a queued still sampled down to the
    /// preview's size (it paints the same bytes); a full-size reader re-renders through [`preview`] at the playhead then.
    pub fn still_is_sampled(&self) -> bool {
        let ph = self.state.playhead;
        self.still.as_ref().is_some_and(|s| self.play.pace.small.iter().any(|&(t, w, h)| t == ph && (w, h) == (s.width, s.height)))
    }
}

#[cfg(test)]
mod striapacetail_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::SYNTH_RATE;
    use std::sync::{Arc, Mutex};

    /// The tests' device: takes every sample; `consumed` lags what was pushed by the shared `lag` frames.
    struct Out {
        pushed: u64,
        lag: Arc<Mutex<u64>>,
    }
    impl AudioOut for Out {
        fn push(&mut self, stereo: &[f32]) -> usize {
            self.pushed += (stereo.len() / 2) as u64;
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.pushed.saturating_sub(*self.lag.lock().unwrap())
        }
    }

    fn face(lag: u64, canvas: (u32, u32)) -> (Face, Arc<Mutex<u64>>) {
        let (tl, src) = synth_fixture();
        let lag = Arc::new(Mutex::new(lag));
        let out = Out { pushed: 0, lag: lag.clone() };
        (Face::new(EditorState::new(tl), src, canvas, PixelOrder::Rgba, false).with_audio(Box::new(out), SYNTH_RATE), lag)
    }

    /// Play from tick 25 (off the fixture's gap) with the device `lag` frames behind and tick `n` times.
    fn played(lag: u64, canvas: (u32, u32), n: usize) -> (Face, Arc<Mutex<u64>>) {
        let (mut f, l) = face(lag, canvas);
        f.state.seek(25);
        f.verb("play");
        for _ in 0..n {
            f.tick();
        }
        (f, l)
    }

    /// STRIAPACETAIL M3: three frames behind, the render reaches the end (35) with 32..34 queued: each drain tick shows the
    /// next frame as the device plays out, nothing more is pushed, and the tick after the last stops at the end.
    #[test]
    fn striapacetail_tail_drains() {
        let (mut f, lag) = played(5760, (320, 160), 10);
        assert_eq!(f.state.playhead, 31);
        let pushed = f.played().pushed;
        assert!(f.tick());
        assert_eq!(f.state.playhead, 32);
        *lag.lock().unwrap() = 3840;
        assert!(f.tick());
        assert_eq!(f.state.playhead, 33);
        *lag.lock().unwrap() = 1920;
        assert!(f.tick());
        assert_eq!(f.state.playhead, 34);
        assert_eq!(f.played().pushed, pushed, "a drain tick renders and pushes nothing");
        assert!(f.playing);
        assert!(f.tick());
        assert!(!f.playing);
        assert_eq!(f.state.playhead, 35);
    }

    /// STRIAPACETAIL M3: a stalled device at the end: 2 * PACE_HOLD drain ticks hold the picture (no repaint), then play
    /// stops at the end as before.
    #[test]
    fn striapacetail_tail_bounded() {
        let (mut f, _) = played(u64::MAX, (320, 160), 10);
        assert_eq!(f.state.playhead, 25);
        for n in 0..2 * PACE_HOLD {
            assert!(!f.tick(), "drain tick {n} holds");
            assert_eq!(f.state.playhead, 25);
        }
        assert!(f.tick());
        assert!(!f.playing);
        assert_eq!(f.state.playhead, 35);
    }

    /// STRIAPACETAIL M3: reverse while 26..28 are queued behind the shown 25: the queue is dropped and the reverse tick
    /// steps back from the frame that was seen.
    #[test]
    fn striapacetail_reverse_clears() {
        let (mut f, _) = played(5760, (320, 160), 4);
        assert_eq!((f.state.playhead, f.play.pace.queue.len()), (25, 3));
        assert!(f.on(&SMessage::BrowserText("j".into())));
        assert_eq!(f.rate, -1);
        assert!(f.tick());
        assert!(f.play.pace.queue.is_empty());
        assert!(f.play.pace.on.is_none());
        assert_eq!(f.state.playhead, 24);
    }

    /// STRIAPACETAIL M3: a 2x shuttle while 26..28 are queued behind the shown 25 starts at 26 (not at the render cursor,
    /// 29), the queue dropped; the next tick steps two frames.
    #[test]
    fn striapacetail_shuttle_from_shown() {
        let (mut f, _) = played(5760, (320, 160), 4);
        assert_eq!(f.state.playhead, 25);
        assert!(f.on(&SMessage::BrowserText("l".into())));
        assert_eq!(f.rate, 2);
        assert!(f.tick());
        assert_eq!(f.state.playhead, 26);
        assert!(f.play.pace.queue.is_empty());
        assert!(f.tick());
        assert_eq!(f.state.playhead, 28);
    }

    /// STRIAPACETAIL M3: on a 32 px wide face (preview box 32 x 64) the held stills are 32 x 24, not the reel's 64 x 48; the
    /// first one shown later is marked sampled; a run with no lag shows full stills.
    #[test]
    fn striapacetail_queue_held_small() {
        let (mut f, _) = played(5760, (32, 160), 4);
        assert_eq!(f.play.pace.queue.len(), 3);
        for q in &f.play.pace.queue {
            let s = q.2.as_ref().expect("a queued still");
            assert_eq!((s.width, s.height), (32, 24), "tick {}", q.0);
        }
        assert!(f.tick());
        assert_eq!(f.state.playhead, 26);
        let _ = f.frames();
        assert_eq!(f.still().map(|s| (s.width, s.height)), Some((32, 24)));
        assert!(f.still_is_sampled());
        let (mut g, _) = played(0, (32, 160), 2);
        let _ = g.frames();
        assert_eq!(g.still().map(|s| (s.width, s.height)), Some((64, 48)));
        assert!(!g.still_is_sampled());
    }

    /// RESAMPLE-AREA (LEDGER SR1413): the face's preview band paints the playhead frame through `view::fit_area` (the area
    /// average at the placed size), not the painter's nearest blit: the placed rect's pixels are the fitted still's.
    #[test]
    fn resamplearea_band_paints_the_area_fit() {
        let (mut g, _) = played(0, (32, 160), 2);
        let _ = g.frames();
        assert!(!g.still_is_sampled());
        let s = g.still().cloned().expect("a still");
        let l = g.layout_for(Role::Whole).with_message(g.labels.is_some());
        let f = view::fit_area(&s, l.w, l.preview_h).expect("the 64 x 48 frame shrinks into the band");
        // the fixture has detail: nearest of the full frame and the area fit are other pictures inside the placed rect
        let d = timeline_core::SizePolicy::Letterbox.place(s.width as usize, s.height as usize, l.w as usize, l.preview_h as usize).dst;
        let (near, area) = (paint_in(&g.state, l, PixelOrder::Rgba, None, Some(&s), None), paint_in(&g.state, l, PixelOrder::Rgba, None, Some(&f), None));
        assert!((0..d.h).any(|y| { let o = ((d.y + y) * l.w as usize + d.x) * 4; near[o..o + d.w * 4] != area[o..o + d.w * 4] }), "nearest is the aliased picture");
        // the face painting the full frame == the face painting the fitted one (which fit_area leaves as is): the band fits
        let full = g.paint();
        g.still = Some(f);
        assert_eq!(full, g.paint(), "the band paints the area fit of the playhead frame");
    }

    /// STRIAPACETAIL M3: a still sampled to the preview box paints the same bytes as the full render through the face's
    /// band (RESAMPLE-AREA SR1413; was: the free `paint_in` of the full still, nearest, the aliased picture): the band fits
    /// the full still by `view::fit_area`, which IS the queued small; sampling it again is a no-op.
    #[test]
    fn striapacetail_small_paints_same() {
        let (tl, src) = synth_fixture();
        let full = preview(&tl, &src, 1).unwrap().expect("a frame at 1");
        let st = EditorState::new(tl);
        let l = Layout::of(32, 160, &st);
        let small = pace_small(&full, l.w, l.preview_h).expect("smaller than the reel");
        assert_eq!((small.width, small.height), (32, 24));
        let fitted = view::fit_area(&full, l.w, l.preview_h).expect("the band's fit");
        assert_eq!((fitted.width, fitted.height, &fitted.rgba), (small.width, small.height, &small.rgba), "the queued still is the band's fit");
        assert_eq!(paint_in(&st, l, PixelOrder::Rgba, None, Some(&small), None), paint_in(&st, l, PixelOrder::Rgba, None, Some(&fitted), None));
        assert!(pace_small(&small, l.w, l.preview_h).is_none());
    }
}
