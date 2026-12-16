# STRIAFACEBIN (LEDGER SR1309) — FACECORE 4b-iii, measured and CUT: this commit is 4b-iii-a (the pointer ORDER of `Face::on` as one core table + dispatcher, and the source monitor's pointer roads, pointer leave and the stale-grab drop)

Worktree /home/user/exec/striafacebin, branch exec-rmbp-striafacebin, cut d1e73a210 (the face line through SR1308). Every
file:line below is at d1e73a210. Tools: SR1308's lex.py / graph.py / closure.py / fields.py copied to my scratch (paths
rewritten), re-run at the cut.

## ALIGN

(a) CODEX handler: **Stria** (docs/CODEX.md:41, A/V, "Premiere, VLC"); the NLE is Stria's (BP-handlers-14). What 4b-iii-a
    builds: the ORDER in which the editor face offers one input to its pointer interceptors and then to the band roads
    (today `Face::on` nle_face.rs:240-268), as ONE core table + dispatcher; and the bodies of the first interceptors: pointer
    leave, the stale-grab drop and the source monitor's ruler press / scrub / drag. Seam: `shared-core`.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std` core, **`timeline_core`** (`unaos/libs/media/timeline_core`, `#![no_std]`
    + alloc), module **`timeline_core::face`** (4a / 4b-i / 4b-ii), plus two sibling modules under face/ (face.rs is 1,191
    lines, cap 1,500; SR1308's `<name>.rs` + `<name>/<child>.rs` convention): `face/route.rs` (the order) and
    `face/source.rs` (the source monitor's pointer roads). Callers: (1) the host face `handlers/stria/src/nle_face.rs`
    (`Face::on` becomes the dispatcher's caller; `pointer_leave`, `drop_stale_grab`, `drop_track_grab`,
    `source_scrub_input`, `source_ruler_input`, `source_drag_input` become adapters); (2) the on-UnaOS face: today the
    kernel Player's EDL band (`unaos/crates/kernel/src/video/player.rs` `edit_press_route` :2379 / `edit_motion` /
    `edit_release`, vplay.rs `edit_press` :2425; rewired by the bench, table at the end; I do not edit it), later STRIA.ELF.
    The kernel already links timeline_core: no Cargo.toml / Cargo.lock line moves. Lines that land OUTSIDE the core, each
    face-only:
    (i) the host input source: `SMessage` -> `face::Event` (one fn `Face::event`: the core `Input` of the message, bandy's
        `MOD_*` through the existing `mods_in`, and the Surface numbers: the message's, the face's, the split preview's and
        tracks'); bandy messages are the host's platform arm;
    (ii) host-only facts: the layouts (`Face::layout`, `layout_for(role)` with the message row: the host's canvases, roles
        and Surfaces), `labels` (the message row exists), `help` (the help overlay is 4c's state), the preview Surface's
        canvas height (its pixels -> tracks pixels), the latched meter in `At` (4e);
    (iii) performing the outcome: `Effect::SourceScrub(from)` -> `source_scrub_burst(from)` (the host audio device over the
        reel swap `on_source_reel`, HOST-ENGINE); the refusal TEXT `source: <e>` (4c owns text); the drop-note clear `note =
        None` (4c text); the re-offer of the same message from the top after a pointer leave (`self.on(msg)`); and the
        dispatcher's host-held rows (below), each answered by the host's existing fn until its cut moves it.
    No behaviour is in one face only: the order and the moved roads are the core's. GATE-ONEFACE: no word, key, help or
    note row moves: no registry or baseline edit expected (a stale row, if the gate reports one, is deleted and said).
(c) Rows kept, each checked against the diff:
    - BP-shape-2 (shape.md:14): the order table, the dispatcher, the leave / stale-grab / source roads and the fields
      `src_scrub`, `src_snap` land in timeline_core (face.rs, face/route.rs, face/source.rs), a core the kernel links by
      path. KEPT.
    - BP-handlers-4 (handlers.md:16, Stria `timeline_core` "the editor's one core, the one NLE6's kernel face links"): the
      interceptor order joins that core; no second core, no host-only copy of a moved road. KEPT.
    - BP-handlers-6 (handlers.md:18, the editor reads a file through demux_core only): the diff touches no read / demux /
      seek code (the source scrub's sound stays the host's existing burst). KEPT.
    - BP-handlers-14 (handlers.md:26, timeline_core holds the model; ONE `view::Drag`; ONE `EditorState::verb`): every
      step stays an existing core call (`EditorState::{source_seek, shown_tick}`, `view::{snap_to, press_nosnap}`,
      `face::{begin_source, drag_move, release, hovered_clip, hover_moved, track_drop}`); the source drag's move / release
      run the 4b-ii roads, not a copy. Statement holds, no sheet edit (handlers.md stays 119 lines).
(d) LAWS: §3 (one arc, the blueprint front gate, executor branch, never stash / rewrite / push), §4 (Opus), §5
    (verification by execution: baselines before, identical name sets after, go-red by mutation for the order table and
    for no_std; a pipe launders a verdict: logs + rc), §8 R131 (this design before any edit). R104 (the core inserted, the
    host face kept), R106 (`./arroyo gates` before the commit).

## M1: the 4b-iii closure re-measured at d1e73a210, and the CUT

Roots `pointer_leave` :21984, `drop_stale_grab` :20487, `source_scrub_input` :11931, `source_ruler_input` :10437,
`source_drag_input` :10642, `xform_split_pointer` :11817, `bin_input` :5337, `preview_meter_input` :7268, `crop_drag_on`
:7619, `xform_drag_on` :9688, `preview_history_input` :9745, `history_pick` :7674, `cursor_changed` :13066; stops `on`,
`layout`, `release`, `hover`, `verb`, `press`, `click`, `key`, `set_note`, `sync_audio`, `scrub_burst`, `click_burst`,
`finish_drag`, `drag_live`: **114 units, 1,084 lines** (scratch 4biii.txt; the same set as SR1308's 4biii.txt). That plus
the order, the core tests (~1,000 lines at SR1306 / SR1308's ratio) and ~200 field-path lines is past one reviewable
commit: **4b-iii IS CUT** (closures by cut, shared units counted in each: scratch cut1/2/3.txt):

| cut | roads | closure |
|---|---|---|
| **4b-iii-a (THIS COMMIT)** | the ORDER of `Face::on` (table + dispatcher); `pointer_leave`, `drop_stale_grab` (+ `drop_track_grab`), `source_scrub_input`, `source_ruler_input`, `source_drag_input` (+ `src_snap_press`, `src_snap_tick`, `src_tick_at`, `src_ruler_band`); fields `src_scrub`, `src_snap` | 26 units / 284 lines |
| 4b-iii-b BIN | `bin_input` and its closure: `bin_press` / `bin_move` / `bin_release` / `bin_scroll` / `bin_click` / `bin_load` / `bin_select` / `bin_lay` / `bin_unused` / `bin_carry` / `bin_carry_begin` / `bin_carry_release` / `bin_carry_kept_marks` / `bin_lost_*` / `bin_header_click` / `bin_bar` / `bin_top`; the bin's surface state (`BinSurface` top / wheel / grab / buttons) | 30 units / 321 lines |
| 4b-iii-c PREVIEW | `xform_split_pointer`, `preview_meter_input`, `crop_drag_on`, `xform_drag_on`, `preview_history_input`, `history_pick`, `cursor_changed` and closure; fields `crop_drag`, `xform_drag`, `xform_at`, `xform_cursor` | 71 units / 607 lines (about 40 units are message-row / export / entry TEXT that stays host: `eta_*`, `export_line*`, `job_*`, `stall_*`, `*_note`, `entry_*`, `caret_line`, `info_text`, `reel_line*`) |

4b-iii-a's units, each disposition:

| unit (nle_face.rs) | class | 4b-iii-a |
|---|---|---|
| `on` :240-268 (the sequence) | ORDER | -> `face::dispatch` over `face::ORDER`; `on` = `Face::event` + `dispatch` + one `offer` match (the rows below) |
| `takes` :1433 | PURE over Surface numbers | -> `face::Surfaces::takes` (the `Takes` row is answered by the core); host `takes` (pub, called by other roads and paint) keeps its name as a one-line call |
| `pointer_leave` :21984 | PURE + host re-offer | -> `face::leave` (bool: re-offer); host adapter does `self.on(msg)` |
| `drop_stale_grab` :20487, `drop_track_grab` :20470 | PURE + 4c text | -> `face::drop_stale_grab` / `face::drop_track_grab` (`Dropped { noted, held }`); host keeps `drop_track_grab` (6 callers) as the adapter that clears `note` when `noted` |
| `source_scrub_input` :11931 | PURE + HOST-ENGINE sound | -> `face::source_scrub` (`Sourced`); host adapter performs `Effect::SourceScrub` |
| `source_ruler_input` :10437 | PURE + 4c text + HOST-ENGINE | -> `face::source_ruler` (`Sourced` with the refusal as data); adapter writes `source: <e>`, performs the effect |
| `source_drag_input` :10642 | PURE (calls the 4b-ii roads) | -> `face::source_drag` (`SourceDragged::{Began, Moved(Moved), Released(Released)}`); adapter performs through the ONE move / release performers (below) |
| `begin_source_drag` :10636 | call | stays the one-line call to `face::begin_source` (cut b's `bin_carry_begin` calls it) |
| `src_snap_press` :14052, `src_snap_tick` :14058, `src_tick_at` :11874, `src_ruler_band` :10394, `SRC_RULER_H` :10390, `struct SrcSnap` :14045 | PURE | -> core (`source.rs`); host `pub use` / `use` them under the same names (tests and painters `paint_source_snap` :14078, :10407, :11885 read `src_ruler_band`, `SRC_RULER_H`, `SrcSnap`) |
| `hovered_clip`, `hover_moved`, `track_drop`, `layout`, `layout_for`, `mods_in` | already core / host geometry | unchanged (facts) |
| `on_source_reel` :11909, `source_scrub_burst` :11922, `swap_reel`, `into_reel`, `out_of_reel` | HOST-ENGINE (reel swap + play device) | STAY; `source_scrub_burst` performs `Effect::SourceScrub` |
| `hover` :476, `release` :451 | adapters (4b-ii) | each SPLITS into build + perform: `hover` -> `moved(hc, Option<Moved>)`, `release` -> `released(Option<Released>)` (bodies moved verbatim, as SR1308 split `click` / `clicked`), so the band and the source drag perform a move / release ONE way |

## Fields: `src_scrub`, `src_snap` join `face::State` (census fields.py: non-test lines / test lines)

| field (Face, nle_face.rs) | type | default (`Face::new` :232) | non-test | test |
|---|---|---|---|---|
| `src_scrub` :214 | `Option<view::Role>` | None | 7 | 8 (`f.src_scrub` 6, `s.src_scrub` 2) |
| `src_snap` :219 | `SrcSnap { off: bool, guide: Option<i64> }` (moved) | `SrcSnap::default()` | 7 | 19 (`f.src_snap` 18, `g.src_snap` 1) |

`impl Default for State` gains both (None / `SrcSnap::default()`). Host reach: field paths `self.core.<f>` (4b-i's shape);
**test edits: 27 lines of field paths, nothing else** (`f.src_scrub` -> `f.core.src_scrub`, etc.). Not moved here (cut c):
`crop_drag`, `xform_drag`, `xform_at`, `xform_cursor` (11 + 13 + 8 + 2 non-test lines, 0 test lines).

## The build (exactly this)

Mechanism extended (by name): 4a / 4b-i / 4b-ii's `face::{Input, Mods, Effect, State, At, begin_source, drag_move, release,
hovered_clip, hover_moved, track_drop, Moved, Released}`; `EditorState::{source_seek, shown_tick, source, timeline.source}`;
`view::{snap_to, press_nosnap, Role, Layout}`. NOT duplicated: no road body copied (each moved body leaves the host); the
source drag's move and release ARE `face::drag_move` / `face::release` (the host performed them by calling its own `hover`
/ `release`; now the core calls the roads and the host performs their answers through the same two performers); the
Surface test `takes` is ONE fn (`Surfaces::takes`) the dispatcher and the host roads both use; no layout composition copied
(the host passes `layout_for(role).with_message(labels)` for the two roles and `layout()` for the drag, as each road read
them); no note / refusal TEXT moves (4c); no sound (Effect). No lock, no static: data moves by `&mut` borrow.

FILES and the shape of each change:

1. `unaos/libs/media/timeline_core/src/face.rs`:
   - module doc: the 4b-iii-a bullet. `Input` gains `Resize { w: u32, h: u32 }` (the leave road refuses it; cut b / c's bin
     and preview resizes dispatch on it); `word` answers `None` for it (the existing pointer arm widened).
   - `Effect` gains `SourceScrub(i64)`: the source monitor's frame at its shown tick sounds once over the reel (the host's
     `source_scrub_burst(from)`; `from` the shown tick before the step).
   - `State` gains `src_scrub: Option<view::Role>` (STRIASOURCESCRUB SR9114: the live source ruler scrub, by the role whose
     layout maps its x) and `src_snap: SrcSnap`; `impl Default` gains both.
   - `pub mod route; pub mod source;` + `pub use route::{dispatch, drop_stale_grab, drop_track_grab, leave, Dropped, Event,
     Road, Surfaces, ORDER};` + `pub use source::{source_drag, source_ruler, source_scrub, src_ruler_band, SourceAt,
     SourceDragged, Sourced, SrcSnap, SRC_RULER_H};`.
2. `unaos/libs/media/timeline_core/src/face/route.rs` (NEW; doc CHARTER line: Stria — shared-core, the face's input order):
   - `pub struct Surfaces { pub got: Option<u32>, pub face: Option<u32>, pub preview: Option<u32>, pub tracks: Option<u32> }`
     (`Default` = all None: a face with one unnumbered surface, the kernel band's case) + `pub fn takes(&self, input:
     Option<&Input>) -> bool`, `Face::takes` :1433 transcribed (`(face, got)` both numbered: equal, or a resize of the split
     preview; else true).
   - `pub struct Event<'a> { pub input: Option<Input<'a>>, pub from: Surfaces }` (input `None`: a message the core has no
     input for, e.g. an aux button or a pinch, which still carries a Surface).
   - `pub enum Road { Leave, StaleGrab, SourceScrub, SourceRuler, SourceDrag, XformSplit, Bin, PreviewMeter, Crop, Xform,
     PreviewHistory, Takes, HistoryPick, Rest, Band }` and `pub const ORDER: [Road; 15]` in exactly `on`'s order
     (:241-243): leave, stale grab, source scrub, ruler, drag, xform split pointer, bin, preview meter, crop drag, placement
     drag, preview history, the `takes` gate, history pick, `Rest` (the host's note / watch / preview-resize / help /
     clipboard / help-typing / entry roads, :243 tail: 4c's and the platform's), `Band` (the band's message match
     :245-266: click, resize, press, release, move, wheel, zoom, select-all, keys). Doc per row: who answers it today.
   - `pub fn dispatch(ev: &Event, mut offer: impl FnMut(Road) -> Option<bool>) -> bool`: walk `ORDER`; `Takes` is the
     core's own (`!ev.from.takes(..)` -> `false`); every other row is offered and the first `Some(r)` is the answer;
     `false` if none (unreachable while `Band` answers every message, kept total).
   - `pub fn leave(ev, st, ed, l: &Layout, labels: bool) -> bool` (`pointer_leave` :21984: a numbered message from another
     Surface, a pointer known, no drag, no source scrub, not a resize: `pointer = None`; `true` when a dwelt hover ended with
     labels on, i.e. the face re-offers the input from the top and takes it).
   - `pub struct Dropped { pub noted: bool, pub held: bool }`, `pub fn drop_track_grab(st, ed, l) -> Dropped` (:20470: a
     live drop note stood (`track_drop`), then `track_grab.take()`), `pub fn drop_stale_grab(ev, st, ed, l) -> Dropped`
     (:20487: on a `Press` only; else nothing).
   - `#[cfg(test)] mod faceroute_tests` (TESTS).
3. `unaos/libs/media/timeline_core/src/face/source.rs` (NEW; doc CHARTER line: Stria — shared-core, the source monitor's
   pointer roads):
   - moved: `pub const SRC_RULER_H: u32 = 6`, `pub fn src_ruler_band(l: Layout) -> Option<(i64, i64)>`, `fn src_tick_at`,
     `pub struct SrcSnap { pub off, pub guide }`, `fn src_snap_press(st, input)` (Alt on a press inverts the snap default),
     `fn src_snap_tick(st, ed, l, dur, x, raw) -> i64` (bodies moved).
   - `pub struct SourceAt { pub help: bool, pub whole: Layout, pub preview: Layout }` (the host's
     `layout_for(Role::Whole / Role::Preview).with_message(labels)`; `fn layout(&self, role)` = preview for `Preview`, else
     whole, as `layout_for` does).
   - `pub struct Sourced { pub repaint: bool, pub from: i64, pub refused: Option<EditError> }` + `fn effect(&self) -> Effect`
     (`SourceScrub(from)`).
   - `pub fn source_scrub(ev, st, ed, at: &SourceAt) -> Option<Sourced>` (:11931 transcribed: a live scrub; Move / Release
     from the scrub's own Surface (`(split, Preview)`: the preview's number, else `takes`); help / nothing loaded / no strip
     ends the scrub (`None`); pointer, the snapped tick, `source_seek`; a release ends it; repaint = tick or guide moved, or
     the release).
   - `pub fn source_ruler(ev, st, ed, at: &SourceAt) -> Option<Sourced>` (:10437 transcribed: not under help, a source
     loaded; a Press, or a Click from a surface that sends no buttons; the role by Surface (split preview not the tracks ->
     Preview; another split Surface -> None; unsplit and taken -> Whole); inside the strip: a press starts the scrub, the
     snap press, `buttons = true` on a press, the snapped tick sought (`refused` = its error); repaint true).
   - `pub enum SourceDragged { Began, Moved(Moved), Released(Released) }`, `pub fn source_drag(ev, st, ed, at: &At, dy: f64)
     -> Option<SourceDragged>` (:10642 transcribed: split, from the preview Surface (not the tracks); Press: a source loaded,
     `buttons = true`, `begin_source(x, y - dy)` else `None`, `pointer = (x, y)` -> `Began`; Move while a Source drag lives:
     `drag_move(Move { x, y - dy })`, `pointer = (x, y)` -> `Moved`; Release while it lives: `release(Release { x, y - dy },
     at)`, `pointer = (x, y)` -> `Released`). `at` is the host's At at the tracks point (layout `Face::layout()`, the meter
     under `(x, y - dy)`), `dy` the preview Surface's canvas height.
   - THE ONE BEHAVIOUR doc lines (no kernel road exists for any of these; the host's is the core's), each naming its pinning
     host test: `source_ruler` (a ruler press on the source strip seeks the reel to the snapped tick and sounds it,
     `striasourcescrub_drag_seeks_the_source_per_move`); `source_scrub` (each tick-changing step sounds,
     `striasourcescrub_step_sounds_through_the_one_scrub_burst`); `source_drag` (the split preview's press drops onto the
     tracks, `striasourcedrag_split_preview_surface_drop`).
   - `#[cfg(test)] mod facesource_tests` (TESTS).
4. `handlers/stria/src/nle_face.rs` (only 4b-iii-a's items and their call sites):
   - `Face` loses `src_scrub`, `src_snap` (struct + `Face::new` initialisers); `self.<f>` -> `self.core.<f>`; `struct SrcSnap`,
     `SRC_RULER_H`, `src_ruler_band`, `src_tick_at`, `src_snap_press`, `src_snap_tick` deleted, replaced by `pub use
     timeline_core::face::{SrcSnap, SRC_RULER_H};` and `use timeline_core::face::src_ruler_band;`.
   - `fn event(&self, msg) -> face::Event` (the input source above).
   - `on` = `let ev = self.event(msg); timeline_core::face::dispatch(&ev, |road| self.offer(&ev, msg, road))`; `fn offer(&mut
     self, ev, msg, road) -> Option<bool>`, one match: `Leave` / `StaleGrab` / `Source*` -> the adapters; `XformSplit` /
     `Bin` / `PreviewMeter` / `Crop` / `Xform` / `PreviewHistory` / `HistoryPick` -> the existing host fns unchanged (cuts b /
     c); `Rest` -> the existing statements and roads of :243's tail, verbatim; `Band` -> `acting` / `primary` / the match /
     `follow_primary`, verbatim, `Some(..)`. Every SR comment on :241-266 moves with its line.
   - adapters: `pointer_leave` (`face::leave` then `self.on(msg)`), `drop_stale_grab`, `drop_track_grab`,
     `source_scrub_input`, `source_ruler_input` (perform `refused` -> `last_error = source: <e>`, then the effect ->
     `source_scrub_burst`), `source_drag_input` (`Began` -> true, `Moved(m)` -> `moved(hc, Some(m))` with `hc = hover_key()`
     read before the core call as `hover` reads it, `Released(r)` -> `released(Some(r))`). Each keeps its name and
     `Option<bool>` signature (host tests call `source_scrub_input` :12050 and `source_ruler_input` :10550 / :10554).
   - `takes` = `self.surfaces(msg).takes(..)` (one-line call); `hover` / `release` split into build + `moved` / `released`.
   - Test field paths: the 27 lines of the census.
5. `docs/dev/LEDGER.md`: ONE row SR1309 at the table's end (7 cells, `fixed-unflown`, the remainder lists inside).
6. `unaos/scripts/oneface.baseline`: only if `./arroyo gates` reports a stale row (deleted, said).
Not touched: unaos/crates/kernel/** (read only), user-stria, keys.rs, handlers.md, oneface.registry, face_goldens.txt, lib.rs,
face/drag.rs, any test expectation.

## TESTS (new: `face::route::faceroute_tests`, `face::source::facesource_tests`)

- `faceroute_order_table`: `ORDER` is the order's ONE written form; the test holds the host's sequence as a second list read
  from `Face::on` and asserts equality (a reorder of either goes red). Scenes: NLE1's fixture (facepress_tests'
  `fixture` / `layout`) x {unsplit unnumbered, unsplit numbered face 4, split preview 0 / tracks 1 (face 1), split preview ==
  tracks 0 / 0} x {nothing loaded, B loaded and marked 1..3, B loaded with a live scrub (Whole / Preview), a live Source
  drag, a held header grab, a known pointer over a clip with and without labels}; inputs Press (Known(0), Known(ALT)),
  Click (buttons off / on), Move, Release, Resize, an input-less message, from each Surface number {None, 0, 1, 4, 9}, at
  every second pixel centre of 320 x 160 (the preview strip and every band row are 6+ px tall). A reference walks `ORDER`
  calling each core row's own fn on a CLONED (State, EditorState) and a stub claim for the host-held rows (each a declared
  rectangle on a declared Surface, so the dispatcher's walk past them is exercised; their bodies are tested by the host
  until their cut); `dispatch` with the same closures on the real states equals it in (row, result, State, EditorState) at
  every point. Every core row answers somewhere (Leave, StaleGrab's drop, SourceScrub, SourceRuler, SourceDrag, Takes'
  drop); each core row that overlaps a later one beats it somewhere (SourceRuler over SourceDrag at a preview-strip press;
  SourceDrag over Takes at a preview press; SourceScrub over Takes at a preview move; Leave over the band at a foreign move).
  GO-RED: SourceRuler and SourceDrag swapped in `ORDER` (and in nothing else): red at a preview-strip press (logged),
  restored byte-identical by sha256, green.
- `faceroute_unknown_mods`: over the sweep, `Mods::Unknown` at every Press gives the row, result and states of `Known(0)`;
  `Known(ALT)` differs somewhere (the source snap's `off`, the source drag's no-snap).
- `faceroute_takes_as_host`: `Surfaces::takes` against `Face::takes`'s cases (no numbers; own; another; the split preview's
  resize).
- `facesource_scrub_as_host` (`striasourcescrub_drag_seeks_the_source_per_move`, :11984: unsplit, B loaded, press (32, y0 + 1)
  -> at 5, `src_scrub` Whole, `Effect::SourceScrub(0)`; move (160, 2) -> 25, repaint; move (161, 2) -> 25, no repaint; release
  (400, 2) -> 49, `src_scrub` None; a later strip move is not the scrub's; playhead 0, undo 0).
- `facesource_scrub_split_as_host` (`striasourcescrub_drag_on_the_split_preview`, :12003: preview 0 / tracks 1; press (80, p0 +
  1) -> 12, Preview; move (160, 5) -> 25; a tracks move is not the strip's; release (0, 5) -> 0, None, playhead 0).
- `facesource_snap_as_host` (`striasourcescrubsnap_*` :14115-14141 numbers: raw 9 -> 10 with guide 10 at 4 px from the in
  mark, the reel's start and last tick, clamped past the strip; Alt at the press snaps nothing).
- `facesource_drag_split_as_host` (`striasourcedrag_split_preview_surface_drop`, :10730: Alt press (20, 10) on the preview ->
  `Began`, a Source drag; move (x, yt + ph) -> `Moved(Drag)`, pointer the raw Surface pixels; release -> `Released { arm:
  Commit(d) }`, `Drag::finish` -> B 1..3 laid on V1 and A1 at 15 in one undo step (Overwrite); unloaded: the preview press is
  no source road).
- `faceroute_leave_as_host` (`striaclipinfohoverleave_another_surface_clears_the_pointer`, tests/nle.rs:31272, its numbers:
  another Surface's move clears the pointer; a dwelt hover with labels re-offers) and `faceroute_stale_grab_as_host`
  (`striatrackorderdragstale_intercepted_press_clears_the_hold`, tests/nle.rs:29234: a press any road takes drops a held
  header; a held drop note says `noted`).
- `faceroute_input_seam`: `word` takes no `Resize`; each road answers None / false to the inputs it does not take and leaves
  `State` untouched.

The brief's four host mirrors: the source ruler scrub is here; the bin carry dropped on the timeline (cut b), the crop drag and
the transform drag (cut c) are owed with the cuts that move those bodies, as is the order table's sweep over a bin with rows,
crop / transform handles, the preview meter and a history list (their claims are host code until then; here they are stubs).

NO_STD: `cargo check -p timeline_core --no-default-features` rc 0; go-red by a temporary `use std::time::Instant;` in
face/route.rs (rc != 0, E0433), removed, rc 0.
GUARD: baselines taken before any edit at d1e73a210 (scratch base-*.log, base-rc.txt): `cargo test -p timeline_core`,
`-p stria --no-fail-fast`, `-p stria-view`, `-p nle`; after: identical pass / fail NAME sets plus the new core tests; expected
red at the cut `striaentryusage_bare_word_refused_with_usage` only; `git diff --exit-code --
handlers/stria/tests/face_goldens.txt` empty; any moved expectation is a STOP-and-report. `./arroyo gates` before the commit
(GATES line, every red row named; ONEFACE findings may only go down). Commit: `stria: STRIAFACEBIN — move the editor face's
input order and the source monitor's pointer roads into timeline_core::face (4b-iii-a)`, body = this design's summary + the
ledger row + the MEASURE line.

## For the bench: what replaces the kernel's pointer door (4b-iii-a) and the kernel-versus-host table (read-only, at d1e73a210)

The Player's band takes the pointer through `player.rs` `edit_press_route` :2379 (press on the band -> `vplay::edit_press`,
then a pointer capture `capture::begin(edit_motion, edit_release)`; off the band: play / pause) and `edit_motion_at` /
`edit_release_at`. Replacement: build `face::Event { input, from: Surfaces::default() }` (one surface, no numbers) and call
`face::dispatch` with an offer that answers `Band` (4b-i / 4b-ii's `press` / `drag_move` / `release`) and `None` for every
row whose road the Player lacks; `Takes` then passes everything (no numbers), as the Player's one surface does.

| interceptor | kernel today | host (= the core's order) | sort |
|---|---|---|---|
| pointer leave | one surface and a capture from press to release: no other Surface's pointer reaches the band | another Surface's pointer clears the hover pointer, re-offers on a dwelt hover | REPORTED (platform: one surface; not A1 / ABSENT / a host-only behaviour) |
| stale grab drop | no header column, no `track_grab` | every press drops a held header | ABSENT |
| source ruler / scrub / drag | no source monitor | the strip press seeks and sounds, the scrub follows, the split preview's press drops onto the tracks | ABSENT; Alt at the ruler press (snap off) also A1 for the ring |
| xform split pointer, crop drag, placement drag | no preview picture handles | placement / crop hover and drags on the preview | ABSENT (cut c); placement drag Alt no-snap A1 |
| bin press / move / release / carry | no bin | bin rows, range, carry onto the tracks | ABSENT (cut b); bin release Shift (load) / Ctrl (select) A1 |
| preview meter | meters painted, no preview meter rect (`meter_rect(None)` is None), a latch clears at close | a press on the latched master meter is taken, its release / click clears the latch | ABSENT |
| preview history / history pick | `H` prints the history line on the wire; the next digit key is a count (`edit_history` vplay.rs:2981) | a press on the shown history line's entry runs `undo <k>` / `redo <q>` | REPORTED (a key road on the kernel against a pointer road on the host: not A1 / ABSENT / order) |
| cursor changed | no cursor keyword on the band | the cursor keyword per hover / drag | ABSENT (cut c) |
| the order itself | press_route's picture arm, else play / pause | `on`'s order | platform, not order (as SR1306) |

## OWED (inside the ledger row)

4b-iii-b BIN (30 units / 321 lines at d1e73a210; with the bin carry host mirror and `Input::Release` gaining `mods`: the bin
release reads Shift / Ctrl), 4b-iii-c PREVIEW (71 / 607, ~40 of them host text; with the crop and transform host mirrors and
the full-scene order sweep), 4c HELP-ENTRY-NOTES, 4d SHUTTLE, 4e METERS, WORDROADS (each re-measured at my tip in the
hand-back), FACECORE-RING-KEYMAP; the kernel rewiring onto `face::dispatch` (bench); the REPORTED rows above.
