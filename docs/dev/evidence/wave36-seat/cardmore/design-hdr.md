# cardmore design 4: HEIF-HDR-TONE

## Measured: what Chromium 158.0.8127.36 (headless, an SDR canvas) shows
985 flat patches (every grey, a 9 x 9 x 9 grid) in one lossless 8-bit AVIF, only its `colr` bytes and an added `clli` box changed. One rule gives all of it, in light:
1. Code values to nits: PQ (ST 2084) as it is; HLG by its inverse OETF and the 1.2 system gamma at 1000 nits, on the picture's own luminance weights.
2. To BT.2020; the largest channel, as a multiple of 203 nits, picks ONE gain for all three.
3. The gain: up to 203 nits a straight line that puts 203 at y; from there a curve to full at the peak; above it, full. The peak is `clli`'s MaxCLL, 1000 where there is none (or 0). y = 1 - 0.5 min(stops of the peak above 203 / stops of 1000 above 203, 1): one half at 1000 and more. A peak of 203 or less: no curve, only a cut.
4. To sRGB. `mdcv` changes nothing.

Against it, the rule computed apart (evidence hdr.txt): PQ and HLG, primaries 1, 9, 12: at most 0.8 of 255. Peaks 250 to 10,000: at most 0.9. Peaks 100 and 203: at most 2.2.
Today such photos are shown as decoded: up to 127 of 255 off on greys alone (128 in PQ is 132 in Chromium, 192 is 255).

## Design
ALIGN: (a) Facet = Images; Matrix's thumbnails. (b) BP-shape-2 / BP-handlers-4 / R104: the rule is ONE function in `icc_core` (no_std), called by thumb_core (the thumbnail on both faces) and gneiss_pal `decode_heif` (Facet, Aether), the two places that call `code_points_to_srgb` today. (c) kept: BP-shape-2, -10, BP-handlers-4. (d) LAWS 3, 5.
1. icc_core, one function and nothing else public: `hdr_to_srgb(primaries, transfer, max_cll: Option<u16>, rgba: &mut [u8]) -> bool`: false and untouched where the transfer is not 16 or 18 or the primaries are not read. It uses `display::colorants`, libm and tables built per call; alpha untouched. Bytes of the crate before and after reported.
2. demux_core `heif::Item` gains `max_cll: Option<u16>` from the `clli` property it steps over today (the same box its MP4 side reads).
3. thumb_core `upright` and gneiss_pal `decode_heif`: where no profile states the colours, `hdr_to_srgb` first, else `code_points_to_srgb` as now. `store::RULE` goes to 2, so a picture kept under the old rule is made again.

Bound held by tests: 3 of 255 against Chromium's own figures (greys, colours, both transfers, three primaries, peaks none / 250 / 400 / 600 / 4000).
Left, stated: our decoders hand over 8 bits, so a 10-bit photo is rounded before the curve; I measure what that costs against Chromium on a 10-bit file and report it, and do not change the decoders here (owed HEIF-HDR-10BIT). A phone's gain-map photo (an SDR picture with a map beside it) is not PQ or HLG and is shown as its SDR picture, as today.
Pins: no Facet or Aether test holds a PQ or HLG photo that I found by name; if one moves I stop and tell you old and new.
Kernel: icc_core is linked by the kernel under `facet` and `dicc`; nothing there calls the new function.
