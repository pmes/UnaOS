# REVIEW 1a038686e (exec-codecsize, round 3)

Third reviewer; did not write the code or the earlier reviews. Read by sha only, in the clone UnaOS-rmbp: delta
`136fe6f38..1a038686e`; the file list of `48f9cd707..1a038686e`. Nothing was built, run or tested. Everything is "by reading".
Times are arithmetic from the code's own cost constants (1 unit = 1 ns of an optimised x86_64 host), not measurements.

## Verdict

**May 1a038686e be merged into the tree that boots on real hardware? Yes, on one condition:** the same merge moves
pixel_core `webp.rs` to `decode_key_frame_within` and `to_rgba_within` with a live room (C21). Without it an ordinary large WebP
still halts the kernel. That halt is older than this branch; the branch makes the cure possible but does not apply it.

- No new halt, panic or real `unsafe` found in shipped code. The kernel reaches only vp8_core and budget_core here.
- C22 (a window frozen about 10 s) should be cured before STRIA.ELF is given to a person. It is ring 3, so it does not block the merge.
- `budget_core` should not be copied into other cores until changes 1 to 6 below are made.

## Findings

### C20 HIGH (API): `room`, `filled`, `copied`, `append` and `push` never ask `max_bytes` or the account
`budget_core/src/lib.rs:362-413`; the doc at 257 says "Every allocation and every piece of work asks it first"

- They ask only work (8 bytes a unit) and `Live::free`. `max_bytes` and the account are asked only by `bytes(total)`, a separate
  call the core must remember, with a total it adds up itself.
- **Case:** `Meter::new(Budget::new(0, 1_000, 1 << 20)).filled(8_000, 0u8)` is `Ok`. With `of_bytes(1 MiB)` a core that uses only
  `filled` may take about 12 GB before the work limit stops it.
- The four codecs do call `bytes` first, so they are not hit. The next adopter (font, SVG, PDF) will be.
- Asks under 4,096 bytes skip the live heap too (364), so many small ones pass `keep`. Only work bounds them.

### C21 MEDIUM (kernel; the merge condition; C12 still open): WebP
`pixel_core/src/webp.rs` `decode_lossy`; `vp8_core/src/lib.rs:140-145`; `vp8_core/src/yuv.rs` `to_rgba`

- Decoding a hostile WebP gives an **error**: the vp8_core buffers on this road are fallible.
- Painting it can **halt**: `to_rgba` is `vec![0u8; w * h * 4]`. The branch's own QUEUE entry says a refused one halts the kernel.
- **Case:** a 4000x3000 lossy WebP on the 48 MiB heap. Planes 18 MB fit; RGBA asks 48 MB. It need not be hostile. On the 256 MiB
  heap the case is 64 Mpx: 96 MB and 256 MB.
- 384 MiB fixed is larger than either heap, so it bounds nothing in the kernel. The allocator is the bound. There is no `keep`.
- Acceptable only between this commit and the webp.rs change, not as a state that ships.

### C22 HIGH (ring 3, a person's window): one packet can freeze Stria for about 10 s, and nothing can stop it
`user-stria/src/ahead.rs:308-335` (`fit`), `pass`, `resized`; `budget_core` `Allowance::SHARE`

- AV1 `picture_work(1920, 1080)` is about 0.63 x 10^9; 16 of them are about **10.1 s**. VP9 and H.264: about 1.8 s. VP8: about 0.4 s.
  A slower machine multiplies this.
- **No worker is the usual case for 1080p AV1 and VP9.** Admission needs about 58 MB of a 64 MiB window. `fit` then finds no room
  for a buffer, 2 MiB and a stack, so the program's own thread decodes.
- On that road nobody can set CANCEL: the thread that would set it is the one decoding. Seek, resize, pause and close all wait.
- **With a worker**, a resize while playing calls `resized(.., sought = false)`, which joins the worker: up to one share again.
- The edit road (`edl/source.rs` `pull`) never uses CANCEL.
- The work allowance does not help: 16 pictures each 33 ms of film time is refilled, so a hostile film does this throughout.
- **Not acceptable.** The seat's position (about 100 ms) is right.
- **Cure:**
  1. Always run a worker. Put its 256 KiB stack and one picture buffer in the film's admission.
  2. Do not join on resize. `turn` already takes `(w, h)` with its buffer: compare them when it returns and discard an old size.
  3. Split the long charges (next table), and give the edit road the same worker and stop.

