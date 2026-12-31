// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 1449-2413,
//! the blocks SURFACEID to STRIAINFOREEL, moved whole.

use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// SURFACEID (LEDGER SR332): the face's pointer from its own Surface only
// ---------------------------------------------------------------------------------------------------------------------

impl Face {
    /// Route this face to Surface number `n` of its tetra tree (quartzite's `tetra::SurfaceMap::number`): a pointer
    /// message from any other Surface is not taken.
    pub fn on_surface(mut self, n: u32) -> Face {
        self.surface = Some(n);
        self
    }
    /// Whether [`Face::on`] reads `msg`: every message when the face has no surface, else every non-pointer message
    /// and the pointer messages (bandy's `SMessage::surface`) of its own Surface.
    pub fn takes(&self, msg: &SMessage) -> bool {
        let ev = self.event(msg);
        ev.from.takes(ev.input.as_ref()) // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's `Surfaces::takes`
    }
    /// STRIAFACEBIN (LEDGER SR1309): `msg` as the face core's input order reads it ([`timeline_core::face::Event`]): its pointer
    /// or resize input (a press's bandy bits through [`mods_in`]; `None` for any other message) and the Surface numbers (the
    /// message's, the face's, the split's preview and tracks).
    pub(super) fn event<'m>(&self, msg: &'m SMessage) -> timeline_core::face::Event<'m> {
        use timeline_core::face::Input;
        let input = match *msg {
            SMessage::BrowserButton { down: true, x, y, mods, .. } => Some(Input::Press { x, y, mods: mods_in(mods) }),
            SMessage::BrowserButton { down: false, x, y, mods, .. } => Some(Input::Release { x, y, mods: mods_in(mods) }), // STRIAFACEBINB (LEDGER SR1310): the release's bits too (the bin's Shift load, Ctrl / Cmd select)
            SMessage::BrowserClick(x, y, _) => Some(Input::Click { x, y }),
            SMessage::BrowserMouseMove(x, y, _) => Some(Input::Move { x, y }),
            SMessage::BrowserScroll(_, dy, _) => Some(Input::Scroll { dy }),
            SMessage::BrowserResize(w, h, _) => Some(Input::Resize { w, h }),
            SMessage::BrowserKey(ref k) => Some(Input::Key(timeline_core::face::KeyIn::Host { name: k, text: false })), // STRIAFACEBINC (LEDGER SR1311): the picture drags' Escape arms read it (a key carries no Surface: no other row takes it)
            SMessage::BrowserText(ref t) => Some(Input::Key(timeline_core::face::KeyIn::Host { name: t, text: true })),
            SMessage::Input { ref target, ref text } if target == SURFACE => Some(Input::Word(text)), // STRIAFACEHISTORY (LEDGER SR1318): the face's word and select-all reach the core (the history note's clear reads them)
            SMessage::BrowserSelectAll => Some(Input::SelectAll),
            _ => None,
        };
        let from = timeline_core::face::Surfaces { got: msg.surface(), face: self.surface, preview: self.split.map(|s| s.preview), tracks: self.split.map(|s| s.tracks), bin: self.split.and_then(|s| s.bin).map(|b| b.n) };
        timeline_core::face::Event { input, from }
    }
}

#[cfg(test)]
mod surfaceid_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn on(n: u32, m: SMessage) -> SMessage {
        let mut m = m;
        *m.surface_mut().expect("a pointer message") = n;
        m
    }

    /// SURFACEID M3: a face on Surface 1 drops press / move / release / wheel / click from Surface 0 (nothing changes),
    /// and takes them from Surface 1 with the result an unrouted face has; verbs and keys pass either way.
    #[test]
    fn surfaceid_face_routes_by_surface() {
        // Select B, drag its in handle (x 80..84) right 3 ticks, then a wheel notch up (the NLE2B witness's gesture).
        let gesture = |n: u32| {
            vec![
                on(n, SMessage::BrowserButton { down: true, x: 81.0, y: 100.0, mods: 0, surface: 0 }),
                on(n, SMessage::BrowserMouseMove(105.0, 100.0, 0)),
                on(n, SMessage::BrowserButton { down: false, x: 105.0, y: 100.0, mods: 0, surface: 0 }),
                on(n, SMessage::BrowserClick(105.0, 100.0, 0)),
                on(n, SMessage::BrowserScroll(0.0, -WHEEL_STEP, 0)),
            ]
        };
        let mut plain = face();
        plain.state.select(0, 1).unwrap();
        for m in gesture(0) {
            plain.on(&m);
        }
        let mut routed = face().on_surface(1);
        routed.state.select(0, 1).unwrap();
        let (tl0, zoom0) = (routed.state.timeline.clone(), routed.state.zoom);
        for m in gesture(0) {
            assert!(!routed.takes(&m) && !routed.on(&m), "{m:?}");
        }
        assert_eq!((&routed.state.timeline, routed.state.zoom, routed.state.undo_depth()), (&tl0, zoom0, 0));
        assert!(routed.dragging().is_none() && routed.pointer().is_none());
        for m in gesture(1) {
            assert!(routed.takes(&m), "{m:?}");
            routed.on(&m);
        }
        assert_eq!(routed.state.timeline, plain.state.timeline);
        assert_eq!((routed.state.zoom, routed.state.undo_depth()), (plain.state.zoom, 1));
        assert_eq!(routed.state.timeline, tl0.trim_in(0, 1, 3).unwrap());
        // Not pointer messages: taken whatever the surface; a resize (NLE2-SURFACERESIZE SR339) only from its own Surface.
        assert!(routed.takes(&SMessage::BrowserKey("Home".into())) && routed.takes(&SMessage::BrowserResize(320, 160, 1)));
        assert!(!routed.takes(&SMessage::BrowserResize(320, 160, 0)));
        assert!(routed.on(&SMessage::Input { target: SURFACE.into(), text: "undo".into() }));
        assert_eq!(routed.state.timeline, tl0);
        // An unrouted face takes every surface's pointer.
        assert!(face().takes(&on(7, SMessage::BrowserMouseMove(1.0, 1.0, 0))));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// NLE2-SPLIT (LEDGER SR339): the preview on its own Surface, the ruler and tracks on another, ONE geometry and ONE painter
// ---------------------------------------------------------------------------------------------------------------------

/// The split editor's preview Surface (the preview frame and the master meter; the transport row sits under it).
pub const PREVIEW_SURFACE: &str = "stria.nle.preview";
/// The split editor's tracks Surface (the ruler, the tracks, the transition widgets and the track meters).
pub const TRACKS_SURFACE: &str = "stria.nle.tracks";

/// A split face's Surfaces: the preview's number and canvas, the tracks' number (its canvas is [`Face::canvas`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub preview: u32,
    pub tracks: u32,
    pub preview_canvas: (u32, u32),
    pub bin: Option<BinPane>, // STRIAPROJECTBIN (SR885): the source bin's Surface ([`Face::with_bin`], file tail)
}

