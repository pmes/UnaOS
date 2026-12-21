# SCHEDULE-NOT-YET (LEDGER SR1548): the readers of the schedule outside render, measured; nothing walks

MEASURE: PASS — the measured census replaces the passed one: no product reader of the schedule outside render reads
picture times, so nothing walks; the arc is the pins that keep it so.

## The design as first passed was wrong

The first design (schedule-not-yet-design.md, passed) said the `nle schedule` print shows the grid's times for an
unwalked cue-less reel and must walk its range first. That was asserted, not measured. Building it showed otherwise:
`timeline_core::schedule::schedule` always runs `Cadence::Grid` (schedule.rs:142, `self.grid()` at :2031). Only the
picture cadence's `fill` (:2233) asks `picture_times`, and only the render's windowed road runs that cadence, and render
already walks first. Measured through the CLI: a 10 s cue-less 24 fps Matroska with pictures 100..150 dropped prints
byte-equal unwalked and opened by its Cues (251 lines), and with the walk-first code removed the pin stayed green. The
walk-first code was dropped (its diff kept in the executor's scratch). Building it would have walked about 230,000 calls
and 6.2 GB on the 2-hour film for a print that does not change.

The `nle schedule` print shows grid times for a variable-rate reel on EVERY open (one step per output tick, the grid
cadence). That is not a lazy-open matter.

## Census (product readers outside `nle::render`)

| reader | site | what it reads | walked and not |
|---|---|---|---|
| `nle schedule` print | tools/nle/src/main.rs:160 | grid steps (src_t on the grid), the open report | byte-equal (tools/nle tests/schedule_walk.rs) |
| `mix_format` | stria nle/blocks.rs:1336 | step reels and reel facts | equal (stria tests/nocues_editor.rs) |
| `range_sources` | nle_face.rs:11794 | each video step's reel and its transition's | equal (the same test: the steps' reels) |
| `audio_sources` | nle_face.rs:13313 | the audio runs' layers | equal (the same test) |

## Pins and go-reds (each alone, red, restored sha256-identical; logs/)

- tools/nle `a_cueless_reels_schedule_prints_as_the_cues_open_and_walks_nothing`: stdout byte-equal, no `walking` on
  stderr. Go-red: the print's schedule on the picture cadence (`Cadence::Source` at schedule.rs:142): stdout differs.
- stria `the_schedule_readers_outside_render_answer_the_same_walked_and_not` (24 fps reel on a 25 fps timeline): mix
  format, step reels and audio layers equal before and after the walk. Go-red: the same cadence mutation, red.

Runs: nocues_editor 6, nle schedule_walk 1, media_edl 2.

## WALK-LOADS-BY-TIME's miss (measured here, built as SR1550)

Release, SR1535's far seek re-run with a temporary per-call print (reverted, sha-checked;
logs/sr1548-walk-calls-release.txt): 166 calls at 226 us a Cluster, p50 9.87 ms, p90 10.02 ms, max 10.54 ms, 19 calls
over the 10 ms share. The first call after the seek ran 4 loads in 0.9 ms, and every Cluster is the same size. The cause
is the control's aim: it is set AT the share. SR1550 cures it.

Rows: BP-handlers-6 / BP-handlers-14 kept (no product code changed).
