LIVEPLAY DESIGN (SR1480-SR1482), from striarender, on e23bec710 (LONGPLAY pushed). Design only; nothing is built. The
measuring tests were throwaways and are deleted; the worktree is clean.

== ALIGN ==
The Player's move onto the renderer still needs three things from the core:
- (1) Grow under source cadence, with HTML's gap stall. This is the live stage (MSE on an ns timeline).
- (2) Curved gain on a fine tick, bounded.
- (3) A measured answer on seek.
Files: schedule.rs and render.rs's walk, window and grow parts only, plus one defaulted SourceIndex method in lib.rs
(ASK a). sound.rs and video.rs are untouched. `window: None` and no-growth renders stay byte-identical.

== (1) LIVEGROW-CADENCE (SR1480) ==
MEASURED TODAY:
- grow under source cadence is refused by name (`source cadence`, SR1448).
- Before SR1448, grow scheduled the grown tail on the GRID: wrong cadence.
- LIVEGROW's not-yet rule already covers runs: a growing source's Ok(None) at the buffered end waits.
- No Source can say WHERE its data is. A gap is invisible: Fixed and Ended play through it by today's rule (the picture
  holds, the sound is silence).
- The host's MSE model already knows its buffered ranges (MediaSourceModel::buffered(), ns).

HOW A SOURCE SAYS IT (ASK a, lib.rs, one defaulted method):
    fn buffered(&self, src: SourceId, at_ns: i64) -> Option<i64> { Some(i64::MAX) }