impl Face {
    /// Split this face over two Surfaces of its tetra tree: `preview` ([`PREVIEW_SURFACE`]) and `tracks`
    /// ([`TRACKS_SURFACE`]). The canvas given at [`Face::new`] is cut where [`Layout::of`] puts the ruler: the preview
    /// takes the band above it, the tracks the rest. The pointer is the tracks Surface's ([`Face::on_surface`]).
    pub fn on_surfaces(mut self, preview: u32, tracks: u32) -> Face {
        let (w, h) = self.canvas;
        let ph = Layout::of(w, h, &self.state).preview_h;
        self.split = Some(Split { preview, tracks, preview_canvas: (w, ph.max(1)), bin: None });
        self.canvas = (w, h.saturating_sub(ph).max(1));
        self.surface = Some(tracks);
        self
    }
    /// The split, when the face has one.
    pub fn split(&self) -> Option<Split> {
        self.split
    }
    /// The role of the Surface the pointer (and [`Face::canvas`]) belongs to.
    pub(super) fn pointer_role(&self) -> Role {
        if self.split.is_some() { Role::Tracks } else { Role::Whole }
    }
    /// The geometry of the Surface showing `role`: the preview's on its own canvas, anything else [`Face::layout`].
    pub fn layout_for(&self, role: Role) -> Layout {
        if role != Role::Preview {
            return self.layout();
        }
        let (w, h) = self.split.map(|s| s.preview_canvas).unwrap_or(self.canvas);
        Layout::of_role(Role::Preview, w, h, &self.state)
    }
    /// NLE2-SURFACERESIZE (SR339): a resize of the split preview Surface sizes the preview's canvas only (`Some(changed)`);
    /// `None` for every other message (the tracks Surface's resize is [`Face::on`]'s, on [`Face::canvas`]).
    pub(super) fn on_preview_resize(&mut self, msg: &SMessage) -> Option<bool> {
        let s = self.split?;
        let SMessage::BrowserResize(w, h, n) = *msg else { return None };
        if n != s.preview || n == s.tracks {
            return None;
        }
        let changed = w > 0 && h > 0 && (w, h) != s.preview_canvas;
        if changed {
            self.split = Some(Split { preview_canvas: (w, h), ..s });
        }
        Some(changed)
    }
    /// The pixels of the Surface showing `role` (the preview at the playhead rendered first, except for the tracks
    /// Surface, which shows none). While a drag is live the drag's preview state ([`Drag::shown`]) is painted. `Whole` is
    /// the one-Surface paint; `Preview` carries no drag guide, marquee or transition thumbnail (their coordinates are the
    /// tracks Surface's).
    pub fn paint_role(&mut self, role: Role) -> Vec<u8> {
        if role == Role::Bin { return self.paint_bin(); } let l = self.layout_for(role).with_message(self.labels.is_some()).with_through_marks(self.through_marks); self.wave_fill(); // STRIAINFOREELSTRIP (SR747): the message row of its own (timeline_core view.rs tail); STRIAPROJECTBIN (SR885): the bin's own painter (file tail); STRIATHROUGHMARK (SR9299): the through edits' ticks when the word has them on (timeline_core view.rs tail)
        let shown = self.drag_shown.get(self.core.drag.as_ref(), &self.state).or_else(|| self.core.crop_drag.as_ref().and_then(|d| d.shown(&self.state)).map(Arc::new)).or_else(|| self.core.xform_drag.as_ref().and_then(|d| d.shown(&self.state)).map(Arc::new)).or_else(|| self.core.grade_slider.drag.as_ref().and_then(|d| d.shown(&self.state)).map(Arc::new)); self.slip_refresh(role, shown.as_deref()); // STRIAGRADESLIDER (SR9986): a live grade slider drag shows its clip at the reached grade (file tail); STRIAPERFDRAGSHOWN (SR936): the drag preview replayed only when the drag or the state it reads changes (timeline_core view.rs tail); STRIACROPMORE (SR960): a live crop drag shows its clip uncropped (timeline_core view.rs tail); STRIAXFORMTHREE (SR9033): a live placement drag shows its clip at the dragged rect (timeline_core view.rs tail); STRIASLIPVIEW (SR858): a Slip drag's first / last frame pair (file tail)
        let st = shown.as_deref().unwrap_or(&self.state); self.peaks.thumbs.fill(&st.timeline, &self.sources, l); // STRIATHUMBNAILS (SR839): the visible video heads decoded before the paint, THUMBS_PER_PAINT / THUMB_BUDGET_MS at most (file tail)
        let reel = st.source_reel(); // SR9837 round eight: the preview key is what `preview_shown` renders: the loaded source's reel at the source playhead, else the timeline at its playhead
        let (key_tl, key_t) = reel.as_ref().map_or((&st.timeline, st.playhead), |v| (v, st.shown_tick()));
        if role != Role::Tracks && !self.pcache.taken(self.play.take_still_of(st.source.as_ref().map(|m| m.src), &mut self.still, st.shown_tick(), shown.is_none() || scrubbing(&self.core.drag))) && self.slip_view().is_none() && !self.pcache.hit(key_tl, key_t) { // STRIAREPAIRFACE (SR10221, port of 17685c784): SR918's taken( closed after SR858's slip guard; it closes after take_still_of // NLEPLAYAUDIO (SR676): a played tick's paint shows its own render; STRIAAUDIOSCRUB (SR865): and a scrub step's, under its live Scrub drag; STRIAPERFPREVIEWCACHE (SR918): an unchanged (timeline, playhead) keeps the still (file tail); STRIASOURCEPLAY (SR9080): keyed on the source playhead while loaded; STRIASOURCEMEMORY (SR9129): the still of the memory it shows (file tail)
            (self.still, self.still_lost) = match if st.source_view().is_some() { preview_shown(st, &self.sources) } else { frame_told(preview_programme(&mut self.play.view, &mut self.play.views, &mut self.play.video, &mut self.play.video_views, &self.state, self.core.drag.as_ref().zip(shown.as_deref())), &self.sources, st.playhead, true) } { // STRIASOURCEVIEWER (SR9045): a loaded source shows through the same frame road (file tail); STRIACLIPONKERNEL (SR9264): no drag: the one cached video-only playing view (file tail); STRIADRAGPREVIEWCOST (SR9282): a live drag too, one view per change of the drag; SR9837 COMPOSED: SR9045 STRIASOURCEVIEWER's preview_shown (a loaded source) ahead of the cached programme road, which lost it
                Ok(s) => s,
                Err(e) => {
                    self.pcache.miss(); self.notes.error = Some(format!("preview: {e}")); // STRIAPERFPREVIEWCACHE (SR918): an error is never cached (file tail)
                    (None, false)
                }
            };
        }
        if let Some(lost) = self.play.took_lost.take() { self.still_lost = lost; } // SR10969: the played still's own word
        self.stack_paint = self.stack_cache(st, role); let shown_seq = self.seq_count_src(); seq_count_fill(&mut self.seq_count_cache, &self.sources, &self.state.timeline, shown_seq); let still = if role == Role::Tracks { None } else { self.slip_view().or(self.still.as_ref()) }; // STRIASLIPVIEW (SR858): the pair replaces the playhead frame while it shows; STRIASEQHOLESCOUNTALL (SR9842): the whole-range walk only while the reel line shows a hold reel (file tail), before the message row paints
        let crop_hover = self.crop_hover(st, l, role); // STRIACROPDRAGHANDLES (SR9984): the crop grab a press at the pointer would begin (file tail)
        let px = self.paint_message(self.paint_source_snap(self.paint_stack(paint_source_labels(view::paint_xform_hover(paint_source_ruler(view::paint_xform_handles(view::paint_xform_drag(self.slipthree_paint_tc(view::paint_crop_hover(view::paint_crop_drag(self.pcache.band(l, vo(self.order), still, self.playing || self.core.drag.is_some(), |s| { let fitted = s.and_then(|s| view::fit_area(s, l.w, l.preview_h)); paint_labelled(st, l, self.order, self.labels.as_ref().map(|s| Labels(s, Some(&self.lcache))), fitted.as_ref().or(s), Some(&self.peaks as &dyn view::PeakSource)) }), l, vo(self.order), self.core.crop_drag.as_ref().filter(|_| role != Role::Tracks)), l, vo(self.order), crop_hover.as_ref()), l, role), l, vo(self.order), self.core.xform_drag.as_ref().filter(|_| role != Role::Tracks)), l, vo(self.order), self.xform_handles(st, l, role).as_ref()), l, self.order, st), l, vo(self.order), self.xform_hover(st, l, role).as_ref()), l, self.order, st, self.labels.as_ref()), l, st, role), l, st), l, role); self.stack_paint = None; // STRIAINFOREEL (SR743): the message line at the preview band's foot (file tail); STRIAPERFLABELSHAPE (SR935): labels through the face's cache (file tail); STRIACROPMORE (SR960): the dragged crop rect over the preview picture; STRIASLIPVIEWTHREE (SR9036): each cell's source timecode over the pair (file tail); STRIAPERFTHREE (SR9037): the band's pixels kept by still (file tail); STRIAXFORMTHREE (SR9033): the dragged placement rect over the preview picture; STRIAXFORMHANDLES (SR9068): the placed clip's corner handles (file tail); STRIASOURCEPLAY (SR9080): the source ruler strip while loaded (file tail); STRIAXFORMHOVER (SR9107): the hovered (or held) handle in SELECT (file tail); STRIASOURCESCRUB (SR9114): its timecodes above it with labels on (file tail); STRIASTACKPAINT (SR9119): the lower layers' badges (file tail).; STRIAKSTACKPAINT (SR9143): one schedule for the note and the badges (file tail).; STRIASOURCESCRUBSNAP (SR9184): the snap guide while a live source scrub holds a snap (file tail); STRIACROPDRAGHANDLES (SR9984): the crop grab under the pointer, its rect and handle (timeline_core view.rs tail)
        if role == Role::Preview {
            return paint_meter_clips(paint_meters(px, l, self.order, &self.meter_levels()), l, self.order, self.meter_hold.clipped());
        }
        { let holes = seq_holes_cached(&mut self.seq_hole_cache, &self.sources, &st.timeline, l.t0..l.tick_at(l.w as f64) + 1, self.playing); let px = paint_marks(paint_loop_band(paint_queue_depth(paint_export(paint_meter_clips(paint_meters(view::paint_snap_badge(view::paint_source_ghost(view::paint_drag(view::paint_roll_cue(self.paint_transition_still(view::paint_tick_marks(px, l, vo(self.order), &holes), l), l, vo(self.order), &self.state, self.core.roll_tool && self.core.drag.is_none()), l, vo(self.order), self.core.drag.as_ref()), l, vo(self.order), self.core.drag.as_ref(), self.still.as_ref()), l, vo(self.order), self.core.snap_off), l, self.order, &self.meter_levels()), l, self.order, self.meter_hold.clipped()), l, self.order, self.export_frac()), l, self.order, self.export_queue.len()), l, self.order, self.marks_loop_span()), l, self.order, self.marks()); self.paint_help(self.paint_track_drop(px, l), l) } // NLEFACEEXPORT (SR694): the progress band over the ruler's foot; NLE5DEXPORTRANGE (SR717): the in / out marks over the ruler; NLE5DKEYSHELP (SR744): the keys help over the timeline band, last (file tail); STRIAEXPORTRANGEBAND (SR9099): the queue depth's notches on the band (file tail); STRIASOURCEGHOST (SR9115): the source drag's ghost over the guide (view.rs tail); STRIASEQSKIPFACE (SR9178): the hole ticks over the clip bodies, a playing face's list kept up to a second (file tail); STRIATRACKORDERDRAGPAINT (SR10021): the held header's drop line, under the help (file tail); STRIAPLAYMARKSLOOPRULER (SR9874): the looped span's band on the ruler under the mark columns (file tail)
    }
    /// Every Surface's blit: [`Face::frame`] alone on one Surface; split, the preview's then the tracks'.
    pub fn frames(&mut self) -> Vec<SMessage> {
        let Some(s) = self.split else { return vec![self.frame()] };
        let preview = self.paint_role(Role::Preview);
        let tracks = self.paint_role(Role::Tracks);
        let (pw, ph) = s.preview_canvas;
        let (tw, th) = self.canvas;
        self.bin_blit(vec![ // STRIAPROJECTBIN (SR885): the bin's blit after the tracks' (file tail)
            SMessage::SurfaceBlit { url: PREVIEW_SURFACE.into(), width: pw, height: ph, pixels: preview, damage: None, scroll: None },
            SMessage::SurfaceBlit { url: TRACKS_SURFACE.into(), width: tw, height: th, pixels: tracks, damage: None, scroll: None },
        ])
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn blit(m: &SMessage) -> (&str, u32, u32, &[u8]) {
        let SMessage::SurfaceBlit { url, width, height, pixels, .. } = m else { panic!("not a blit: {m:?}") };
        (url.as_str(), *width, *height, pixels.as_slice())
    }

    /// NLE2-SPLIT M3: both Surfaces paint the one state: the preview's pixels are the one-Surface paint's rows above the
    /// ruler, the tracks' its rows from the ruler down; an unsplit face's frames are its one frame.
    #[test]
    fn split_surfaces_paint_the_one_state() {
        let mut whole = face();
        whole.state.select(0, 1).unwrap();
        let all = whole.paint();
        let cut = whole.layout().ruler_y as usize * 320 * 4;
        assert_eq!(cut, 64 * 320 * 4);
        let frames = whole.frames();
        assert_eq!(frames.len(), 1);
        assert_eq!(blit(&frames[0]), (SURFACE, 320, 160, all.as_slice()));
        let mut split = face().on_surfaces(0, 1);
        split.state.select(0, 1).unwrap();
        assert_eq!((split.split().unwrap().preview_canvas, split.canvas), ((320, 64), (320, 96)));
        let frames = split.frames();
        assert_eq!(frames.len(), 2);
        assert_eq!(blit(&frames[0]), (PREVIEW_SURFACE, 320, 64, &all[..cut]));
        assert_eq!(blit(&frames[1]), (TRACKS_SURFACE, 320, 96, &all[cut..]));
        assert!(split.still().is_some(), "the preview Surface renders the playhead's frame");
    }

    /// NLE2-SPLIT M3: the NLE2B handle drag at the same coordinates: on the preview Surface it is not taken (nothing
    /// changes), on the tracks Surface it is the one trim.
    #[test]
    fn split_press_in_tracks_trims_not_in_preview() {
        let mut f = face().on_surfaces(0, 1);
        f.state.select(0, 1).unwrap();
        let tl0 = f.state.timeline.clone();
        let gesture = |n: u32| {
            vec![
                SMessage::BrowserButton { down: true, x: 81.0, y: 36.0, mods: 0, surface: n },
                SMessage::BrowserMouseMove(105.0, 36.0, n),
                SMessage::BrowserButton { down: false, x: 105.0, y: 36.0, mods: 0, surface: n },
                SMessage::BrowserClick(105.0, 36.0, n),
            ]
        };
        for m in gesture(0) {
            assert!(!f.takes(&m) && !f.on(&m), "{m:?}");
        }
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0));
        assert!(f.dragging().is_none() && f.pointer().is_none());
        for m in gesture(1) {
            assert!(f.takes(&m), "{m:?}");
            f.on(&m);
        }
        assert_eq!(f.state.timeline, tl0.trim_in(0, 1, 3).unwrap());
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// NLE2-SURFACERESIZE M3: a resize of one Surface changes only that Surface's canvas and rects; another Surface's
    /// number is not taken.
    #[test]
    fn split_resize_changes_only_its_surface() {
        let mut f = face().on_surfaces(0, 1);
        let tracks = f.layout();
        assert!(f.on(&SMessage::BrowserResize(400, 90, 0)));
        assert_eq!((f.split().unwrap().preview_canvas, f.canvas, f.layout()), ((400, 90), (320, 96), tracks));
        assert_eq!(f.layout_for(Role::Preview), Layout::of_role(Role::Preview, 400, 90, &f.state));
        assert!(!f.on(&SMessage::BrowserResize(400, 90, 0)), "the same size: no repaint");
        let preview = f.layout_for(Role::Preview);
        assert!(f.on(&SMessage::BrowserResize(500, 120, 1)));
        assert_eq!((f.split().unwrap().preview_canvas, f.canvas, f.layout_for(Role::Preview)), ((400, 90), (500, 120), preview));
        assert_eq!(f.layout().tracks_y, RULER_H);
        assert!(!f.takes(&SMessage::BrowserResize(1, 1, 7)) && !f.on(&SMessage::BrowserResize(1, 1, 7)));
        let frames = f.frames();
        assert_eq!((blit(&frames[0]).1, blit(&frames[0]).2, blit(&frames[1]).1, blit(&frames[1]).2), (400, 90, 500, 120));
        // The preview's rect set holds no hit target.
        let l = f.layout_for(Role::Preview);
        assert_eq!(l.hit(&f.state.timeline, 81.0, 36.0), Hit::None);
    }
}