**Where the stop is asked, and the longest stretch between two checks** (1920x1080, by the constants)

| Core | Asked at | Longest stretch |
|---|---|---|
| AV1 | each OBU header, tile, superblock, second or scaled reference | **restoration, whole frame: 194 ms** (`restoration.rs:44`); CDEF 130 ms (`cdef.rs:13`); grain 41 ms; deblock 39 ms |
| VP9 | each superblock row step | loop filter, whole frame: 23 ms (`decoder.rs:225`) |
| H.264 | each NAL, slice, macroblock | end of picture: 16 ms (`decoder.rs:406`) |
| VP8 | each macroblock | loop filter, whole frame: 6.5 ms (`decoder.rs:448`) |

Only AV1 misses 100 ms on the reference host. A machine three times slower takes about 0.6 s. Charge the AV1 filters by row of
64 lines: 17 checks a frame. The container read and the scale-and-convert step have no check.

### C23 MEDIUM (ring 3): one odd timestamp ends the film's work allowance
`budget_core/src/lib.rs:206-214`

- `high` is the latest time seen and never comes down. Credit is added only past it.
- **Case A:** a good recording whose times restart at 0 after an hour. After 64 pictures' work every picture is left out, until the
  person seeks. The window says "Some pictures".
- **Case B:** one packet with a far-future time does the same.
- **Cure:** fill the allowance from the player's own clock, which `Pics::step` already has as `media`, not from packet times. A file
  cannot forge it.

**Good heavy films otherwise:** the count is of work, not time, so a slow machine is not throttled more than a fast one.

| Film | Pictures' work for each picture |
|---|---|
| 60 fps | 8 |
| 120 fps | 4 |
| 240 fps | 2 |
| 480 fps | 1 |

One picture's work already assumes every tool on, so 120 fps is safe and 240 fps is close. Past about 480 fps pictures are left
out. 4K60 AV1 never gets this far: admission needs about 232 MB and refuses it at open.

### C24 MEDIUM (host): the AVIF still is bounded in size, but not enough in time or when many are open
`gneiss_pal/src/dsp/image.rs:98-108`; `aether/src/images/mod.rs:442-470`; `aether/src/net/mod.rs:1100-1106`

- **C11's main hole is closed.** `av1_core/src/image.rs:247` holds the stream's own frame size to `max_pixels` before any frame
  buffer. A stream that says 64x64 and codes 16384x16384 is `TooLarge` before a frame is made. A test covers it.
- **Time:** a file that truthfully states 8192x8192, or states nothing, gets 8 x 20 = about **163 s** of work. Aether's comment says
  decode "stays on this thread", so the page waits. No stop is passed.
- **Many at once:** each lazy image has its own thread. Each asks `for_host()` and is promised half of the same free memory, up to
  3.3 GB. Four of them on an 8 GiB machine can pass it. `Account` exists for this and is not used.
- **Cure:** one `static` Account for the host's decoders, a stop tied to the page, and a work limit near 2 pictures.
- **What the person sees:** the image is missing; only the ledger has `img-avif-refused`. Refusing a larger frame is right. Nothing
  on the page says "too large".
- Refusals of Bytes and Work reach the caller as `Unsupported("over the decode budget: ...")`, not `TooLarge`. Harmless.

### C25 MEDIUM (host, older than this branch): HEIC has no room at all
`gneiss_pal/src/dsp/image.rs` `heic_tile`

- `still_room` is computed and not passed: "hevc_core counts none yet". The stream's size is checked only after the decode.
- **Case:** a small HEIC with `ispe` 64x64 around a very large coded frame, opened in host Facet, which has the `hevc` feature.
  This is C11 again. Aether asks only for `av1`.
- Put it in the QUEUE by name.

### C26 MEDIUM (kernel, when adopted): the kernel's own work constants are host time
`budget_core/src/lib.rs:96-98`

- `STEP_WORK` is documented as "within the desktop's own pass": 0.13 s on the reference host. At 5 to 50 times slower it is 0.7 to 7 s.
  `STILL_WORK`, 1.6 s, becomes 8 to 80 s.
- The crate says "a caller that means a time multiplies", and then does not do so itself. This is C18's trap, now inside the crate.
- `STEP_*`, `stepped`, `of_heap` and `of_live` have no caller in the cores or callers read at this sha.

