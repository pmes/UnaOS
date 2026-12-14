# RENDERGUARD (SR1400) + SOURCEINDEX-ONE (SR1401) + RENDERGUARD-PTS (SR1402) — what was built

The design as sent is `design-as-sent.md` (one page, the measurement first). MEASURE: PASS came with ONE CHANGE (the limit)
and answers; this records what changed from the page.

## The PASS's change: two limits, not one
- `render::MAX_SOURCE_SIDE` = 65536: the largest side any decoder in the tree states (av1/vp9 by syntax, pixel_core and
  raw_core by MAX_DIM). Above it: a lie or a corrupt header, `Error::Size` naming the reel (facts at `Renderer::new`, each
  picture at the pull, a sequence file).
- `render::MAX_RASTER_SIDE` = 16384: what the renderer makes (the programme raster, `Options::raster`, a title card, a
  fit's output; h264enc_core writes no larger).
- A source picture between the two is admitted. Its conversion: `Dims::len` in u64 (65536^2 x 4 = 2^34), converted to usize
  checked, asked of the caller's budget (`Error::Room { what: "picture", need, free }`), then `try_reserve_exact` (the
  allocator refusing: `Error::Room` with `free` 0) — never an abort.
- A programme raster from a reel's own size is that size fitted under 16384 keeping its aspect (`guard::raster_of_reel`):
  a panorama opens. An Adopt frame above 16384 is fitted as Letterbox (no frame handed on is larger than the raster limit).
- THE HOST (Budget::UNBOUNDED) and a 65536 x 65536 still: `own`'s budget ask never refuses; the conversion's
  `try_reserve_exact(2^34)` is the allocator's answer: on a machine that cannot map 16 GiB it fails and the person reads
  "decode: room: picture need=17179869184 free=0" (`from_core`'s Room arm); under Linux overcommit the reserve can succeed
  and the conversion then writes 16 GiB (the decoder already made such a picture: the source's own memory is the bound).
  Tested at no cost: a test-only cap in `guard::rgba_buf` answers as a refusing allocator (lies.rs `..._huge_picture_...`).

## The answers
(a) a picture other than its facts is a size switch: admitted (tested). (b) facts (0, 0) stay "none stated"; one zero
side refused (tested). (c) `Options::raster` with a zero side: `Error::Size { src: None, .. }`; `None` the only none
(tested). (d) cost estimates saturate (tested, both straight and reversed). (e) zero-fill first: measured (zerofill.txt);
RGBA-INTO-COUNT owed either way.

## What carries the bound
`render/guard.rs`: `Dims` (built only by `Dims::source` / `Dims::raster`), `rgba_buf`, `raster_of_reel`, `planes_cover`.
`Held::Src` keeps the `Dims` checked at pull (the source's `size()` is asked once). `Shot::rgba_of` builds a title card or
sequence file only with its size checked and its bytes exactly `w * h * 4`.

## Products touched (file:line at c14639468 -> what now)
render.rs:325 black (the raster is checked first: <= 2^30) · video.rs:39 Run::held (saturating) · video.rs:81 fit_pic's
source conversion (`rgba_buf`) · video.rs:117 Runs::held (saturating) · video.rs:140 Shot::rgba (`rgba_buf`) ·
video.rs:170 Cx::raster (bounded: comment) · video.rs:189 pic_bytes fallback (bounded) · video.rs:200 / 221 / 500
raster + pic_bytes (saturating_add) · video.rs:236 a mix's black (bounded) · video.rs:259 stack need (saturating fold) ·
video.rs:448-449 the grade rect (inside the checked raster: comment) · sound.rs:92-93 CHUNK * ch (bounded: comment) ·
sound.rs:115 the read's slice (`Error::Count` before it) · seq.rs:32 (`Shot::rgba_of`) · video.rs:290 the title card
(`Shot::rgba_of`) · video.rs:510 planes (`guard::planes_cover`). budget.rs already saturating. view.rs:255 (outside
render*.rs, not edited) is reached only with checked sides.

## Beyond the page (needed to compile)
`export_core/src/drive.rs`: `DriveFail`'s Display matches `render::Error` exhaustively (my design's grep looked for
`E::` and missed its `R::` alias): the two variants worded as the export's sentences and pinned
(`renderguard_drive_words_name_the_reel`). The host's `from_core` arms were granted by the PASS.

## SR1402 RENDERGUARD-PTS (added to the arc by the seat)
- Audio (`render/sound.rs`): `samples()` takes its product in i128 and saturates into i64; `pts - origin` saturating.
  A block whose pts lies past the sample asked for waits (`Aud::pend`) and only the silence up to that sample is laid:
  every ask is inside the run the schedule plays, so a block past the run is the run's end (a pts of i64::MAX: silence
  to the run's end, no hole grown to it). The first block seats the buffer at `min(pts, want)`. A block before the
  buffered end has its covered frames dropped (i64::MIN: the whole block). `seat`'s distances saturate. An honest gap
  is byte for byte today's (pinned). Preroll's `t_ns - pre` saturating (pre < 2^32 x 10^9 < 2^63).
- Video (`render/video.rs`): a picture's time on its run's clock is `rel(pts, origin)`: saturating and clamped to
  +-2^62 ns, so the pick's and the schedule's `+- tol` (schedule.rs back_step, not edited) never overflow. THE PICK'S
  RULE for a lying pts: a picture whose time goes backwards (before the target) is decoded unseen and becomes the held
  one; a jump forward (i64::MAX) holds the last picture shown to the run's end.