// ---- NLEHOSTSAVE (LEDGER SR677): the host face's save through timeline_core's ONE writer (named tail block) ----

/// NLEHOSTSAVE (SR677): the document path, the derived dirty reading and the save. The EDL text is
/// `timeline_core::edl::write`'s (the kernel face's `edit_save` writer), titled by the file stem as the kernel's
/// `edl_stem` titles it; every refusal names its cause (no path) or the path.
impl Face {
    /// The face opened from `path` (`None`: no document, `save` refuses).
    pub fn with_doc(mut self, path: Option<&std::path::Path>) -> Face {
        self.doc_path = path.map(std::path::Path::to_path_buf); self.offer_autosave(); self.offer_kept_autosave();
        self.note_unreachable_presets(); // STRIAEXPORTPRESETEDLCOLON (SR9970): presets a --do token cannot reach named at open (file tail)
        self.load_snapshots(); // STRIASNAPSHOTEDL (SR9918): the document's kept versions back on the store; an autosave offer keeps the message row (file tail)
        self
    }
    /// The path the document was opened from.
    pub fn doc_path(&self) -> Option<&std::path::Path> {
        self.doc_path.as_deref()
    }
    /// True when the timeline differs from the one last opened or saved (an undo back to it reads clean).
    pub fn dirty(&self) -> bool {
        self.state.timeline != self.clean
    }
    /// The `save` verb: a refusal is the face's `last_error` (`save: <why>`), like every refused verb.
    pub(super) fn save_verb(&mut self, v: &str) -> Option<bool> {
        if v != "save" {
            return None;
        }
        if let Err(e) = self.save_noted() { // STRIASAVENOTE (SR9508): a successful save leaves its note (file tail)
            self.save_failed(format!("save: {e}"));
        }
        Some(true)
    }
    /// Write the timeline to the document's path; the bytes written. The face is clean after.
    pub fn save(&mut self) -> Result<usize, String> {
        let Some(path) = self.doc_path.clone() else { return Err("no document path".into()) };
        self.keep_through_marks(); // STRIACLIPTHROUGHMARKSAVE (SR9913): the face's through-marks flag rides the document (file tail)
        self.state.keep_source_mon(); let text = self.doc_text(&path)?; // STRIASEQAUTOSAVE (SR10161): the one text, `doc_text` (its write: seq_doc_rel over seq_rated over doc_timeline, versions through snapshot_doc), the autosave's too (file tail); STRIASNAPSHOTEDL (SR9918): the kept versions after the document (file tail); STRIAVIEWSTATEAUTOSAVE (SR9927): the timeline as saved, the autosave's one fn, equal to the live one after the two keep lines (file tail); STRIASEQRELINK (SR9174): a pattern under the document's folder written relative to it (nle.rs `seq_doc_rel`); STRIASEQRATEEDL (SR9053): each sequence reel's open rate rides the document (nle.rs `Sources::seq_rated`); STRIASOURCEKEPT (SR9206): the loaded source monitor rides the document (timeline_core editor.rs tail)
        std::fs::write(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        self.clean = self.state.timeline.clone(); self.drop_autosave();
        Ok(text.len())
    }
}

// ---- NLEPLAYAUDIO (LEDGER SR676): the face plays sound; a played tick renders once (named tail block) ----

/// NLEPLAYAUDIO (SR676): the face's play path — the device (a `media::AudioOut`, `None` muted / headless / in tests), whether
/// it is released (`live`: playing at rate 1), the playhead the last played render was shown at (`shown`) and where that
/// render ended (`next`: the next played tick steps the playhead there first; a range that does not continue it flushes the
/// ring and resets the meters, as `MixMeters::feed` resets them), and the still a played tick rendered, tagged by the
/// playhead its paint shows (`pending`).
#[derive(Default)]
pub(super) struct PlayAudio {
    pub(super) out: Option<Box<dyn crate::media::AudioOut>>,
    pub(super) live: bool,
    pub(super) next: Option<i64>,
    pub(super) shown: Option<i64>,
    pub(super) pending: Option<(i64, Option<Still>)>,
    /// SR10969: the ticks whose played still stands for a lost picture, of the run going on; and the word of the still the paint has just taken.
    pub(super) lost: std::collections::BTreeSet<i64>,
    pub(super) took_lost: Option<bool>,
    pub(super) source_mem: PlayMemory, // STRIASOURCEMEMORY (SR9129): the source playhead's play memory, swapped in with the reel (file tail)
    pub(super) no_picture: Option<timeline_core::SourceId>, // SR10230: the picture-less reel this run already said (`Face::note_no_picture`)
    pub(super) renders: u64,
    pub(super) pushed: u64,
    run_base: u64,
    run_pushed: u64,
    pub(super) rate: u32, pub(super) stretch: Option<ShuttleStretch>, pub(super) rev_next: Option<i64>, pub(super) sync: PlaySync, pub(super) pace: PlayPace, pub(super) view: Option<(u64, Timeline)>, pub(super) views: u64, video: Option<(u64, Option<DragKey>, Timeline)>, pub(super) video_views: u64, // STRIAPLAYSYNCPACE (SR9055): the shown still paced to the AudioClock (file tail); STRIAJKLNEXT (SR987): the A/V offset against consumed (file tail); STRIAJKLTRANSPORT (SR873): the shuttle's ONE stretch (file tail); STRIAJKLMORE (SR945): two stages past 4x, and where the last reverse render began (file tail); STRIACLIPOFFKERNEL (SR9245): the one cached playing view and its rebuild count (file tail `programme`); STRIACLIPONKERNEL (SR9264): the paint's video-only view and its rebuild count (file tail `preview_programme`); STRIADRAGPREVIEWCOST (SR9282): keyed on the drag too
    pub(super) scrub: Option<(u64, u64)>, // STRIAAUDIOSCRUBMORE (SR947): the last scrub burst (device consumed before it, frames it pushed)
    pub(super) scrub_retry: Option<(i64, ScrubHead)>, // STRIASOURCESCRUBORDER (SR9162): ONE record tagged with its playhead, the newest step's (file tail); STRIAAUDIOSCRUBNEXT (SR988): the tick a refused scrub step owes
}

impl PlayAudio {
    /// The played tick's still into `into` when it was rendered for `playhead` and no drag preview is painted (`live`); true
    /// when taken (the paint then renders no `preview`).
    pub(super) fn take_still(&mut self, into: &mut Option<Still>, playhead: i64, live: bool) -> bool {
        match self.pending.take() {
            Some((at, s)) if live && at == playhead => {
                self.took_lost = Some(self.lost.contains(&at));
                *into = s;
                true
            }
            _ => false,
        }
    }
    /// SR10969: the still a tick shown at `at` rendered stands for a lost picture, or does not.
    pub(super) fn stands_in(&mut self, at: i64, lost: bool) {
        if lost {
            self.lost.insert(at);
        } else {
            self.lost.remove(&at);
        }
    }
}

/// What the play path has done: renders through [`PlaySink`], PCM frames handed to the device, whether it is released.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayStats {
    pub renders: u64,
    pub pushed: u64,
    pub live: bool,
}

