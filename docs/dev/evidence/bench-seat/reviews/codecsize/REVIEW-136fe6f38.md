# REVIEW 136fe6f38 (exec-codecsize, round 2)

Second reviewer, did not write the code. Read by sha only, in the clone UnaOS-rmbp: delta `323194bbd..136fe6f38`,
whole branch `48f9cd707..136fe6f38`, and pixel_core at `e72211508`. Nothing was built, run or tested. Everything below
is "by reading". Sizes and times are arithmetic from the code's own formulas and cost constants, not measurements.

## Verdict

**May it be merged into the tree that boots on real hardware? Yes, on two conditions.**

1. The same merge brings a webp.rs that calls `vp8_core::decode_key_frame_within` and `yuv::to_rgba_within` with a
   live room. `e72211508` does not do this yet (C12).
2. The AVIF caller in gneiss_pal states its own budget (C11). This does not touch the kernel. It must land before the
   host build is given out, and the same merge is the simplest place.

I found no new halt, panic or `unsafe` in the delta by reading. C13 to C16 are ring 3 and may follow.

**House shape:** this branch's Meter, with pixel_core's constructors, in one crate. Reasons at the end.

## C2 to C10

| # | State | Where |
|---|---|---|
| C2 | closed | the level constant is gone from av1 obu.rs; size is asked at av1 image.rs:255-256, before `FrameState::new` at 258 |
| C3 | closed within one call, open across calls | `Meter::begin` resets `spent`; see C14 |
| C4 | closed | the QUEUE text now states 6 bytes a pixel |
| C6 | closed in shape | user-stria budget.rs:62-75 is one live room for all decoders; see C13 |
| C7 | closed for headroom, but went too far | defaults are now so wide they bound nothing on the host; see C11 |
| C8 | mostly closed | all four codecs name the refusal and show the stand-in; the webp.rs part is on the other branch; see C16 |
| C9 | closed | h264 decoder.rs:383-388, one shared blank a gap; dpb.rs:331-339 counts it once; blank samples are 0/128/128 as before |
| C10 | closed | encoder-made and film fixtures in all four cores; I did not look at a clash of the duplicated test kit |

## Findings

### C11 HIGH (host): the default lets a web page take gigabytes
`libs/gneiss_pal/src/dsp/image.rs:150`, `av1_core/src/limits.rs:18`

- `avif_tile` checks the container's stated size (lines 144-147). It then calls `decode_item_planes` under DEFAULT
  (2^28 px, 12 GiB). The stream's real size is checked at line 151, after the decode.
- **Input:** a small AVIF with no `ispe`, or one that says 64x64, around a coded frame of 16384x16384. I estimate 1 to 2 KB
  of file; I did not build one.
- **Cost before line 151 refuses it:** about 3.5 GiB in 4:2:0, 5.8 GiB in 4:4:4, 10.6 GiB in 4:4:4 with grain. About 64 s
  of work by the code's own constants.
- **Road:** an `<img>` in Aether, `handlers/aether/src/images/mod.rs:109-110`.
- On Linux, overcommit usually lets `try_reserve` succeed. The `resize` then touches the pages and the OOM killer acts,
  so fallible allocation is not a bound there.
- The previous sha stopped this file at 35.7 Mpx and 2 GiB, so this is looser than before.
- **A grid multiplies the time.** `image.rs:55-60` decodes each tile with a fresh budget, and `parse_grid` allows
  256 x 256 tiles. A tile that decodes at an accepted size is paid for again each time its id is listed.
- **Cure:** call `decode_item_planes_within` with `max_pixels` 2^26 and a stated `max_bytes`. Use one work allowance for the whole item,
  tiles included.

### C12 MEDIUM (kernel; a merge condition): the kernel has no live room yet
`pixel_core/src/webp.rs:348-349` at this sha, `361-370` at `e72211508`

- `decode_key_frame_strict` uses DEFAULT (`vp8_core/src/lib.rs:148`), with no `live` and no `keep`. What bounds memory is
  pixel_core's 2^26 px gate and fallible allocation alone.
- By reading, every vp8_core allocation on the key-frame road is fallible and asked, so the decoder itself does not halt.
- It may still drain the heap. Any infallible kernel allocation on another core then fails and halts the machine.
- `yuv.rs:32` `to_rgba` is an infallible `vec!` and is on the kernel's road.
- `e72211508` makes a trial allocation, drops it, then calls the same two functions. Another core can take the memory in
  between. Its comment that vp8_core allocates infallibly is also out of date once this branch lands.
- **Input:** a 16 Mpx lossy WebP opened in Facet on the 48 MiB heap. RGBA alone is 64 MB. A smaller one that nearly fits
  is the dangerous case.
