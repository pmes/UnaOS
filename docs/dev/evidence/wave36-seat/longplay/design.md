LONGPLAY DESIGN (SR1448-SR1451) — striarender, on the JOIN 8dba0283b. Design only: nothing built.

== ALIGN ==
Goal: a Renderer can play a 2 h (or 24 h) file at bounded memory and bounded per-call cost, on a 1/fps, 1/90000 or ns
timeline, so the Player can move onto it (PLAYERFACE, not mine). I stay in timeline_core except where named below.
Answer to "is the window extension grow's splice?": NOT the splice as built. grow schedules its tail COLD and then repairs
the seam: it clears the seek and merges flat runs. That repair cannot cover a fade, a crossfade, a dissolve, a stack or a
picture straddling an arbitrary window edge. The right single mechanism is a RESUMABLE WALK: the schedule's own loop with
its carried state (v_next, m_next, s_next, v_shown, the previous video step, audio next/xnext, the cadence clip cursor) held
in a struct, advanced to a horizon and resumed. The whole-range schedule IS the walk run to the range's end, so window
equivalence holds by construction (one road), and the tests prove it.
ONE mechanism, three callers: new (the first window), the window extension (the horizon follows the play point), grow (the
horizon follows the duration). grow keeps exactly one seam rule: the moved clip-end edge merges the last flat run
(`merges`); its seek-clearing repair is deleted because the walk carries v_next.

== MEASURED TODAY (release build, a throwaway test on this host; numbers in longplay-measure1.txt) ==
size_of: Step 240 B, AudioRun 40 B (+ layers Vec), Layer 56 B.
| cost | count | bytes / time |
|---|---|---|
| source cadence, 2 h at 25 fps, whole at new (1/25 and ns) | 180,000 steps; picture_times answered 180,000 times | 43.2 MB held; 1.44 MB transient; 0.04 s |
| grid, 2 h at 1/25 + an audio track | 180,001 steps | 43.2 MB held; 0.04 s |
| audio_runs (one flat clip), per tick ~54-64 ns | 2 h: 1/25 180,000 ticks; 1/48000 3.46e8; 1/90000 6.48e8; 1 ns 7.2e12 | 0.01 s; 19.2 s; 40.4 s; 458,752 s = 127 HOURS |
| video() per call: collects every remaining video step's index (render.rs `let idx: Vec<usize> = (self.next..).filter().collect()`) | 2 h grid: mean 90,901 indices a call | mean 0.705 ms a call (allocs up to 1.44 MB); 127 s over a 2 h play |
| LIVEGROW (SR1432): played steps never dropped | 25 steps/s | 21.6 MB/h; 518 MB/24 h |
The video() scan is a fourth blocker, not on your list: fixed in SR1448 (scan from `next` while out_t <= now; no Vec).
For a 2-hour indexed fragmented file, picture_times over the whole range loads every fragment's table (SOURCECADENCE's
cost.md).

What Renderer holds today: tl (a clone), steps (the whole range), sound.runs (the whole range), the video runs and their
held pictures (budgeted), the audio slots, report, refusals, LIVEGROW's growth / live / range.

== EVERY CALLER OF THE WHOLE-RANGE FORM ==
- render.rs new (schedule_cadence + audio_runs): windowed when `Options::window` is Some; None = today's whole build,
  byte for byte. All tests and faces keep None until they opt in.
- render.rs grow: becomes a horizon advance of the walk, plus the clip-end merge.
- render_all and the export (export_core drive.rs, through video(None)/sound()): both receive `src`, so both CAN window.
  An export of a 2-hour source-cadence film then holds window + keep-back steps instead of 180,000. One line of drive.rs
  must change: line 98's progress `total` counts `r.steps()`, which under a window is only the held list. ASK: grant
  drive.rs:98 -> `r.video_total()`. Grid's total is the closed form (one video step per tick of the range when a video
  track exists, provably today's count). Source cadence's is a counting pre-walk by windows: bounded memory, one extra
  index read, measured in SR1448. ASK also: export_core tests/common/mod.rs, one line, so the existing export pins run
  with a window and prove byte identity.
