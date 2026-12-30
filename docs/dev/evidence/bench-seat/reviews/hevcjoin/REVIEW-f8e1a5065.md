# Review of exec-hevcjoin f8e1a5065 (delta b263cd1fc..f8e1a5065, 3 commits, SR10787 to SR10789)

By reading, by SHA. Nothing was built, run or tested.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `ht/` = unaos/libs/media/hevc_core/tests, `gp/` = libs/gneiss_pal/src/dsp.

## Verdict

- **Branch may close at this sha: yes. Merge into the boot tree: yes.** No HIGH, no MEDIUM. Six LOW.
- H22, H23 and H24 are answered.

## Findings

**H25, LOW. gp/video/hevc.rs:81-86, `flush` (called at the end of a film): a frame lost for want of a slot is lost in silence there.**
`flush` calls `dec.flush()`, then `take_frames()`, and never `take_lost()`. Since this delta, `Out::push` can drop a frame inside a flush.
Sequence: a film with six pictures waiting, a list of 4 slots, another reader has drawn the rest of the shared account. The flush pushes; the growth to 8 slots (1,344 bytes) is refused by `hold_total` (hv/out.rs:51); the frames past the fourth are dropped. Stria gets a shorter ending and no word. Before the delta the growth was not asked, and those frames came out unless the heap itself failed.
The silence is older (SR10781's lost picture has it too); this way into it is new. LEDGER SR10788 says the loss "says so as any refusal does": true of hevc_core, not of this caller.

**H26, LOW. hv/out.rs:51, hv/decoder.rs:554: the ask for the growth is a little too low in two places.**
- `start_picture` asks one step: `max(len + waiting + 1, 2 * cap, 4)`. `push` grows one frame at a time by doubling. With an empty list and 16 pictures waiting it asks for 17 slots; the list goes 4, 8, 16, 32, and holds 16 + 32 at the last move.
- `push` asks again, but its `beside` is `dpb.bytes()` alone. In `make_room`, inside `start_picture`, the new picture's planes are made already and are in neither `beside` nor `m.held()`. So the sum is under what is `allowed`, and `hold_total` says yes without looking.
The overshoot is at most some 5 KB past `max_bytes`. The live heap is asked each time. The next `settle` counts it right.

**H27, LOW. hv/decoder.rs:593 with `decode_annexb`: a loss inside `start_picture` is told as the error of a unit that is good.**
`make_room` drops an OLD frame; `start_picture` goes on and returns Ok; `unit` then answers `Refused`. `nal` saw Ok, so `cur` stays. `decode_annexb` stops at the first error, so the later slices in the chunk are never read, and `end_access_unit` finishes and stores a picture with a hole. SR10775 drops such a picture when a slice is refused; here nothing does.
Only Annex B, several slices a picture, and a refused growth. `decode_sample` goes on past Memory and Bytes, and is right.

**H28, LOW. gp/image.rs:245-247, `item_room`: the allowance is looser than "less than one smallest coding block a side".**
It is up to the next multiple of 64 a side, whatever the stream's own smallest block is, and it is held as an AREA, not side by side.
Sequence: `ispe` 10000 x 6710; a stream with smallest blocks of 8 coded 10048 x 6720, its window cropping 48 and 10. It is taken: 67,522,560 samples, 0.6% over MAX_PIXELS. The strict rule would stop at 10000 x 6712.
The worst found is a thin box, since MAX_DIM is 65,536: 65000 x 1032 may be coded 65024 x 1088, 70.7 million, 5.4% over.
It is bounded and charged (see 3), so this is a difference from the order and not a hole. The strict rule needs the SPS, which this function does not have. An item with no `ispe` still has MAX_PIXELS for its coded size, so H24 stands for that rare file.

**H29, LOW. hv/out.rs:84: a plain `+` after a saturated count.** `enters` answers `u64::MAX` past every number, so that every budget refuses; `self.bytes + self.free()` would then wrap in a release build and panic in a debug one. No stream reaches 2^64 bytes, by reading. `saturating_add` keeps the intent. The sum in `room` (line 51) is plain too.

**H30, LOW. The charge for free slots, and the ask for the growth, have no test that goes red without them.** See 5.

## 1. The 360 bytes

- It is `size_of::<Frame>()` plus a literal `6 * 32` (hv/limits.rs:118-121). The first part follows the struct. The second is a fact about the heap and the number of buffers; a seventh buffer in `Frame` would leave it stale.
- `Frame` is h264_core's (src/lib.rs:133). On 64 bits: 72 (`planes`) + 72 (`planes16`, the None in a niche) + 8 (`tag`) + 8 (`width`, `height`) + 4 (`poc`) + 4 single bytes = 168. The ledger's 168 agrees.
- It is an upper charge, not a lower bound, for small buffers: glibc's head and rounding cost at most 31 bytes over what is asked, for one byte. Empty planes take nothing and are charged all the same.
- "At most 32 bytes" (the comment) is not so for a buffer glibc maps by itself (128 KB and more by default): up to a page is lost to rounding. That is about 3% of such a buffer at worst, and not a road for a hostile file.
- 32 bits: `size_of` shrinks with the pointers and the heap's cost does not grow, so the charge still covers. I found no 32-bit target in arroyo or the toml files searched.
- Charge at push and release at pop are the same function, `limits::frame`, over the frame's own plane lengths. `shown` is the ask before, from the coded size, so never less than `frame`.
- Free slots are worked out from capacity and length each time, not kept, so an error cannot leak or double them. While a list grows, `allowed` holds old and new; the next `settle` puts it back. A refused `try_reserve_exact` leaves `allowed` high until the same `settle`, which every public call makes.
- A waiting picture's slot is in `dpb.bytes()` through `shown`, and may also be a free slot of the list: counted twice, on the safe side, 168 bytes a picture.

| road | the count after |
|---|---|
| push | plus `frame(f)`, after `room` said yes |
| push refused | unchanged; `make` is never called |
| pop | minus the same; the free slot is counted |
| take | 0, and the list's own storage goes to the caller |
| clear (reset) | 0, storage dropped, `lost` cleared |

It equals a recomputation on each.

## 2. The new refusals

- `room` refuses before the frame is made and before the count is raised. The list and its count stay as they were.
- `bump` then marks the picture as output, and removes it if it is no reference. It is dropped, not kept for a second try. The loop ends, since each turn clears one `output_needed`.
- The frame's place in the order is a gap. Later frames may still get in. Several losses in one call are told as one, the last.
- `Out::take_lost` is joined into `Decoder::take_lost`; `reset` and `set_budget` clear it. An earlier loss of a picture wins over it.
- `take` cannot fail: `Vec::from(VecDeque)` uses the same storage, moving items if the head is not at the start.
- `to_frame` still makes its planes infallibly. That is older, and limits.rs says so.

## 3. The padding

Can a small box pass a huge coded size? No, by reading.
- `n` comes from the `ispe`, not from the stream's window. A box of 16 x 16 gives (16 + 64)^2 = 6,400 samples. A stream coded 16384 x 16384 is refused at `meter.output(size)` in `start_picture`, on the coded size, before `Geometry` or a plane is made.
- The most any file gets is the box rounded up to 64 a side, the box itself being held to MAX_PIXELS and MAX_DIM by `heic_dims`. A file that states a box near the limit, and crops to 16 x 16, can have about MAX_PIXELS coded: as before the delta.
- Coded bytes are charged in full: `made` and `beside` are on `sps.width * sps.height`, asked of the budget and the live heap before the first plane. `max_bytes` is still the lesser of the host's room and 48 a sample.
- No `ispe`: the coded size is held to MAX_PIXELS.
- What comes out is held to `heic_dims` again.
- AV1 items pass `past` = 0 and are unchanged.

## 4. House rules

No new `unsafe`, `unwrap`, `expect` or index in the shipped lines. `next_multiple_of` is on a u64 made from a u32 and cannot overflow. In `growth`, `2 * cap` is of a list that exists. `capacity - len` cannot go under. In `room`, `grown / SLOT` is at least `len + 1`. Budget before work: kept, but for H26. Plain sums: H29.

## 5. The tests, by reading

| test | without its change |
|---|---|
| `a_tiny_frame_that_waits_is_counted_whole` | red: 200,000 frames count one byte each |
| `tiny_frames_fill_a_room` | red: no refusal at 8 MB |
| `a_list_that_cannot_grow_is_a_refusal` | red: the child aborts |
| `the_frames_are_taken_without_a_second_list` | red: 11 MB and 10 more under 18 |
| `the_rows_a_picture_is_coded_in_are_not_what_is_shown` | red: 10592 x 6336 is over MAX_PIXELS |

- Its last case (6,368 rows, 32 MB ceiling) holds the upper side: 67,449,856 against 67,313,664.
- Take `free()` out and all stay green: 360 a frame is more than the slack, and `walked` calls the same `free()`. Take `growth` out of `start_picture` and all stay green too: `push` asks again.
- No test pushes a frame that is refused by the budget or the account. Only the heap's refusal is tested.
- `a_tiny_frame...` reads /proc/self/statm and allows `counted <= 4 * grown`: it leans on glibc.

## Not read

- The Recommendation; any stream; the builder's logs and PLAN.md; the order itself beyond the words in my task.
- The test kit's writer, so not whether the new streams are coded as meant.
- UnaOS's own allocators, kernel and ring 3: the 32 bytes were judged against glibc alone.
- hv/ deblock, SAO, intra, palette, transform, ctu; the motion concealment; av1_core.
- Stria and Facet above gneiss_pal; the rest of LEDGER.md.
- Whether it builds, whether GATE-BUFFERS passes, and the red runs the ledger gives. No trial merge was made.
