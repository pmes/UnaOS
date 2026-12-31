// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 8623-9710,
//! the blocks STRIARIPPLETHREE to STRIAKMETER, moved whole.

use super::*;

// ---- STRIARIPPLETHREE (LEDGER SR9034): the ripple-all tool — a face mode that makes a ripple drag run on every track (named tail block) ----
// Every modifier on the selected clip's edge zone is taken (SR850), so the all-tracks ripple drag (NLE-RIPPLE-ALL-DRAG) is
// a face TOOL in the roll tool's shape: `ripple-all` (VERBS, the Ripple All button, the key `A`) turns it on / off, a
// view-only toggle (no undo step, the document stays clean). While it is on, `press` maps the begun drag through
// timeline_core's `Drag::synced`: a shift-drag on the selected clip's trim handle (SR850's ripple) commits as SR953's ONE
// `EditorState::ripple_trim_all` (every track's twin trims, every track's later material follows, one undo step); every
// other drag is unchanged. `message_text` names the tool after the export line. Default off: every golden is unchanged.
// Owed: NLE-RIPPLE-ALL-KERNEL (the Player's tool needs a new EDIT_KEYS byte), NLE-RIPPLE-ALL-PAINT (a cue on the band).


impl Face {
    /// STRIARIPPLETHREE: the ripple-all tool is on.
    pub fn ripple_all(&self) -> bool {
        self.core.ripple_all
    }
    /// The tool's line for [`Face::message_text`] while it is on.
    pub(super) fn ripple_all_note(&self) -> Option<String> {
        timeline_core::face::notes::ripple_all_note(&self.core) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}

// ---- STRIASLIPVIEWTHREE (LEDGER SR9036): a slide's four cells, each cell's source timecode (named tail block) ----
// Two additions to SR858's ONE pair (`Face::slip_refresh`: its render through `preview`, its cache, its throttle and the
// serve clock unchanged). A slide (a Ctrl / Cmd Slide drag or a held `slide` word) shows FOUR cells: the butted previous
// clip's new last frame | the slid clip's own first | its own last | the butted next clip's new first (a side with no
// butted neighbour FIELD; neither butted: no pair, SR946's rule), composed by SR858's `slip_split` nested twice. Each cell
// carries the SOURCE timecode of the frame it shows (`edl::timecode` of the cell clip's `src_in + t - at`), painted with
// labels on at the cell's foot inside the letterbox rect `paint_in` uses (THE geometry `SizePolicy::Letterbox.place`), so
// the text keeps its size whatever the pair's scale; with labels off not a pixel changes. Owed: NLE3E-SLIP-VIEW-ASYNC,
// NLE3E-SLIP-VIEW-KERNEL.

/// STRIASLIPVIEWTHREE (SR9036): the cells SR858's loop renders. A slip: SR946's two cells as they are. A slide: the
/// previous clip's cell, the slid clip's own first (`at`) and last (`end - 1`) frame, the next clip's cell.
pub(super) fn slipthree_cells(tl: &Timeline, track: usize, idx: usize, slide: bool, two: [Option<(Timeline, i64)>; 2]) -> Vec<Option<(Timeline, i64)>> {
    let [prev, next] = two;
    if !slide {
        return vec![prev, next];
    }
    match slip_clip_timeline(tl, track, idx) {
        Some((own, c)) => vec![prev, Some((own.clone(), c.at)), Some((own, c.end() - 1)), next],
        None => vec![prev, next],
    }
}

/// STRIASLIPVIEWTHREE (SR9036): the cells side by side through SR858's ONE [`slip_split`]: two cells as SR858 did; four
/// as two halves (each a `slip_split` pair) split again, so each half lands 1:1 in its outer cell.
pub(super) fn slipthree_split(cells: &[Option<Still>]) -> Option<Still> {
    let at = |i: usize| cells.get(i).and_then(|c| c.as_ref());
    if cells.len() == 4 {
        let (l, r) = (slip_split(at(0), at(1)), slip_split(at(2), at(3)));
        return slip_split(l.as_ref(), r.as_ref());
    }
    slip_split(at(0), at(1))
}

/// STRIASLIPVIEWTHREE (SR9036): each cell's source timecode: the cell clip's source tick at the shown tick
/// (`src_in + t - at`) as `HH:MM:SS:FF` at the timeline's fps (25 when it has none); a FIELD cell `None`.
pub(super) fn slipthree_tcs(cells: &[Option<(Timeline, i64)>]) -> Vec<Option<String>> {
    cells
        .iter()
        .map(|c| {
            c.as_ref().and_then(|(one, t)| {
                let clip = one.tracks.first()?.clips.first()?;
                Some(timeline_core::edl::timecode(clip.src_in + (*t - clip.at), one.fps().unwrap_or(25)))
            })
        })
        .collect()
}

/// STRIASLIPVIEWTHREE (SR9036): where each of `n` cells' timecode goes when a `sw` x `sh` composite is letterboxed into the
/// `w` x `h` preview band (THE geometry `SizePolicy::Letterbox.place`, the rect `paint_in`'s `blit_fit` fills): per cell
/// `(x, baseline, clip)` = the cell's left + 4, the rect's foot - 4, the cell's columns. Any size 0 or no cell: none.
pub fn slip_tc_spots(sw: u32, sh: u32, w: u32, h: u32, n: usize) -> Vec<(f32, f32, (i32, i32))> {
    if sw == 0 || sh == 0 || w == 0 || h == 0 || n == 0 {
        return Vec::new();
    }
    let d = timeline_core::SizePolicy::Letterbox.place(sw as usize, sh as usize, w as usize, h as usize).dst;
    (0..n)
        .map(|i| {
            let (x0, x1) = (d.x + i * d.w / n, d.x + (i + 1) * d.w / n);
            (x0 as f32 + 4.0, (d.y + d.h) as f32 - 4.0, (x0 as i32, x1 as i32))
        })
        .collect()
}

impl Face {
    /// STRIASLIPVIEWTHREE (SR9036): the cells' timecodes over a painted canvas (one line per cell at [`slip_tc_spots`],
    /// through [`Labels`]); unchanged with labels off, on the tracks Surface, or with no pair showing.
    pub(super) fn slipthree_paint_tc(&self, px: Vec<u8>, l: Layout, role: Role) -> Vec<u8> {
        let Some(style) = self.labels.as_ref() else { return px };
        if role == Role::Tracks {
            return px;
        }
        let Some(v) = self.slip_view.as_ref() else { return px };
        let Some(s) = v.still.as_ref() else { return px };
        let spots = slip_tc_spots(s.width, s.height, l.w, l.preview_h, v.tcs.len());
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        for (tc, (x, baseline, clip)) in v.tcs.iter().zip(spots) {
            if let Some(tc) = tc {
                view::Text::text(&mut Labels(style, Some(&self.lcache)), &mut c, tc, x, baseline, clip);
            }
        }
        c.px
    }
    /// STRIASLIPVIEWTHREE (SR9036): the shown pair's cells' source timecodes, left to right (a FIELD cell `None`).
    pub fn slip_timecodes(&self) -> Option<&[Option<String>]> {
        self.slip_view.as_ref().filter(|v| v.still.is_some()).map(|v| v.tcs.as_slice())
    }
}

#[cfg(test)]
mod striaslipviewthree_tests {
    use super::*;

    /// A `w` x `h` still of one byte value.
    fn px(w: u32, h: u32, v: u8) -> Still {
        Still { width: w, height: h, rgba: vec![v; (w * h * 4) as usize] }
    }