/// NLEPLAYAUDIO (SR676): the ONE render of a played tick: the last frame is the face's still (what `preview` gave), the mix
/// and each track's share feed the meters through `MixMeters`' own `RenderSink` (the pushes `MixMeters::feed` makes), and
/// the mix goes to the device as stereo (`media::to_stereo`) when one is released.
pub(super) struct PlaySink<'a> {
    pub(super) meters: &'a mut MixMeters,
    pub(super) out: Option<&'a mut Box<dyn crate::media::AudioOut>>,
    pub(super) still: Option<Still>,
    pub(super) lost: (bool, bool), // SR10969: whether the frame to come stands for a lost picture, and whether the still does
    pub(super) blind: bool, // SR10226: a gap tick's second pass: no frame wanted, the sound still played
    pub(super) pushed: u64, pub(super) stretch: Option<&'a mut ShuttleStretch>, pub(super) rev: Option<Vec<f32>>, // STRIAJKLTRANSPORT (SR873): the shuttle's stretch, None at 1x (file tail); STRIAJKLMORE (SR945): a reverse render's stereo, collected (file tail)
}

impl RenderSink for PlaySink<'_> {
    fn frame_wanted(&mut self, _out_t: i64) -> bool {
        !self.blind
    }
    fn stands_in(&mut self, lost: bool) {
        self.lost.0 = lost;
    }
    fn proxy(&self) -> bool { true } // STRIAPROXYMEDIA (SR882): the played still decodes a source's attached proxy too
    fn frame(&mut self, _out_t: i64, width: u32, height: u32, rgba: &[u8]) {
        if self.rev.is_none() || self.still.is_none() { self.still = Some(Still { width, height, rgba: rgba.to_vec() }); self.lost.1 = self.lost.0; } // STRIAJKLMORE (SR945): a reverse render keeps its FIRST frame, the new playhead (file tail)
    }
    fn pcm(&mut self, out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        RenderSink::pcm(&mut *self.meters, out_t, rate, channels, interleaved); if let Some(r) = self.rev.as_mut() { r.extend(crate::media::to_stereo(interleaved, channels as usize)); return; } // STRIAJKLMORE (SR945): a reverse render's audio is pushed by `reverse_tick`, frames reversed (file tail)
        if let Some(o) = self.out.as_mut() {
            let took = o.push(&shuttle_pcm(self.stretch.as_deref_mut(), crate::media::to_stereo(interleaved, channels as usize))); // STRIAJKLTRANSPORT (SR873): stretched at 2x / 4x (file tail)
            self.pushed += (took / 2) as u64;
        }
    }
    fn taps_tracks(&self) -> bool {
        true
    }
    fn track_pcm(&mut self, out_t: i64, track: usize, rate: u32, channels: u16, interleaved: &[f32]) {
        RenderSink::track_pcm(&mut *self.meters, out_t, track, rate, channels, interleaved);
    }
}

