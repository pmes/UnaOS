# SOURCECADENCE (SR1417, core): DESIGN — a one-clip render whose steps are the source's own picture times

Base: exec-rmbp-striahostroads 1ae61210d (SR1415). Plan of record: ONEFACE-FRAMESINK design.md step 3. Core first: the
editor, the host Player (PLAYERFACE, step 5) and the bench's ring-3 player all get it from timeline_core.

ALIGN: R104 (one capability, one core); BP-handlers-14 (timeline_core is Stria's one core); ONEFACE-FRAMESINK's verdict
"frame pick: the Player is right for a file; the renderer lacks a source-cadence schedule".

## Measured (timeline_core at 1ae61210d)
- `schedule::schedule(tl, range, idx)` (schedule.rs:137) makes ONE video step per output tick. `Step.len` is 1 for video
  (schedule.rs:66: "Ticks covered (1 for video)").
- `Timeline.tb` is a general `Timebase { num, den }`: a timeline of ns ticks (1/1_000_000_000) is representable, and EDITMAP
  already lays a file's edit list on one (media.rs `edit_map_of`). At ns ticks, one step per tick is unusable (10^9 a second).
- `SourceIndex` (lib.rs:637) states `duration` and `keyframe_ns` only: the core cannot learn a source's picture times.
- `Renderer::video(now)` shows the newest step with `out_t <= now` and drops earlier ones. It does not care about `len`, so
  steps of uneven length need no change there.
- Implementors of `SourceIndex`:
  - the kernel: one (vplay.rs, at the bench's tip);
  - the host: nle.rs:277 `Sources`, :1762 `SeqRated`, :2756 `Host`;
  - the core's tests and fakes: preview.rs, view.rs, render/tests.rs, render/lies.rs, lib.rs.

## The rule (written once, in schedule.rs)
- **Grid cadence (today, the default):** one video step per output tick. The editor and the export are unchanged, byte for
  byte.
- **Source cadence:**
  - **Where steps fall:** for a video clip whose source states its picture times, one video step per source picture inside
    the clip's played range, at `out_t` = the picture's time mapped through the clip (its `at`, `src_in`, speed), with `len`
    = until the next picture's step (the clip's end for the last).
  - **What a step shows:** the same picture the grid would show at that tick (the picture whose interval holds it).
  - **Gaps:** keep one step per gap, of the gap's length.
  - **No stated times:** a source that states none falls back to grid cadence, so a CFR source on a 1/fps timeline gives the
    same steps either way.
  - **When it is chosen:** only by the caller (`Options::cadence`).
  - **Scope:** one video track with no transitions, which is the one-clip timeline a file player builds. Anything else under
    source cadence is refused by name (`Error::Cadence`, naming the first transition or second track). This is not silently
    gridded, so a later arc can widen it on a measurement (two cadences meeting in a mix need a rule of their own).

## The change
1. **`SourceIndex::picture_times`** (lib.rs), defaulted to `None`:
   `fn picture_times(&self, _src: SourceId, _from_ns: i64, _to_ns: i64) -> Option<Vec<i64>> { None }`. It gives the source's
   presentation times, in ns from its start, inside `from_ns..to_ns`, ascending. Every existing implementor compiles
   unchanged.
2. **`render::Cadence { Grid, Source }`** and **`render::Options::cadence: Cadence`**, `Grid` by default (`Options` derives
   `Default`). `Renderer::new` asks the schedule for source cadence when the caller says so.
3. **`schedule::schedule_cadence(tl, range, idx, cadence)`**; the existing `schedule` stays as the `Grid` call. The source
   steps come from `picture_times` and the audio steps are unchanged.
4. **A size guard:** at most `MAX_SOURCE_STEPS` (RENDERGUARD's shape) steps per render range; beyond that it is refused by
   name.

## Who changes outside the core
- **handlers/stria/src/nle.rs:2902** builds `render::Options` as a full literal. That one line gains `cadence:
  Cadence::Grid` (or `..Default::default()`); its behaviour is unchanged. Listed now, before it changes.
- The kernel names neither `render::Options` nor `Cadence`. Its one `SourceIndex` impl compiles through the default. KERNEL
  LINES THAT STOP COMPILING: none expected; to be searched at the bench's tip of the day.
- The host Source does NOT implement `picture_times` in SR1417. That is the host's adoption, owed (SOURCECADENCE-HOST,
  measured against the Player's frame list on a VFR file), done with PLAYERFACE (step 5). SR1417 is core only.

## Tests (core, timeline_core)
- **`sourcecadence_steps_are_the_pictures`.** A fake source with VFR picture times (0, 33, 50, 100, 133, 200 ms) on an
  ns-tick timeline, one clip: the video steps' `out_t` equal the times, each `len` reaches the next, the clip's end closes
  the last, and the audio steps are unchanged.
- **`sourcecadence_video_now_shows_each_picture_at_its_time`.** `video(now)` at each picture time shows that picture, and
  between two picture times shows the earlier one (newest due).
- **`sourcecadence_falls_back_to_the_grid`.** A source with no stated times gives the grid's steps, byte for byte; a CFR
  source on a 1/fps timeline gives the same steps under both cadences.
- **`sourcecadence_refuses_a_mix_by_name`.** A transition, or a second video track, under source cadence is
  `Error::Cadence`.
- **The guard:** past `MAX_SOURCE_STEPS` the render is refused by name.
- **Every existing schedule and render test stays byte-identical** (grid is the default), proven by the whole timeline_core
  binaries before the commit.
- no_std check, with a go-red: drop the fallback, and the grid-equality test goes red.

## Commit split
One commit, SR1417: the core change and its tests, plus the one host line (nle.rs:2902). R143 testing:
- before the commit: the whole timeline_core binaries and the stria binaries that build `Options`;
- the full four-crate run once at this commit;
- gates once, ONEFACE new=0.

SR1416 FILEFACTS (bare audio files in the host Source) is independent of this and keeps its own design.

## As built (SR1417)
- **Clock of `picture_times`:** ns from the SOURCE'S START, the clock of `keyframe_ns` and of every seek the schedule makes.
  The coordinator's note read "origin not subtracted, as Picture::pts_ns". `SourceIndex` has no origin, and a list on another
  clock than its keyframes could not be mapped through `src_in`. So the host's adoption (SOURCECADENCE-HOST) subtracts the
  origin when it implements this, as it already does for `keyframe_ns`. Stated in the trait's doc.
- **Input rules** (`picture_ticks`, schedule.rs): the list is mapped to ticks by `Timebase::from_ns` and filtered to
  `[from, to)`, the clip's own source range. Then it is clamped to `[first, last-1]`, sorted and deduped. Duplicates,
  unsorted input and values outside (including `i64::MIN` and `i64::MAX`) cannot reorder, double or escape a step. Tested:
  `sourcecadence_lying_source_is_sorted_deduped_and_bounded`.
- **Where a clip opens:** the clip's first played tick always opens a step (a range that starts mid-picture shows the
  picture covering it). After that, one step per stated picture. `seek` is `seek_for`'s, as in the grid.
- **Gaps:** one step of the gap's length. The grid steps a gap per tick, so "no stated times gives the grid" holds for clips
  laid edge to edge. A gap is the one place the two cadences differ. Tested: `sourcecadence_range_mid_clip_and_gap`.
- **Audio:** `audio_runs`, unchanged. Its run headers are placed after the video step covering their first tick, keeping
  the grid's order. Tested: `sourcecadence_audio_headers_follow_their_covering_step`.
- **Speed, reverse, an edit list (condition 3):**
  - an EDIT LIST laid as 1x clips of one source is mapped through each clip's `src_in` and `at`, and the second clip seeks
    (`sourcecadence_maps_an_edit_list`);
  - SPEED (`rate_q16 != 1x`), REVERSE, OPACITY below opaque or keyed, and PLACEMENT (xform or keys) are refused by name,
    `ScheduleError::Cadence(CadenceRefusal::…)`, each naming the source, because a picture's time through a speed ramp or a
    reversed run needs its own rule. Tested in `sourcecadence_refuses_by_name`, which also covers a second video track, a
    transition, and the step cap.
- **Cap:** `Options::max_source_steps: Option<usize>`, `None` = `schedule::MAX_SOURCE_STEPS` (1 << 20). The refusal names
  both figures: "source cadence: at least 2 steps, more than the cap of 1".
- **Outside the core, three lines beyond the grant:** besides nle.rs:2902 (granted), three test literals in export_core
  (`tests/drive.rs:20`, `tests/common/mod.rs:294`, `tests/planes.rs:109`) build `render::Options` in full. Each gains
  `..Default::default()`, with no behaviour change. The design's search missed them because it looked only at handlers.
- **KERNEL LINES THAT STOP COMPILING:** none. Searched at a764e87ca, the last ref fetched (`git grep` over unaos/crates):
  the one `SourceIndex` impl (vplay.rs:939) takes the defaulted method; `Step` is unchanged; nothing matches on
  `ScheduleError`; nothing names `render::Options`.