- **Cure:** `decode_key_frame_within` and `to_rgba_within`, with a live room and a keep.

### C13 MEDIUM (ring 3): the live number counts memory the asker cannot use
`vp8_core/src/budget.rs:32` (the hook), `user-stria/src/budget.rs:62-75`, `vein_ring3/src/heap.rs:139-143`

- The ring-3 heap has power-of-two classes. A freed block returns only to its own class. `spare()` says of itself that it is
  an upper bound, not a promise.
- So `free()` counts listed blocks of other classes, and the 1 MiB SIDE share is not really held back.
- **Input:** a film whose key frames change size, so a 32 MiB block is freed and listed, and 16 MiB planes then take the
  rest of the kernel's room. The large asks are fallible and stay safe. The next small infallible allocation ends STRIA.
- **Cure:** make the hook a question, `may(bytes) -> bool`, answered by class. Or count only unlisted room for SIDE.

### C14 MEDIUM (ring 3): work is bounded per packet, and nothing bounds the film
`vp8_core/src/budget.rs` (`begin`), `user-stria/src/media.rs:437-441`, `ahead.rs:340`, `ahead.rs:377`

- A million tiny frames are each inside the budget. The core leaves the total to its caller, and user-stria has no
  such count.
- Per packet, user-stria allows DEFAULT / 4: about 1 s for vp8, 4 s for h264 and vp9, 43 s for av1, in optimised-host time.
  The target machine may be slower.
- The decode holds the `pics` lock. A seek waits for it (`hold`, line 340), and so does closing (`quit` joins the worker).
  With no worker, `pass` (line 377) decodes on the program's own thread.
- **Input:** an AV1 film where each packet costs just under the limit. The window stops answering for up to about 43 s
  at a time, for as long as the film lasts.
- **Cure:** a much smaller `max_work` a packet, a running allowance against film time, and a stop flag read in `charge`.

### C15 MEDIUM (ring 3): one heavy packet spoils the rest of the film
`user-stria/src/media.rs:483-496`, `525-529`

- An exhausted meter stays refused, which is right for a retry. `reset` keeps it, and user-stria never calls `set_budget`.
- **Input:** a good film with one packet over the limit. The person sees bars until they reopen the file; a seek does not help.
- The edit road is not affected: it opens a new decoder for each run.
- **Cure:** `set_budget` on a seek the person asked for. Do not do it on the automatic late jump.

### C16 LOW (ring 3): a refusal in mid-film has no words
`user-stria/src/media.rs:525-529`, `main.rs:686`, `edl/play.rs:264`, `edl/play.rs:715`

- The note in the window is set only when the open fails. In mid-film the person sees bars, and the reason goes only to the
  wire. The edit road shows its words at the end.
- **Input:** a film that changes to a size the room cannot hold.
- **Cure:** set the same note at the first refusal.

### C17 LOW: a host decoder's RGBA step is outside the budget
`av1_core/src/image.rs:587`

- `planes_to_rgba_with` uses an infallible `vec!` of w x h x 4. At 2^28 px that is 1 GiB on top of the planes.
- **Input:** the 16384x16384 still with a truthful caller that has no size gate, such as `tools/av1-check` main.rs:729.
  gneiss_pal gates it at line 151. I found no kernel or ring-3 caller.

### C18 LOW: four types from one file, and two units of work
`#[path = "../../vp8_core/src/budget.rs"]` in three crates; `pixel_core/src/budget.rs`

- The four cores each compile their own `Budget`, so user-stria needs a macro (media.rs:437).
- pixel_core has a fifth type with the same field names. Its `max_work` is in soft-float kernel nanoseconds; here it is
  optimised-host nanoseconds. The same number means different times.
- **Input:** whoever writes the webp.rs cure and copies `max_work` across. The limit is then wrong with no error.

### C19 LOW: small work that is not counted

- `vp8_core/src/decoder.rs:694-697` clears the macroblock list before the first macroblock charge. **Input:** many truncated
  frames of a few bytes at 16383x16383, up to about 24 MB cleared for each.
- Scaled references and compound prediction are charged as plain blocks, in vp9 (`inter.rs:94-228`) and av1.
  **Input:** a stream of small compound blocks on scaled references. The undercount is a constant factor, not unbounded.

## The defaults (item 3)

What really bounds memory in each place:

| Place | Real bound today |
|---|---|
| Kernel, WebP | pixel_core's 2^26 px gate, then the allocator saying no. No live room, no keep. |
| STRIA.ELF | the live room (window at most 64 MiB, top class 32 MiB). `max_bytes` and `max_pixels` stay at DEFAULT and never bite. |
| Host (Aether, gneiss_pal, tools) | nothing, on an 8 GiB machine |