### C27 LOW: `Account` can be inflated by a caller
`budget_core/src/lib.rs:81-88`

- `give` is public and saturates. A double give of 10 MB makes 10 MB of room that others hold. There is no debug check.
- Inside the crate it is sound: `Meter` gives only what it drew, once, also on drop.
- user-stria needed its own `Held` guard (`budget.rs`). That guard belongs in the crate, with `draw` and `give` private.

### C28 LOW: the test picture is still made on a trial allocation
`user-stria/src/media.rs`, end of `decode`

- It allocates, drops, then calls an infallible `test_pattern_rgba`. Another thread can take the block between.
- **Cure:** a `test_pattern_into(&mut [u8])` in demux_core.

### C29 LOW: smaller things

- H.264 frames moved to `ready` in media.rs are given back to the account while still held (`next_frame` settles). The live check
  covers it.
- `a_still_of_64_mpx_has_its_room` reads free memory twice and compares. It can fail on a machine with under about 6.4 GiB available.
- `Allowance::packet` can overflow u128 for a `picture` above about 4 x 10^16. No core reaches that.
- demux_core's packet buffer is infallible (the builder's own open item). **Case:** a packet larger than the room ends the program.
  The new heap reserve does not help: it serves 256 KiB at most.
- `for_host` guesses 8 GiB where `/proc/meminfo` is missing, and does not see container limits.

## budget_core, line by line

**Correct, by reading**

- `draw` uses a checked add. `left`, `less`, `of_free` and `held` cannot underflow. `charge` saturates upward and so refuses.
- `take` compares `free < n + keep` with a saturating add: refuses. `less` and `stepped` only lower.
- The type is safe across threads: `Account` is atomics (Sync); `Meter` has `Cell`s, so it can move but not be shared.
- `Relaxed` is enough, because the count publishes no memory.
- `refill` against `draw` or `give` on another thread can be wrong for a moment by the amount in flight. The live check covers it.
- `keep` is not atomic with the allocation: two cores may both pass and dip into it once each.
- Work that ran out stays out until `set`. `Stopped` clears by itself. Nothing resets the count by accident.
- `unsafe`: the one hit is `#![forbid(unsafe_code)]`.
- `no_std`, no dependency, `alloc` needed and stated.

**Can a caller build an unlimited budget?** Not by accident: all three numbers are required. `Budget::new(u64::MAX, ..)` is
possible and its name is not loud. `for_host_of(u64::MAX)` is 12 GiB and 172 s.

**Meter: 14 public methods.**

| Method | Judgement |
|---|---|
| `new`, `set`, `begin`, `spent`, `charge`, `pixels` | needed |
| `bytes` / `held` | needed, but the names mislead: `bytes(n)` is a new **total**, not `n` more. Say `hold_total`, `release_to` |
| `take` | overlaps `bytes`; make it private |
| `room`, `filled`, `copied`, `push` | needed; must obey C20 |
| `append` | no caller in the four cores; keep if pixel_core uses it |
| `budget` | needed by `reset` |

`filled` and `copied` take `T: Clone`. With `T = Vec<_>` each clone allocates infallibly. They should take `Copy`.

**`Refused::words`, verbatim:** "over the decode budget: pixels" / "over the decode budget: bytes held" / "over the decode budget:
work" / "out of memory" / "stopped by the caller". These are engineer's words and should never reach a person. vp8_core carries them
as `Malformed(words)`, so a good WebP that did not fit is called malformed. `Refused::of` recovers the limit by comparing strings.

**The unit.** Keep a count, and stop calling it a time. It is a count today: each core charges fixed constants, so tests are
deterministic. The name is the harm. It invites a caller to read `max_work` as a deadline (C26), and it invites someone to lower a
constant after a speed-up, which moves every caller's limit. Define it as "one basic step on one sample; the constants are each core's
and are fixed". Real time belongs to the stop flag and the caller's clock.

**Tests in the crate.**

- Covered: sharing, refusal draws nothing, `held`, `set` on the same account, clone, drop, work out, stop, live, `of_free`, `less`,
  the allowance, words.
- Missing: `set` to another account, a give larger than drawn, draw overflow, threads, `stepped`, `of_heap`, `of_live`, work charged
  by `room` and `grow`, `max_bytes` against `filled`, the 4,096-byte rule, times that restart.

## budget_core as the house type: ADOPT WITH THESE CHANGES

