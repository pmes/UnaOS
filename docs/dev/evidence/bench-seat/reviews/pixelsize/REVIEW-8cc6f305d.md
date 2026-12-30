# Review of exec-pixelsize 8cc6f305d (delta 48f9cd707..8cc6f305d)

Independent, read only, BY READING. No build and no test was run by the reviewer. Every time below is an ESTIMATE.
Paths are at 8cc6f305d. K = unaos/crates/kernel/src, PC = unaos/libs/media/pixel_core, RC = unaos/libs/media/raw_core.

## Verdict

**8cc6f305d may be merged into the tree that boots on real hardware.** At every site read it is at least as strict as the
base, and I found no new way for it to take the kernel down. It does not make pictures safe in the kernel: P1 hangs the
desktop from a folder listing, and P2 can still end the kernel. Both are older than this delta. Cure them next, and correct the
ledger sentence that the rest of the kernel keeps a quarter of the heap (P2, P4, P5 are the cases where it does not).

## Findings

### P1. HIGH, older than the delta, not cured by it. A small TIFF hangs the desktop, from a folder listing.
RC/src/tiff.rs:317-323 and RC/src/exif.rs:41-52. `raw_core` IS linked by the kernel, through pixel_core
(K/fs/attrfacts.rs:504, K/video/facet_raw.rs:116). The cloud's note says it is not; so SR2067 is a kernel matter too.
- Every MAKE or MODEL entry of IFD0 calls `r.ascii(e)` again, which walks the whole string and builds a `String`.
- Every EXIF_IFD entry of IFD0 calls `exif::read` again on the same IFD; every LENS_MODEL entry there walks its string again.
- No count, no "seen" list and no work limit covers either. MAX_IFDS covers only the outer walk.

Input: a TIFF of 256 KiB. IFD0 has 5,000 entries 0x8769, all naming one EXIF IFD. That IFD has 5,000 entries 42036
(ASCII), all naming one 130 KB run of 'A'. 5,000 x 5,000 x 130,000 = 3 x 10^12 steps: an hour or more.
Roads: Facet's open (`info_of` reads a 256 KiB head) and Quarry's columns (attrfacts.rs:217 reads up to 4 MiB,
:111 calls `raw_facts`; by attrcols.rs:19 a few files a pass). For the second, showing the folder should be enough, if the
file is typed as a raw; I did not follow the typing rule to its end.
Cure: first entry of a tag wins; one EXIF IFD per file; `ascii` cut at a few hundred bytes.
Also here, from the cloud's SR2067: a 47-byte CR2 decoded on zeros to 65,535 x 8,191 (RC/src/decode.rs:108-131 gives zeros
after the end of the data). `facet_raw` streams rows, so in the kernel this costs time and not that memory.

### P2. MEDIUM to HIGH, older order, budget does not cover it. Two animations are held at once.
K/video/facet.rs:1433: `anim::probe` reads the new file and builds the new stream BEFORE `close()` frees the old one. The
stream on show keeps its canvas and file for as long as its window is open. Each may take 3/4 of what is free when it opens.
Input: two GIFs of a few dozen bytes, each with a logical screen sized to just fit, opened one after the other.
Free heap: x86 256 -> 64 -> 16 MiB; aarch64 48 -> 12 -> 3 MiB (starting from an empty heap; really less).
Any infallible allocation in the kernel that finds no run then goes to `handle_alloc_error` and stops the machine.
After the swap one animation still holds 3/4 while it is open, so 12 MiB is all an aarch64 desktop has left.
The plain picture road (:1438) also decodes before `close()`, but its large buffers are gone after the reduction.
Cure: free the old stream before the probe, as the PNG road does, and use the figure under "The budget figure".

### P3. MEDIUM. AETHER.ELF holds two pages' pictures at once: 64 MiB of a 64 MiB window.
unaos/crates/user-aether/src/main.rs:500 and :1146-1178, style.rs:272-275. `old.free()` frees the old page's arena, not its
bitmaps. Those stay in `style::IMAGES` until `set_images`, which runs after every new picture is decoded. `room` starts at
the full 32 MiB for each page and does not count them.
Input: a page with about 31 MiB of decoded pictures, then reload, or a link to another such page.
A decode that finds no room is only a failed picture. The next fetch, or any other infallible allocation, ends the program.
Cure: `set_images` with an empty map before the loop.
Otherwise the page's sum is held: `max_bytes` falls by each kept picture. `max_pixels` does not fall, but 4 bytes a pixel
implies it. Largest single picture: about 4.8 Mpx JPEG 4:2:0, 4 Mpx RGBA PNG, 3.3 Mpx lossy WebP. So a normal 12 Mpx phone
photograph is refused. The person sees the alternative text as for a broken picture, and is not told that it was too large.

### P4. MEDIUM. A WebP's colour profile is outside the budget.
PC/src/webp.rs:64 and :1033-1046, PC/src/anim.rs:87. Up to 8 MiB of ICCP is copied and never counted, and it is held during
the picture's own peak. Input: on aarch64 with 30 MiB free, a WebP that just fits 22.5 MiB, with an 8 MiB ICCP chunk: almost
nothing is left. PNG's profile is counted and cut at 1 MiB. Cure: the same here.

### P5. MEDIUM, only in images built with UNAOS_SVG=1. The budget inside an SVG ignores the heap.
PC/src/svg.rs:16: `NESTED` is a fixed 192 MiB. aarch64's whole heap is 48 MiB. An SVG that embeds a PNG whose size just fits
the free heap takes all of it. The queue row names svg_core's own work, not this figure. Cure: pass the caller's budget in.