    /// Rule: a slip keeps SR946's two cells; a slide's four are [previous clip's last, own first, own last, next's first].
    #[test]
    fn striaslipviewthree_cells_kats() {
        let (tl, _src) = synth_fixture();
        let (a, b) = (tl.tracks[0].clips[0], tl.tracks[0].clips[1]);
        let tick = |c: &Option<(Timeline, i64)>| c.as_ref().map(|(one, t)| (one.tracks[0].clips[0], *t));
        let s = slipthree_cells(&tl, 0, 1, false, slip_cells(&tl, 0, 1, false).unwrap());
        assert_eq!(s.iter().map(tick).collect::<Vec<_>>(), vec![Some((b, 10)), Some((b, 19))]);
        let s = slipthree_cells(&tl, 0, 1, true, slip_cells(&tl, 0, 1, true).unwrap());
        assert_eq!(s.iter().map(tick).collect::<Vec<_>>(), vec![Some((a, 9)), Some((b, 10)), Some((b, 19)), None]);
        assert_eq!(slipthree_tcs(&s), vec![Some("00:00:00:22".to_string()), Some("00:00:00:00".to_string()), Some("00:00:00:09".to_string()), None]);
    }

    /// Rule: four cells land as exact quarters (each half 1:1 in its outer cell); a missing cell is FIELD; two cells are
    /// SR858's `slip_split`.
    #[test]
    fn striaslipviewthree_split_kats() {
        let s = slipthree_split(&[Some(px(2, 1, 1)), Some(px(2, 1, 2)), Some(px(2, 1, 3)), None]).unwrap();
        assert_eq!((s.width, s.height), (8, 1));
        let mut want = [vec![1u8; 8], vec![2u8; 8], vec![3u8; 8]].concat();
        want.extend(FIELD.repeat(2));
        assert_eq!(s.rgba, want);
        assert_eq!(slipthree_split(&[Some(px(2, 1, 1)), Some(px(2, 1, 2))]), slip_split(Some(&px(2, 1, 1)), Some(&px(2, 1, 2))));
        assert_eq!(slipthree_split(&[None, None]), None);
    }

    /// Rule: the spots sit at each cell's left + 4 and the letterbox rect's foot - 4, clipped to the cell's columns.
    #[test]
    fn striaslipviewthree_tc_spots_kats() {
        assert_eq!(slip_tc_spots(160, 50, 320, 100, 2), vec![(4.0, 96.0, (0, 160)), (164.0, 96.0, (160, 320))]);
        assert_eq!(slip_tc_spots(160, 50, 320, 100, 4).iter().map(|s| s.0).collect::<Vec<_>>(), vec![4.0, 84.0, 164.0, 244.0]);
        assert_eq!(slip_tc_spots(100, 100, 320, 100, 1), vec![(114.0, 96.0, (110, 210))], "pillarbox");
        assert_eq!(slip_tc_spots(320, 50, 320, 100, 1), vec![(4.0, 71.0, (0, 320))], "letterbox");
        assert!(slip_tc_spots(0, 50, 320, 100, 2).is_empty() && slip_tc_spots(160, 50, 320, 100, 0).is_empty());
    }

    /// Rule: with labels off the timecodes paint nothing (byte-equal without them); with labels on they change pixels
    /// only inside the pair's letterbox rect of the preview band.
    #[test]
    fn striaslipviewthree_timecodes_paint_only_with_labels() {
        for labels in [false, true] {
            let (tl, src) = synth_fixture();
            let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, labels);
            face.state.select_at(0, 12).unwrap();
            assert!(face.verb("slip+"));
            let with = face.paint();
            assert!(face.slip_timecodes().is_some_and(|t| t.len() == 2 && t.iter().all(|c| c.is_some())));
            let (sw, sh) = face.slip_view().map(|s| (s.width, s.height)).unwrap();
            face.slip_view.as_mut().unwrap().tcs = vec![None, None];
            let without = face.paint();
            if !labels {
                assert_eq!(with, without, "labels off: not a pixel");
                continue;
            }
            let l = face.layout_for(Role::Whole).with_message(true);
            let d = timeline_core::SizePolicy::Letterbox.place(sw as usize, sh as usize, l.w as usize, l.preview_h as usize).dst;
            let diff: Vec<(usize, usize)> = (0..with.len() / 4).filter(|&i| with[i * 4..i * 4 + 4] != without[i * 4..i * 4 + 4]).map(|i| (i % l.w as usize, i / l.w as usize)).collect();
            assert!(!diff.is_empty(), "labels on: the timecodes paint");
            assert!(diff.iter().all(|&(x, y)| x >= d.x && x < d.x + d.w && y >= d.y && y < d.y + d.h), "only inside the pair's rect");
        }
    }
}

// ---- STRIATCTHREE (LEDGER SR9030): the play clock reads an NTSC time base (named tail block) ----
// `serve`'s clock stepped a 30000/1001 timeline (now read from a drop-frame EDL) at the fallback 25 fps. An NTSC base
// `1001/(k*1000)` ticks every `tb.to_ns(1)`; every other base is `1_000_000_000 / fps` as before (byte-identical).

/// STRIATCTHREE (SR9030): the face clock's period (ns) for time base `tb`; `fps` is the rate for any base that is not NTSC.
pub fn clock_ns(tb: timeline_core::Timebase, fps: u32) -> u64 {
    if timeline_core::edl::ntsc_nominal(tb).is_some() { tb.to_ns(1).max(1) as u64 } else { 1_000_000_000 / fps.max(1) as u64 }
}

#[cfg(test)]
mod striatcthree_tests {
    use super::*;
    use timeline_core::Timebase;

    /// STRIATCTHREE (SR9030) M3: 30000/1001 ticks every 33_366_667 ns, 60000/1001 every 16_683_333 ns; a 1/n base is today's
    /// `1_000_000_000 / fps`.
    #[test]
    fn striatcthree_clock_reads_ntsc() {
        assert_eq!(clock_ns(Timebase { num: 1001, den: 30000 }, 25), 33_366_667);
        assert_eq!(clock_ns(Timebase { num: 1001, den: 60000 }, 25), 16_683_333);
        assert_eq!(clock_ns(Timebase { num: 1, den: 25 }, 25), 40_000_000);
        assert_eq!(clock_ns(Timebase { num: 1, den: 30 }, 30), 1_000_000_000 / 30);
    }
}

// ---- STRIAPERFTHREE (LEDGER SR9037): the painted preview band kept by still (named tail block) ----
// SR890 measured `paint_in` filling the preview band FIELD and nearest-scaling the still into it per output pixel on every
// paint. Inside the one painter nothing else paints rows `0..preview_h` (the ruler, markers, rows and playhead start at
// `ruler_y >= preview_h`; label glyphs rise at most 9 / 15 px over baselines `ry + 9` / `y0 + 15`), so the band's bytes are a
// function of (the still, the width, min(preview_h, h), the byte order) alone. SR918's `PreviewCache` now keeps those bytes
// from the paint that made them, keyed on the still's VALUE (the fold's slip pair and scrub stills are other values, so a
// generation key would go stale); a repeat paint paints without the still and copies the kept band back: the same bytes,
// no blit re-implemented. Bypassed while playing or dragging (a new still every paint). Overlays painted after `paint_in`
// returns (the message row, meters, help, the siblings' outlines) stay outside `band`. Owed: NLE-PERF-DAMAGE.

/// STRIAPERFTHREE (SR9037): the band's key (width, rows, byte order, the still), its bytes, and the hits made.
pub(super) struct BandPx {
    w: u32,
    rows: u32,
    order: Order,
    still: Still,
    px: Vec<u8>,
    hits: u64,
}