1. `room`, `filled`, `copied`, `append` and `push` ask `max_bytes` and draw on the account themselves, as a running count. `bytes`
   stays as the early check of a whole frame.
2. `take`, `Account::draw` and `Account::give` become private. Add a guard type `Held` that gives back on drop.
3. `filled` and `copied` take `T: Copy`.
4. Redefine the unit as a count. Remove `STILL_WORK`, `STEP_WORK` and `STEP_PIXELS`, and the per-arch `KEEP` and `CAP`: they are one
   kernel's policy and belong to the kernel.
5. State the stop rule in the crate: no single charge above 10 million units, so a stop is answered in about 10 ms on the reference
   host. Test it in each core.
6. `Allowance` takes the player's clock, not packet times (C23).
7. Each core's `Error` gets a variant `Refused(Refused)`. Remove `Refused::of`.
8. Rename `bytes` and `held` as above, and add one worked example of 20 lines to the crate doc: `begin`, `pixels`, `charge` before
   the loop, `filled`, `held` at the end. The doc today does not show the order, so a builder must read a codec to learn it.
9. Add the missing tests.

Changes 1 to 6 come before another core adopts it. 7 to 9 may follow.

## The other questions

**No bare default (item 2).** No `Budget::DEFAULT`, `Budget::default` or `impl Default` is left in the four cores, gneiss_pal,
user-stria or the two tools. `usage_core` has a different type also named `Budget`, with a Default. hevc_core's `Decoder` still has a
Default and no budget (C25). Literal figures: `vp8_core/src/lib.rs:144`; `1 << 26` pixels in `user-stria/src/budget.rs:96`.

**Host video.** gneiss_pal's four video decoders get `for_host()` with no stop and no allowance: up to 172 s a packet. C14 is cured
in STRIA.ELF only.

**Gives (item 4).** I found no path in user-stria that loses one. `Planes` drops its samples before its guard; `fit` drops the guard
when the allocation fails; decoders give back on error, reset and drop. VP9 `decode` can return early with too much drawn; the next
call corrects it.

**The heap reserve** cures C13: large asks are fallible and small ones have 1 MiB behind them.

**Closed by reading:** C11 in size, C13, C15, C16 (a sentence is shown), C17, C19. C14 is closed for the film road, apart from C22
and C23. C18 is closed for the four cores; pixel_core remains.

**The sentences (item 5).** They show once over the picture for 6 s, then stay beside the film's name.

| Sentence | True? |
|---|---|
| "Some pictures of this film take too much work to decode and are left out." | Not always. After C23 it is all of them. Pictures that follow a missing one are also shown wrong until the next keyframe, which it does not say. |
| "This film's pictures need more memory than there is. A test picture is shown." | Not when it matters most: with no room for the test picture the window is **black** (`out.black()`). It also stays after the film recovers at the next keyframe. |
| "This film has pictures that Stria cannot decode. A test picture is shown." | True when first shown. It also stays after a recovery. |

The test picture is colour bars with a frame number. "A test picture" means little to most people. Suggested:

- "Some pictures of this film are too heavy for Stria and are skipped. The picture may look wrong for a moment."
- "This film needs more memory than Stria has. Colour bars stand in for the picture."
- "Stria cannot decode part of this film. Colour bars stand in for the picture."

Draw the bars straight into the window, so the second is true with no memory. Clear the note when the film comes back. Whoever
approves the house's words should approve these.

**Tests (item 6).** The four `fixtures_same.rs` files and `speed_pins.rs` changed only in how the decoder is made. Their expected
hashes are not in the delta and the assertions remain.

**Guarded files (item 7).** player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy and video/text.rs are not in the file list
of `48f9cd707..1a038686e`. No kernel file is. The one new `unsafe` block is in a vein_ring3 test. New `expect` and `unwrap` calls are
in tests and in the av1-check tool.

## Not read, or only skimmed

- the bodies of the four codecs beyond the delta, the charge sites and the lines quoted; the time between two charges inside a
  superblock was judged from the constants
- the cores' own tests beyond the changed lines; no hash was recomputed; h264enc_core and timeline_core tests
- user-stria: selftest.rs, export, scan, reader, most of main.rs, `thumb_core::poster::rule` (how many packets a poster may decode)
- the kernel's allocation-failure handler (the halt is the branch's own statement), the Facet thread, the lock files
- the seat's later branches; pixel_core at any other sha
