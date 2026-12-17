# PNG-ENCODED-LEN-BOUND (SR1478): `PngEncoder::encoded_len` was documented as a bound and was not one

Found by STRIAEXPORT-FIT's measure (SR1459): SHOTZIP writes ONE fixed-Huffman block, where a literal 144..=255 costs 9
bits, so its output can exceed the old STORED writer's size that `encoded_len` returned. The worst RGB picture,
streamed through `PngEncoder::new` exactly as the kernel streams it, writes 258,888 B at 320x240 against the old
figure's 230,723 B (+12.2%).

## MEASURE: every caller (searched across the whole tree and at a764e87ca)

`git grep encoded_len` at a764e87ca and at this base finds exactly two callers. unafs's `codec::encoded_len` is an
unrelated function.

1. **unaos/libs/media/pixel_core/src/png/encode.rs:297** (`PngEncoder::with_bpp`, the constructor behind `new`,
   `new_rgba` and `zlib_compress`).
   - What it did with the number: a REFUSAL THRESHOLD only. `None` gave `EmptyImage` or `TooLarge`, a zlib stream over
     0x7FFF_FFFF gave `TooLarge`, and then `let _ = total;`. Nothing is reserved by it; the encoder's memory is
     constant.
   - What happened when the real output exceeded it: the threshold was the stored size of an RGB picture, for EVERY
     bpp. An RGBA picture (`new_rgba`, 4 bytes a pixel) was judged by the 3-byte figure, so the encoder took pictures
     whose worst-case stream is above the chunk length's signed limit.
     - RGB edge: old about 1x536.8M, now 1x477,218,586.
     - RGBA edge: was the RGB figure, now 1x381,774,869.

     No such picture is reachable from any face here (the largest is a 2880x1800 panel). No panic, truncation or
     wrong file results: the stream's positions are u32 and the chunk lengths are written from the real bytes.
2. **unaos/crates/kernel/src/video/prtscr.rs:1228** (at a764e87ca and unchanged at this base; the kernel links the
   encoder through `video/png.rs`: `pub use pixel_core::png::encode::*`).
   `let need = PngEncoder::encoded_len(width, height).unwrap_or(0);` is used:
   - as the start witness line `:: PRTSCR: <name> WxH ... stored-size bound <need> ...` (a figure the bench reads);
   - as `Job::need`, read by the progress line `:: PRTSCR: slice n=<k> bytes=<done>/<need> ::` (a progress figure);
   - in `Refusal::Encode(e, w, h, need)`, whose sentence is "screenshot: encoder declined (<e>) for WxH (<need> bytes)"
     plus the witness line "... needing <need> bytes — capture skipped" (a sentence a person reads);
   - in `Refusal::Vanished(.., done, need)`, whose sentence is "screenshot: <name>: volume vanished mid-capture at
     <done>/<need> bytes" (a sentence a person reads).

   What happened when the real output exceeded it: the progress line and the Vanished sentence could read
   done > need (more than 100%). Nothing is reserved, refused or truncated by it: the stream writes the real bytes.
   No panic and no bad file, but wrong figures, and the start line called the number a bound.

## ONE place (the fix)

`encoded_len(w, h)` now IS the bound: `encoded_bound(w, h, 3)` (`PngEncoder::new` is the RGB writer the kernel
calls), and `None` where the encoder refuses (TooLarge). No caller wants an estimate: the kernel's figures are a
ceiling for progress and for "how big"; the constructor's is a refusal threshold. `with_bpp` reads the same zlib bound
at ITS bpp. One rule (`zlib_bound`), two entries: `encoded_len` for the RGB writer, and `encoded_bound` at any bpp.

## What a kernel line now sees (for the bench; the kernel is not edited)

The `need` figure on the PRTSCR start line, on the slice progress lines and in the Encode / Vanished sentences is
12.5% larger, and `done` never exceeds it:

| panel | old figure | new figure |
|---|---|---|
| 2880x1800 (rMBP) | 15,555,053 | 17,501,282 |
| 2560x1600 | 12,290,603 | 13,828,385 |
| 1920x1200 (Pi bench) | 6,913,793 | 7,778,831 |
| 1280x800 | 3,073,098 | 3,457,589 |
| 640x480 (QEMU raspi4b) | 922,218 | 1,037,585 |

The start line still SAYS "stored-size bound". That label is the kernel's text and is now a misnomer (the number is
the true bound). Owed: PRTSCR-NEED-WORDS, for the kernel's own arc. A bench grep pinned to the old number at a panel
size would move. No refusal threshold a screenshot can reach changes.

## Pins moved

None outside the new tests. The encoder's output bytes are unchanged (pixel_core's KATs, oracle digests and PNG KATs
are all green), and no test pinned `encoded_len`'s value or the TooLarge edge.
