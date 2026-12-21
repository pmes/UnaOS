# TABLE-CALLERS (SR1508) + TABLE-DEFAULT (SR1509) + NOCUES-CALLERS (SR1510) — design at 72627c11f

Branch exec-rmbp-tablecallers. SR1512 (LEDGER-TWO-ROWS) is committed first at 41711c281 (ledger-check 2962 -> 2960).

## ALIGN

- (a) CODEX: Stria is the A/V handler (docs/CODEX.md:22): playback (the Player, Aether's delegate), the editor and export.
  thumb_core is Matrix's (its CHARTER line: "Matrix — shared-core"), the Files face's posters. Both read media through
  demux_core.
- (b) BP-shape-2 / BP-handlers-4 / R104: the capability (a long film's table read where it lies; a cue-less Matroska
  opened by its head) is wholly in ONE no_std core, `unaos/libs/media/demux_core`, built by SR1474-SR1477/SR1486. Its two
  callers: the host handler (handlers/stria through gneiss_pal's `dsp::demux` re-export; thumb_core for Matrix) and the
  ring-3 ELF (unaos/crates/user-stria; the kernel links it too). This arc changes the core ONLY at the default and the
  scan test (SR1509), plus at most one accessor (Q1 below). Every other line is a face's CALL moving from one core
  accessor to its core twin: no capability lands in a face. The kernel tree is not touched: its calls are listed as
  TABLE-CALLERS-KERNEL (below) for the bench.
- (c) Rows, checked against the diff: BP-shape-2 kept (the core only); BP-shape-10 kept (no dependency; the testkit is a
  dev edge, SR1488, deps gate count unchanged); BP-handlers-4 kept (no face copy of a reader); BP-handlers-6 kept and
  its DEMUX-READ-TABLE clause extended IN PLACE (one sentence: paged is the default for the `_at` opens; the Player and
  posters open Matroska cue-less lazily); handlers.md stays at 119 lines. BP-handlers-14 kept (timeline_core untouched).
- (d) LAWS: §3 (one arc, the blueprint gate, ledger rows), §4 (an executor proves its own fixture), §5 (verification by
  execution, go-red per claim, counts with their sha, no piped verdicts), §8 R131 (this measure).

## 1. The census re-taken at 72627c11f (src, demux calls of the five EMPTY-on-paged accessors)

Gone since callers.md (ea674f0c0), the Player rebuilt on the renderer (SR1453-SR1458):
- media.rs:672 (frames before ns), :985 / :1025 / :1034 / :1037 (position / samples() scans: the old pump): DELETED with
  the Player's decode road (SR1457).
- media.rs:357 / :372 / :1165 moved to :431 / :446 / :1067 (same computations).
- media.rs:1427 moved to :1301 (`track_audio_bitrate`).
New:
- media.rs:1318 `video_pts` (every picture's pts, the road's ordinals: RoadSink / prog0).
- nle.rs:375 `picture_times_in` (LONGPLAY SR1451: a clip's picture times; whole arm and index arm).
- nle.rs:3818 `live_ranges`, :3870 `LiveRun::resume` (PLAYERFACE SR1457: the live MSE source).
- thumb_core poster.rs:27 `rule` (THUMB-POSTER SR1483-1485): an `open_at` film; on a paged open it would read NOTHING and
  answer "no picture".
Unchanged: nle.rs:220 (`from_demux` origin), decode_swap.rs:136-137 (`reseed`), :253 (`stamp`), :276-277 / :289
(`SetIndex::of` / `scan`); gneiss_pal audio_track.rs:95 (SR1487's index arm), video.rs:394 (`#[cfg(test)]`, a memory
open); audio_core container.rs:489 (SR1487 `units_of`'s non-paged arm).
No call in: timeline_core (no Demuxer: its sources are the face's `SourceIndex`), export_core src (muxers only; it renders
through stria's `Sources`), tools/nle, tools/play-check src (play-check's `--md5` oracle is a memory open by design).

Who can hold a paged open after the flip (the `_at` opens, outside demux_core): stria media_open.rs:101 (the Player,
`open_at`), nle.rs:190-198 (`Media::open_reel`: `open_wav_at`, `open_indexed_at` (opens a progressive MP4 whole: paged),
`open_at`); thumb_core poster.rs:46, strip.rs:35 (`open_at`). Memory opens (`Demuxer::open*` over bytes, `from_frames`)
are never paged: an in-memory open is UNCHANGED by the flip.

## 2. Per caller: today's accessor -> its twin; a read fault it could not get before

| # | site | today | twin | a fault (or a lie's refusal) |
|---|---|---|---|---|
| T1 | thumb_core poster.rs:27 `rule` | `track_samples(vi).take(8)` | `try_track_samples(vi).take(8)` | `Why::Unreadable`, the word `try_packet_at`'s fault already takes there; `src.stopped()` keeps its precedence (cancel / cap) |
| S1 | stria nle.rs:220 origin | min over `track_samples` | `first_pts(i)` (memory) | none possible but `WINDOW`: an index open keeps its window's min (SR1487's `Timing::of` shape) |
| S2 | stria media.rs:431, :446, :1067 (audio start, video start, `edit_map_of` origin) | min over `track_samples` | `first_pts(i)` | as S1 (the Player never holds an index open today) |
| S3 | stria media.rs:1301 `track_audio_bitrate` | size sum over `track_samples` | `track_bytes(i)` (a paged table reads its sizes once, kept) | the estimate is dropped and the line says so: `~?` (Q2); an index open keeps its window sum |
| S4 | stria media.rs:1318 `video_pts` | pts over `track_samples` | `try_track_samples(i)` | at open (`open_from`): `OpenError::Container(e)`, the open refused by name; at `refresh_live` (memory): cannot fault |
| S5 | stria nle.rs:375 `picture_times_in`, whole arm | filter over `track_samples` | `try_track_samples(track)` | `SourceIndex::picture_times` is `Option` (timeline_core's trait, the kernel implements it too: not widened). A fault answers `None` (the grid) AND is noted on `Sources` beside `stand_in` (`note_fault`), and the run's own reads then refuse by name (RenderError::Demux / the Player's Stopped): never "no pictures" silently (Q3) |
| S6 | stria decode_swap.rs:136-137 `reseed` | `keyframe_before` + `samples()[key]` | `keyframe_at_or_before(ti, t)` + `sample(ti, k)` | `reseed` returns `Option<bool>` (None = left alone). A fault: logged by name and None; the run's first read of that same keyframe then refuses by name (the cursor's `try_next_packet`). An index cursor keeps its window arm |
| S7 | stria decode_swap.rs:253 `stamp` | `samples().len()` | the sum of `Track::sample_count` (memory) | none |
| S8 | stria decode_swap.rs:289 `scan`, whole arm | keyframes over `samples()` | `try_track_samples(ti).filter(keyframe)` | `SetIndex::of` becomes fallible; `Vid::open` (already `Result<_, RenderError>`) refuses by name; the existing packet-fault swallow (`try_packet_at(..).unwrap_or_default()`) is carried the same way. The OnceLock is set only on success |
| S9 | stria nle.rs:3818 `live_ranges`, :3870 `LiveRun::resume` | `track_samples` / `samples()` | none needed | the live demuxer is `from_frames` in memory: never paged, never faults. Left, guarded (section 4) |
| S10 | the index arms: nle.rs:220 / :375 / decode_swap :136 / :276-277 / gneiss_pal :95 | the loaded window | none (the twins refuse an index open by design, SR1477) | unchanged contract: the window of an index open |

Not touched (already on twins or memory): gneiss_pal `Timing::of` (SR1487), audio_core `units_of` (SR1487), gneiss_pal
video.rs:394 (cfg(test) memory).

## 3. Modules no binary compiles

Read at 72627c11f: every touched file is a `pub mod` of its crate's lib (thumb_core lib.rs:39 poster, :42 strip; stria
lib.rs:61 media, :63 media_open, :65 nle, :73 decode_swap), compiled by the crate's tests and the stria / nle /
play-check binaries. None of the census sites is in an orphan module; one found orphaned later is left and listed.

## 4. SR1509 TABLE-DEFAULT

- demux_core at.rs: `OpenOptions::default().paged_table = true` (the `_at` opens and an index open that opens a
  progressive MP4 whole). Opt-out kept: `OpenOptions { paged_table: false, .. }` (its doc says: the whole table, for a
  test that compares against it). A memory open is unchanged (it never reads through pages).
- Tests that need the whole table take the opt-out explicitly; measured at the flip (every test red after the flip
  alone, by name, in the evidence); known before measuring: audio_core paged_door.rs:73 (its "whole" side would turn
  paged: vacuous).
- The scan (`the_accessors_that_answer_empty_on_a_paged_open_are_a_closed_set`) gains a second half: it reads the src
  of every crate outside demux_core that links it (handlers/stria, libs/gneiss_pal, unaos/libs/media/{audio_core,
  thumb_core,export_core,timeline_core}, tools/nle, tools/play-check) and reds on a call of one of the five that is not
  on a line naming the open kind it holds: `indexed()` (an index open's window) or `in_memory()` (a memory open) — the
  shape spans_host's SR1427 rule already uses for `sample_data(`. `#[cfg(test)]` modules are skipped. unaos/crates is
  outside the scan and named: TABLE-CALLERS-KERNEL. Go-red: an unguarded `track_samples(` added to thumb_core: red;
  reverted, byte-checked. (Q1: the alternative is a literal zero, which needs one new core accessor for an index open's
  window; I propose the guard.)
- Measured before and after (evidence table, figures only): held bytes after open (a counting global allocator in the
  test binary) and open time (wall, median of 3) for the Player (`Opened::from_source` + `Player::open_opened`), the
  editor (`Sources::add_at`, the door tools/nle reaches through `add_file`) and export (the editor's Sources + one
  encoded frame through `nle_export`), on demux_core's testkit 2-hour progressive film (the READ-TABLE method:
  517,500 samples, generated, never materialised; "the largest committed vector stretched" taken as that generator,
  stated). Plus the largest committed MP4 vector as is.
- tools/nle: reels move from `std::fs::read` + `Sources::add` to `Sources::add_file` (the path door), so the editor
  gets the paged table; a media file given as the EDL (`from_media`, bytes) stays read whole: named, owed.

## 5. SR1510 NOCUES-CALLERS

- `cueless_lazy` acts only through `open_indexed_at`. Opt in: thumbnails (poster.rs: `open_indexed_at` with
  `cueless_lazy`, the rule reading its first pictures through the cursor `try_next_packet`, which serves every open
  kind; the first picture after 2 calls instead of the whole walk) and the Player for Matroska only (media_open.rs:
  `open_indexed_at` + `cueless_lazy` when the head says Matroska; MP4 stays `open_at`, paged).
- The Player on an index open: S1/S2 take the window arm after `load_at` of the first span; S4 `video_pts` cannot list
  every picture without the walk. The road's ordinal (`RoadSink::at`, the count of pictures before the shown one) then
  comes from the visited Clusters. Rule: a seek past the visited stretch fires `MediaWaiting` (the bus's existing word,
  SR1457) while the Player walks forward Cluster by Cluster to the target (a bounded number of loads per tick, so the
  bus stays live), then `MediaWaiting { waiting: false }` (the one word, both edges: bandy signals.rs:363): ordinals exact, the cost of a far seek the walk up to it (paid once, never
  again), the first picture after 2 calls (Q4).
- Must not: export and the editor (tools/nle, the face) open through `Media::open_reel` with `cueless_lazy` off: a
  cue-less reel is walked whole at add (its table in memory), every seek exact from memory, as today. NOCUES-EDITOR
  stays owed.
- The sound strip (strip.rs) stays `open_at`: it reads the whole sound anyway.

## 6. Commits (one family each; each proven by that family's existing tests, NO test edits, and its goldens)

1. thumb_core: T1 (+ SR1510's poster switch in its own commit after). thumb_core suite.
2. handlers/stria: S1-S8 (nle.rs, media.rs, decode_swap.rs). stria suite incl. playerface (golden 1,000 EQUAL) and
   playerface_live (217 EQUAL), never regenerated; Player budget files untouched.
3. tools/nle: `add_file`. tools/nle tests.
4. timeline_core / gneiss_pal / export_core / play-check: no src change (stated in the evidence; their suites are run
   once at the end, and `--no-run` for dependents).
5. SR1509: the flip + the scan + opt-outs + the measured table.
6. SR1510: the Player's and the poster's lazy Matroska opens (MediaWaiting on a far seek).
7. SR1511 TESTKIT (test-only), then the docs/blueprint/ledger commit.

Go-reds (each applied alone, seen red, reverted, byte-checked): T1 back on `track_samples` under a paged open (a
thumb_core test over a paged film: red); S4 a fault at open swallowed (red on a stria test over a faulting Src); S8 the
scan swallowing a table fault; the flip off (the scan's paged-default assertion red); the scan's guard (above); S5
`note_fault` dropped.

## TABLE-CALLERS-KERNEL (the bench's; kernel tree not touched)

vplay.rs:618 / :922 (first_pts), :845 (try_track_samples.take(8)), :952 (key::keyframe_ns), :1162 / :4820
(try_samples_from); player.rs:1568-1569 / :2074 (Track::sample_count; try_survey().reordered), :1750 / :1883 / :2175
(try_track_samples); user-stria main.rs:329 (first_pts). Until they move, a kernel `_at` open must pass
`paged_table: false` (it uses `Demuxer::open` over bytes today: unchanged by the flip).

## Questions for the measure

- Q1: the scan's rule as a GUARD (calls allowed on a line naming `indexed()` / `in_memory()`) instead of a literal zero.
- Q2: S3's display on a fault: `~?` (an unknown estimate) — or the fault's words in the info line?
- Q3: S5's fault noted on `Sources` and the grid answered (the trait stays `Option`: the kernel implements it).
- Q4: the lazy Player's far seek walks to the target under MediaWaiting to keep ordinals exact (vs. probing and losing
  the ordinal).

## The seat's verdict (verbatim conditions, binding)

MEASURE: PASS — one core, faces move to its twins, every fault named; conditions below are binding.
- Q1: the SR1427 shape (allowed only on a line naming `indexed()` or `in_memory()`), no new accessor. The guard is a real
  branch, not a comment: the scan rejects the name inside a comment or string; one go-red: a call whose guard is only in a
  comment goes red.
- Q2: the bitrate shows `?` (never a number, never `~`); the fault's own words go where that file's other read faults
  already go (one place, once). A test: a table fault is not shown as 0 kb/s.
- Q3: None + noted on Sources, no trait widening. A test: a FAULT is refused by name and never read as "no pictures"; the
  kernel's impl named in TABLE-CALLERS-KERNEL.
- Q4: built as its OWN last product commit after the flip; both playerface goldens equal untouched; the walk cancelled by a
  newer seek and by close; a test seeks to the end of a cue-less film, pins reads per tick and the exact ordinal a
  whole-walk open gives. If ordinals cannot stay exact or a golden moves: STOP, keep the Player on open_at for Matroska,
  report SR1510-PLAYER owed.
- SetIndex::of fallible / Vid::open no longer swallowing try_packet_at faults: old -> new behaviour in that commit body
  with a test on a truncated vector.
- Every test opt-out listed in the evidence with why it needs the whole table.