impl PreviewCache {
    /// THE paint `paint` (timeline_core's `paint_in` with the face's labels) with the band rows `0..min(preview_h, h)` kept
    /// by `still`: a hit paints with no still and copies the kept rows back; a miss paints with the still and keeps its rows.
    /// No still, `moving` (playing / a drag) or an empty band: `paint(still)` as before.
    pub(super) fn band(&self, l: Layout, order: Order, still: Option<&Still>, moving: bool, paint: impl Fn(Option<&Still>) -> Vec<u8>) -> Vec<u8> {
        let rows = l.preview_h.min(l.h);
        let n = l.w as usize * rows as usize * 4;
        let Some(s) = still.filter(|_| !moving && n > 0) else { return paint(still) };
        let mut g = self.band.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = g.as_mut().filter(|b| b.w == l.w && b.rows == rows && b.order == order && b.still == *s) {
            let mut px = paint(None);
            if px.len() >= n && b.px.len() == n {
                px[..n].copy_from_slice(&b.px);
                b.hits += 1;
                return px;
            }
            return paint(Some(s));
        }
        let px = paint(Some(s));
        if px.len() >= n {
            let hits = g.as_ref().map_or(0, |b| b.hits);
            *g = Some(BandPx { w: l.w, rows, order, still: s.clone(), px: px[..n].to_vec(), hits });
        }
        px
    }
}

impl Face {
    /// STRIAPERFTHREE (SR9037): how many paints copied the kept preview band instead of scaling the still.
    pub fn band_hits(&self) -> u64 {
        self.pcache.band.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |b| b.hits)
    }
}

#[cfg(test)]
mod striaperfthree_tests {
    use super::*;

    fn face(order: PixelOrder, labels: bool) -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), order, labels);
        f.state.playhead = 3;
        f
    }

    fn pixels(blits: Vec<SMessage>) -> Vec<u8> {
        match blits.into_iter().last() {
            Some(SMessage::SurfaceBlit { pixels, .. }) => pixels,
            _ => panic!("a blit"),
        }
    }

    /// STRIAPERFTHREE M3: a repeat paint copies the kept band and paints the same bytes.
    #[test]
    fn striaperfthree_band_repaint_copies() {
        let mut f = face(PixelOrder::Rgba, false);
        let a = pixels(f.frames());
        assert!(f.still().is_some(), "the synth reel gives a still at tick 3");
        assert_eq!(f.band_hits(), 0);
        let b = pixels(f.frames());
        assert_eq!(f.band_hits(), 1);
        assert_eq!(a, b);
    }

    /// STRIAPERFTHREE M3: a hit's bytes are a miss's bytes, in both byte orders, labels on.
    #[test]
    fn striaperfthree_band_bytes_identical() {
        for order in [PixelOrder::Rgba, PixelOrder::Bgra] {
            let mut a = face(order, true);
            a.frames();
            let hit = pixels(a.frames());
            assert_eq!(a.band_hits(), 1);
            let mut b = face(order, true);
            assert_eq!(hit, pixels(b.frames()), "{order:?}");
        }
    }

    /// STRIAPERFTHREE M3: a new still misses and paints what a fresh face paints; playing bypasses the band.
    #[test]
    fn striaperfthree_band_key_and_motion() {
        let mut f = face(PixelOrder::Rgba, false);
        f.frames();
        f.state.playhead = 10;
        let got = pixels(f.frames());
        assert_eq!(f.band_hits(), 0, "a new still is a miss");
        let mut fresh = face(PixelOrder::Rgba, false);
        fresh.state.playhead = 10;
        assert_eq!(got, pixels(fresh.frames()));
        f.frames();
        assert_eq!(f.band_hits(), 1);
        f.playing = true;
        f.frames();
        assert_eq!(f.band_hits(), 1, "playing: the band is not read");
        f.playing = false;
        let none = PreviewCache::default();
        let l = view::Layout::of(320, 240, &f.state);
        let px = none.band(l, Order::Rgba, None, false, |s| { assert!(s.is_none()); vec![7; 4] });
        assert_eq!(px, vec![7; 4], "no still: the paint as before");
    }
}
// ---- STRIAMARKERCHAPTERS (LEDGER SR9046): the chapters sidecar beside an export (named tail block) ----
// `start_export` keeps the timeline's markers inside the exported range as an ffmetadata chapters text
// (`Timeline::chapters`, times from the one `Timebase::to_ns`) in `ExportJob.chapters`, computed on the face's thread from
// the same timeline the export thread clones; `finish_export` writes it to `<dir>/chapters.txt` ONLY on a finished export
// with at least one chapter and names it as one clause on the done line. No markers in range, a cancel or a refusal: no file.

/// STRIAMARKERCHAPTERS (SR9046): the sidecar's name in the export directory.
pub const CHAPTERS_FILE: &str = "chapters.txt";

impl Face {
    /// The chapters text of the markers inside the range an export takes (`range`: the marked range, `None` the whole
    /// timeline, `start_export`'s span rule); empty when no marker stands in it.
    pub(super) fn export_chapters(&self, range: &Option<std::ops::Range<i64>>) -> String {
        self.state.timeline.chapters(range.clone().unwrap_or(0..self.state.timeline.end()))
    }
}

/// Write `text` to `<dir>/chapters.txt` and word the done line's clause: `, chapters.txt <n> chapter(s)`, or
/// `, chapters.txt: <io error>` (the movie stands); "" (and no file) when `text` is empty.
pub fn chapters_done(dir: &std::path::Path, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let n = text.lines().filter(|l| *l == "[CHAPTER]").count();
    match std::fs::write(dir.join(CHAPTERS_FILE), text) {
        Ok(()) => format!(", {CHAPTERS_FILE} {n} chapter{}", if n == 1 { "" } else { "s" }),
        Err(e) => format!(", {CHAPTERS_FILE}: {e}"),
    }
}
// ---- STRIACLIPSPEEDTHREE (LEDGER SR9031): the ripple speed button — bare `rspeed` cycles SPEED_CYCLE with a ripple (named tail block) ----

// ---- STRIATRACKSTHREE (LEDGER SR9038): the track header column on the face (named tail block) ----
// NLE-TRACK-HEADER: the `headers` word toggles timeline_core's header column (`Layout::with_headers`, THE layout the face
// paints and hits); it is view-only (no commit, the document stays clean). While it shows, a click on a row's header
// (`Layout::header_at`) fires THE `target <label>` word, the editor's insert target (STRIATARGETHEADER SR9215: `pick_header`);
// any other click leaves it, and timeline_core's `retrack` moves it with a track add or remove. Bare `track-` with a target is
// the explicit `track- <ch>` THE verb already takes (only while the column shows). Off by default: no column.
impl Face {
    /// The word the track road runs: bare `track-` while the column shows and the editor has an insert target names that
    /// track (STRIATARGETHEADER SR9215: ONE target, kept right by timeline_core's `retrack`); any other word as it is.
    pub(super) fn headed(&self, v: &str) -> String {
        match self.state.target.filter(|_| self.core.headers).and_then(|t| self.state.timeline.track_word(t)) {
            Some(word) if v.trim() == "track-" => format!("track- {word}"),
            _ => v.to_string(),
        }
    }
}
// ---- STRIATHUMBNAILSTHREE (LEDGER SR9044): the visible tiles are never evicted (named tail block) ----
// SR839's `Thumbs::insert` dropped the OLDEST entry at THUMB_CACHE with no regard for the paint in hand: a view wanting more
// tiles than the cap (SR949's filmstrip on a wide canvas or many rows) evicted tiles that same paint wanted, so every paint
// re-decoded THUMBS_PER_PAINT of them, `pending` never cleared and `serve`'s clock decoded forever. RULE (the same map,
// `thumb_for` and budget; seq untouched, so "a hit refreshes nothing" stays true):
// * `fill`'s one loop marks every key `view::thumb_want` tests into `wanted` (`want`'s semantics, SR10173; `fill_strip` is gone).
// * `insert` evicts the oldest key that is NOT `spared` (wanted by this paint or kept from the last one); none such: no
//   eviction, the map holds the visible set past the cap.
// * `begin_paint` (the first line of `fill`) rolls the sets (`kept` = the last paint's `wanted`) and trims the map back to
//   THUMB_CACHE oldest-first among keys the last paint did not want, so a view that moved gives its memory back.
// Steady state over an unchanged view: zero decodes and `pending` false. SR997 (worker folds on `thumb_for` / `wave_fill`)
// and SR9019 (`fill` one loop over `view::thumb_want`, `fill_strip` deleted) touch the same fns on their branches: at the
// fold the `want` marking goes inside that one loop; `spared` / `begin_paint` stay as written.

