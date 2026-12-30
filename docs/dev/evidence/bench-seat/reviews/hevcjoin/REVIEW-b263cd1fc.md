# Review of exec-hevcjoin b263cd1fc (delta 2860185b2..b263cd1fc, 5 commits, 13 files)

By reading, by SHA. Nothing was built, run or tested.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal/src/dsp.

## Verdict

- **Push: yes. Merge into the boot tree: yes.** No HIGH. One MEDIUM that is older than the delta, two LOW.
- The running count equals the old walk on every path found.

## Findings

**H22, MEDIUM, older than the delta; the delta writes a wrong bound over it. hv/out.rs:33, hv/limits.rs:137-142.**
The line says a list slot is "asked of the meter with its frame in `start_picture`". It is not. `start_picture` asks for samples (`made` + `beside`, hv/decoder.rs:553-554), and `limits::frame` counts plane bytes alone. The `Frame` itself (about 168 bytes on 64 bits, by its fields) and the heap's overhead on each plane are counted nowhere.
Sequence: a HEIC item with no `ispe`, holding a long run of monochrome 8x8 IDR pictures of about 9 bytes, with a conformance window that leaves 1x1. Each waiting frame counts 1 byte and holds about 200 (uncropped: 64 counted, about 250 held). `Refused::Bytes` does not come; only the work stops it, at 20,000 units and more a picture. By `still_room` that is on the order of a million pictures, so some hundreds of MB that the count does not show. The caller refuses "not exactly one picture" only after that.
The old walk left out the same bytes, so this is no regression. But the walk was so slow that the end was hard to reach; now it takes seconds. The gate's number went down to 155 on this line's word.
Cure: add `size_of::<Frame>()` and a fixed overhead in `limits::frame`, so both sides of the count move together, and ask the same in `start_picture`. Or else correct the comment to "bounded by the work".

**H23, LOW. hv/out.rs:32-46: the list grows, and is copied, infallibly.** `push_back` may double the list, and `take` collects into a second list of the same length while the first keeps its capacity (uncounted) for the decoder's life. A failed allocation aborts. Older than the delta. `limits.rs` says that the buffers are taken infallibly after the ask; here there was no ask. `Vec::from(mem::take(&mut self.frames))` would need no second list.

**H24, LOW. gp/image.rs:244: a good picture just under the edge is refused.** `n` is compared with the CODED size, a multiple of the smallest coding block; the box says the SHOWN size.
Sequence: `ispe` 10000 x 6710 = 67,100,000, under MAX_PIXELS (67,108,864). Coded 10000 x 6712 = 67,120,000. `meter.output` refuses it: TooLarge. Before this commit it was shown.
This is the other seat's rule, as they asked for it. The comment says "a box at the edge has no room beside it", so it is a choice and not a slip. Rare: no ordinary camera size meets it.

## 1. The running count

| road | place | the count |
|---|---|---|
| in | `Out::push`, from `Dpb::bump` alone (dpb.rs:250) | plus `limits::frame(f)` |
| out, one | `Out::pop`, from `next_frame` | minus `limits::frame(f)` |
| out, all | `Out::take`, from `take_frames` | 0, and the list is drained |
| reset | `Out::clear` (decoder.rs:208) | 0, and the list is cleared |

- `bump` is reached from `store`, `make_room` and `bump_all`; `bump_all` from flush, end of sequence, an IRAP and a change of shape (decoder.rs:288, 433, 535, 582). All go through `push`.
- Both fields are private, and nothing in the crate replaces `self.out`. No retain, truncate or swap.
- Add and subtract cannot differ. The size is read from the lengths of the frame's own planes, never from an SPS, and nobody can change a frame while it is in the list. A new size or depth changes nothing for frames already waiting.
- No error can come between the two changes: none of the four functions returns a `Result`. `pop` returns early only on an empty list.
- The loss path (`finish_picture`, `flush`) drops `cur`, which was never in the list. `dpb.clear()` drops pictures, not frames.
- Overflow: `checked_add`, else `u64::MAX`, which refuses. Underflow: `checked_sub`, else 0 with a `debug_assert`. In a release build that would hide a fault as 0, the unsafe side. By reading no road reaches it, since each subtraction is of a frame that was added. `u64::MAX` there would fail on the safe side.
- decoder.rs:587 (`held_bytes() - dpb.bytes()`) still cannot go under.

## 2. Its tests

- `the_count_is_what_a_walk_finds` recomputes the sum after each unit, and after one frame taken, a loss, a flush, all taken, a new size and depth, an end of sequence, and a reset. It takes a frame of the old size while the new SPS is active, which is the case that matters.
- It does not cover an IRAP in mid-stream, with or without `no_output_of_prior_pics_flag`. Those use the same `push`, or do not touch the list.
- `a_sample_of_eighty_thousand_pictures_measures_each_once` counts frames measured, not seconds. Red with a walk put back.
- There is no recount outside these tests: the other test files would not see a wrong count.

## 3. The other commits

**Overlap rule, ctu.rs:1439.** It refuses when the source's last column is at or past the coding unit's left edge AND its last row at or past the unit's top. `pb.xc, pb.yc` are the coding block's corner (ctu.rs:986), not the prediction block's. So a source that meets the coding block at all is refused, the second prediction block copying from the first included; the two extra chroma samples are in `xe, ye`. It holds for merged and coded vectors and for both lists, before a sample is read. This is what change 3 asks.
The test: without the rule, (-15,-15), (-12,-12) and the second-half case would be accepted, so it goes red. (0,0) and (-11,-12) are refused by availability already and hold nothing of this rule.

**`.min(MAX_PIXELS)`.** Restored, for AV1 items too (harmless there: `past` is 0). The edge test holds both sides: 8192x8256 refused under a 32 MB ceiling, 8192x8192 shown. See H24.

**The two exact tests.** The loop in decode.rs now asserts Ok, size, depth and luma samples. sizes_hevc.rs asserts `Truncated`, and has a whole two-tile picture beside it. Neither can pass on a refusal for room.

**The gate.** GATE-BUFFERS, unaos/scripts/buffers-check.sh and budget_core tests/buffers.rs: a line that grows a buffer asks the meter or says `// bounded: <by what>`. It reads that words are there, not that they are true. `take`'s bound (out.rs:45) is true. `push`'s (out.rs:33) is true in "one a picture" and not in "asked of the meter": H22. The number 155 fits: the old `collect` in decoder.rs is gone, and the two new lines are marked. The four commits before the tip are red at that gate.

## 4. House rules

No new `unsafe`, no index, no panic a stream can reach. The `debug_assert` cannot fire, by reading. Budget before work: unchanged. Fallible allocation: H23. `extern crate std` and the kit come in under `cfg(test)` alone.

## Not read

- The Recommendation; any stream; the builder's logs and PLAN.md; the other seat's report.md beyond for-bench.md and the overlap probe.
- The test kit's CABAC writer bin by bin, so not whether the new streams are coded as meant.
- hv/ deblock, SAO, intra, palette, transform; the motion concealment.
- Whether it builds, and the times and red runs the ledger gives. No trial merge was made.
- The figures in H22 are counted by hand from the fields and the costs, not measured.
