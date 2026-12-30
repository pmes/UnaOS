# Review of exec-pixelsize 8983a7ade (delta e72211508..8983a7ade, round 3)

Independent, read only, BY READING. No build and no test was run by the reviewer. A time marked "est." is an estimate. Line numbers
are at 8983a7ade.
K = unaos/crates/kernel/src, PC = unaos/libs/media/pixel_core/src.

## Verdict

1. **8983a7ade may be merged into the tree that boots on real hardware.** I found no new way for a picture file to panic, overrun
   the stack of, or exhaust the kernel. (Older and still open: svg_core, only in a kernel built with UNAOS_SVG=1; the builder's
   QUEUE says so.)
2. **Cure P21 first if the host's Stria comes along in the same merge.** It is a plain regression of a shipped feature, and by reading
   an existing test goes red on it.
3. P22 to P25 are faults a person will see. None halts the machine. P22 and P23 are small cures and belong before the metal boot.
4. The tasks (`wallpaper::apart`) were type-checked by the builder and never run. A boot must cover: Facet, Quick Look, an animation,
   the wallpaper, a folder of raws, and a Log Out during an open, on both machines.
5. The CODECSIZE-WEBP-BUDGET text in QUEUE will not compile against 1a038686e (P29).

## P12 to P20

| | state | where |
|---|---|---|
| P12 | closed | K/fs/appres.rs:480-523: an icon that failed is remembered for 60 s, one log line a minute; its budget is fixed |
| P13 | closed where there is a worker core | K/video/quarry/attrcols.rs:284: a task; with no worker 4 ms a pass, one file at least |
| P14 | closed | the streamed PNG and raw roads charge work (`cost::png_rows`, `raw_rows`) |
| P15 | closed | PC/gif.rs `step_inner`/`draw`: only the rectangle covered is saved. Host Facet counts frames for 3 s at most (handlers/facet/src/source.rs:221) |
| P16 | closed | the decoder's own size is used, and the bytes are checked before the buffer |
| P18 | closed for file reads | relative left: P32 |
| P19 | open, queued | unaos/libs/web/pdf_core/src/render/image.rs:81 still takes a host's budget inside AETHER.ELF |
| P20 | closed | `decode_shown` is gone |

## New findings

**P21, HIGH (host Stria; not the kernel). An animated file in an image sequence loses its animation.**
unaos/libs/media/timeline_core/src/seq.rs:59-60 now calls `decode_first_frame_within`, which always returns `frames: None`
(PC/anim.rs:267-287). handlers/stria/src/nle/mod.rs:1356-1357 still does `seq_canvases(img.frames.take(), ..)` to keep every canvas
(SR9053), so it now keeps one.
Input: two 2-frame GIFs `a_0001.gif`, `a_0002.gif` opened as `a_%04d.gif@25/3`. Before: ticks W B B W B B. Now: W W W W W W.
The test `striaseqrateedl_animated_frames_across_ticks` (handlers/stria/tests/nle.rs) asserts the first, so by reading it is red.
Cure: a second entry point that keeps the frames for the host (with its budget), the kernel Player keeping the first-frame one.

**P22, MEDIUM. A finished decode can be thrown away as "panel-busy".** K/video/facet.rs:1572 (`open_base`) and :1396 (`mint`) read the
panel with `panel_info_nonblocking`, a try_lock (K/video/mod.rs:417). They now run on a worker core beside the compositor that takes
that lock. A refusal after seconds of decoding drops the picture; `show_message` then goes through `mint` too and can be refused as
well, so nothing is shown at all.
Input: any picture opened while the screen is being drawn. How often is not known by reading; B1105 records such refusals on metal.
Cure: `panel_wh_held()` (K/video/mod.rs, just below), or read the panel once before the decode. The wallpaper already reads it first.

**P23, MEDIUM. Two roads still decode on the desktop, and their limit went up five times.** facet.rs:123-124 says no caller of a decode
is the desktop's pass. That is not so:
- K/video/settings.rs:330 (`apply_wall`) and the shell's `wallpaper <path>` (K/shell.rs:5722) call `wallpaper::cmd` -> `load` ->
  `decode_file_as` in place.