impl Thumbs {
    /// STRIATHUMBNAILSTHREE (SR9044): mark `(src, tick)` wanted by this paint; true when it is keyed already.
    fn want(&mut self, src: timeline_core::SourceId, tick: i64) -> bool {
        self.wanted.insert((src, tick));
        self.map.contains_key(&(src, tick))
    }
    /// STRIATHUMBNAILSTHREE (SR9044): key `k` was wanted by this paint or the last one (never evicted).
    pub(super) fn spared(&self, k: &(timeline_core::SourceId, i64)) -> bool {
        self.wanted.contains(k) || self.kept.contains(k)
    }
    /// STRIATHUMBNAILSTHREE (SR9044): a paint starts: the last paint's wanted keys are kept, and the map trims back to
    /// THUMB_CACHE, the oldest unkept first.
    pub(super) fn begin_paint(&mut self) {
        self.kept = std::mem::take(&mut self.wanted);
        while self.map.len() > THUMB_CACHE {
            let Some(old) = self.map.iter().filter(|e| !self.kept.contains(e.0)).min_by_key(|e| (e.1).0).map(|e| *e.0) else { break };
            self.map.remove(&old);
        }
    }
}

#[cfg(test)]
mod striathumbnailsthree_tests {
    use super::*;

    fn still() -> Option<Still> {
        Some(Still { width: 1, height: 1, rgba: vec![1, 2, 3, 255] })
    }

    #[test]
    fn striathumbnailsthree_wanted_tiles_outlive_the_cap() {
        let mut t = Thumbs::default();
        let id = timeline_core::SourceId(0);
        t.begin_paint();
        for i in 0..=THUMB_CACHE as i64 {
            assert!(!t.want(id, i));
            t.insert((id, i), still());
        }
        assert_eq!(t.map.len(), THUMB_CACHE + 1, "every key the paint wants stays past the cap");
        assert!(t.get(id, 0).is_some(), "the oldest wanted key was not evicted");
        t.begin_paint();
        assert_eq!(t.map.len(), THUMB_CACHE + 1, "the next paint keeps the last paint's keys");
        assert!((0..=THUMB_CACHE as i64).all(|i| t.want(id, i)), "the same view: every key a hit, no decode");
        println!("striathumbnailsthree: {} wanted keys kept over a cap of {}", t.map.len(), THUMB_CACHE);
    }

    #[test]
    fn striathumbnailsthree_eviction_takes_the_oldest_unwanted() {
        let mut t = Thumbs::default();
        let id = timeline_core::SourceId(0);
        for i in 0..THUMB_CACHE as i64 {
            t.insert((id, i), still());
        }
        t.begin_paint();
        for i in 0..10 {
            assert!(t.want(id, i));
        }
        t.insert((id, 1000), still());
        assert_eq!(t.map.len(), THUMB_CACHE);
        assert!(t.get(id, 0).is_some(), "a wanted key survives though it is the oldest");
        assert!(!t.map.contains_key(&(id, 10)), "the oldest unwanted key went");
        assert!(t.get(id, 1000).is_some());
    }

    #[test]
    fn striathumbnailsthree_trim_back_after_the_view_moves() {
        let mut t = Thumbs::default();
        let id = timeline_core::SourceId(0);
        t.begin_paint();
        for i in 0..THUMB_CACHE as i64 + 40 {
            t.want(id, i);
            t.insert((id, i), still());
        }
        assert_eq!(t.map.len(), THUMB_CACHE + 40);
        t.begin_paint(); // the view moved: this paint wants other keys
        t.want(id, 5000);
        t.begin_paint(); // the paint after it: the old view's keys are no longer kept
        assert_eq!(t.map.len(), THUMB_CACHE, "trimmed back to the cap");
        assert!(!t.map.contains_key(&(id, 39)) && t.get(id, 40).is_some(), "oldest first");
    }
}
// ---- STRIAMARKERRANGES (LEDGER SR9052): the marker marks word's note and refusals; range-end names (named tail block) ----
// `marker marks` (the Marker Marks button) is timeline_core's `EditorState::verb` word (SR723's marks commit: one or none);
// the face words the result: a success is the note `marks <in>..<out> from marker M1`, a refusal is `last_error`
// (`marker marks: no marker at or before <tc>`, `marker marks: M1 is a point marker (no range)`). A marker jump that lands
// on a range end names it `M1 end` (a marker standing on that tick is named instead).

impl Face {
    /// The name a marker jump word gives tick `t`: the marker at `t`, else `<name> end` of a marker whose range ends at `t`.
    pub(super) fn marker_jump_name(&self, t: i64) -> String {
        let tl = &self.state.timeline;
        tl.marker_at(t).map(|m| m.name.clone()).or_else(|| tl.markers.iter().find(|m| m.len > 0 && m.at + m.len == t).map(|m| format!("{} end", m.name))).unwrap_or_default()
    }
    /// The `marker marks` word (`timeline_core::editor::marker_marks_word`) through the one dispatch, with its note or
    /// refusal; `None` for any other word.
    pub(super) fn marker_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_marks_word(v) {
            return None;
        }
        let ph = self.state.playhead;
        let before = self.state.timeline.marker_before(ph).map(|m| (m.name.clone(), m.at, m.len));
        let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
        match (r, before) {
            (Ok(()), Some((name, at, len))) => self.notes.set(Some(format!("marks {}..{} from marker {name}", self.marker_tc(at), self.marker_tc(at + len)))),
            (Err(EditError::Marker), None) => self.notes.error = Some(format!("marker marks: no marker at or before {}", self.marker_tc(ph))),
            (Err(EditError::Marker), Some((name, _, 0))) => self.notes.error = Some(format!("marker marks: {name} is a point marker (no range)")),
            (r, _) => self.notes.error = Some(format!("marker marks: {}", r.err().map_or_else(String::new, |e| e.to_string()))),
        }
        Some(true)
    }
}
// ---- STRIAXFORMTHREE (LEDGER SR9033): the placement drag on the preview picture and its routing (named tail block) ----
// NLE-XFORM-DRAG on the face: `Face::on`'s first line hands every message here first. A press on a PLACED primary's rect in
// the preview picture (the split face's preview Surface, or an unsplit face's preview band through `takes`) begins
// timeline_core's `view::XformDrag` over the layout the face paints that band with (`layout_for(..).with_message(..)`)
// and the preview still's size (`self.still`, else ONE `preview` call: THE frame road); while live, that Surface's moves
// update it, its release commits ONCE (`XformDrag::finish`: `EditorState::set_xform`; the message row then reads the
// placement through [`placement_note`], SR938's line; a refusal is `last_error` as `xform-drag: <e>`), Escape drops it;
// the one-Surface face keeps its `pointer` through them as `press` / `release` do. Anything else (no drag, a press off a
// placed rect, the help shown) returns `None`: the old road, unchanged. At the fold this call follows SR962's meter click
// and follows SR960's `crop_drag_on` on the same line; `CropDrag::begin` does not look at the placement, so a press it takes
// (a picture edge, or inside a cropped clip's rect, placed or not) is the crop drag's and the rest of a placed rect is this drag's.
// NLE-XFORM-NUDGE-BUTTON: `pip left` / `pip right` / `pip up` / `pip down` are VERBS words (their buttons in stria-view),
// SR975's nudge words through the one `Face::verb` road (`xform_note_verb`).