impl Face {
    /// Play through `out` (a `media::resonance_out` feed at `rate` Hz): the render's audio rate is set to the device's
    /// (`Sources::set_audio_rate`), the device starts paused and is released while playing at rate 1.
    pub fn with_audio(mut self, mut out: Box<dyn crate::media::AudioOut>, rate: u32) -> Face {
        out.set_paused(true);
        std::sync::Arc::get_mut(&mut self.sources).expect("with_audio is a builder: no export shares the sources yet").set_audio_rate(rate);
        self.play.rate = rate;
        self.play.out = Some(out);
        self.play.live = false;
        self.sync_audio();
        self
    }
    /// What the play path has done.
    pub fn played(&self) -> PlayStats {
        PlayStats { renders: self.play.renders, pushed: self.play.pushed, live: self.play.live }
    }
    /// The device follows the transport: released while playing at rate 1; otherwise paused and its ring flushed (a
    /// forward 2x / 4x shuttle is heard through ONE WSOLA stretch, STRIAJKLTRANSPORT SR873; 8x through its two stages and reverse at every rate, STRIAJKLMORE SR945). A run's end logs what the device consumed, once.
    pub(super) fn sync_audio(&mut self) {
        let want = self.playing && (1..=SHUTTLE_MAX).contains(&self.rate.abs()); self.shuttle_stretch(); // STRIAJKLTRANSPORT (SR873): the forward shuttle is heard (file tail); STRIAJKLMORE (SR945): every rate, either direction (file tail)
        if want == self.play.live {
            return;
        }
        self.play.live = want; self.play.scrub = None; self.play.scrub_retry = None; self.sync_run(want); self.pace_run(want); // STRIASOURCESCRUBORDER (SR9162): the one record, either playhead's; STRIAAUDIOSCRUBNEXT (SR988): and the owed retry; STRIAAUDIOSCRUBMORE (SR947): a transport change ends the scrub gate (file tail); STRIAJKLNEXT (SR987): a heard run starts / ends its A/V measurement (file tail); STRIAPLAYSYNCPACE (SR9055): and its pacing (file tail); STRIASOURCESCRUBMORE (SR9149): and the source's owed retry
        let rate = self.play.rate;
        let Some(o) = self.play.out.as_mut() else { return };
        if want {
            o.set_paused(false);
            self.play.run_base = o.consumed();
            self.play.run_pushed = self.play.pushed;
        } else {
            o.set_paused(true);
            o.flush();
            let frames = o.consumed().saturating_sub(self.play.run_base);
            if frames > 0 || self.play.pushed > self.play.run_pushed {
                log::info!("[STRIA] :: nle play audio rate={rate} frames={frames}");
            }
        }
    }
    /// One played forward tick at playhead `ph`: when the last played render was shown at `ph`, the playhead first steps to
    /// where that render ended; then ONE render of `playhead..playhead + rate` (clamped to the end) through [`PlaySink`], shown
    /// at that playhead (the frame, the line and the audio pushed are the same tick). The end stops play. False for a reverse
    /// rate (the old path: `feed_meters` resets, the nudge, the paint renders `preview`). An error is `last_error` and resets
    /// the meters; the paint then renders `preview`, as before, and the next tick still steps on.
    pub(super) fn play_tick(&mut self, ph: i64) -> bool {
        self.pace_clear(); if self.rate <= 0 { if self.reverse_tick(ph) { return true; } // STRIAPACETAIL (SR9087): a shuttle or reverse tick clears the pace queue, from what was seen (file tail); STRIAJKLMORE (SR945): with a released device a reverse tick is ONE render, heard backward (file tail)
            return false;
        }
        self.play.pending = None;
        if let (Some(at), Some(n)) = (self.play.shown, self.play.next) {
            if at == ph {
                self.state.seek(n);
            }
        }
        let ph = self.state.playhead;
        let end = (ph + self.rate).min(self.play_stop()).min(self.play_end()).min(self.state.timeline.end_playing()); // STRIACLIPOFFMORE (SR9219): the programme's end; STRIAPLAYLOOP (SR9253): the out mark while looping (file tail); STRIAPLAYAROUND (SR9278): the render never crosses a play-around bound (file tail)
        self.play.shown = None;
        if end <= ph && self.pace_tail(ph) { // STRIAPACETAIL (SR9087): at the end the queued stills drain at the AudioClock before play stops or wraps (file tail); SR10226: drained first, never only after a wrap
            return true;
        }
        if end <= ph && self.loop_wrap() { // STRIAPLAYLOOP (SR9253): a looping play wraps to the loop start; the re-entry takes the seek road (file tail)
            return self.play_tick(self.state.playhead);
        }
        if end <= ph {
            self.playing = false;
            self.sync_audio();
            return true;
        }
        if self.play.next != Some(ph) {
            self.play.lost.clear();
            self.play.no_picture = None; // SR10230: a new run says a picture-less reel again
            self.meters.reset(); if let Some(w) = self.play.stretch.as_mut() { w.reset(); } // STRIAJKLTRANSPORT (SR873): the stretch restarts with the ring
            if let Some(o) = self.play.out.as_mut() {
                o.flush();
            }
        }
        self.sync_mark(ph); let out = if self.play.live { self.play.out.as_mut() } else { None }; // STRIAJKLNEXT (SR987): the shown tick against the AudioClock, before its push (file tail); STRIAJKLTRANSPORT (SR873): live is 1x / 2x / 4x forward
        let mut sink = PlaySink { meters: &mut self.meters, out, still: None, lost: (false, false), blind: false, pushed: 0, stretch: self.play.stretch.as_mut(), rev: None }; // STRIAJKLTRANSPORT (SR873); STRIAJKLMORE (SR945): forward pushes as it renders
        let mut r = render(programme(&mut self.play.view, &mut self.play.views, &self.state), ph..end, &self.sources, &mut sink); // STRIACLIPOFFKERNEL (SR9245): the one cached playing view (file tail)
        if matches!(r, Err(RenderError::NoSize)) { // SR10226: a tick wholly in a video gap sizes no frame (refused before any push): it plays its sound with no still, the preview's gap
            sink.blind = true;
            r = render(programme(&mut self.play.view, &mut self.play.views, &self.state), ph..end, &self.sources, &mut sink);
        }
        let mut no_picture = None;
        if let Err(RenderError::Schedule(timeline_core::schedule::ScheduleError::NoKeyframe(_))) = r { // SR10230: a video clip whose reel has no video stream: the tick plays with it off (no picture), said once a run
            if let Some((tl, src)) = crate::nle::picture_off(programme(&mut self.play.view, &mut self.play.views, &self.state), &self.sources) {
                r = render(&tl, ph..end, &self.sources, &mut sink);
                if matches!(r, Err(RenderError::NoSize)) {
                    sink.blind = true;
                    r = render(&tl, ph..end, &self.sources, &mut sink);
                }
                no_picture = r.is_ok().then_some(src);
            }
        }
        let (still, lost, pushed) = (sink.still, sink.lost.1, sink.pushed); self.play.stands_in(ph, lost);
        self.note_no_picture(no_picture);
        self.play.renders += 1; self.pcache.played(&self.state.timeline, ph, end); // STRIAPERFMORE (SR974): a one-tick render may seed the preview key (file tail)
        self.play.pushed += pushed;
        match r {
            Ok(_) => self.play.pending = Some((ph, still)),
            Err(e) => {
                self.notes.error = Some(format!("meters: {e}"));
                self.meters.reset();
            }
        }
        (self.play.shown, self.play.next) = (Some(ph), Some(end)); self.play.rev_next = None; self.pace(end); self.pace_queued(); // STRIAPACETAIL (SR9087): stills left queued held at the preview size (file tail); STRIAPLAYSYNCPACE (SR9055): the still shown when the AudioClock reaches it (file tail); STRIAJKLMORE (SR945): a forward tick ends a reverse run (the next reverse tick flushes)
        true
    }
}

impl Face {
    /// SR10230: after a played tick: `src` is the reel of a video clip it played with no picture because the reel has no
    /// video stream (`nle::picture_off`), said once a run on the message row, `play: <reel> has no picture`; a gap is not
    /// this (the preview's field is the gap, nothing said). A tick with no such clip forgets the reel, so a later clip of it
    /// is said again.
    pub(super) fn note_no_picture(&mut self, src: Option<timeline_core::SourceId>) {
        let Some(src) = src else {
            self.play.no_picture = None;
            return;
        };
        if self.play.no_picture == Some(src) {
            return;
        }
        self.play.no_picture = Some(src);
        self.notes.error = Some(timeline_core::face::notes::no_picture_note(&self.state.timeline, src)); // STRIAFACENOTES (SR1321): timeline_core::face's text
    }
}

#[cfg(test)]
pub(super) mod playaudio_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::{SYNTH_RATE, synth_sample};
    use gneiss_pal::dsp::video::TestPattern;
    use std::sync::{Arc, Mutex};

    /// What the recording device saw, in order.
    #[derive(Debug, Clone, PartialEq)]
    pub(in crate::nle_face) enum Ev {
        Push(Vec<f32>),
        Paused(bool),
        Flush,
    }

    /// The tests' `AudioOut`: records every call; takes every sample; `consumed` is what it took.
    pub(in crate::nle_face) struct RecordingOut(pub(in crate::nle_face) Arc<Mutex<Vec<Ev>>>);

    impl AudioOut for RecordingOut {
        fn push(&mut self, stereo: &[f32]) -> usize {
            self.0.lock().unwrap().push(Ev::Push(stereo.to_vec()));
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.0.lock().unwrap().iter().map(|e| if let Ev::Push(s) = e { s.len() as u64 / 2 } else { 0 }).sum()
        }
        fn flush(&mut self) {
            self.0.lock().unwrap().push(Ev::Flush);
        }
        fn set_paused(&mut self, paused: bool) {
            self.0.lock().unwrap().push(Ev::Paused(paused));
        }
    }

    pub(in crate::nle_face) fn face() -> (Face, Arc<Mutex<Vec<Ev>>>) {
        let (tl, src) = synth_fixture();
        let log = Arc::new(Mutex::new(Vec::new()));
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(RecordingOut(log.clone())), SYNTH_RATE);
        (f, log)
    }

    pub(in crate::nle_face) fn pushes(log: &Arc<Mutex<Vec<Ev>>>) -> Vec<Vec<f32>> {
        log.lock().unwrap().iter().filter_map(|e| if let Ev::Push(s) = e { Some(s.clone()) } else { None }).collect()
    }

    pub(in crate::nle_face) fn still_at(t: i64) -> Option<Still> {
        let (tl, src) = synth_fixture();
        preview(&tl, &src, t).unwrap()
    }

    /// NLEPLAYAUDIO M3: a played tick is ONE render; its paint takes the played still (no `preview` render), which is the
    /// frame at the playhead the line shows: the first tick at 0, the next steps to 1.
    #[test]
    fn nleplayaudio_played_tick_renders_once() {
        let (mut f, _) = face();
        f.verb("play");
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.played().renders), (0, 1), "the first played tick is shown at its own playhead");
        assert!(f.play.pending.is_some());
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "the paint took the played still");
        assert_eq!(f.played().renders, 1);
        assert_eq!(f.still().cloned(), still_at(0));
        assert!(f.tick());
        let _ = f.frames();
        assert_eq!((f.state.playhead, f.played().renders), (1, 2));
        assert_eq!(f.still().cloned(), still_at(1));
        assert_eq!(TestPattern::read_counter(&f.still().unwrap().rgba, 64, 48), Some(14), "reel A, source tick 14");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// NLEPLAYAUDIO M3: each played tick hands the device rate / fps frames (48000 / 25 = 1920), stereo, L = R = the mono
    /// mix (reel A from source tick 13 at unity gain: the source's own samples).
    #[test]
    fn nleplayaudio_pcm_per_tick() {
        let (mut f, log) = face();
        f.verb("play");
        f.tick();
        f.tick();
        let p = pushes(&log);
        assert_eq!(p.len(), 2);
        for (k, s) in p.iter().enumerate() {
            assert!((s.len() as i64 / 2 - (SYNTH_RATE / 25) as i64).abs() <= 1, "{}", s.len());
            for (i, fr) in s.chunks_exact(2).enumerate() {
                assert_eq!(fr[0], fr[1]);
                assert_eq!(fr[0], synth_sample(0, (13 + k as u64) * 1920 + i as u64) as f32 / 32768.0, "tick {k} frame {i}");
            }
        }
        assert_eq!(f.played().pushed, 3840);
    }

    /// NLEPLAYAUDIO M3: the meters after two played ticks are `MixMeters::feed` of the same two ticks, bit for bit.
    #[test]
    fn nleplayaudio_meters_bit_for_bit() {
        let (mut f, _) = face();
        f.verb("play");
        f.tick();
        f.tick();
        let (tl, src) = synth_fixture();
        let mut m = MixMeters::default();
        m.feed(&tl, 0..1, &src).unwrap();
        m.feed(&tl, 1..2, &src).unwrap();
        assert_eq!(f.meters().levels(), m.levels());
        assert_eq!(f.meters().levels().len(), 2);
    }

    /// NLEPLAYAUDIO M3: the device starts paused, play releases it, stop pauses it then flushes; a 2x shuttle stays released and its tick is stretched (STRIAJKLTRANSPORT SR873); it was
    /// silent (paused, flushed, nothing pushed on its tick); a face with no device plays and pushes nothing.
    #[test]
    fn nleplayaudio_pause_flushes() {
        let (mut f, log) = face();
        assert_eq!(*log.lock().unwrap(), vec![Ev::Paused(true)]);
        f.verb("play");
        assert_eq!(log.lock().unwrap().last(), Some(&Ev::Paused(false)));
        assert!(f.played().live);
        f.tick();
        log.lock().unwrap().clear();
        f.verb("play");
        assert_eq!(*log.lock().unwrap(), vec![Ev::Paused(true), Ev::Flush]);
        assert!(!f.played().live);
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserText("l".into()));
        f.on(&SMessage::BrowserText("l".into()));
        assert_eq!((f.playing, f.rate), (true, 2));
        assert!(f.tick());
        assert_eq!(log.lock().unwrap().iter().filter(|e| !matches!(e, Ev::Push(_))).cloned().collect::<Vec<_>>(), vec![Ev::Paused(false)], "STRIAJKLTRANSPORT (SR873): the 2x shuttle stays released, nothing paused or flushed");
        assert_eq!((f.state.playhead, f.played().renders, f.played().pushed), (1, 2, 1920 + 1440)); // STRIAJKLTRANSPORT (SR873): the 2x tick pushes its stretch (3840 frames in, one 960-frame WSOLA window held: (3840 - 960) / 2)

        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        mute.verb("play");
        assert!(mute.tick());
        assert_eq!(mute.played(), PlayStats { renders: 1, pushed: 0, live: true });
    }

    /// NLEPLAYAUDIO M3: stopped, the line is the frame shown and the repaint is `preview`'s; a seek while playing repaints
    /// with `preview` at the new tick, and the next played tick renders there (the meters and the ring restart).
    #[test]
    fn nleplayaudio_stopped_repaint_is_preview() {
        let (mut f, log) = face();
        f.verb("play");
        f.tick();
        f.tick();
        f.verb("play");
        let _ = f.frames();
        assert_eq!((f.state.playhead, f.still().cloned()), (1, still_at(1)));
        f.verb("play");
        f.tick();
        assert_eq!(f.state.playhead, 2, "a resumed run steps past the tick it showed");
        f.state.seek(30);
        let _ = f.frames();
        assert_eq!(f.still().cloned(), still_at(30));
        log.lock().unwrap().clear();
        f.tick();
        assert_eq!(f.state.playhead, 30);
        assert_eq!(log.lock().unwrap().first(), Some(&Ev::Flush), "a range that does not continue flushes the ring");
        let _ = f.frames();
        assert_eq!(TestPattern::read_counter(&f.still().unwrap().rgba, 64, 48), Some(28));
    }
}