- When `apart` answers false (x86 with one AP; aarch64 with no core free of render, input and pump), `open_job(0)` (facet.rs:1197),
  `step(0)` (K/video/facet_anim.rs:374), `make_all` (K/video/quarry/quicklook.rs:546) and the wallpaper probe run in place.
The limit is now SHOW_WORK, 2^33 units, where it was 3 x 2^29.
Input: a PNG of under 4 MB and 16384 x 16384 chosen as wallpaper in Settings: about 6 to 8 s frozen on the build host, est. 25 to 40 s on
a Pi 4. Cure: `apart` for Settings and the shell; a small work limit whenever the decode is in place.

**P24, MEDIUM (aarch64). Pictures just over 2 megapixels are halved.** PC/cost.rs:60-62: the output cap is the room / 8, at most
2,097,152 pixels, and scales are whole numbers.
Input: a 1920 x 1200 JPEG (2,304,000 pixels) on the Pi whose panel is that size: made 960 x 600 in Facet and as wallpaper. The
wallpaper is never enlarged, so it sits small in the middle. At e72211508 the same baseline 4:2:0 JPEG fitted (about 16.1 of
16.8 MB). A plain PNG is not affected (it is streamed into the viewer's words).
Cure: make the viewer's 4-byte words directly, so a pixel costs 4 bytes and not 8.

**P25, MEDIUM (quality). An interlaced PNG is point-sampled, not averaged.** PC/png/decode.rs:131-149 uses only the first Adam7 passes at
k = 2, 4, 8. At k = 8 one pixel of 64 decides. PC/reduce.rs:7 promises the mean of k x k.
Input: an interlaced 12000 x 9000 scan with text or thin lines at 1/8: lines vanish or break up. For an odd k the whole grid is held
instead, so it may not fit and k grows. No test makes an interlaced PNG at a reduced size.
Cure: add every pixel of all seven passes into per-output-pixel sums; that needs no full grid either.

**P26, MEDIUM to LOW. No word and no stop while Facet opens.** `open_inner` closes the old window first, then decodes; `service` returns
at once while OPENING (facet.rs:1184-1187). For the whole decode there is no window, and next, previous and close wait.
Input: the 12000 x 9000 16-bit PNG: about 6 s on the build host, longer on the machines. Quick Look does show a "Reading" card.
Cure: a small "Opening..." window and a stop flag (budget_core has `stop`).

**P27, LOW to MEDIUM. Every animation frame spawns a task.** facet_anim.rs:373. On x86 that is a zeroed 64 KiB stack taken infallibly from
the heap, painted and guarded, 10 to 50 times a second. On aarch64 the 64 KiB pool has 12 slots (K/arch/aarch64/kstack.rs:90); when
all larger slots are taken too it falls to the heap and the `STACKS` line counts it as FAIL. The `pi` build prints a line per spawn.
Input: any GIF left open. Cure: one standing task that sleeps between frames.

**P28, MEDIUM (limits by file size, not by picture).** facet.rs:1636 MAX_FOREIGN: any non-PNG over 16 MiB is refused on both machines, and
the file's bytes come out of the same room. facet.rs:116 MAX_FILE: a PNG over 64 MiB is refused.
Input: a 108-megapixel phone JPEG (typically 25 to 40 MB): refused on x86 with 128 MiB of room, though its streamed decode would need
little. On aarch64 a 15 MB camera JPEG leaves about 1 MB to decode in.
Cure: read the JPEG scan by chunks, as the PNG already is.

**P29, MEDIUM (the coming merge). The WebP change in QUEUE.md:631 does not match vp8_core at 1a038686e.** `decode_key_frame_within`,
`Refused`, `Error::refusal` and `vp8_core::budget` are there as written. But `Budget` has a fifth field, `stop`, and `Live` a third,
`account` (budget_core/src/lib.rs:30-50); the literals name neither, so they do not compile. Also:
- `max_work: b.left()` mixes units: budget_core counts optimised host nanoseconds, pixel_core the soft-float kernel's. The bound is
  several times too loose.
- every refusal but Memory becomes `Limit::Bytes`, so a work refusal is misnamed.
- vp8_core's own counting then ends as an I420 picture of 1.5 bytes a pixel: C1 and C5 are met for this call, since nothing calls
  `to_rgba` any more. Then `decode_key_frame_strict` should go, as codecsize's own row asks.
Cure: `vp8_core::Budget { live, ..Budget::new(px, bytes, work) }` with `account: None`, and a stated ratio for work.

**P30, LOW. Progressive JPEG on aarch64 is softer than it need be.** 24 megapixels 4:2:0 is 72 MB of coefficients (QUEUE.md:630 says
36), so only each block's mean is kept: 750 x 500. Keeping the lowest 2 x 2 coefficients (4.5 MB) and one "nonzero" bit each
(4.5 MB, for refinement scans) fits in 16 MiB and gives 1/4.

**P31, LOW. The budget has soft edges.** PC/budget.rs:101-110 `of_output`, `of_bytes`, `of_work` silently give 256 MiB or 4 Gi units and
no live heap; :114 `for_host` can be called from the kernel; PC/lib.rs `decode`, `zlib_decompress`, `decode_jpeg_scaled`,
`jpeg::decode` and `svg::decode_at` still take a host's budget unasked. No kernel caller was found. `give` twice is silent.
Cure: put `for_host` and those names behind a feature the kernel does not set.

**P32, LOW. Various.**
- The wallpaper's panel-size buffer (9.2 MB at 1920 x 1200) and its veil are outside the budget.
- AETHER.ELF has one work budget for all pictures of a page, so one hostile picture starves the later ones.
- Averaging is done on gamma-coded values, so bright thin detail darkens a little. Alpha is weighted correctly.
- The kernel's viewer does not apply EXIF orientation. It did not at 48f9cd707 either.
- QUEUE.md:630 (5) says a lossless WebP holds all its pixels; the code holds 5 MiB (PC/webp.rs:808, :903).

## Good pictures still refused, per arch (by arithmetic)

Room: x86 128 MiB when at least 256 MiB are free, less on a used desktop. aarch64 16 MiB when 32 MiB or more are free.

| picture | x86 | aarch64 | what the person sees |
|---|---|---|---|
| lossy WebP, 12 Mpx, today (10 B a pixel) | needs about 233 of 256 MiB free: likely refused on a used desktop | refused (limit about 1.6 Mpx) | Facet's message window with the reason |
| the same after the merge | shown | refused (limit about 8.5 Mpx; its I420 is 18 MB) | the same |
| JPEG over 16 MiB (108 Mpx) | refused | refused | "too-large(.. bytes, max ..)", which names 64 MiB, not the 16 MiB limit that applied |
| JPEG of 10 to 15 MB | shown | depends on free memory | reason "over budget: memory" |
| PNG over 64 MiB (50 Mpx, 16-bit photo) | refused | refused | too-large |
| GIF 3000 x 2000 | shown | refused (held whole, over 2 Mpx) | "over budget: output" |
| RLE BMP over 2 Mpx | shown to 16 Mpx | refused | the same |
| animated WebP or APNG, 8K (33 Mpx) | refused | refused | the same |
| raw over 67 Mpx mosaic | half develop or embedded preview only | the same, smaller | shown small when a preview exists |

Shown, but smaller: 24 Mpx baseline JPEG 1/4 on both; progressive about 1/3 to 1/4 on x86, 1/8 on aarch64; 48 Mpx progressive 1/8 on x86.
Animations over about 2 Mpx show their first frame only.
**A path for WebP on aarch64:** let vp8_core hand out rows of macroblocks. A key frame needs only the row above and the loop filter's
delay; `Reducer` takes rows already. Then any size fits.

## How each format is made smaller

| format | holds the full size? | filter |
|---|---|---|
| JPEG, one baseline scan | no, one row of MCUs | scaled IDCT, then mean |
| JPEG, progressive or many scans | coefficients, else block means | the same, or 1/8 |
| PNG | no | mean; interlaced: P25 |
| BMP, QOI | no, one row (RLE BMP: yes) | mean |
| WebP lossless | 5 MiB | mean |
| WebP lossy | the I420 planes | mean |
| GIF, APNG, animated WebP | yes | mean |
| SVG | drawn at the size | none needed |

ICC is applied after the reduction. Odd sizes: the last block is averaged over the pixels it has. 16-bit is cut to 8 before the mean.

## The questions asked

- **Allocator (1).** Only a constant, `ROOM` (K/allocator.rs:1351). No lock, interrupt or allocation changed. `heap_free` is the total,
  not the largest block, but the decoders reserve fallibly, so a broken-up heap gives an error, not a halt.
- **Lock order and cores (2).** `apart` uses `worker_cpu(0)`, not `xhci_worker_cpu`, and with two APs that is the service core, which
  smp.rs forbids for tasks that take XHCI_CONTROLLER. I judge it benign: that lock is now held only briefly with interrupts masked,
  and a controller in use answers Busy (K/drivers/xhci/mod.rs:677-694). The wallpaper's probe did the same before. The comment in
  smp.rs is stale; the owner of that rule should say so.
- **"About 6 s" (5).** With a worker core it is the worker's, in Facet, Quick Look, the wallpaper's probe and a folder's facts. It is the
  desktop's in the cases of P23.
- **Budget type (6).** The faults named before are cured: work and bytes are running counts, small allocations are summed and the heap
  is asked each 64 KiB, all allocation is fallible. It is sound. It is not a mechanical swap with budget_core at 1a038686e: that is
  a Copy limit plus a Meter, its `room` means another thing, and a work refusal there is sticky, which would break the retry in
  `each_denom`. For callers I prefer pixel_core's shape, plus budget_core's `stop`, `Account` and `Allowance`.
- **Merge with exec-codecsize (8).** By `git merge-tree`, gneiss_pal's image.rs merges by itself; the edits are in different places and
  both are wanted. Only docs/dev/LEDGER.md conflicts. No user of the removed re-exports was found.
- **Tests (9).** The last edits of qoi.rs do not change its pixels, by reading: the same steps, row by row. cost.rs can change only
  refusals and the scale chosen. So the 409 digests should stand, but they were not run after those edits as far as the commits
  say: run them. The big-picture tests do check content: the 108 Mpx PNG every pixel, the 24 Mpx JPEGs against the mean of the full
  decode. Not covered: interlaced, RLE, raw and 16-bit alpha at reduced sizes, and P21's road.
  thumb_core: its kit reads an MP3 and an M4A under audio_core/tests/vectors (tests/common/mod.rs:24-25), which git holds at neither
  48f9cd707 nor here. So those failures are missing files, not this branch's. They panic; they should say NOT RUN.
- **Registry (10).** 48f9cd707 to here: crate:pixel_core 199302 to 294678; crate:raw_core a new line, 80494; facet.rs 43405 to 45756;
  facet_raw.rs 12574 to 13538; facet_anim.rs 11353 to 12366; appres.rs 22045 to 22743; quicklook.rs 11229 to 12933; attrcols.rs
  14246 to 14725; wallpaper.rs 21769 to 21765; millercols.rs 17374 to 17373. pixel_core's raise is large, and the wall counts its tests.
  New `unsafe`: one read of a static in user-aether and a test allocator; none in the kernel or the cores. No guarded file changed
  (player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs).

## Not read

PC facts.rs, png/encode.rs and steps.rs; svg_core; docsize's and codecsize's reviews; vp8_core beyond its API, limits and buffer sizes;
the older bodies of the kernel files outside the delta and its callers; most of the test kits; the first half of sites.txt. The
builder's own measurements were not repeated.
