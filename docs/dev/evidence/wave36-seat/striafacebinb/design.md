# STRIAFACEBINB (LEDGER SR1310 cut b, SR1311 cut c) — FACECORE 4b-iii-b BIN and 4b-iii-c PREVIEW: the bin Surface's pointer roads and the preview picture's interceptors into timeline_core::face

Worktree /home/user/exec/striafacebinb, branch exec-rmbp-striafacebinb, cut a6e5181f2 (the face line through SR1309). Every
file:line below is at a6e5181f2. Tools: SR1309's lex.py / graph.py / closure.py / fields.py copied to my scratch, re-run here.
TWO commits on this branch, each its own section below; cut c is built only after cut b is committed and green.

## ALIGN

(a) CODEX handler: **Stria** (docs/CODEX.md:41, A/V, "Premiere, VLC"); the non-linear editor is Stria's (BP-handlers-14). What
    this arc builds: the bodies of the input-order rows SR1309 left host-held, in two cuts: (b) the source BIN Surface's pointer
    roads (press / move / release / click / wheel / resize, the thumb and row-range drag, the lay, the Shift load, the Ctrl
    select, the carry onto the tracks and its kept-marks restore) and (c) the PREVIEW picture's interceptors (the split
    preview's hover pointer, the latched master meter's press, the crop drag, the placement drag, the history line's pick on
    either Surface, and the pointer cursor keyword). Seam: `shared-core`.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std` core, **`timeline_core`** (`unaos/libs/media/timeline_core`, `#![no_std]`
    + alloc), module **`timeline_core::face`**, two NEW sibling modules (face.rs is 1,215 lines, cap 1,500): `face/bin.rs`
    (cut b) and `face/preview.rs` (cut c). Callers: (1) the host face `handlers/stria/src/nle_face.rs` (its `Face::offer`
    answers `Road::Bin` / `XformSplit` / `PreviewMeter` / `Crop` / `Xform` / `PreviewHistory` / `HistoryPick` through the core
    fns; the old host fns become adapters + performers); (2) the on-UnaOS face: today the kernel Player's EDL band (no bin, no
    preview picture handles, no history pick: it answers those rows `None`, table at the end; the bench rewires; I do not edit
    the kernel), later STRIA.ELF. The kernel already links timeline_core: no Cargo.toml / Cargo.lock line moves. Lines that
    land OUTSIDE the core, each face-only:
    (i) the host input source: `Face::event` (bandy `SMessage` -> `face::Event`): the release's bandy bits through the existing
        `mods_in`, the bin's Surface number (cut b), a key message as `Input::Key` (cut c: the two drags' Escape arms read it);
    (ii) host-only facts handed in per input: the bin's canvas (its Surface's size, like `Split::preview_canvas`), the bin's
        file facts through ONE trait `face::BinFacts` (a sequence reel's facts line, a lost sequence reel, the kinds a reel's
        media feeds: `nle::Sources`, the host's file access), the picture's size (cut c: the rendered still, `preview()`, the
        host's render engine), the latched master meter (4e), the note text and the face's font hit (cut c: 4c text, the
        platform's font);
    (iii) performing the outcome: the word road `Face::verb` (the row's word, `bin-sort`, `undo <k>` / `redo <q>`: the host's
        word road, WORDROADS), the message-row TEXT as named host note fns (`bin_lost_row`, `source: <e>`, `<word>: <e>`,
        `source_select_noted`, `crop-drag: <e>`, `xform-drag: <e>`, `placement_note`), the source play memory reset
        (`forget_source_play`, HOST-ENGINE), the meter latch clear (4e), the re-offer of a message from the top (`self.on(msg)`),
        `SMessage::BrowserCursorChanged` (the bus); the ONE move / release performers (`moved` / `released`, SR1309).
    No behaviour is in one face only: every decision of the moved roads is the core's; the kernel face has no bin, no preview
    picture handle and no history pick (ABSENT, table). GATE-ONEFACE: no word, key, help or note row moves; no registry or
    baseline edit expected (a stale row, if the gate reports one, is deleted and said).
(c) Rows kept, each checked against the diff (both commits):
    - BP-shape-2 (shape.md:14): the bin roads, the bin state (`BinState`, `BinGrab`), the preview roads and their four fields
      land in timeline_core (face.rs, face/bin.rs, face/preview.rs), a core the kernel links by path. KEPT.
    - BP-handlers-4 (handlers.md:16, Stria `timeline_core` "the editor's one core, the one NLE6's kernel face links"): no
      second core, no host copy of a moved road; the host keeps adapters and text. KEPT.
    - BP-handlers-6 (handlers.md:18, the editor reads a file through demux_core only): no read / demux / seek code moves; the
      file facts stay `nle::Sources` behind `BinFacts`; the picture size is the host's existing still. KEPT.
    - BP-handlers-14 (handlers.md:26, timeline_core holds the model; ONE `view::Drag`; ONE `EditorState::verb`): every step
      stays an existing core call (`view::{bin_hit_from_in, bin_hit, bin_hit_from, bin_thumb, bin_thumb_top, bin_clamp,
      bin_range, bin_range_word, bin_rows, bin_point, bin_offset, bin_shown, bin_top, bin_header_hit, bin_strip,
      CropDrag::{begin, update, finish, hover}, XformDrag::{begin, begin_nosnap, update, finish, hover}, Drag::cursor_rolled_at,
      meter_rect}`, `EditorState::{load_source, place_tracks_at_playhead, select_many}`, `Timeline::uses_of`,
      `face::{begin_source, drag_move, release, drop_track_grab}`); the carry's move and release ARE the 4b-ii roads; the words
      still go through the one verb road. Statement holds; no sheet edit (handlers.md stays 119 lines).
(d) LAWS: §3 (one arc, the blueprint front gate, executor branch, never stash / rewrite / push), §4 (Opus), §5 (verification
    by execution: suites before and after, identical name sets, go-red by mutation per table and for no_std; a pipe launders
    a verdict: logs + rc), §8 R131 (this design before any edit). R104 (the core inserted, the host face kept), R106
    (`./arroyo gates` before each commit).

## M1 at a6e5181f2 (scratch cut2.txt / cut3.txt, closure.py over graph.py's units, the same stops as SR1309 plus the 4b-iii-a
## performers `moved`, `released`, `source_at`, `event`, `takes`)

- cut b BIN, root `bin_input` :5392: **30 units / 289 lines** (SR1309 measured 321 at d1e73a210; the stops now include the
  performers). Moving: `bin_input` :5392, `bin_click` :5420, `bin_scroll` :6621, `bin_unused` :6635, `bin_press` :8931,
  `bin_move` :8952, `bin_release` :8969, `bin_lay` :8984, `bin_load` :9866, `bin_carry` :19921, `bin_carry_begin` :19934,
  `bin_carry_release` :20165, `bin_carry_kept_marks` :20270 (+ `bin_carry_cancel` :20280, Escape's share, its one caller),
  `bin_lost_lay` :20387, `bin_select` :21995, `bin_header_click` :15380, `bin_bar` :23897, `source_select_pick` :19771 (its
  select; its text stays), `enum BinGrab` :8923; the predicate of `bin_lost_row` :20379 and `bin_lost_at` :14492 (their text
  stays). Staying host, named: `bin` :5386 (Surface accessor), `bin_facts` :14487 (the facts provider), `bin_top` :14968 (pub,
  becomes a one-line call), `begin_source_drag` :10663 (already a call to `face::begin_source`), `forget_source_play` :12902
  (HOST-ENGINE), `mods_in`, `release` / `hover` / `verb` (stops).
- cut c PREVIEW, roots `xform_split_pointer` :11828, `preview_meter_input` :7323, `crop_drag_on` :7674, `xform_drag_on` :9743,
  `preview_history_input` :9800, `history_pick` :7729, `cursor_changed` :13062: **70 units / 579 lines**, of which ~40 units /
  ~260 lines are message-row / export / entry TEXT reached through `message_text` that stays host (`eta_*`, `export_line*`,
  `job_*`, `stall_*`, `*_note`, `entry_*`, `caret_line`, `info_text`, `reel_line*`, `marks_loop_*`, `seq_marks_fact`,
  `label_tag`, `reel_named`, `frame_in`, `pass_of`, `byte_at`). Moving (~21 units / ~320 lines): `xform_split_pointer`,
  `xform_preview_corner` :11866, `preview_meter_input`, `crop_drag_surface` :7667, `crop_drag_on`, `xform_drag_surface` :9736,
  `xform_drag_on`, `history_pick` (its pointer pick), `history_pick_at` :7750, `history_entry_at` :7774, `redo_pick_at` :8778,
  `redo_entry_at` :8793, `preview_history_input`, `xform_hover` :11657, `crop_hover` :21311, `crop_hover_sides` :21324,
  `preview_key` :21332, `hover_key` :21328, `xform_cursor_now` :13041, `band_cursor` :13547, `cursor_changed` (its keyword).
- Both cuts with ~600 core test lines each fit one reviewable commit each; neither is cut further. Cut c is the larger risk
  (four fields, two new Input mappings); if its build departs from this design it STOPS and is handed back measured.

## CUT b — 4b-iii-b BIN (commit 1, LEDGER SR1310)

### Fields: `BinSurface`'s `buttons` / `top` / `wheel` / `grab` join `face::State` as `bin: BinState`

| field (host `BinSurface`, :5369) | non-test reads / writes | test lines |
|---|---|---|
| `buttons` | 2 (bin_input press set, the click guard) | 0 |
| `top` | 13 (hits, clamps, thumb, paint, carry, select) | 8 `f.bin().unwrap().top` + stria-view 3 (KEPT: see below) |
| `wheel` | 2 (bin_scroll) | 0 |
| `grab` | 11 (press / move / release / carry / select / paint / bar) | 2 `f.bin().unwrap().grab` -> `f.core.bin.grab` |

`BinSurface` keeps its name as the value `Face::bin()` answers, `{ pub n, pub canvas, pub top }` (the Surface number and canvas
the host stores in `Split::bin` as a new `BinPane { n, canvas }`, and `top` read from `self.core.bin.top`), so stria-view's
three `face.bin()?.n / .canvas / .top` reads and the eight `f.bin().unwrap().top` test lines read the core's row unchanged
(vessels/stria-view is not in my file list and is not edited). **Test edits: 2 lines of field paths (`.grab`), nothing else.**

### The build (exactly this)

Mechanism extended (by name): SR1309's `face::{Event, Surfaces, Road, ORDER, dispatch}`; 4b-i / 4b-ii's `face::{State, At,
Mods, begin_source, drag_move, release, Moved, Released}`; the view bin fns listed in (c); `EditorState::{load_source,
place_tracks_at_playhead, select_many}`, `Timeline::uses_of`. NOT duplicated: no bin body copied (each leaves the host); the
carry's move / release ARE `drag_move` / `release`, performed by the host's ONE `moved` / `released`; the header slot count and
the range bar are ONE core fn each that the host painter and witnesses also call (`face::bin_slots`, `face::bin_bar`); the
source select is ONE core fn the `source-select` word adapter calls too; no text moves; no lock, no static (data by `&mut`).

FILES and the shape of each change:

1. `unaos/libs/media/timeline_core/src/face.rs`:
   - module doc: the 4b-iii-b bullet.
   - `Input::Release { x, y, mods: Mods }` (was `{ x, y }`): doc "the modifiers held at the release: the bin reads Shift (load
     the row into the source monitor) and Ctrl / Cmd (select the row's clips); `Mods::Unknown` holds neither, so a person on
     UnaOS loses the bin release's load and select until the ring ABI carries modifier bits (ONE-STRIA-PLAN A1)". Every
     existing constructor gains `mods: Mods::Known(0)` and every match gains `..` (core: drag.rs 4 lines, source.rs 3, route.rs
     3, face.rs 0; host: 3) — counted in the commit body.
   - `State` gains `pub bin: BinState` (STRIAPROJECTBIN SR885 / STRIABINSCROLL SR939 / STRIABINTHREE SR9025); `Default` gains
     `bin: BinState::default()`; face/drag.rs's `facedrag_state_default_is_the_face_opening` literal gains the one field (a full
     struct literal needs it; SR1309 had the same two-line departure, now designed).
   - `pub mod bin;` + `pub use bin::{bin, bin_bar, bin_carry_cancel, bin_carry_kept_marks, bin_slots, select_source, BinAct,
     BinAt, BinFacts, BinGrab, BinState, Binned, Load};`.
2. `unaos/libs/media/timeline_core/src/face/route.rs`: `Surfaces` gains `pub bin: Option<u32>` (the bin's Surface; `Default`
   None); `takes` unchanged (a bin message stays another Surface's for the band); `Road::Bin`'s doc now names the core's
   [`super::bin`]; the faceroute tests' Surfaces literals gain `bin: None` (5 lines) and the sweep its bin scenes (TESTS).
3. `unaos/libs/media/timeline_core/src/face/bin.rs` (NEW; doc CHARTER line: Stria — shared-core, the source bin Surface's
   pointer roads; THE ONE BEHAVIOUR doc lines below):
   - moved: `pub enum BinGrab { Thumb { off: i64 }, Range { row: usize, x0: i64, x: i64 } }` (host `pub use`s it).
   - `pub struct BinState { pub buttons: bool, pub top: usize, pub wheel: i64, pub grab: Option<BinGrab> }` (Default all off).
   - `pub trait BinFacts { fn facts(&self, tl: &Timeline, id: SourceId) -> Option<String>; fn lost(&self, tl: &Timeline, row:
     usize) -> bool; fn feeds(&self, src: SourceId, kind: Kind) -> bool; }` (the host's file facts; a face with no files: no
     facts, nothing lost, feeds nothing).
   - `pub struct BinAt<'a> { pub canvas: (u32, u32), pub view: &'a view::BinView, pub src: &'a dyn BinFacts, pub tracks: At<'a>,
     pub th: f64 }` (`tracks`: the host's At at the tracks point `(x, y + th)` for the carry; `th` the tracks canvas height:
     bin `(x, y)` is tracks `(x, y + th)`).
   - `pub enum Load { Missed, Lost(usize), Loaded, Refused(EditError) }` (the Shift load's answer: nothing under the point; a
     lost sequence row (by its unscrolled hit, as `bin_lost_at` read it); loaded (the face forgets its source play memory);
     refused).
   - `pub enum BinAct { Taken(bool), Canvas { w: u32, h: u32 }, Verb(String), Lost(usize), LayRefused { word: String, e:
     EditError }, Picked { row: usize, n: Option<usize> }, Moved(Option<Moved>), Released(Option<Released>) }` and `pub struct
     Binned { pub load: Option<Load>, pub act: BinAct }` (the face performs `load` first, then `act`; `Released`'s contract: the
     face performs it, then calls [`bin_carry_kept_marks`] — the release's `Drag::finish` reads the carried marks, so the
     restore comes after, exactly as `bin_carry_release` ordered it).
   - `pub fn bin(ev: &Event, st: &mut State, ed: &mut EditorState, at: &BinAt) -> Option<Binned>`: `bin_input` :5392
     transcribed: `None` unless `ev.from.bin` is `Some(n)` and `ev.from.got == Some(n)`; the carry first (`carry`); then
     Resize (changed -> `Canvas`), Press (`buttons = true`, `press`), Release (Shift -> `load`, else Ctrl or Meta -> `select`,
     else `release_at`), Click while `!buttons` (`click`), Scroll (`scroll`), Move (`moved`), anything else `Taken(false)`.
   - private, each transcribed from its host fn: `carry` (:19921: a live Source drag's Move -> `drag_move` at the tracks point ->
     `Moved`, its Release -> `release` at the tracks point -> `Released`; a Move above the bin -> `carry_begin`), `carry_begin`
     (:19934: the armed Range row's reel through `load` at `(x0, y_row)`, grab cleared; loaded the row's source: marks = the bin
     range when ranged else kept, `begin_source(tracks layout, x, y + th, Known(SHIFT))` (refused: `None`, the walk goes on to the
     move arm exactly as the host's `?` did), `bin_carried = true`, then `drag_move` -> `Moved`; the load rides in `Binned.load`),
     `press` (:8931), `moved` (:8952), `release_at` (:8969), `lay` (:8984 + `bin_unused` :6635 + `bin_lost_lay` :20387),
     `load` (:9866), `select` (:21995), `click` (:5420 + `bin_header_click` :15380), `scroll` (:6621), `lost_at` (`bin_lost_at`'s
     unscrolled hit, by `BinFacts::lost`).
   - pub, one fn each the host also calls: `bin_slots(tl, h, view, src) -> usize` (`Face::bin_top`'s `view::bin_top` over the
     shown rows), `bin_bar(tl, w, g, src) -> Option<(usize, i64, i64)>` (:23897; the painter's and the move's ONE bar rule),
     `select_source(ed, id) -> Option<usize>` (:19771's select: every clip of `id` selected, not additive; `None` unused),
     `bin_carry_kept_marks(st, ed)` (:20270), `bin_carry_cancel(st, ed) -> bool` (:20280).
   - THE ONE BEHAVIOUR doc lines (no kernel bin exists; the host's is the core's), each naming its pinning host test: `bin`
     (a row click lays its reel through the one lay: `striabinscroll_unused_reel_lays_on_its_kind_track`,
     `striabinthree_row_drag_lays_the_range`), the carry (`carry_begin`:
     `striabindrag_row_carried_onto_v1_inserts_the_reel`), the Shift load (`load`: `striabinmonitor_shift_release`,
     `striabinmonitor_shift_load_refuses_a_lost_row`), the Ctrl select (`select_source`: `striasourceselectbin_ctrl_release_selects_the_rows_source`), the lost row
     (`striaseqbin_lost_reel_is_named_and_refused`, `striabinlostrange_used_lost_row_range_is_refused`), the bar (`bin_bar`:
     `striabinrangeminmove_short_move_asks_no_repaint`).
   - `#[cfg(test)] mod facebin_tests` (TESTS).
4. `handlers/stria/src/nle_face.rs` (only cut b's items and their call sites):
   - `BinSurface` -> `{ pub n, pub canvas, pub top }` (the answer of `bin()`), `Split::bin: Option<BinPane>` with `pub struct
     BinPane { pub n: u32, pub canvas: (u32, u32) }`; `with_bin` stores the pane and resets `self.core.bin`; `pub use
     timeline_core::face::BinGrab;` (enum deleted).
   - `event`: the release carries `mods: mods_in(mods)`; `Surfaces.bin = self.split.and_then(|s| s.bin).map(|b| b.n)`.
   - `struct BinSrc<'a>(&'a nle::Sources)` + `impl BinFacts` (facts = `Sources::bin_facts`, lost = `lost_text(..).is_some()`,
     feeds = `Sources::feeds`); `fn lost_text(sources, tl, i) -> Option<String>` (`bin_lost_row`'s body); `bin_lost_row` = its
     one-line call (the text note fn); `bin_lost_at` deleted (its one rule is the core's `lost_at`; its callers moved).
   - `bin_input` = adapter: builds `BinAt` (canvas from the pane, `&self.bin_view`, `&BinSrc(&self.sources)`, the tracks At at
     `(x, y + th)` with `meter_clip_at` there as `source_drag_input` does, `th = self.canvas.1`), reads `hc = hover_key()`
     before, calls `face::bin`, then `binned(hc, b)`: the ONE bin performer (`load`: Loaded -> `forget_source_play`, Refused ->
     `source: <e>`, Lost(r) -> `source: <bin_lost_row(r)>`; `act`: Taken(r) -> r, Canvas -> store the pane's canvas, true;
     Verb(w) -> `self.verb(&w)`; Lost(r) -> `last_error = bin_lost_row(r)`, true; LayRefused -> `<word>: <e>`, true; Picked ->
     `source_select_noted(reel, n)`; Moved(m) -> `moved(hc, m)`; Released(r) -> `released(r)` then `bin_carry_kept_marks`).
   - deleted (moved): `bin_click`, `bin_scroll`, `bin_unused`, `bin_press`, `bin_move`, `bin_release`, `bin_lay`, `bin_load`,
     `bin_carry`, `bin_carry_begin`, `bin_carry_release`, `bin_carry_kept_marks`, `bin_lost_lay`, `bin_select`,
     `bin_header_click`, `bin_bar` (each named tail block keeps its header comment, the body a one-line pointer to the core fn,
     as SR1306 did for emptied blocks); `bin_carry_cancel` / `bin_top` / `bin_range_paint` / `source_select_pick` keep their
     names as one-line calls (`source_select_pick` = `select_source` + `source_select_noted`, the word road's caller unchanged).
   - Test field paths: the 2 lines of the census.
5. `docs/dev/LEDGER.md`: ONE row SR1310 at the table's end (7 cells, `fixed-unflown`, the remainder inside).
6. `docs/dev/evidence/wave36-seat/striafacebinb/`: design.md, the suites / gates / go-red / no_std logs as .txt, closures.
Not touched in cut b: unaos/crates/kernel/** (read only), user-stria, keys.rs, handlers.md, oneface.registry / baseline (unless
stale), face_goldens.txt, lib.rs, vessels/stria-view, any test expectation.

### TESTS (cut b: `face::bin::facebin_tests`, and the order sweep)

- `facebin_carry_as_host` (`striabindrag_row_carried_onto_v1_inserts_the_reel`, its numbers: the fixture (= `synth_fixture`'s
  timeline) split 0 / 1, bin on 2, canvas 320 x th; row B pressed at (x of tick 10, `bin_point(1).y`), moved to (x, yt - th):
  `Moved`, a Source drag on track 0, B loaded with no marks, grab None, the timeline untouched; the release: `Released(Commit)`,
  `Drag::finish` -> B 0..50 inserted at 10 on V1 and A1, one undo step; kept marks restored after).
- `facebin_ranged_carry_as_host` (`striabindrag_ranged_row_carries_its_range`: 20 -> 168 along B = 0..25, carried: marks 0..25).
- `facebin_thumb_and_wheel_as_host` (`striabinscroll_*` / `striabinmore_*` numbers: a wheel notch moves top by one, clamped; a
  thumb press off the thumb jumps, on it keeps).
- `facebin_release_mods`: Shift -> `Load::Loaded` (B in the monitor), Ctrl and Meta -> `Picked { n: Some(2) }`, Known(0) -> the
  click's lay (`Verb("insert B")` or the unused lay), `Unknown` equals Known(0).
- `facebin_lost_and_unused`: a facts stub marking row B lost: click -> `Lost(1)`, Shift -> `Load::Lost(1)`, range -> `Lost(1)`,
  the bar None; an unused reel on no track (a third source) -> laid at the playhead in one commit; a reel feeding nothing ->
  the word road.
- `facebin_input_seam`: only the bin Surface's messages are taken; a resize sizes the canvas only; an input-less bin message is
  `Taken(false)`; a click while buttons are sent is `Taken(false)`.
- THE FULL-SCENE ORDER SWEEP (route.rs `faceroute_order_table`): a fifth configuration, split 0 / 1 with the bin on Surface 2
  (canvas 320 x 54: three rows, one past the canvas so the thumb shows), scenes as now plus a row range armed, a thumb grab and a
  live carry; the sweep's Surface numbers gain 2; the `Bin` row's stub is replaced by the real `bin` (a test `BinFacts`: no
  facts, nothing lost, every source feeds video and audio); dispatch equals the reference walking `HOST_ON` at every point;
  `Bin` wins somewhere and beats `Takes` somewhere (pin added: a bin press, swapped, is dropped by Takes). Release joins the
  swept inputs as Known(0) / Known(SHIFT) / Known(CTRL). `faceroute_unknown_mods` widens to the release: Unknown equals
  Known(0) at every press AND release; Known(SHIFT) at a release differs somewhere (the load).
- GO-RED (one per table): the bin's release arms Shift and Ctrl swapped in `bin` (logged), red in `facebin_release_mods` and
  the sweep; and `Road::Bin` moved after `Takes` in `ORDER`, red in `faceroute_order_table` at a bin press; each file restored
  byte-identical (sha256), green.

## CUT c — 4b-iii-c PREVIEW (commit 2, LEDGER SR1311; built after commit 1 is green)

### Fields: `crop_drag`, `xform_drag`, `xform_at`, `xform_cursor` join `face::State`

| field (Face, nle_face.rs) | type | default (`Face::new` :230) | non-test | test |
|---|---|---|---|---|
| `crop_drag` | `Option<view::CropDrag>` (Copy, PartialEq) | None | 11 | 0 |
| `xform_drag` | `Option<view::XformDrag>` (Copy, PartialEq) | None | 13 | 0 |
| `xform_at` | `Option<(f64, f64)>` | None | 8 | 0 |
| `xform_cursor` | `&'static str` | `"default"` | 2 | 0 |

(SR1309's census; re-run at the cut b tip before the cut c edit, any difference said.) Host reach `self.core.<f>`; `Default`
gains the four; face/drag.rs's default literal gains four lines. Test edits: 0 expected.

### The build (exactly this)

Mechanism extended: `face::{Event, Input, KeyIn, State, Surfaces, drop_track_grab, Dropped}`; `view::{CropDrag, XformDrag,
Drag::cursor_rolled_at, meter_rect, Role, Layout::with_message}`. NOT duplicated: the two picture drags keep their view models;
the hover lights (`preview_key` / `hover_key`) are ONE core fn the host's move performer and painter call; the Escape arms drop
the header hold through the core's `drop_track_grab`; no text moves.

1. `face.rs`: module doc bullet 4b-iii-c; `State` gains the four fields (+ Default); `pub mod preview;` + its re-exports.
2. `face/preview.rs` (NEW; CHARTER line: Stria — shared-core, the preview picture's interceptors):
   - `pub struct PreviewAt<'a> { pub help: bool, pub labels: bool, pub split: Option<(u32, u32)> (preview, tracks), pub whole:
     Layout, pub preview: Layout, pub tracks: Layout (the band's, for the band cursor), pub role: Role (the pointer's Surface
     role, `pointer_role`), pub still: Option<(u32, u32)>, pub picture: &'a mut dyn FnMut() -> Option<(u32, u32)> (the host's
     render of the still, asked only where `crop_drag_on` / `xform_drag_on` rendered it: a press that begins a picture drag with
     no still), pub master: bool (the master meter latched, 4e) }`.
   - `pub fn lit(st, ed, at, role) -> (Option<u8>, u8)` (`hover_key` / `preview_key` :21328 / :21332 over `xform_hover` :11657
     and `crop_hover` :21311).
   - `pub fn xform_split(ev, st, ed, at) -> Option<Split>` (:11828; `Split::{Repaint(bool), Reoffer}`: another Surface that
     unlit a corner re-offers the message from the top, the host's `self.on(msg)`).
   - `pub fn preview_meter(ev, at) -> Option<Meter>` (:7323; `Meter::{Pressed, Unclip}`: the press is taken and begins nothing,
     the release / click clears the master's latch, the host's `meter_hold.unclip(None)`).
   - `pub fn crop(ev, st, ed, at) -> Option<Cropped>` and `pub fn xform(ev, st, ed, at) -> Option<Placed>` (:7674 / :9743
     transcribed: live Move / Release from the picture's Surface (pointer kept on a one-Surface face), the release's `finish`
     (refusal as data), Escape (`Input::Key(Host "Escape")`) drops the drag and the header hold (`Dropped`); a Press (not under
     help) on the picture's Surface begins the drag over the still (asked through `picture` when none), Alt at an xform press
     snaps nothing, `buttons = true`; `Placed` says `moved` so the host writes `placement_note`).
   - `pub fn history_pick(ev, st, ed, at, note: Option<&str>, shown: bool, hit: &dyn Fn(&str, f64) -> usize, role: Role) ->
     Option<Picked>` (:7750 + :7774 + :8778 + :8793 transcribed: the message row's geometry from the role's layout, the undo
     entry `undo <depth + 1 - p>` or the redo entry `redo <q>` (`Picked::{Undo(k), Redo(q), Off}`), `buttons = true` on a
     press); the two rows' pointer gates (`preview_history_input` :9800: the split preview's press / click-only click while a
     note stands; `history_pick` :7729: the history note's press / click-only click on the pointer's role) are
     `preview_history(ev, ..)` and `history(ev, ..)`. The note's CLEAR on another acting input and the re-offer (:7740-7746)
     stay the host's (4c note state: the `Rest` row's `clear_note` family), named in the adapter.
   - `pub fn cursor(st, ed, at) -> &'static str` (:13041 + `band_cursor` :13547) and `pub fn cursor_changed(st, ed, at) ->
     Option<&'static str>` (:13062: the keyword when it changed, kept in `xform_cursor`); the host wraps it in
     `SMessage::BrowserCursorChanged`.
   - THE ONE BEHAVIOUR doc lines, each naming its pinning host test (no kernel road for any: ABSENT; history pick by pointer is
     the one behaviour, seat SR1309).
   - `#[cfg(test)] mod facepreview_tests` (TESTS).
3. `face/route.rs`: the six rows' docs name the core fns; the sweep's stubs for those rows become the real fns (TESTS).
4. `handlers/stria/src/nle_face.rs`: the four fields to `self.core`; `event` maps `BrowserKey(k)` / `BrowserText(t)` to
   `Input::Key(KeyIn::Host { name, text })` (the existing core rows ignore keys: a key carries no Surface); `preview_at()` (the
   facts above); the seven roots are adapters (names and `Option<bool>` signatures kept) performing the answers; `hover_key` /
   `preview_key` / `xform_hover` / `crop_hover` / `crop_hover_sides` / `xform_preview_corner` / `band_cursor` /
   `xform_cursor_now` become one-line calls or are deleted where their only caller moved; `history_entry_at` /
   `redo_entry_at` move (no host caller left but the moved fns).
5. `docs/dev/LEDGER.md`: row SR1311 at the table's end. Evidence beside cut b's.

### TESTS (cut c: `face::preview::facepreview_tests`, and the order sweep)

- `facepreview_crop_drag_as_host` and `facepreview_xform_drag_as_host`: the host tests that pin the crop drag
  (`striacropmore_*`) and the transform drag (`striaxformthree_*`), their numbers (the still size they render, the press, the
  moves, the committed crop / placement in one undo step, the refusal text's data).
- `facepreview_meter_as_host` (`striametersmore_*`), `facepreview_history_pick_as_host` (`striaundomore_*`, `striaundothree_*`,
  `striahistorysplit_*`: undo / redo entries, off an entry, a fixed-width font hit), `facepreview_split_pointer_as_host`
  (`striaxformaligned_*`, `striaxformhoverleave_*`), `facepreview_cursor_as_host` (`striaxformalignmore_*`,
  `striabandcursors_*`, `striacrophovercursor_*`).
- THE SWEEP: every remaining stub replaced (a still of 64 x 36, a selected clip with a placement, a latched master, a history
  note shown with labels); each moved row wins somewhere and beats a later overlapping row somewhere (pins: Crop over Xform at a
  picture press inside both, Xform over PreviewHistory, PreviewMeter over Crop on the meter bar, PreviewHistory over Takes on
  the split preview's row, HistoryPick over Band on the unsplit row); key inputs (`Escape`, `j`) join the sweep; Unknown mods
  equal Known(0); go-red: Crop and Xform swapped in ORDER, logged, restored by sha256.
- After cut c, ORDER's host-held rows are exactly two: `Rest` (the note / watch / preview-resize / help / clipboard / help-typing
  / entry roads: 4c HELP-ENTRY-NOTES and the platform's watch) and `Band`'s non-pointer arms (the word Input, the help field,
  the band resize storing the host canvas, zoom, select-all, keys: their performers; its pointer arms are already the core's).
  The commit says so with the row list.

## GUARDS (both commits)

NO_STD: `cargo check -p timeline_core --no-default-features` rc 0 per commit, go-red by a temporary `use std::time::Instant;`
in the new module (E0433), removed, rc 0. SUITES: baselines at a6e5181f2 before any edit (`cargo test -p timeline_core`,
`-p stria --no-fail-fast`, `-p stria-view`, `-p nle`; running now); after each commit: identical pass / fail NAME sets but the
new core tests; the only expected red `striaentryusage_bare_word_refused_with_usage`; `git diff --exit-code --
handlers/stria/tests/face_goldens.txt` empty; a moved host expectation is a STOP-and-report. GATES per commit: `./arroyo gates`
(the GATES line, every red row named; deps is the one known red), ONEFACE findings only down, `bash
unaos/scripts/ledger-check.sh` RED count before and after (my rows add none). Commits: `stria: STRIAFACEBINB — move the editor
face's bin Surface roads into timeline_core::face (4b-iii-b)` and `stria: STRIAFACEBINC — move the editor face's preview picture
interceptors into timeline_core::face (4b-iii-c)`, bodies = this design's summary + the ledger row + the MEASURE line.

## For the bench: kernel versus host (vplay.rs / player.rs read-only at a6e5181f2)

| row moved | kernel today | host (= the core) | sort |
|---|---|---|---|
| Bin (press / move / release / wheel / carry / lay / load / select) | no bin Surface (the Player has one surface; `grep bin` in vplay.rs / player.rs finds none) | the bin's roads | ABSENT; the release's Shift load and Ctrl select are also A1 for the ring (`Mods::Unknown` holds neither) |
| XformSplit (split preview pointer) | one surface: no split preview | the hover pointer on the preview Surface | platform (one surface; `Surfaces::default`) |
| PreviewMeter | meters painted, no preview meter rect | the latched master's press / clear | ABSENT |
| Crop / Xform drags | no picture handles (`p` / `P` keys set / clear a placement point, vplay.rs:2033) | the picture drags | ABSENT; the placement drag's Alt no-snap A1 |
| PreviewHistory / HistoryPick | `H` prints the history line (vplay.rs:2018, :2954) | a press on an entry runs `undo <k>` / `redo <q>` | host-is-the-one-behaviour (seat SR1309; R134 removed the kernel's H then digit) |
| cursor keyword | no cursor on the band | the keyword per hover / drag | ABSENT |

Replacement on the kernel band: answer `Road::Bin`, `XformSplit`, `PreviewMeter`, `Crop`, `Xform`, `PreviewHistory`,
`HistoryPick` `None` (no such Surface or handle), `Surfaces::default()` (no bin number), until STRIA.ELF grows them from these fns.

## OWED (inside the ledger rows)

4c HELP-ENTRY-NOTES (191 units / 1,885 lines at a6e5181f2; re-measured at my tip with a proposed commit cut in the hand-back),
4d SHUTTLE, 4e METERS, WORDROADS, FACECORE-RING-KEYMAP; the kernel rewiring onto `face::dispatch` (bench); A1 (modifier bits on
the ring: the bin release's load / select, the placement drag's Alt).