// ---- NLEFACEEXPORT (LEDGER SR694): the export verb, its job off the face's thread, the progress band (named tail block) ----

pub(super) use std::sync::Arc;
pub(super) use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub(super) use crate::nle_export::{AudioOut, Container, ExportError, ExportReport, H264Opts, PresetOpts, VIDEO_NAMES, VideoEncoder, export_as_with, pass1_stats, video_named_with}; // STRIAEXPORTPRESETS (SR871): the table with a preset's H.264 options
pub(super) use export_core::words::{Road, TwoPass}; // STRIAEXPORTWORDS (SR1419): THE export word table's road and two-pass mode

/// NLE5d (SR694): the export band's height (px), painted over the ruler's foot while an export runs.
pub const EXPORT_BAND_H: u32 = 2;

/// NLE5d (SR694): one export running off the face's thread: `nle_export::export_as_with` (the one door) over the face's
/// timeline (cloned at the verb) and its sources (the `Arc` the preview reads too). The thread stores the reading in
/// `done` / `total`; the face stores `cancel`, which the progress closure reads and refuses with the existing
/// `ExportError::Io(Interrupted, "cancelled")`. The result is the thread's return, joined once it has finished.
pub struct ExportJob {
    pub(super) dir: std::path::PathBuf,
    pub(super) done: Arc<AtomicU64>,
    pub(super) total: Arc<AtomicU64>,
    pub(super) cancel: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<Result<ExportReport, ExportError>>>,
    /// The fnv1a of the export line ([`job_line`]) the last [`Face::export_tick`] saw (a repaint only when it moved: done or the eta word, NLE5DEXPORTMESSAGEETABAND SR803).
    shown: u64,
    /// NLE5DEXPORTRANGE (SR717): the marked range exported (`None`: the whole timeline), named in the result line.
    pub(super) range: Option<std::ops::Range<i64>>, pub(super) video: String, pub(super) audio: AudioOut, pub(super) started: std::time::Instant, pub(super) rate_ema: f64, pub(super) rate_at: (std::time::Instant, u64), pub(super) passes: u8, chapters: String, pub(super) named: bool, pub(super) marker: Option<String>, // NLE5DEXPORTMESSAGEAUDIO (SR756): the video word and the audio the result line and the witness name; STRIAEXPORTRANGEBAND (SR9099): the entry is named on the running row (a queued start or a marker word, file tail); STRIAEXPORTNAMES (SR9124): the marker entry's real name, on the result line (file tail)
    pub(super) sgen: u64, pub(super) used: Option<Vec<timeline_core::SourceId>>, pub(super) timeline: Timeline, // STRIAEXPORTAGAINSNAPSHOT (SR9887): the timeline this job renders, kept for `export-again as-exported` (file tail); STRIAPROXYWORKERSCAN (SR9132): the sources the exported range reads (None: unknown, every reel) (file tail); STRIAPROXYSCAN (SR9116): the sources generation the export cloned (file tail)
    pub(super) opts: (H264Opts, u8), // STRIAEXPORTAGAINOPTS (SR9908): the H.264 options and scale the job started with, kept for export-again (file tail)
    pub(super) layout: (Container, bool), said: String, // STRIAEXPORTWORDS (SR1419): the container and crash-safe word (export-again keeps them); the choice in words, the result line's
}

