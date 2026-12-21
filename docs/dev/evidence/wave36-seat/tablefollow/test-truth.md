# TEST-TRUTH (SR1526): two tests made to measure what their names claim

Branch exec-rmbp-tablefollow, cut 99461c067. No product code.

## (a) audio_core tests/paged_door.rs `paged_equals_whole`

Since TABLE-DEFAULT (SR1509) `OpenOptions::default()` opens a progressive MP4 PAGED, so the "whole table over a source"
side (`Demuxer::open_at(.., OpenOptions::default())`) was a second paged open. It now takes the explicit opt-out
`OpenOptions { paged_table: false, .. }` and asserts it holds its whole table (`!paged()`, `samples()` not empty).

- Run: `cargo test -p audio_core --test paged_door`: 2 passed.
- Go-red (applied alone, reverted, sha256 identical b3de6dae…): audio_core container.rs `units_of` drops the last unit of a
  PAGED open only. Red at paged_door.rs:81 `m04.m4a: the paged door, block for block`; the whole side (line 76) stays
  green, which it could not have before (it was paged too). Diff and output: logs/sr1526-go-reds.txt.

## (b) demux_core tests/spans_heap.rs: the heap counter is per thread

`a_two_hour_fragmented_film_costs_the_same_memory_and_reads_at_any_bitrate` failed inside a full crate run (held
322,910 B against 313,180 B, a 9,730 B spread over the 4 KiB slack) and passed alone. Every test of the binary already
took the `ONE` lock, so the interference was not another measuring test: it was the harness's own threads (libtest
spawning the next test's thread, dropping a finished test's captured output), which allocate and free on a
process-wide counter beside a measurement and which no lock a test takes can hold off. CHOSEN: a per-thread counter
(`thread_local!` Cells read with `try_with`, the shape this crate's fmp4_heap.rs and stream_heap.rs already use), not a
binary-wide lock, because a lock cannot cover threads the harness owns. A thread's count starts at 2^40 so a free of a
block another thread allocated never takes it below zero. The `ONE` lock stays to serialise the 2-hour films (CPU); the
measure no longer depends on it. NO bound changed (the 4 KiB slacks and every pin are as before; two comments that
blamed the harness threads now say the count is this thread's).

- The red does not reproduce on demand: the OLD file ran 5 times under the same load (3 busy loops of ours) and was
  green 5 of 5 (logs/sr1526-old-5-loaded-runs.txt). Stated, not hidden.
- The new file, the whole binary 5 times under that load: 5 of 5 green, 4 passed each (145-278 s a run;
  logs/sr1526-spans_heap-5-loaded-runs.txt).
- Go-red "hold the table" (applied alone, reverted, sha256 identical 09d97d02…): `Demuxer::open_indexed_at` leaks room
  for the whole film's table (`Vec<Sample>` of index length x 75). Red: `1 Mb/s: no allocation near the file's
  906329933 B` (spans_heap.rs:125): the per-thread counter sees the reader's own allocations.