- next_step / frame / run_pcm (stria's host offline render, nle.rs:474): next_step(&mut self) gets no `src`, so it cannot
  extend. It stays whole: Grid at 1/fps on editor ranges is 43 MB for 2 h. A windowed form needs a signature change:
  owed LONGPLAY-HOSTSTEP, not this arc.
- nle.rs:2598 audio_runs (STRIA-CHANNEL-MAP's scan) and nle_face.rs:11787/11792/13306 (one-tick or short spans): they stay
  whole; SR1449's edge walk makes 2598 cheap.
- The kernel's vplay.rs:1067 (schedule) and 1461 (audio_runs) under unaos/crates: untouchable. They gain SR1449's speed
  with no change; their own windowing is owed LONGPLAY-KERNEL. tools/nle: whole, a CLI.
- No signature change (verified): the window extension reads `src: &S` (S: Source: SourceIndex), which video(), sound()
  and render_all receive. CONTRACT: with a window, `new`'s `idx` must be the same view as S's own SourceIndex. Verified
  for every face that would window: the host Host<'_> delegates to SeqRated(sources, tl), the same view nle.rs:2954
  passes; export_core, growtests and livegrow pass `src, src`. The core tests that pass `Synth::default()` keep None.
  Options gains fields (`window`, `keep_back`); every literal in the tree uses `..Default::default()` (checked at build).

== THE MECHANISM ==
schedule.rs (the SOURCECADENCE author's file, mine this arc; every hunk named in the commit bodies):
- `pub struct Walk`: the carried state above plus `t` (the next tick), the cadence clip cursor and its PENDING pictures
  (fetched ahead, not yet emitted).
- `Walk::advance(&mut self, tl, idx, to) -> Result<(Vec<Step>, Vec<AudioRun>), ScheduleError>`: emits the steps and runs
  that START before `to`.
- schedule() = Walk::new(range).advance(range.end) (Grid). schedule_cadence(Source) = the same with the cadence walk. The
  public signatures are unchanged.
- GRID: the per-tick loop, unchanged in body, with its locals moved into Walk. `out.iter().rev().find(video)` (hand_on_prev)
  becomes Walk's `prev_video: Option<Step>`.
- SOURCE CADENCE, by window: a step's len needs the NEXT picture, so the walk fetches one window AHEAD and emits a picture's
  step only once its successor (or the clip's end) is known. A window edge inside a picture therefore never forces a step:
  today's `at.push(first)` stays, but only at the clip's first tick and the range's first tick, as the rule already says.
  Each window asks picture_times(src, from, to) for [from, to) and keeps exactly [from, to). The windows are disjoint and
  increasing, so the concatenation is sorted and deduped globally: the SR1417 input rule, applied piecewise. A window that
  answers nothing holds the current picture; the fetch-ahead then DOUBLES its span until a picture or the clip's end, so an
  empty stretch costs O(log) asks, never one per window.
- AUDIO (SR1449): runs found by EDGE, not by tick. From t, the run's end is the first candidate edge after t where the key
  or a pan piece changes. The candidates: each clip's at / end, fade-in end, fade-out start, crossfade at / end, gain-env
  points, pan keys, the under clip's and black's edges. Only candidates are compared, so a run costs O(edges), whatever
  the tick. Runs are therefore always COMPLETE when emitted (a 2 h flat clip is one run, found in O(1)): never provisional.
- The old per-tick walk is kept as the ORACLE (`audio_runs_ticked`, #[doc(hidden)]). In debug builds audio_runs compares
  against it when the range is at most 4096 ticks, so every existing test in timeline_core, export_core, nle and stria
  checks byte-identical runs during the final run. The debug cost is at most 4096 x 60 ns = 0.25 ms a call; release pays
  nothing. ASK if you would rather a cfg(test)-only check plus a replay test.
render.rs:
- Options { window: Option<i64> (ticks the horizon runs ahead of the play point; None = whole), keep_back: Option<i64>
  (ticks kept behind it; None = keep all) }.
- Renderer holds the Walk. extend(src) advances the horizon by `window` until at least one step lies past the play point,
  or the range ends. It is called by video() when nothing is due ahead, by sound() before it decides that its last run is
  the end, and by render_all at the end of the held list.
- The play point: min(video's next out_t, sound's run start).
- TRIM (SR1450): drop the steps and runs that END more than keep_back behind the play point. Offsets (`step_base`,
  `run_base`) keep every index the API hands out absolute: next_step's ri, audio_run(ri), run_pcm(ri), Next. steps()
  returns the HELD list (documented). A trimmed index answers None.
- Seek: a Renderer has no backward seek today: `now` only drops forward, and a face seeks by a new Renderer::new(t..end).
  With a window, new builds only its first window. So "a seek into an unbuilt window" is new(t..end) windowed, and "and
  back" is new(t0..end) again; both are proven equal to the whole build of the same range. A seek behind keep-back inside
  one Renderer does not exist; PLAYERFACE asks for Renderer::seek if it wants one (named LONGPLAY-SEEK, owed, not built).
- grow (LIVEGROW): it extends the timeline's clip and the range, then advances the walk (the same call), then applies the
  clip-end merge (the old end edge vanished). The steps cap counts HELD steps under TRIM.
- The video() scan fix: walk from `next` while out_t <= now; byte-identical picks.

== HOW THE HARD CASES COMPOSE ==
- A dissolve, a stack or an opacity mix straddling a window edge (Grid): their continuation state (m_next, s_next) lives
  in Walk, so the step after the edge is the whole schedule's step. Source cadence refuses transitions today; unchanged.
- Pre-roll across a window edge: a continuing layer's seek is None (the walk's next[ti] continues), so no reopen and no
  pre-roll at an edge; pre-roll happens only where the whole schedule has it.
- Reverse: Grid reverse steps are per tick from the walk's state; the back refill is per step (video.rs). Reverse under
  source cadence stays refused by name.
- grow under a window: the horizon is min(range end, play point + window). grow moves the range end and the walk resumes;
  the run merge is the moved edge's.
- LIVEGROW's Lenient pending keyframes: the extension wraps `src` in Lenient for growing sources, as new and grow do.

== HOSTILE (picture_times lying across window calls) ==
- An answer is kept only inside its own [from, to). Overlap and a duplicate at the seam are dropped; out of order is
  sorted within the window. So each picture is emitted at most once and in order, whatever the source says.
- A window answering nothing: the picture holds, and the doubling fetch bounds the asks.
- None after Some on the same clip is read as an empty window (named in the contract). Some after a None first answer:
  the clip is already grid-stepped and is not asked again. A huge answer: the SR1417 cap (`max_source_steps`) applies to
  each window's answer and to the HELD list (named refusal Steps { steps, max }).
- Caps are caller values: window, keep_back, max_source_steps, grow's max_steps.
- A lying source gets a bounded, well-formed schedule; equivalence is claimed only for a consistent one (a window's answer
  = the whole answer inside the window).

== WHAT EACH Source IMPL MUST DO ==
- Answer picture_times(src, from, to) at a cost proportional to [from, to): an indexed reel reads only the spans that
  overlap. The host's impl (nle.rs Sources / SeqRated, SR1451) follows SOURCEINDEX-ONE's keyframe pattern:
  `d.share()`, `load_at(track, t)` span by span to `to`, the track's sample pts in [from, to) less the origin. No
  demux_core change.
- The kernel's impl takes the default (None: grid). No change; its cadence is owed with LONGPLAY-KERNEL.
- Test sources answer by window: a VFR list filtered, plus the hostile liars.

== THE PROOF: WINDOW EQUIVALENCE (the form of LIVEGROW's split equivalence) ==
- Frames, PCM, per-run pull logs and runs opened are byte-identical, with windows of 1 step, 7 steps, 1 s and whole, and
  keep_back None / 0 / 1 step / 1 s.
- Timelines (Grid at 1/25): cut, dissolve, crossfade, stack, opacity, rated, reverse, fades, a gap.
- Timelines (Source cadence): a VFR source on an ns timeline with an audio track, plus a 1/25 CFR one.
- Drive patterns: video(None) and sound() alternating; video(now) at scattered nows (drops); render_all.
- Every window boundary is hit, because the windows are 1 step. A seek into an unbuilt window is new(t..end) windowed vs
  whole, for t at each boundary and +-1, and then back to an earlier t. grow under every window (growtests' drive with a
  window).
- Plus: the export pins under a window (needs the drive.rs and tests/common lines above).

== TESTS AND GO-REDS ==
- SR1449: the existing suites under the debug oracle. A closed-form run list on a 2 h ns timeline with fades, a crossfade
  and pan keys, measured in ms against today's 127 h. Go-reds by name: drop the fade-out start edge, drop the crossfade
  end edge, drop the pan-key edges (the oracle or the closed form goes red).
- SR1448: windowtests.rs (render/), hostile tests in tests/cadence.rs (append only), a fetch-count bound test. Go-reds:
  reset the walk state at each advance (the opens and pulls differ); a forced step at a window start (an extra present);
  a window answer not cut to its range (a seam duplicate); no extension in sound() (short PCM); no doubling (the fetch
  bound); the old video() scan stays as a test-only reference (the pick differs).
- SR1450: memory at 1 h and 24 h (25 fps, a 1 s window, a 1 s keep_back): the held steps and bytes are flat, against
  21.6 MB/h and 518 MB/24 h today. Go-reds: trim behind sound's play point (PCM differs); no trim (the memory bound);
  run_base off by one (next_step / audio_run).
- SR1451: the host's windowed picture_times on a VFR file vs the Player's frame list (stria test); the spans loaded for one
  window are counted (bounded). Go-reds: ignore the window (spans loaded = all); origin not subtracted (the list differs).
- All run by name while building; the suites of timeline_core, export_core, nle and stria ONCE at the last commit,
  through the load wait (load1 and load5 under 6).

== COMMIT SPLIT ==
1. SR1449 AUDIO-RUNS-BY-EDGE (schedule.rs: the edge walk and its oracle).
2. SR1448 SOURCECADENCE-WINDOWED: schedule.rs Walk (schedule / schedule_cadence as walk-to-end); render.rs window,
   extend, grow on the walk, the video() scan; render/windowtests.rs; tests/cadence.rs hostile (append). With the grant:
   drive.rs:98 and export_core tests/common/mod.rs, one line each.
3. SR1450 LIVEGROW-TRIM: render.rs keep_back, bases, trim; memory tests.
4. SR1451 SOURCECADENCE-HOST (windowed): nle.rs picture_times on Sources / SeqRated only; a new stria test file.
Evidence: docs/dev/evidence/wave36-seat/longplay/ (this design, measure.txt, gored, suites, gates, memory).

== FILES ==
- timeline_core: src/schedule.rs, src/render.rs, src/render/sound.rs (run index base only if needed),
  src/render/windowtests.rs (new), tests/cadence.rs (append).
- export_core (ASK): src/drive.rs line 98, tests/common/mod.rs (one line).
- stria: src/nle.rs (picture_times for Sources / SeqRated only), tests/longplay.rs (new).
- LEDGER rows SR1448-SR1451; evidence. Untouched: unaos/crates, demux_core, face*, exec-branches.txt.

== OWED (named, not built) ==
LONGPLAY-HOSTSTEP (a windowed next_step needs src), LONGPLAY-SEEK (an in-Renderer seek), LONGPLAY-KERNEL (vplay's
windowing and cadence).

== ASKS ==
(a) export_core drive.rs:98 and tests/common/mod.rs, one line each. Without them the export keeps the whole build and the
export-pin proof is owed.
(b) The debug-build oracle check in audio_runs (at most 4096 ticks), or cfg(test) only.