impl Face {
    /// The `export` verb: `export [<dir>] [h264|png|i420|y4m|raw] [wav|aac[:KBPS]|mp4|none]` (default h264, wav audio: NLE5DEXPORTAUDIOOPTIONS SR722; a lone format word is the format, a lone
    /// other word the directory; no directory = `<document's dir>/<stem>-export`). Every outcome is the face's one message
    /// line `last_error`: a refusal (`export: busy (d/t)`, `export: no directory (no document path)`, `export: <dir>: <io>`,
    /// `export: unknown format ..`) at once; the result (a report, not an error) when [`Face::export_tick`] sees it finish.
    pub(super) fn export_verb(&mut self, v: &str) -> Option<bool> {
        let mut words = v.split_whitespace();
        if words.next() != Some("export") {
            return None;
        }
        let args: Vec<&str> = words.collect();
        let c = match export_core::words::parse(&args, self.presets, Road::Face, self.export_preset) { // STRIAEXPORTWORDS (SR1419): THE table's one parse (export_core::words): the last word written wins, every refusal before any dir or job
            Ok(c) => c,
            Err(e) => {
                self.notes.error = Some(format!("export: {e}"));
                return Some(true);
            }
        };
        if let Some((d, t)) = self.export_progress().filter(|_| self.export_queue.len() >= EXPORT_QUEUE_MAX) { // STRIAEXPORTQUEUE (SR881): busy = running and the queue full
            self.notes.error = Some(format!("export: busy ({d}/{t})"));
            return Some(true);
        }
        let idle = self.export.is_none();
        let started = self.export_dir(c.dir.as_deref()).and_then(|dir| {
            let range = self.choice_range(&c)?;
            self.export_or_queue(&dir, c.video, range, c.audio, (c.h264.clone(), c.scale), ExportPlan::of(&c)) // STRIAEXPORTQUEUE (SR881): a running job queues the request (file tail)
        });
        match started {
            Ok(()) if idle => { let room = self.room_line.take().map(|l| format!("; {l}")).unwrap_or_default(); self.notes.set(Some(format!("export: {}{room}", c.words()))) } // STRIAEXPORT-FIT (SR1460): a tight / may-not-fit / skipped line after it (nothing when it fits with room) // STRIAEXPORTWORDS (SR1419): the pre-run line, the effective choice in words, until the job's first frame (export_tick); a queued request has its queued line
            Ok(()) => {}
            Err(e) => self.notes.error = Some(format!("export: {e}")),
        }
        Some(true)
    }
    /// Start the job: the directory made here (a bad one refused by name, no thread), the encoder built on the thread
    /// (encoders are not `Send`), `range` (the marked range, NLE5DEXPORTRANGE SR717; `None`: the whole timeline), `audio` (the verb's word, default `AudioOut::Wav`, NLE5DEXPORTAUDIOOPTIONS SR722) into `Container::Mp4` (`nle export`'s defaults).
    /// `pause_at`: the job holds after frame k (k = 0: before the first, NLEFACEEXPORTJSONZERO SR1110) until cancelled ([`Face::export_paused_at`]).
    pub(super) fn start_export(&mut self, dir: &std::path::Path, fmt: &str, pause_at: Option<u64>, range: Option<std::ops::Range<i64>>, audio: AudioOut, (opts, scale): (H264Opts, u8), plan: ExportPlan) -> Result<(), String> { // STRIAEXPORTPRESETS (SR871): `opts` moved into the thread, as `fmt` is; STRIAEXPORTPRESETSNEXT (SR989): the preset's `scale` beside it; H264ENCTWOPASSQCOMPFACE (SR1076): the plan's two-pass (its options ride `opts`)
        if let Some((d, t)) = self.export_progress() {
            return Err(format!("busy ({d}/{t})"));
        }
        if !VIDEO_NAMES.contains(&fmt) {
            return Err(format!("unknown format {fmt} ({})", VIDEO_NAMES.join("|")));
        }
        self.striaaacratecapface_check(&range, audio)?; // STRIAAACRATECAPFACE (SR9871): an aac word above the mix's own cap is refused before any dir or thread (file tail)
        self.range_check(&range)?;
        let size = crate::nle_export::export_size(&self.state.timeline, self.striaaacratecapface_span(&range), &self.sources, fmt, &opts, audio, scale); // STRIAEXPORT-FIT (SR1460): THE one question, before the directory exists (every start: the verb's, a queued one's, a marker's, a replay's)
        self.room_line = crate::nle_export::room_check(size, &*(self.room_of)(dir), plan.skip_space, "skip-space-check")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let passes = 1 + (plan.two_pass && fmt == "h264") as u64; let span = self.striaaacratecapface_span(&range); let (done, total, cancel) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(crate::nle_export::export_total(&self.state.timeline, &span) * passes)), Arc::new(AtomicBool::new(false))); let span_used = span.clone(); // STRIAPROXYWORKERSCAN (SR9132): the span the clause's reels are read over; NLE5DEXPORTMESSAGEETATOTAL (SR820): the range resolved once, the total seeded before the spawn; STRIACLIPOFFMORE (SR9219): the whole span ends at the programme's end
        let (d, t, c) = (Arc::clone(&done), Arc::clone(&total), Arc::clone(&cancel));
        let kept = (opts.clone(), scale); // STRIAEXPORTAGAINOPTS (SR9908): the settings kept on the job before the thread takes them (file tail)
        let (layout, said) = ((plan.container, plan.fragmented), plan.said.clone()); // STRIAEXPORTWORDS (SR1419): the container and crash-safe word, and the choice in words for the result line
        let video = fmt.to_string(); let (tl, sources, path, fmt, span) = (self.state.timeline.clone(), Arc::clone(&self.sources), dir.to_path_buf(), fmt.to_string(), span);
        let handle = std::thread::Builder::new()
            .name("nle-export".into())
            .spawn(move || {
                let mut progress = |n: u64, of: u64| -> Result<(), ExportError> {
                    d.store(n, Relaxed);
                    t.store(of, Relaxed);
                    if pause_at == Some(n) {
                        while !c.load(Relaxed) {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                    if c.load(Relaxed) {
                        return Err(ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")));
                    }
                    Ok(())
                };
                progress(0, t.load(Relaxed))?; let video = crate::nle_export::scaled(face_video(&fmt, &tl, span.clone(), &sources, &path, ExportPlan { opts, ..plan }, &mut progress)?, scale); crate::nle_export::export_as_with_layout(&tl, span, &sources, &path, video, audio, layout.0, layout.1, &mut |n, of| progress(n + (passes - 1) * of, passes * of)) // H264ENCTWOPASSFACEPROGRESS (SR1093): pass 1 inside the one closure; pass 2 reads frames + n of 2 x frames; NLEFACEEXPORTJSONZERO (SR1110): reading 0 once before the first frame (the k = 0 hold); fold3-trunk: the encoder's options are the start's `opts` (a preset's, or the plan's words when no preset: SR871 refuses the two together), the frames through SR989's scaler
            })
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        let started = std::time::Instant::now(); self.export = Some(ExportJob { dir: dir.to_path_buf(), done, total, cancel, handle: Some(handle), shown: 0, chapters: self.export_chapters(&range), range, video, audio, started, rate_ema: 0.0, rate_at: (started, 0), named: false, sgen: self.sources_gen, marker: None, used: range_sources(&self.state.timeline, &span_used, &*self.sources, audio), timeline: self.state.timeline.clone(), opts: kept, passes: passes as u8, layout, said }); // STRIAEXPORTAGAINSNAPSHOT (SR9887): the clone the thread renders, the queued snapshot under SR914's swap (file tail); STRIAEXPORTRANGEBAND (SR9099): a plain start is unnamed (file tail); STRIAPROXYWORKERSCAN (SR9132): the range's reels, for the stale clause (file tail)
        Ok(())
    }
    /// The deterministic seam: start an export of `fmt` into `dir` that holds after frame `k` until it is cancelled (Esc,
    /// [`Face::cancel_export`]). The verb's own job is this with no hold.
    pub fn export_paused_at(&mut self, dir: &std::path::Path, fmt: &str, k: u64) -> Result<(), String> {
        self.start_export(dir, fmt, Some(k), self.export_range(), AudioOut::Wav, (H264Opts::default(), 1), ExportPlan::default()) // STRIAEXPORTPRESETSNEXT (SR989): unscaled
    }
    /// True while an export's result has not been reported.
    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }
    /// The running export's reading `(frames done, frames total)` (total seeded at the start from `nle_export::export_total`).
    pub fn export_progress(&self) -> Option<(u64, u64)> {
        self.export.as_ref().map(|j| (j.done.load(Relaxed), j.total.load(Relaxed)))
    }
    /// What the band shows: the done fraction while an export runs, `None` otherwise.
    fn export_frac(&self) -> Option<f64> {
        self.export_progress().map(|(d, t)| if t == 0 { 0.0 } else { (d as f64 / t as f64).min(1.0) }).or_else(|| self.loudness_frac()) // STRIALOUDNESSMORE (SR961): else the running loudness measure's fraction (file tail)
    }
    /// NLE5DEXPORTMESSAGEETA (SR796): the running export's remaining time from its rate so far ([`eta_of`] over the
    /// [`Face::export_progress`] pair and the job's `started`, SR756); `None` with no export, before the first frame, or under 1 ms.
    pub fn export_eta(&self) -> Option<Duration> {
        let j = self.export.as_ref()?;
        let (d, t) = self.export_progress()?;
        job_eta(j, d, t)
    }
    /// One clock tick for the export: a finished job's result goes to the message line and the job is cleared; true when
    /// that happened or the reading moved (the band repaints).
    pub fn export_tick(&mut self) -> bool {
        let Some(j) = self.export.as_mut() else { return false };
        if j.handle.as_ref().is_some_and(|h| h.is_finished()) {
            self.finish_export(); self.start_queued(); // STRIAEXPORTQUEUE (SR881): the next queued request starts as this one is reported (file tail)
            return true;
        }
        eta_sample(j, std::time::Instant::now()); let d = fnv1a(job_line(j).as_bytes());
        let ran = j.done.load(Relaxed) > 0;
        let moved = d != j.shown;
        if ran && self.notes.note.as_deref().is_some_and(|n| n.strip_prefix("export: ").is_some_and(|r| r == j.said || r.starts_with(&format!("{}; ", j.said)))) {
            self.notes.clear(); // STRIAEXPORTWORDS (SR1419): the pre-run line gives way to the running line at the first frame
        }
        let Some(j) = self.export.as_mut() else { return false };
        j.shown = d;
        moved
    }
    /// Esc's export arm: ask the running job to stop (its next frame refuses); false when none runs.
    pub fn cancel_export(&mut self) -> bool {
        let Some(j) = self.export.as_ref() else { return false };
        j.cancel.store(true, Relaxed); self.drop_queue_on_cancel(); // STRIAEXPORTQUEUE (SR881): Esc drops the waiting requests too; STRIAEXPORTQUEUEMORE (SR971): and names the dropped count (file tail)
        true
    }
    /// Block until the running export ends and report it as [`Face::export_tick`] would; false when none runs.
    pub fn wait_export(&mut self) -> bool {
        if self.export.is_none() {
            return false;
        }
        self.finish_export();
        true
    }
    /// Join the job and put its outcome on the message line: `export: <n> frames, <bytes> bytes, <video> + <audio> in <t> -> <dir>` (`<video>, no audio in <t>`), the cancel
    /// `export: cancelled at d/t frames; partial files left in <dir>`, or the refusal `export: <ExportError>`.
    fn finish_export(&mut self) {
        let Some(mut j) = self.export.take() else { return };
        let (d, t) = (j.done.load(Relaxed), j.total.load(Relaxed));
        let line = match j.handle.take().map(|h| h.join()) {
            Some(Ok(Ok(r))) => format!("export: {} frames{}{}, {} bytes, {} -> {}{}", r.frames, ticks_note(&j.range), r.lost_words(), r.bytes, export_words(&j.video, j.audio, &j.said, j.started.elapsed(), r.frames, (self.state.timeline.tb.den, self.state.timeline.tb.num)), j.dir.display(), chapters_done(&j.dir, &j.chapters)),
            Some(Ok(Err(ExportError::Io(e)))) if e.kind() == std::io::ErrorKind::Interrupted && j.cancel.load(Relaxed) => {
                format!("export: cancelled at {d}/{t} frames; partial files left in {}", j.dir.display())
            }
            Some(Ok(Err(e))) => format!("export: {e}"),
            _ => "export: the export thread panicked".to_string(),
        };
        self.notes.error = Some(marker_line(line, j.marker.as_deref())); self.watch_seen.export = Some(Vec::new()); self.export_stale(j.sgen, j.used.as_deref()); self.remember_export(&j); // STRIAPROXYSCAN (SR9116): an export cloned before a reload says so (file tail); STRIAEXPORTNAMES (SR9124): a marker entry's line names its marker (file tail); STRIAPROXYWORKERSCAN (SR9132): only the range's reels; STRIAEXPORTAGAIN (SR9183): the ended request kept for export-again (file tail)
        self.seq_follow_owed(); // STRIASEQUNDOEXPORT (SR9936): a follow the export refused runs now, before a queued export takes the sources (file tail)
    }
}