DEFAULT is 1 GiB for vp8, 3 GiB for h264, 12 GiB for av1, 5 GiB for vp9. No single constant suits all three places.

**Proposed rule. The seat's leaning is right:**

1. No `Budget::DEFAULT`, no `Default`, and no `new()` without a budget in the no_std cores.
2. Every caller states its room. The kernel and ring 3 must pass a live room with a keep. The type should require it: a
   `no_std` constructor takes `live`, and only the host one does not.
3. The host uses a named `Budget::for_host()`, behind the `std` feature or in gneiss_pal. For stills: 2^26 px. For bytes:
   the smaller of a stated cap and a share of the machine's real memory.
4. Keep the 4x headroom lesson as a test for each caller, not as a constant in the core.

**Call sites that change:**

- vp8_core `lib.rs:141`, `lib.rs:148`, `Decoder::new`, `Meter::default`; h264_core `Decoder::new`; vp9_core `Decoder::new`
- av1_core `image.rs:77`, `101`, `384`, `488`, and `516` (`..Decoder::default()`)
- `Budget::of_bytes`, which takes the default work
- pixel_core `webp.rs:348-349` (kernel)
- gneiss_pal `dsp/image.rs:150`, `dsp/video/av1.rs:41`, `h264.rs:81`, `vp8.rs:21`, `vp9.rs:28`
- user-stria `media.rs:437-453` (it fills from `..DEFAULT`)
- tools: `av1-check/src/main.rs:472`, `561`, `675`, `755`; `pixel-check/src/main.rs:166`
- the cores' own tests

## The other questions

- **Budget type (item 2).** Sums saturate or are checked; I found no overflow. `keep` does not underflow. `live.free` is asked at each
  allocation of 4096 bytes or more; smaller ones do not ask, which is reasonable. The infallible ones left in
  h264 are small and bounded by the format (slice list, reference lists, parameter-set clones).
- **Shared room (item 4).** One room, drawn on by all decoders. It comes back on drop, error and reset, but only to the same size
  class. The first decoder can take it all; the others then hold their last picture or show bars. Nothing waits for
  room, so I see no deadlock.
- **Work (item 5).** All four charge before the work: vp8 a macroblock (705) and filter (450); h264 a NAL (239), slice (453),
  gap (383) and undecoded macroblocks (537-540); av1 a tile and superblock (decode.rs:672, 744, 750) and each filter;
  vp9 a superblock (409-410). The h264 gap is one picture's cost however long it is.
- **C2's cure (item 6).** 2^28 px, 4:4:4, 12-bit: 5.77 GiB, or 10.56 GiB with grain. Both are under 12 GiB and are asked before the
  first allocation. 4:2:0 is 3.47 GiB, or 5.94 GiB with grain. A 64 Mpx 4:2:0 still is 0.88 GiB. It is inside its budget; the budget is
  the problem (C11).
- **Output (item 7).** I found no change to samples on good streams. The pins are hashes the author states were taken at the base;
  I did not run them.
- **Panics and guarded files (item 8).** No new `unsafe`, `unwrap`, `expect` or `panic` outside tests in the added lines. player.rs,
  keymap, una-abi, xhci, quartzite, bandy and video/text are not in the branch's file list.
- **Merge.** A trial `git merge-tree` of this sha with `e72211508` conflicts only in `docs/dev/LEDGER.md`.

## Which Budget is the better house shape

**This one, as the base.** Four reasons:

- Its work count runs through the whole call and stays refused. pixel_core at `e72211508` compares each list with the whole
  limit, so many small lists never add up.
- Every allocation goes through it, is charged, and is fallible.
- The refusal says which limit was hit.
- The caller can read and set the limits.

**Take from pixel_core:** the constructors from a live heap (`of_live`, `of_heap`), the keep by architecture, `less` for a
nested step, `stepped`, and `append` / `push`.

**Change in both:** one small crate, one type, one stated unit of work, no DEFAULT, and `may(bytes)` in place of `free()`.

## Not read, or only skimmed

- h264: macroblock, CABAC, CAVLC, intra and deblock bodies that did not change
- av1: mode info, transform, loop filter, CDEF and restoration internals; obu.rs beyond the diff
- vp9: mode info, intra, transform, loop filter, probabilities
- vp8: tables, IDCT, prediction, loop filter
- the test files and noise kit line by line; no fixture hash was recomputed
- user-stria: player.rs, poster.rs, scan.rs, and main.rs beyond the lines quoted
- gneiss_pal `video/*.rs` beyond the call sites; hevc_core and h264enc_core, which reuse h264 parts
- the kernel allocator and the Facet thread; the claim that a full heap halts another core comes from the first review