impl Face {
    /// STRIAXFORMTHREE (SR9033): the live placement drag on the preview picture.
    pub fn xform_dragging(&self) -> Option<&view::XformDrag> {
        self.core.xform_drag.as_ref()
    }
    /// The placement drag's messages (`Some(repaint)`); `None` hands the message on to [`Face::on`]'s road. STRIAFACEBINC
    /// (LEDGER SR1311): the road is timeline_core::face's `xform`; this performs its answer (the placement note, the refusal).
    pub(super) fn xform_drag_on(&mut self, msg: &SMessage) -> Option<bool> {
        let r = self.picture_road(msg, timeline_core::face::xform)?;
        Some(match r {
            timeline_core::face::Pictured::Moved(r) => r,
            timeline_core::face::Pictured::Done { moved, result } => {
                match result {
                    Ok(()) if moved => self.notes.xform = self.state.selected().map(|c| placement_note(&c)),
                    Ok(()) => {}
                    Err(e) => self.notes.error = Some(format!("xform-drag: {e}")),
                }
                true
            }
            timeline_core::face::Pictured::Escaped(d) => {
                if d.noted { self.notes.set(None); } // STRIATRACKORDERDRAGESCMORE (SR10040): the Escape this road takes drops a held header too
                true
            }
            timeline_core::face::Pictured::Began => {
                self.notes.xform = None;
                true
            }
        })
    }
    /// STRIAFACEBINC (LEDGER SR1311): one picture drag road (`face::crop` / `face::xform`) with the face's facts; the still the
    /// core asks for ([`timeline_core::face::PreviewAt::picture`], only where these roads rendered it) is the face's `preview`
    /// at the playhead, kept as the face's still.
    pub(super) fn picture_road(&mut self, msg: &SMessage, road: fn(&timeline_core::face::Event, &mut timeline_core::face::State, &mut EditorState, &mut timeline_core::face::PreviewAt) -> Option<timeline_core::face::Pictured>) -> Option<timeline_core::face::Pictured> {
        let ev = self.event(msg);
        let sources = self.sources.clone();
        let mut rendered = None;
        let r = {
            let mut picture = |ed: &EditorState| {
                let (s, lost) = preview_told(&ed.timeline, &sources, ed.playhead, true).unwrap_or_default();
                let size = s.as_ref().map(|s| (s.width, s.height));
                rendered = Some((s, lost));
                size
            };
            let mut at = self.preview_at(&mut picture);
            road(&ev, &mut self.core, &mut self.state, &mut at)
        };
        if let Some(s) = rendered {
            (self.still, self.still_lost) = s;
        }
        r
    }
    /// STRIAFACEBINC (LEDGER SR1311): the face's facts for the preview roads (`face::PreviewAt`), `picture` the still's ask.
    pub(super) fn preview_at<'p>(&self, picture: &'p mut dyn FnMut(&EditorState) -> Option<(u32, u32)>) -> timeline_core::face::PreviewAt<'p> {
        timeline_core::face::PreviewAt { help: self.help.shown, labels: self.labels.is_some(), split: self.split.is_some(), face: self.layout(), preview: self.layout_for(Role::Preview), role: self.pointer_role(), master: self.meter_hold.clipped().contains(&None), still: self.still_size(), picture }
    }
    /// The rendered still's size, when there is one.
    pub(super) fn still_size(&self) -> Option<(u32, u32)> {
        self.still.as_ref().map(|s| (s.width, s.height))
    }
}

// ---- STRIAHISTORYSPLIT (LEDGER SR9056): the history line picked on the split preview Surface (named tail block) ----
// Split, the message row (and so the noted history line) is painted on the preview Surface, whose pointer `takes` drops.
// One fold ahead of `takes` (SR962's shape) hands a press down / click-only click there, while a note stands, to the ONE
// pick fn `history_pick_at` with `Role::Preview` (its geometry from `layout_for`): an undo entry runs SR934's `undo <k>`,
// a redo entry `redo <q>`, a press on the row off any entry is taken and moves nothing; anything else falls to `takes`.
impl Face {
    /// STRIAHISTORYSPLIT (SR9056): a split preview Surface's press down / click-only click while a note stands, picked on the
    /// preview's row; `None` for anything else, which [`Face::takes`] then drops as before. STRIAFACEBINC (LEDGER SR1311): the
    /// road is timeline_core::face's `preview_history`.
    pub(super) fn preview_history_input(&mut self, msg: &SMessage) -> Option<bool> {
        let p = self.history_road(msg, true)?;
        self.history_picked(msg, p)
    }
}
// ---- STRIAOPACITYKEYS (LEDGER SR9048): the opacity point words and their note (named tail block) ----
// `opacity-key [<pct>]` / `opacity-unkey` (typed words) go through timeline_core's ONE verb dispatch (one commit each);
// a success is the face note `opacity key: <pct> % at <tick>` (the first selected clip under the playhead, its value
// there) or `opacity key cleared at <tick>`; a refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIAOPACITYKEYS: an opacity point word through the one dispatch, its result on the note; `None` for any other word.
    pub(super) fn opacity_key_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "opacity-key" | "opacity-unkey" | "opacity-ease") { // STRIAOPACITYEASEFACE (SR9212): the ease word leaves the same note
            return None;
        }
        let ph = self.state.playhead;
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) if word != "opacity-unkey" => { // STRIAOPACITYEASEFACE (SR9212): `opacity-key` and `opacity-ease`
                self.notes.error = None;
                self.notes.set(Some(self.state.opacity_key_note())); // STRIAOPACITYEASEFACE (SR9212): the key with its leave (timeline_core editor.rs)
            }
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(format!("opacity key cleared at {ph}")));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIASOURCEVIEWER (LEDGER SR9045): the source monitor's preview and the bin's load (named tail block) ----
// A source loaded into timeline_core's `EditorState::source` (session state: its own playhead and in / out marks) shows
// in the preview through THE one frame road, [`preview`], over `EditorState::source_view` (a one-clip timeline at its tick
// 0); nothing loaded paints exactly as before. Playback stays the timeline's transport (its played stills show) and a live
// drag paints the timeline (`Drag::shown` carries no source). Shift on the bin's release loads that row's reel with the
// kinds its media holds (`Sources::holds`); a plain click still lays it. The words and the three-point insert are
// timeline_core's (`EditorState::verb`); the message line reads `EditorState::source_line`.

