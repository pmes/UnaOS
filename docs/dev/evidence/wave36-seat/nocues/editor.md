# NOCUES-EDITOR (LEDGER SR1536): the editor adds a cue-less Matroska by its head and walks it on lay; export walks first

MEASURE: PASS (design.md, the seat's conditions). nle_face.rs (21,238 lines, over the cap; STRIA-FACE-FILE-CAP owed, its
own arc) is NOT split: it gains ONE call line, the first line of `Face::tick` (21,239 lines).

## As built (handlers/stria)

- nle/mod.rs `Media::open_reel`: a reel through its source opens `open_indexed_at` with `cueless_lazy` (bytes in hand
  unchanged: a memory open reads every Cluster at add).
- nle/walk.rs (SR1535's module): `Sources::walk_tick(&Timeline, loads) -> Walking` walks each laid cue-less reel toward
  its furthest laid clip end plus `WALK_REACH_NS` (6 s: a windowed schedule asks a window past what it builds);
  `walk_range` (a batch walks its range FIRST, `stop` asked before each step, the first too); `face_walk_tick` (the face's
  tick: `FACE_WALK_LOADS` 8 Clusters; while the reel under the playhead is not walked as far as its clip needs there the
  message row reads `waiting: walking <reel> <t> s of <d> s`, the playhead holds while playing and the preview keeps its
  last still; the line goes once walked; a stopped walk is the message row's error). No bus event (Q1).
- nle/mod.rs `render`: a sink that is not the preview walks its range first (the CLI's render, a saved frame, the meters,
  loudness); the preview never walks: over an unwalked stretch its run is refused by `waiting: the reel is walked to ...`.
- nle_export.rs `walk_first` (named tail block), in `export_as_with_layout` and `pass1_stats` before `core_render` and
  before any file: the walk is named on the log (`export: walking <reel> ...`), the progress reads 0 of the total between
  steps, so the face's Esc (the progress closure's refusal) stops it there and nothing is written; a walk that cannot go
  on refuses the export by name. Condition 6 / Q2: every export that works today works at the same total cost.

## Figures

| | figure |
|---|---|
| the add, 2-hour 8 Mb/s testkit WebM, through `Sources::add_at` (tools/nle's and the face's door) | 59 calls, 1,810,092 B (pinned; was the whole walk: 180,001 calls, 5.9 GB) |
| the 10 s fixture walked by the face's ticks | 3 ticks of 8 Clusters |
| the face at 8 s of that reel, playing | waited 3 ticks with the word, then played |

## Tests (tests/nocues_editor.rs; the same reel read whole, bytes in hand, is the oracle)

- A lazy reel laid and walked by ticks: picture times, every rendered frame and audio run (md5), and the exported H.264 MP4
  bytes equal the whole reel's.
- An export from a reel nobody walked walks first: the same bytes. Esc at the walk's first ask: refused, no file in the
  directory.
- The face: a playing tick at 8 s holds the playhead under `waiting: walking A ...`, the line goes, then it plays.
- An invalid Cluster: the export refuses with `demux: walking reel 0: ...`; the face's message row names the fault
  (`invalid container: ...`).
- The add's reads pinned (above).

Go-reds, each alone, restored sha256-identical (logs/sr1536-gored-*.txt): export not walking first (the export is refused
by the run's `waiting:` guard: red); the face not holding (red); the reel not lazy (the "not yet" assert red); Esc not
asked during the walk (red).

## Owed (found here, not built)

- CHAPTERS-AT-SCAN: `demux_core::facts::chapters_at`, called by `Sources::from_media_at` (a media file opened as the
  edit), finds Chapters by stepping every top-level element: on the 2-hour cue-less WebM 7,261 calls / 5,594,284 B at
  open (a backtrace in the evidence run). The SeekHead names Chapters' place; reading it there is the core's fix.
- (Corrected by SCHEDULE-NOT-YET, LEDGER SR1548, measured: no product reader of the schedule outside `render` reads
  picture times. `schedule::schedule` is `Cadence::Grid`; only the render's picture cadence asks `picture_times`, and
  render walks first. The `nle schedule` print, `mix_format` and the face's `range_sources` / `audio_sources` answer the
  same walked and not; nothing outside render walks: striafollow/schedule-not-yet.md.)

Rows: BP-handlers-6 kept, its NOCUES clause extended in place; BP-handlers-14 kept (timeline_core untouched, no trait
widening); BP-handlers-4, BP-shape-2, BP-shape-10 kept.