- It answers the end (ns, exclusive, the source's clock) of the buffered stretch holding `at_ns`.
- `None` means `at_ns` is not buffered: a gap, or past the buffered end.
- It is read ONLY while the source answers Growing (the C2 snapshot, once a call).
- The three states:
  - Growing and not buffered: WAIT. "Nothing here yet" and "a gap with later data" are the same to the renderer, the
    HTML stall. Whether data ever lands in the gap is the source's business.
  - The end is Ended (end of stream): never a buffered answer.
  - Fixed or Ended: buffered is ignored, so a finished source's hole plays through by today's rule.
- The default answer (everything buffered) leaves every existing source byte-identical.
- Runs keep LIVEGROW's contract, stated in the contract: a growing source's video and audio runs answer Ok(None) at
  the end of the buffered stretch they are in, not at the next stretch, so they wait. No sound.rs change.

THE WALK (schedule.rs: Cur, fill, source, regrow; advance gains the growing set, all pub(crate)):
- Fetch clamp: a growing clip's fetch window is clamped to its frontier F = buffered(src, from). F = None means
  F = from, which parks the walk.
- THE PARKED STEP: the step needs its successor. When the fetch stops at F before the clip's end on a growing source,
  the walk emits the current picture's step with a PROVISIONAL length (to F), so the player SHOWS the last buffered
  picture as HTML does. The walk then PARKS: it remembers the step and does not count the clip as spent.
  - On resume (grow said more arrived, or the answer changed), the next fetch from F finds the successor q. The walk
    hands back a FIX: the parked step's length becomes q - s, and v_next becomes (src, q).
  - So the next step's seek is the whole build's (None when it continues), and the step list after the fix is the
    whole build's.
  - A picture is presented once at its out_t; its length only places the run headers, which follow it in the same order.
- regrow: updates the Cur of the live clip (its last, end and end_ns, from the grown clip) and un-spends it.
- end of stream: Ended drops the clamp, so the fetch reaches the clip's end, the parked step gets its final length
  (to the clip's end), and the walk is spent.
- No-growth renders: no clamp, no park, no fix. Byte-identical.

THE RENDERER (render.rs: extend, grow, video(), sound(), splice):
- grow under cadence: the refusal is removed. The same walk continues on a clone (C3 kept: a refused grow changes
  nothing).
- extend: also runs when the walk is parked under `window: None`. Today a whole build never extends; a live whole
  build must resume.
- splice: applies the walk's fix to the held parked step, found by its out_t from the back.
- video() / sound(): with nothing past the park, they answer Waiting { at } (at = the park's tick). The clock holds,
  as LIVEGROW's does.

TRIM: keep_back composes unchanged. The parked step is the one playing, never behind the play point. grow's cap counts
held steps. A live session of hours stays flat (SR1450's bound, asserted again under cadence with growth).

HOSTILE (each bounded, one rule):
- A frontier that shrinks or moves backwards: the clamp only limits FUTURE fetches; what was fetched stays (`from`
  never decreases), so the walk parks and never regresses.
- buffered answering beyond the clip, or i64::MAX: clamped to the clip's end.
- Flapping between None and Some: parks or resumes, never emits twice (a step is emitted once; a fix applies only to
  the parked step).
- A buffered answer from a non-growing source: never read.

PROOF, SPLIT EQUIVALENCE UNDER CADENCE (LIVEGROW's form):
- A VFR source on an ns timeline, with an audio track, fed (a) at every picture boundary, (b) mid-picture, and (c) in
  chunks smaller and larger than an audio CHUNK. Under windows of 1 step / 7 steps / 1 s / whole and keep_back none /
  0 / 1 s, it equals the whole (Fixed) render: frames, PCM, pulls and opens, byte for byte.
- The gap: a buffered gap. The renderer shows the last picture before it, then answers Waiting at the gap's start (the
  clock holds, no PCM past it). It resumes when the gap fills and equals the whole render. The same gap on an ENDED
  source plays through and equals the Fixed render with a hole.
- The hostile frontiers above, and growth flapping, stay bounded.
- Tests live in render/livegrowtests-cadence (windowtests' WSrc gains `buffered`).

GO-REDS (by name):
- the fix not applied: the step list or opens differ;
- the step emitted without a park, with its length to the clip end: frames differ at a resume;
- the clamp ignored: a fetch past the frontier, so the gap is not waited;
- v_next not fixed: an extra seek, so the opens differ;
- buffered read on an Ended source: the hole does not play through;
- extend not run when parked under window None: the live whole build stalls.

== (2) AUDIO-RUNS-CURVE-FINE (SR1481) ==
MEASURED (release, on an ns timeline, a throwaway): about 1e6 runs/s at 96-152 B a run. The shapes that cost one run
a tick are read from the run key: xpiece `t + 1` for an EQUAL-POWER crossfade, including fades from and to silence;
env_piece `t + 1` inside any RAMPING gain-envelope segment, linear or curved, because dB is not linear in gain;
under_piece `t + 1` for the outgoing clip's ramp under a crossfade; and black_key's tail with a ramp. Pan automation is
NOT per tick: it changes with the rounded pan value, at most 255 a segment.
| shape on ns | runs | bytes | time |
|---|---|---|---|
| a 1 s equal-power crossfade | 1.0e9 | 152 GB | 1,014 s |
| a 1 s crossfade over an outgoing ramp | 1.0e9 | 152 GB | 884 s |
| a 2 h gain ramp | 7.2e12 | 691 TB | 5.3e6 s (61 days) |
On a 1/25 timeline these are 25 runs a second (today's behaviour, fine).

MECHANISM: CUT AT A BOUNDED STEP. Only schedule.rs changes, no sound.rs.
- The three curved words become `t.div_euclid(q) + 1`, with q = the curve step in ticks =
  max(1, ceil(CURVE_STEP_NS / tick_ns)).
- For every tick at or above the step, q = 1 and the word is exactly today's `t + 1`: the keys, runs and PCM are
  identical by construction.
- Finer ticks give runs CURVE_STEP_NS long. The envelope is still exact at every run edge (env_q16, rise, genv_scale,
  tail_env evaluated at the edge, as today) and linear inside: the mixer's own interpolation, unchanged.
- The word stays monotone, so SR1449's edge walk needs no new edge (it never returns).
- The per-tick walk stays the oracle under `oracle`; it uses the same key, so the compare still holds.
- CURVE_STEP_NS = 1 ms (ASK c).
- At 1 ms, on ns: a 1 s crossfade is 1,000 runs (about 1 ms); a 2 h ramp is 7.2e6 runs, about 7 s of walk over 2 hours,
  streamed by the window and flat under trim.
- Quality: linear segments of 1 ms (48 samples) on an equal-power or dB curve. NOT yet measured: the build measures
  and states the largest gain error against the exact curve. Real mixers ramp per 32-64-sample block.
- WHY 1 ms IS SAFE: the finest tick in any existing test that has a curve is 1 ms (lib.rs's den 1000). Everything else
  with curves is 1/25, 1/30 or 1001/30000. So every existing test keeps q = 1, byte-identical.
- What it changes: a REAL project on a 1/48000 or 1/90000 timeline with a curve would get 1 ms segments instead of 21
  or 11 us ones. That is inaudible but not byte-identical to today. If byte identity must hold down to 1/96000, take
  CURVE_STEP_NS = 10 us (q = 1 for every tick of 10.4 us or more): a 2 h ramp on ns is then 7.2e8 runs, about 12 min
  of walk over 2 hours (10 % of real time), still flat in memory. Your call (ASK c).

PROOF:
- Every existing test unchanged; the oracle compare runs in all four crates.
- PCM byte-identical at 1/25, 1/30, 1001/30000, 1/1000 and 1/90000 (10 us variant) on random timelines with
  equal-power crossfades, gain ramps (linear and curved, clip and outgoing) and fades to silence: the render vs a
  render of the same timeline whose runs are forced per tick.
- On ns, a closed form: run counts exactly ceil(span / step) for each shape; edges at step multiples; 2 h ramp count and
  time printed and bounded.
GO-REDS (by name):
- q forced to 1 on ns: the bound test goes red (the count explodes);
- q left at 2 on coarse ticks: the PCM equivalence goes red;
- the word not monotone (bucket by t % q): the oracle compare goes red.

== (3) LONGPLAY-SEEK (SR1482): measured, CLOSE as "not needed" ==
MEASURED (release). The 2-hour source-cadence film is the fragmented MP4 behind the host's Sources (the counting reader,
1 Mbit/s). Renderer::new over [t, end) with a 1 s window:
| new at | time | reads | allocations |
|---|---|---|---|
| 1 min (first, cold) | 3.815 ms | 15 calls, 170,660 B | 265, 10,035,166 B |
| 119 min | 3.000 ms | 15 calls, 170,660 B | 265, 10,035,166 B |
| 1 min again | 0.666 ms | 21 calls, 238,924 B | 318, 10,135,242 B |
| the source's own reads for that window (picture_times + 2 keyframes) | 0.101 ms | 9 calls, 102,396 B | |
| a scrub of 30 seeks across the film | 0.684 ms a seek (20.5 ms for 30: 2.1 % of a second) | | |
- Steady state meets the budget: 0.68 ms a seek INCLUDING the source's reads, against 1 ms plus reads.
- Minute 119 costs what minute 1 does: the window, not the position.
- The cold first opens (3-3.8 ms) are first-touch page faults of the 10 MB.
- What new allocates: 8.3 MB of it is ONE black 1080p frame (render.rs:489, `[0,0,0,255].repeat(w * h)`), built at
  every new and used only by a gap or a to-black step. Making it lazy is a one-hunk change in render.rs's new, outside
  my walk/window/grow parts. Named owed: RENDER-BLACK-LAZY (ASK b: mine in this arc, or its owner's).
- DECISION: an in-renderer seek is NOT needed. A new Renderer over [t, end) with a window is the seek. CLOSE
  LONGPLAY-SEEK.
- The pin (stria tests/longplay.rs): a new under a window at minute 1 and at minute 119 reads the SAME calls and bytes,
  bounded (deterministic counts, not time). Its allocation count is pinned below 400 and its bytes below 11 MB (below
  1.5 MB once RENDER-BLACK-LAZY lands). A scrub of 30 news finishes under a generous 100 ms (a regression guard, not the
  budget; the budget figure is the measured table).
- Go-red: the summary walked by fetching (cadence) instead of by clip structure, so the reads grow with position:
  minute 119 reads more than minute 1, red.

== FILES AND HUNKS ==
- lib.rs: SourceIndex::buffered (defaulted). ASK a.
- schedule.rs:
  - SR1480: Cur (park, frontier); Walk::advance's growing set; fill (the clamp, the park); source (the provisional
    step, the fix); regrow (Cur updated).
  - SR1481: the curve step `curve_q` and the three words in RunWalk's key (xpiece / env_piece / under_piece call sites)
    and black_key.
- render.rs: extend (parked, window None), splice (the fix), grow (the refusal removed), video() / sound() (Waiting at
  the park). Named hunks only; none in sound.rs or video.rs.
- render/windowtests.rs: WSrc gains buffered; the tests above.
- tests/edges.rs: the ns closed form and the step equivalence (append).
- handlers/stria/tests/longplay.rs: the SR1482 pin (append; the host is unchanged).
- I expect a textual merge with your sound.rs / video.rs arcs. None of my hunks are in those files. render.rs:211-220,
  :712 and :736 are theirs; mine avoid those lines.

== COMMITS ==
1. SR1481 (schedule.rs only; independent).
2. SR1480 (lib.rs + schedule.rs + render.rs + tests).
3. SR1482 (the pin, the CLOSE row; RENDER-BLACK-LAZY if ASK b says mine).
The suites (timeline_core, export_core, nle, stria) run once at the last commit, through the load wait.

== OWED (named) ==
RENDER-BLACK-LAZY (unless ASK b), DEMUX-TEST-KIT (yours, noted), LONGPLAY-HOSTSTEP, LONGPLAY-KERNEL.
PLAYERFACE wires MediaSourceModel::buffered() into its Source's `buffered` (the host's MSE Source is its).

== ASKS ==
(a) lib.rs: one defaulted SourceIndex method, `buffered`.
(b) RENDER-BLACK-LAZY: mine in SR1482 (one hunk in render.rs new and the two uses at :778-779), or owed to its owner.
(c) CURVE_STEP_NS: 1 ms (every existing test byte-identical; real fine-tick projects with curves change inaudibly) or
    10 us (byte-identical down to 1/96000; a 2 h ramp on ns costs about 12 min of walk).