/// The frame the preview shows: the loaded source's one-clip view at its tick 0, else the timeline at the playhead.
/// With it, whether that frame stands for a lost picture (SR10969).
pub(super) fn preview_shown(st: &EditorState, sources: &Sources) -> Result<(Option<Still>, bool), RenderError> {
    match st.source_reel() { // STRIASOURCEPLAY (SR9080): the reel the play road plays, at the source playhead
        Some(v) => preview_told(&v, sources, st.shown_tick(), true),
        None => preview_told(&st.timeline, sources, st.playhead, true),
    }
}

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striasourceviewer_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// A loaded source paints its own frame through the one frame road; stepping and `unload` push nothing and dirty
    /// nothing; unloaded, the preview is the timeline's again.
    #[test]
    fn striasourceviewer_preview_shows_the_loaded_source() {
        let mut f = plain();
        f.paint();
        let timeline = preview(&f.state.timeline, &f.sources, 0).unwrap();
        assert_eq!(f.still().cloned(), timeline);
        for v in ["source B", "src-next", "src-next", "src-next"] {
            assert!(f.verb(v), "{v}");
        }
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        f.paint();
        let want = preview(&f.state.source_view().unwrap(), &f.sources, 0).unwrap();
        assert!(want.is_some(), "B's frame 3");
        assert_eq!(f.still().cloned(), want);
        assert_ne!(f.still().cloned(), timeline, "the source, not the timeline");
        assert!(f.verb("unload"));
        f.paint();
        assert_eq!(f.still().cloned(), timeline);
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
    }

    /// Shift on the bin's release loads the row's reel (no edit); a plain click still lays; with marks, `insert` lays the
    /// marked range at the timeline playhead on V1 and A1 in one undo step.
    #[test]
    fn striasourceviewer_bin_shift_release_loads_then_insert_lays() {
        let mut f = plain().on_surfaces(0, 1).with_bin(2);
        let tl0 = f.state.timeline.clone();
        let (x, y) = view::bin_point(1);
        assert!(f.on(&SMessage::BrowserButton { down: false, x, y, mods: bandy::MOD_SHIFT, surface: 2 }));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.at, m.kinds.clone())), Some((SourceId(1), 0, vec![Kind::Video, Kind::Audio])));
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0), "loading lays nothing");
        for v in ["src-next", "src-in", "src-next", "src-next", "src-out"] {
            assert!(f.verb(v), "{v}");
        }
        f.state.deselect();
        f.state.seek(15);
        assert!(f.verb("insert"));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let c = Clip::new(SourceId(1), 1, 3, 15);
        assert_eq!(f.state.timeline, tl0.set_source_marks(SourceId(1), (Some(1), Some(3))).unwrap().place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c)); // STRIASOURCEMARKSDOC (SR9180): B keeps its marks on the document
        assert_eq!((f.state.undo_depth(), f.state.playhead), (1, 17));
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0.set_source_marks(SourceId(1), (Some(1), Some(3))).unwrap()); // STRIASOURCEMARKSDOC (SR9180): undo keeps B's marks
        assert!(f.verb("unload"));
        f.state.seek(15);
        assert!(f.on(&SMessage::BrowserClick(x, y, 2)), "a plain click is SR852's insert word, as before");
        assert_eq!(f.state.timeline, tl0.set_source_marks(SourceId(1), (Some(1), Some(3))).unwrap().place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap()); // STRIASOURCEMARKSDOC (SR9180): B keeps its marks on the document
    }

    /// The message line reads the loaded source after a standing error; a src word with nothing loaded is refused by name.
    #[test]
    fn striasourceviewer_message_line_reads_the_source() {
        let mut f = plain();
        assert!(f.verb("src-in"));
        assert_eq!(f.notes.error.take(), Some(format!("src-in: {}", EditError::NoSource)));
        for v in ["source B", "src-next", "src-next", "src-next", "src-in"] {
            assert!(f.verb(v), "{v}");
        }
        assert_eq!(f.message_text().as_deref(), Some("source B 00:00:00:03  in 00:00:00:03  out --"));
        assert!(f.verb("src-out"));
        assert_eq!(f.message_text(), Some(format!("src-out: {}", EditError::Marks)), "the error first");
    }
}
// ---- STRIANORMALIZELUFS (LEDGER SR9054): `normalize lufs [<LUFS>]` — the clip's gain from its loudness, bounded by its true peak (named tail block) ----
// `normalize lufs [<LUFS>]` (default -23, EBU R128) measures the selected audio clip ALONE at unity (nle.rs
// `loudness_clip`: SR995's one measure body over a one-clip render) and sets its gain so the integrated loudness lands
// on the target, bounded so the true peak never passes `NORMALIZE_TP_CEILING_CDB` (-1 dBTP, R128's maximum): both
// readings move one-for-one with the gain (BS.1770's relative gate is scale-free; only the -70 LUFS absolute gate is
// not). The gain goes through SR838's one road (`set_selected_gain`: validate, one commit, one undo step), the scan
// through SR9035's (`scan.thread`: off the face's thread under `serve`, joined by `normalize_tick`). The success line is
// the face note (`Face.note`, read by `message_text` after `last_error`), and so is `measuring` (SR10033); every refusal
// rides `last_error` as SR878's lines do. A host-face word: the kernel Player never sees it (the gain is the `* UNA GAIN` it reads).

/// STRIANORMALIZELUFS (SR9054): the target when the word names none, centi-LU (-23 LUFS, EBU R128).
pub const NORMALIZE_LUFS_TARGET_CDB: i32 = -2300;

/// STRIANORMALIZELUFS (SR9054): the true-peak ceiling the gain never passes, centi-dB (-1 dBTP, EBU R128's maximum).
pub const NORMALIZE_TP_CEILING_CDB: i32 = -100;

/// STRIANORMALIZELUFS (SR9054): what one normalize scan read: SR9035's peak, or one clip's loudness reading.
#[derive(Debug, Clone, PartialEq)] // STRIANORMALIZELUFSMORE (SR9086): not Copy (a selection's readings are a Vec)
pub enum NormalizeRead {
    Peak(f32),
    Lufs(crate::nle::LoudnessReading), LufsMany(Vec<Option<crate::nle::LoudnessReading>>), PeakMany(Vec<Option<f32>>), // STRIANORMALIZELUFSMORE (SR9086): a selection's readings, one per clip in the run's order (file tail)
}

/// STRIANORMALIZELUFS (SR9054): the gain (centi-dB) that brings reading `r` to `target_cdb` LUFS, rounded DOWN, and
/// bounded (rounded down) so the true peak stays at or under [`NORMALIZE_TP_CEILING_CDB`]; the flag is true when that
/// ceiling set the gain. `None` for a silent clip (integrated not finite or at the meter's -70 LUFS floor).
pub fn normalize_lufs_gain_cdb(r: &crate::nle::LoudnessReading, target_cdb: i32) -> Option<(i32, bool)> {
    if !(r.lufs.is_finite() && r.lufs > gneiss_pal::dsp::audio::meter::LUFS_FLOOR) {
        return None;
    }
    let by_l = (target_cdb as f64 - 100.0 * r.lufs).floor();
    let by_tp = if r.true_peak_db.is_finite() { (NORMALIZE_TP_CEILING_CDB as f64 - 100.0 * r.true_peak_db).floor() } else { by_l };
    Some((by_l.min(by_tp) as i32, by_tp < by_l))
}

impl Face {
    /// The `normalize lufs [<LUFS>]` word; `None` for any other word (SR878's `normalize_verb` keeps the rest).
    pub(super) fn normalize_lufs_verb(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        w.next().filter(|w| *w == "normalize")?;
        w.next().filter(|w| *w == "lufs")?;
        let (arg, extra) = (w.next(), w.next());
        let r = self.normalize_lufs(arg, extra);
        Some(self.normalize_lufs_say(r))
    }
    /// The rule behind [`Face::normalize_lufs_verb`]: `Ok` the success line (or `measuring` for a served face's scan,
    /// `Ok` too, so it rides the face note since SR10033), `Err` a refusal (the timeline unmoved).
    fn normalize_lufs(&mut self, arg: Option<&str>, extra: Option<&str>) -> Result<String, String> {
        if let Some(x) = extra {
            return Err(format!("{x} is not a LUFS level"));
        }
        let target = match arg {
            None => NORMALIZE_LUFS_TARGET_CDB,
            Some(a) => timeline_core::editor::cdb_of(a).ok_or_else(|| format!("{a} is not a LUFS level"))?,
        };
        if target > 0 {
            return Err("target above 0 LUFS".to_string());
        }
        if let Some(r) = self.normalize_lufs_many(target) { return r; } let (track, index) = self.state.selection.ok_or_else(|| EditError::NoClip.to_string())?; // STRIANORMALIZELUFSMORE (SR9086): two or more selected audio clips, each measured alone (file tail)
        let c = self.state.selected().ok_or_else(|| EditError::NoClip.to_string())?;
        if self.state.timeline.tracks.get(track).map(|t| t.kind) != Some(Kind::Audio) {
            return Err("not an audio clip".to_string());
        }
        if !self.scan.thread { let _ = self.scan_see("normalize", self.sources_gen, &[]); // STRIAWITNESSWAIT (SR9222): a synchronous measure reads at the current generation: a fresh verdict (file tail)
            let r = normalize_lufs_read(&self.state.timeline, track, index, &self.sources, None, target).map_err(|e| e.to_string())?.ok_or_else(|| "no audio".to_string())?; // STRIANORMALIZEPEAKCANCEL (SR9120): a second pass near the gate (file tail)
            return self.normalize_lufs_finish(r, target);
        }
        if self.scan.job.is_some() {
            return Err("busy".to_string());
        }
        let (tl, sources) = (self.state.timeline.clone(), self.sources.clone()); let run = LufsRun::new(&[((track, index), c)], true); let w = run.watches[0].clone(); // STRIANORMALIZELUFSMORE (SR9086): the measure's watch, SR903's stop and progress (file tail)
        let handle = std::thread::spawn(move || normalize_lufs_read(&tl, track, index, &sources, Some(w), target).map(|r| r.map(NormalizeRead::Lufs)).map_err(|e| e.to_string())); // STRIANORMALIZEPEAKCANCEL (SR9120): a second pass near the gate (file tail); STRIANORMALIZELUFSMORE (SR9086): watched
        self.scan.job = Some(NormalizeJob { track, index, clip: c, target, os: 0, lufs: Some(run), handle, sgen: self.sources_gen }); // STRIANORMALIZELUFSMORE (SR9086): the run rides the job
        Ok(NORMALIZE_SCANNING.to_string()) // STRIAFACENOTEJOBS (SR10033): `measuring` is a progress line, the face note
    }
    /// The gain from a loudness reading `r` set through SR838's one road, and its line: `lufs <l> LUFS, true peak <t>
    /// dBTP -> gain <g>`, ` (true-peak bound)` when the ceiling set it.
    pub(super) fn normalize_lufs_finish(&mut self, r: crate::nle::LoudnessReading, target: i32) -> Result<String, String> {
        let (cdb, bound) = normalize_lufs_gain_cdb(&r, target).ok_or_else(|| "silent clip".to_string())?;
        self.state.set_selected_gain(cdb).map_err(|e| e.to_string())?;
        Ok(format!("lufs {:.1} LUFS, true peak {:.1} dBTP -> gain {}{}", r.lufs, r.true_peak_db, db_words(cdb), if bound { " (true-peak bound)" } else { "" }))
    }
    /// A normalize-lufs outcome on the message row: success the face note (any standing error cleared), else
    /// `last_error`; each prefixed `normalize: `. True (repaint).
    pub(super) fn normalize_lufs_say(&mut self, r: Result<String, String>) -> bool {
        match r {
            Ok(line) => {
                self.notes.error = None;
                self.notes.set(Some(format!("normalize: {line}")));
            }
            Err(line) => self.notes.error = Some(format!("normalize: {line}")),
        }
        true
    }
}