/// The export band over a painted canvas: rows `tracks_y - EXPORT_BAND_H .. tracks_y` (the ruler's foot), x `0 .. w * frac`,
/// in timeline_core view's `GUIDE` (the drag guide's token, the editor table's; NLE6VIEW-TOKENS owes palette_core).
/// `None` paints nothing.
fn paint_export(px: Vec<u8>, l: Layout, order: PixelOrder, frac: Option<f64>) -> Vec<u8> {
    let Some(f) = frac else { return px };
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    let y1 = l.tracks_y as i64;
    let x1 = (l.w as f64 * f.clamp(0.0, 1.0)).round() as i64;
    c.rect(0, y1 - EXPORT_BAND_H as i64, x1, y1, view::GUIDE);
    c.px
}

// ---- NLE5DEXPORTRANGE (LEDGER SR717): the in / out marks, the range an export takes, their ruler marks (named tail block) ----

impl Face {
    /// The marks `(in, out)` as set (either may be `None`).
    pub fn marks(&self) -> (Option<i64>, Option<i64>) {
        self.state.timeline.marks // NLE5DRANGESAVE (SR723)
    }
    /// The range an `export` takes: `in..min(out, end)` when both marks are set; `None` (the whole timeline) otherwise.
    /// The range is empty when an edit shortened the timeline to the in mark or before it ([`Face::range_check`] refuses).
    pub fn export_range(&self) -> Option<std::ops::Range<i64>> {
        self.state.timeline.export_range() // NLE5DRANGESAVE (SR723); STRIACHAPTERSCLIRANGE (SR9154): THE rule, lifted onto the Timeline (timeline_core lib.rs tail) so `nle export` reads it too
    }
    /// A marked range holding no tick of the timeline is refused by name (no directory made, no thread).
    pub(super) fn range_check(&self, range: &Option<std::ops::Range<i64>>) -> Result<(), String> {
        self.state.timeline.range_check(range) // NLE5DRANGESAVE (SR723); STRIACHAPTERSCLIRANGE (SR9154): THE refusal, lifted onto the Timeline (timeline_core lib.rs tail)
    }
}

/// The result line's range note: ` ticks <in>..<out>` for a marked export, nothing for the whole timeline.
pub(super) fn ticks_note(range: &Option<std::ops::Range<i64>>) -> String {
    range.as_ref().map(|r| format!(" ticks {}..{}", r.start, r.end)).unwrap_or_default()
}

/// The in / out marks over a painted canvas: each set mark a 1 px column at its tick's x over the ruler's rows
/// (`ruler_y .. tracks_y`), in timeline_core view's `GUIDE` (the export band's token). No mark set paints nothing.
fn paint_marks(px: Vec<u8>, l: Layout, order: PixelOrder, marks: (Option<i64>, Option<i64>)) -> Vec<u8> {
    if marks == (None, None) {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    for t in [marks.0, marks.1].into_iter().flatten() {
        let x = l.x_of(t);
        c.rect(x, l.ruler_y as i64, x + 1, l.tracks_y as i64, view::GUIDE);
    }
    c.px
}

// ---- NLE5DEXPORTAUDIOOPTIONS (LEDGER SR722): the export verb's audio word through the one audio table (named tail block) ----
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); its rule is a row there.

// ---- STRIAINFOREEL (LEDGER SR743): the face's message line — an error, else the selected clip's reel summary (named tail block) ----
// `last_error` stays THE message; its idle text is the selected clip's reel line (`<reel>: <nle::Sources::summary>`). It paints as
// one quiet line over the preview band's foot through the face's own `Labels` hook (the clip labels' style and ink, no fill),
// only when labels are on, so every labels-off golden is byte-identical. Owed: STRIA-INFO-REEL-STRIP (a message row of its own
// in timeline_core::view's Layout), STRIA-INFO-REEL-ELIDE (an ellipsis at the band's width: none is reachable here, the paint
// clips at it), STRIA-INFO-REEL-HOVER (the summary on hover over an unselected clip).

/// STRIAINFOREEL (SR743): the message line's height (px): a band shorter than this shows no message.
pub const MESSAGE_H: u32 = view::MESSAGE_H;

impl Face {
    /// The hovered clip's reel ([`Face::hovered_clip`], STRIAINFOREELHOVER SR762), else the selected clip's: `<reel name>: <summary>` (`nle::Sources::summary`); `None` with no clip
    /// selected or a reel with nothing to say.
    pub fn reel_line(&self) -> Option<String> {
        let c = self.reel_line_clip()?; self.clip_reel_line(c) // STRIASOURCEINFO (SR875): THE one `<reel>: <summary>` line (file tail); STRIASEQHOLESCOUNTALL (SR9842): THE line's clip is one fn the count's condition reads too (file tail)
    }
    /// The face's message line: the last error while one stands, else [`Face::reel_line`].
    pub fn message_text(&self) -> Option<String> {
        self.with_frame_lost(self.message_line())
    }
    fn message_line(&self) -> Option<String> {
        self.entry_line().or_else(|| self.notes.error.clone().or_else(|| self.info_text()).or_else(|| self.notes.xform.clone()).or_else(|| self.notes.preset.clone()).or_else(|| self.notes.note.clone())).or_else(|| self.export.as_ref().map(|j| job_line(j) + &self.running_note() + &self.waiting_note())).or_else(|| self.shuttle_line()).or_else(|| self.roll_tool_note()).or_else(|| self.ripple_all_note()).or_else(|| self.state.source_line()).or_else(|| self.stack_note()).or_else(|| self.marks_loop_line()).or_else(|| self.reel_line()).or_else(|| self.picked_line()) // STRIAXFORMPRESETS (SR938): the placement line after a pip / scale word (file tail) // STRIAJKLMORE (SR945): the shuttle rate after the export line (file tail); STRIAEXPORTQUEUEMORE (SR971): the running row names the waiting count (file tail); STRIAEXPORTPRESETSNEXT (SR989): the picked preset as the last fallback (file tail); STRIAOPACITYNEXT (SR993): a standing note after the error (file tail); STRIAGAPSTHREE (SR9028): the face note after the error (file tail); STRIARIPPLETHREE (SR9034): the tool's line while it is on; STRIASOURCEVIEWER (SR9045): the loaded source's standing line (timeline_core editor.rs tail); STRIASTACKTOOL (SR9093): the layer count under the playhead (file tail).; STRIAGOTOMORE (SR9097): the open entry line wins the row (file tail); STRIAEXPORTRANGEBAND (SR9099): the running entry's name (file tail); STRIALOOPMARKSPAINT (SR9349): a running loop-marks names its range before the reel line (file tail)
    }
    /// The message over a painted canvas: one line at x 4, baseline the message row's foot - 4, clipped to the canvas width, through
    /// [`Labels`]; unchanged with labels off, on the tracks Surface, or a band under [`MESSAGE_H`].
    fn paint_message(&self, px: Vec<u8>, l: Layout, role: Role) -> Vec<u8> {
        let Some(style) = self.labels.as_ref() else { return px };
        if role == Role::Tracks || l.message_h < MESSAGE_H {
            return px;
        }
        let px = self.paint_tc(px, l); let Some(text) = self.message_text() else { return px }; // STRIATIMECODEDISPLAY (SR872): the readout on the row's left half first (file tail)
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        view::Text::text(&mut Labels(style, Some(&self.lcache)), &mut c, &text, (self.tc_split(l) + 4) as f32, (l.message_y + l.message_h) as f32 - 4.0, (self.tc_split(l) as i32, l.w as i32)); self.paint_entry_hint(&mut c, l, &text); // STRIATIMECODEDISPLAY (SR872): the right half while the readout shows (x 4, the whole row, off) // STRIAPERFLABELSHAPE (SR935): the message line through the cache (file tail); STRIAENTRYHINT (SR9193): the dim hint after the entry (file tail)
        c.px
    }
}

