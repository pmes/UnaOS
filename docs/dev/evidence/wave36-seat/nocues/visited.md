# NOCUES-VISITED (LEDGER SR1534): a cue-less open's walked prefix in demux_core

MEASURE: PASS with conditions (design.md, the seat's verdict verbatim at its end). This commit is the core.

## As built (unaos/libs/media/demux_core/src/walk.rs, CHARTER: Stria — shared-core; lib.rs: `Lazy::walk`, `pub mod walk`)

- `walk::Record` (a cue-less open only): the walked PREFIX, contiguous from the head's first Cluster: each Cluster's
  `(pos, end)`; per video track every picture's pts (ns, decode order), every keyframe's `Sample`, the highest pts, and
  the pts of each CLEAN keyframe; `done` at the Segment's end; `stop` once a Cluster would not validate. `share()`
  carries it.
- `Demuxer::walked(from_ns, to_ns) -> Walked { Whole | NotYet { at_ns } }`: `Whole` on every other open.
- `Demuxer::walk(to_ns, loads) -> Result<Walked, Error>`: at most `loads` Clusters (`mkv::next_visit`, then
  `mkv::load_cluster`), each recorded; window and cursor untouched; a read fault is the answer (nothing recorded, the
  next call reads it again); a Cluster that will not validate, or a Timestamp that goes back, stops the walk by name,
  `index_trusted()` false, and every later call answers that refusal (`walk_stopped()`): never an endless "not yet".
- `walked_times(track, from, to)`, `walked_keys(track, from, to)`: `Some` only when `Whole` (never a partial list).
- `walk_held()`: Clusters walked, the record's heap.

## The cover rule (condition 1: widened to what the data shows)

A CLEAN keyframe has a pts above every pts decoded before it. Every picture presented before clean keyframe K is
decoded before the next clean keyframe K' (K''s pts is above everything decoded before it, so a picture decoded after
K' and presented before K would be presented before K' while decoded after it: a reorder across a clean key). So with
K' walked, every picture below pts(K) is in the record: the prefix covers `..pts(K)` for the SECOND-TO-LAST clean
keyframe walked (the minimum over the video tracks), and everything once the walk is done.

The fixture (tests/spans_walk.rs `reordered`): OPEN GOPs, decode order I3 B0 B1 B2 I7 B4 B5 B6 ..., three video blocks a
Cluster ([I3 B0 B1] [B2 I7 B4] [B5 B6 I11] ...): B2 (80 ms) opens Cluster 1 below Cluster 0's I3 (120 ms). Go-red: the
narrower rule (the LAST clean keyframe) answers `Some([])` for 60..100 ms after one step where the walk has 80 ms: red
(logs/sr1534-gored-margin.txt). A closed-GOP reorder (I0 P3 B1 B2) did not tell the two rules apart; it was replaced.

## Tests (tests/spans_walk.rs; the whole walk `open_at` is the oracle)

- `a_walked_stretch_is_the_whole_walk_and_an_unwalked_one_is_not_yet`: the 8 NOCUES fixtures and the reordered one;
  NotYet at open, `walked_times` `None` before; after EVERY one-Cluster step, every stretch on a 20 ms grid (40 ms, 280 ms,
  1.24 s long) that the record calls Whole holds exactly the walk's pictures and keyframes, and every other answers
  `None`; the covered time never goes back; at most one Cluster a call; walked whole = every picture the walk's.
- `walks_resume_between_seeks_and_plays_on_the_same_open`: a seek and 20 packets between steps equal the walk's.
- `a_walk_step_reads_one_cluster`: the plain fixture's first four steps 2 / 65,536, then 6 / 67,584 calls / B each.
- `an_invalid_cluster_stops_the_walk_by_name`: the fourth Cluster's Timestamp ID broken: the walk refuses with
  `Invalid(".. no Cluster")`, again on the next call, `walk_stopped()` says it, `index_trusted()` false.
- `a_read_fault_is_the_answer_and_the_walk_goes_on`: a Gone and a Busy at one call: one fault answered, then the walk
  ends as the whole walk's.
- `the_two_hour_films_record_is_its_pictures_not_its_bytes`: the testkit 2-hour WebM walked whole: 7,200 Clusters,
  180,000 pictures, the record 2,016,000 B (pinned; shrunk to fit at the end), the same at any bitrate, against the
  whole walk's 30.2 MB table at 8 Mb/s.

Go-reds, each alone, restored identical (logs/): `walked` always Whole (3 tests red); the record keeping only its first
Cluster (3 red); `loads` ignored (2 red); the narrower cover rule (above).

## Condition 2: a seek to the END of the 2-hour 8 Mb/s film (measured, release, logs/sr1534-seek-to-end-8mbps-release.txt)

`measure_a_seek_to_the_end_of_the_two_hour_8_mbps_film` (by name, `--ignored`): the walk from the head to the end at
the Player's 4 Clusters a tick:

| | figure |
|---|---|
| reads | 230,393 calls, 6,156,255,674 B (today: EVERY cue-less open walks 180,001 calls, 5.9 GB, before anything plays) |
| CPU on this box | 1.73 s (the testkit's generated source in memory: no disk) |
| ticks at 4 Clusters each | 1,801: at 50 Hz, **36 s of waiting** before the picture at the end shows |
| the longest tick | 3.33 ms: a newer seek or a close is answered at the next tick |

Plainly: at WALK_LOADS = 4 a seek to the end of this film waits about 36 seconds (over the 10 s the seat named). On a
real disk the 6.2 GB read is the floor (at 500 MB/s about 12 s; slower media longer). The cost is paid once per open,
only by a seek past the walked part, where today it is paid by every open. The figure names the lever: 4 loads take
3.33 ms of a 20 ms tick, so 16 loads a tick (about 13 ms) would make it about 9 s of ticks from memory; WALK_LOADS stays
4 as passed (Q3) and the Player commit pins it; raising it is owed by this figure (WALK-LOADS-BY-TIME).

no_std: `cargo check -p demux_core` rc=0 (logs/sr1534-nostd.txt). Rows: BP-handlers-6 kept, its NOCUES clause extended in
place; BP-handlers-4, BP-shape-2, BP-shape-10 kept (the core only, no dependency, the kernel tree untouched).