// The face note (the settled SR990 shape; this branch had none): `Face.note` is read by `message_text` after
// `last_error` (an error wins) and before the export line and the reel line; it stands across repaints until the next
// acting input clears it.

// ---- STRIAPLAYSYNCPACE (LEDGER SR9055): NLEPLAY-SYNC-PACE, the played still shown at the AudioClock's tick (named tail block) ----
// The render and push cadence stay as they are (the device ring keeps its fill); only what is SHOWN is paced. Each forward 1x
// heard tick's rendered still is queued with its tick and end; the parent's ONE AudioClock (as `sync_mark` fed it before the
// push) and ONE gneiss_pal `avsync::Scheduler` (early = half a timeline frame, media.rs's `Player::tick` loop shape) decide
// Present / Wait / Drop for the queue's head. The presented tick becomes the playhead and the paint's `pending`, and the
// parent's DriftMeter records ITS pts against the clock; nothing presented holds the playhead and `shown` on the last
// presented tick and `tick` returns false (no repaint: the glass holds). More than PACE_HOLD queued stills present the head
// regardless, so a stalled device delays the picture by at most PACE_HOLD ticks and never freezes it. No clock (no device,
// muted, paused, shuttle, reverse): pass-through, the queue cleared. Wire: `[STRIA] :: nle play pace presented= dropped=
// held= queued_max=` once per heard run; `Face::play_pace`. Owed: NLEPLAY-SYNC-PACE-TAIL (the queued stills at the
// timeline's end are not shown), NLEPLAY-PACE-STILLMEM (the queue holds full render frames).

/// STRIAPLAYSYNCPACE (SR9055): the most stills the pace holds back: half a second at 25 fps, the depth of
/// `media::resonance_out`'s ring (sample_rate / 2 frames). Past it the head is shown regardless (a stalled device).
pub const PACE_HOLD: usize = 12;

/// STRIAPLAYSYNCPACE (SR9055): the rendered stills not yet shown (tick, end, still), the one Scheduler, where the queue's last
/// render ended, the presented tick (tick, end), whether the next presentation is a run's seed (not recorded), whether this
/// tick held, and the deepest the queue went.
pub(super) struct PlayPace {
    pub(super) queue: std::collections::VecDeque<(i64, i64, Option<Still>)>,
    sched: gneiss_pal::dsp::avsync::Scheduler,
    pub(super) next: Option<i64>,
    pub(super) on: Option<(i64, i64)>,
    pub(super) fresh: bool,
    pub(super) held: bool,
    queued_max: usize, pub(super) tail: usize, pub(super) small: Vec<(i64, u32, u32)>, // STRIAPACETAIL (SR9087): the drain ticks at the end, and the queued ticks sampled down with their size (file tail)
}

impl Default for PlayPace {
    fn default() -> Self {
        PlayPace { queue: std::collections::VecDeque::new(), sched: gneiss_pal::dsp::avsync::Scheduler::new(0), next: None, on: None, fresh: true, held: false, queued_max: 0, tail: 0, small: Vec::new() }
    }
}

impl Face {
    /// STRIAPLAYSYNCPACE (SR9055): after a forward played tick at `shown` rendered to `end`: queue its still and show the
    /// head the AudioClock has reached (Scheduler::decide), or hold the last presented tick. Pass-through without a clock.
    pub(super) fn pace(&mut self, end: i64) {
        use gneiss_pal::dsp::avsync::{Decision, Scheduler};
        let Some(ph) = self.play.shown else { return };
        let pending = self.play.pending.take();
        let (now, still) = match (self.play.sync.clock.as_ref().map(|c| c.media_ns()), pending) {
            (Some(now), Some((at, s))) if at == ph => (now, s),
            (_, p) => {
                self.play.pending = p;
                let pace = &mut self.play.pace;
                pace.queue.clear();
                (pace.next, pace.on, pace.fresh) = (None, None, true);
                return;
            }
        };
        let tb = &self.state.timeline.tb;
        let pace = &mut self.play.pace;
        if pace.next != Some(ph) {
            pace.queue.clear();
            pace.fresh = true;
            pace.sched = Scheduler::new((tb.to_ns(1) / 2).max(0) as u64);
        }
        pace.next = Some(end);
        pace.queue.push_back((ph, end, still));
        pace.queued_max = pace.queued_max.max(pace.queue.len());
        let mut shown = None;
        while let Some(t) = pace.queue.front().map(|q| q.0) {
            let pts = tb.to_ns(t);
            let next = pace.queue.get(1).map(|q| tb.to_ns(q.0));
            let d = if pace.queue.len() > PACE_HOLD {
                pace.sched.stats.presented += 1;
                Decision::Present
            } else {
                pace.sched.decide(pts, next, now)
            };
            match d {
                Decision::Wait(_) => break,
                Decision::Drop => {
                    pace.queue.pop_front();
                }
                Decision::Present => {
                    shown = pace.queue.pop_front().map(|(t, e, s)| (pts, t, e, s));
                    break;
                }
            }
        }
        pace.sched.on_display_tick(shown.is_none() && pace.on.is_some());
        match shown {
            Some((pts, t, e, s)) => {
                if !pace.fresh {
                    self.play.sync.meter.av_offset(pts, now);
                }
                pace.fresh = false;
                pace.on = Some((t, e));
                self.play.pending = Some((t, s));
                self.play.shown = Some(t);
                self.state.seek(t);
            }
            None => {
                pace.held = true;
                if let Some((t, _)) = pace.on {
                    self.play.shown = Some(t);
                    self.state.seek(t);
                }
            }
        }
    }
    /// STRIAPLAYSYNCPACE (SR9055): a heard run starts (a fresh pace) or ends: the next resume steps ONE frame from the presented
    /// tick (not from the render cursor ahead of it), the run's counts are logged once and the queue is dropped.
    pub(super) fn pace_run(&mut self, live: bool) {
        if live {
            self.play.pace = PlayPace::default();
            return;
        }
        if let Some((t, e)) = self.play.pace.on {
            if self.play.shown == Some(t) {
                self.play.next = Some(e);
            }
        }
        let st = self.play.pace.sched.stats;
        if st.presented > 0 {
            log::info!("[STRIA] :: nle play pace presented={} dropped={} held={} queued_max={}", st.presented, st.dropped, st.repeated, self.play.pace.queued_max);
        }
        let pace = &mut self.play.pace;
        pace.queue.clear();
        (pace.next, pace.on, pace.fresh, pace.held) = (None, None, true, false);
    }
    /// STRIAPLAYSYNCPACE (SR9055): the current (or last) heard run's pace: stills presented, dropped, and ticks held.
    pub fn play_pace(&self) -> gneiss_pal::dsp::avsync::SchedStats {
        self.play.pace.sched.stats
    }
}