### P6. MEDIUM. An animation can starve the desktop for as long as it is open.
K/video/facet_anim.rs, `tick`: a frame is decoded and the WHOLE canvas is box-reduced under ANIM and VIEW, with no limit on
work a step. Input: an APNG of 3 frames, 4000 x 4000 of zeros, delay 20 ms (some tens of KB). About 0.6 s a step, repeated
without end. The budget admits it. Cure: a pixel limit for an animation's canvas, far below the one for a still picture.

### P7. LOW to MEDIUM. The worst single decode is seconds, on the render pass.
Bounded, no longer endless. Estimates at the x86 budget edge: progressive JPEG refinement 3-6 s; empty dynamic DEFLATE
blocks (four allocations for about 12 bytes, 16 MiB of them) several seconds; the ICC pass over the full picture BEFORE the
reduction (K/video/facet.rs:1586), about a second or more by integer runs. Only the last is proportional to output, and it would be
far cheaper after the reduction, though rounding would change.

### P8. LOW to MEDIUM. 32 KiB may cross a 64 KiB stack.
PC/src/inflate.rs:265: `Box::new([0u8; 32768])`. Whether the array is first built on the stack depends on the optimiser; it
cannot be decided by reading. It is also infallible. Older than the delta, but the GIF table was moved off the stack
for this very reason. Cure: a fallible `filled` vector, as elsewhere.

### P9. LOW. `heap_free()` is sampled once and is a total, not the largest run.
Two decodes at the same time (wallpaper, Facet, camera) are each given 3/4 of the same room. Fragmentation is harmless where
the allocation is fallible. vp8_core's buffers are not fallible (webp.rs:365-366; the builder says so).

### P10. LOW. Good animations are now refused on the host.
PC/src/budget.rs `DEFAULT` (2^27 pixels over ALL frames). handlers/facet/src/source.rs:235 uses the plain `decode`, which
makes every frame. A good 480x270 GIF of more than 1,035 frames, or 640x480 of more than 436, opened before if memory allowed
and now says too large. vessels/vug-view, tools/photo and timeline_core call the same function. Cure: stream them.

### P11. LOW. Some red tests are red by a clock.
docs/dev/evidence/pixelsize/red.txt: 9 of the 19 fail as HANG after a wall-clock limit (2 s; one 4 s, one 10 s). A slow or
loaded host can make good code red. A much faster host could pass old code in the shortest of them. One of the nine also
asserts TooLarge. The other ten fail by assertion, panic or a capped allocator, which is sound. The mutation test in
tests/budget.rs uses a 2 s clock too. No test runs on a 64 KiB stack.

## The budget figure
"3/4 of free heap, at most 192 / 36 MiB" is safe only for a single short decode with nothing else asking. A fraction leaves
less each time it is used; a fixed floor does not. Proposed, a judgement and not a measurement:
- x86: min(free/2, free - 64 MiB), at most 128 MiB.
- aarch64: min(free/2, free - 16 MiB), at most 16 MiB.

Reason: the kernel still asks lazily for stage pools (8 x 4 MiB) and window surfaces (about 20 MiB at 2880x1800, 9 MiB at
1920x1200). Cost: 16 MiB on aarch64 refuses pictures over about 2.4 Mpx JPEG 4:2:0, so scaled JPEG decoding matters there.
Inside one decode, the budget is asked before each large file-sized allocation I read, and the parts are summed, except P4, P5
and small tables (Huffman tables, inflate's window).

## Good pictures
- No change seen in rounding, colour, alpha, orientation or animation timing. The builder's digests over tracked pictures
  (tests/shipped_pictures.rs) are the right evidence for this; I did not run them.
- JPEG scan cut short but followed by a marker: before, the missing blocks were decoded from zero bits (a smear). Now they
  stay flat, and progressive files keep the earlier scans. This is better. A file that ends inside a scan is
  `Truncated`, before and after (PC/src/jpeg.rs:796-798).
- PNG whose stream is longer than the picture: accepted at its cap, without the Adler check. An iCCP over 1 MiB is dropped.

## Callers
Each kernel change is the budget argument only. No lock moved; errors leave by the same paths; no leak or half-drawn window was
added in what I read. uvc.rs changed because each camera frame used the plain `decode_jpeg`; `decode_jpeg_on` gives it the
heap's budget. user-aether also moved to the first frame only, which is the one it draws.

## Registry and guarded files
- kernelwall.registry: exactly five `raise` lines changed, same form. 43405+67=43472, 11353+67=11420, 12574+67=12641,
  22045+67=22112, 199302+34877=234179: the sums agree. Not compared with a built image.
- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: not in the diff.

## Looked for and not found
Index panics, division by zero or unbounded recursion in JPEG, GIF, PNG/APNG, VP8L, ALPH, BMP, QOI, facts and inflate; large
file-driven stack frames other than P8. ICO, arithmetic JPEG and 12-bit JPEG are refused or absent.

## Not read
- facet_raw.rs after line 200; facet.rs outside its open, decode, close and ICC parts; wallpaper.rs beyond its calls.
- vp8_core bool_decoder, predict, idct, loopfilter, tables, yuv and `read_block`.
- raw_core wb, matrix, demosaic, synth, the start of cr2, the end of nef, and decode.rs after line 330.
- svg_core; icc_core except `apply_rgba`; yuv_core `to_rgba`; png/encode.rs.
- Tests: scaled_tests.rs, the ends of budget.rs and shipped_pictures.rs.
- AETHER.ELF's allocator (that a failed allocation ends the program is the source comment's statement).
- The old versions of webp, png, anim and scaled were not compared line by line with the new ones.