#[cfg(test)]
mod striaplaysyncpace_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::SYNTH_RATE;
    use std::sync::{Arc, Mutex};

    /// The tests' device: takes every sample; `consumed` lags what was pushed by `lag` frames.
    struct Out {
        pushed: Arc<Mutex<u64>>,
        lag: u64,
    }
    impl AudioOut for Out {
        fn push(&mut self, stereo: &[f32]) -> usize {
            *self.pushed.lock().unwrap() += (stereo.len() / 2) as u64;
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.pushed.lock().unwrap().saturating_sub(self.lag)
        }
    }

    fn face(lag: u64) -> Face {
        let (tl, src) = synth_fixture();
        let out = Out { pushed: Arc::new(Mutex::new(0)), lag };
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(out), SYNTH_RATE)
    }

    /// STRIAPLAYSYNCPACE M3: a device 5760 frames behind (120 ms, three frames at 25 fps): tick 1 seeds and shows 0, ticks
    /// 2-4 hold the picture on 0 (no repaint), then every tick shows the next frame at the clock: offsets 0.
    #[test]
    fn striaplaysyncpace_holds_ring_lead() {
        let mut f = face(5760);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.state.playhead, 0);
        for n in 2..=4 {
            assert!(!f.tick(), "tick {n} holds");
            assert_eq!(f.state.playhead, 0, "tick {n}");
        }
        for n in 5..=8 {
            assert!(f.tick(), "tick {n} shows");
            assert_eq!(f.state.playhead, n - 4, "tick {n}");
        }
        let r = f.play_sync();
        assert_eq!((r.av_count, r.av_max_ns), (4, 0), "{r:?}");
        assert_eq!(f.play_pace().repeated, 3);
    }

    /// STRIAPLAYSYNCPACE M3: a stalled device (nothing consumed): the picture holds PACE_HOLD ticks, then moves one frame a
    /// tick, the queue never deeper than PACE_HOLD.
    #[test]
    fn striaplaysyncpace_stalled_device_moves() {
        let mut f = face(u64::MAX);
        f.verb("play");
        assert!(f.tick());
        for n in 2..=(PACE_HOLD + 1) {
            assert!(!f.tick(), "tick {n} holds");
            assert_eq!(f.state.playhead, 0);
        }
        assert!(f.tick());
        assert_eq!(f.state.playhead, 1);
        assert!(f.tick());
        assert_eq!(f.state.playhead, 2);
        assert_eq!(f.play.pace.queue.len(), PACE_HOLD);
    }

    /// STRIAPLAYSYNCPACE M3: no device: every tick shows its own render, nothing queued (today's path).
    #[test]
    fn striaplaysyncpace_no_device_passthrough() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.verb("play");
        for n in 0..3 {
            assert!(f.tick());
            assert_eq!(f.state.playhead, n);
            assert!(f.play.pace.queue.is_empty());
        }
    }

    /// STRIAPLAYSYNCPACE M3: stopped while the picture held on 0 (the render cursor at 4): play again shows frame 1, one
    /// frame from what was seen.
    #[test]
    fn striaplaysyncpace_resume_one_frame() {
        let mut f = face(5760);
        f.verb("play");
        for _ in 0..4 {
            f.tick();
        }
        assert_eq!(f.state.playhead, 0);
        assert!(f.on(&SMessage::BrowserText("k".into())));
        assert!(!f.playing);
        assert_eq!(f.state.playhead, 0);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.state.playhead, 1);
    }
}
// ---- STRIAGAINENVELOPE (LEDGER SR9047): the gain envelope words and their note (named tail block) ----
// `env [<dB>]` / `env-` / `env+` / `env-del` / `env-clear` ride timeline_core's ONE verb dispatch (`set_selected_gain_env`
// through the one commit). After an edit the NOTE reads `env: <db_words> at <playhead>, <n> points` (the envelope's offset
// at the playhead's source tick, the point count); a refusal stays `<the word as typed>: <EditError>` on `last_error`.
impl Face {
    /// The env words and their note; `None` for any other word.
    pub(super) fn env_face_verb(&mut self, v: &str) -> Option<bool> {
        v.split_ascii_whitespace().next().filter(|w| matches!(*w, "env" | "env-" | "env+" | "env-del" | "env-clear"))?;
        match self.state.verb(v) {
            Some(Ok(())) => {
                let ph = self.state.playhead;
                self.notes.set(self.state.acting().map(|c| format!("env: {} at {ph}, {} points", db_words(c.gain_env.at(c.key_tick(ph))), c.gain_env.points().len())));
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            None => return None,
        }
        Some(true)
    }
}
// ---- STRIATRANSITIONKERNEL (LEDGER SR9057): a released transition edge drag names its new length (named tail block) ----
// `release`'s commit goes through [`Face::finish_drag`]: `Drag::finish` as before.
// SR10228: the committed edge drag's note is STRIADRAGNOTE's one drag wording (`Face::drag_note_text`):
// `transition: out by +00:00:00:03, duration 00:00:00:07`, the edge, its signed move and the length it lands.
// A refused drag sets none (the error stays `drag: <e>`); the next press drops the note (`clear_note`).

// ---- STRIAKMETER (LEDGER SR9058): the strip, hold and clip latch moved to timeline_core::view, both faces call them (named tail block) ----

#[cfg(test)]
mod striakmeter_tests {
    use super::*;

    /// M3: the host's strip and clip caps are timeline_core's, byte for byte, in both byte orders (the kernel Player's
    /// band paints the same fns); the host's hold is the view's type.
    #[test]
    fn striakmeter_host_paints_the_view_strip() {
        let mut st = EditorState::new(synth_fixture().0);
        st.seek(15);
        let l = Layout::of(320, 160, &st);
        let base = paint(&st, 320, 160, PixelOrder::Rgba, None, None);
        let levels = [MeterLevel { track: Some(1), peak_db: -6.0, rms_db: -30.0 }, MeterLevel { track: None, peak_db: 0.0, rms_db: -15.0 }];
        let clipped = [Some(1), None];
        for (po, vo) in [(PixelOrder::Rgba, Order::Rgba), (PixelOrder::Bgra, Order::Bgra)] {
            assert_eq!(paint_meters(base.clone(), l, po, &levels), view::paint_meters(base.clone(), l, vo, &levels));
            assert_eq!(paint_meter_clips(base.clone(), l, po, &clipped), view::paint_meter_clips(base.clone(), l, vo, &clipped));
        }
        let h: view::MeterHold = MeterHold::default();
        assert!(h.strip(false, levels.to_vec()).is_empty());
        assert_eq!(view::meter_hold_ticks(st.timeline.fps()), METER_HOLD_S * st.timeline.fps().unwrap_or(25).max(1));
    }
}
