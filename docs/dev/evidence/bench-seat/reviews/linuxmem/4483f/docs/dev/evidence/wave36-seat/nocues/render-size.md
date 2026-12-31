# RENDER-SIZE-FROM-PICTURE (LEDGER SR1538): a track that states no size plays at its bitstream's size

MEASURE: PASS (design.md "SR1537 PLAYER-OWED" item 3, recommended: a playable file refused). Wrong before: a video track
stating 0 x 0 over a codec a real decoder takes gave the renderer no size: measured on the fixture below with the fix
removed, the Player opened and showed 0 of its 25 pictures (logs/sr1538-gored-facts-stated-only.txt).

## As built (handlers/stria nle/engine.rs, named tail block; nle/mod.rs one Media field)

- `Host::facts`: a video track stating 0 x 0 takes `Media::picture_size` (a run from the reel's start, its first decoded
  picture's size), only when a REAL decoder takes the track (the stand-in keeps its own size rule, PLAYERFACE SR1454);
  kept on the reel once found (`OnceLock`), a miss asked again (a cue-less reel not walked there yet). The Player and the
  editor read the same facts.
- Hostile size: `picture_side_bound` takes a side in 1..=16,384 (`PICTURE_SIDE_MAX`, h264_core ps.rs's own refusal:
  "picture larger than 16384 samples on a side"); anything else sizes nothing (the refusal stays the renderer's NoSize).

## Tests (tests/render_size.rs; the fixture is made in the test, nothing fetched)

The test pattern at 160 x 120 through the in-tree H.264 export, its avcC and samples written by demux_core's build into a
Matroska `V_MPEG4/ISO/AVC` track with PixelWidth / PixelHeight 0 (asserted 0 x 0 after a parse): the Player shows all 25
pictures at 160 x 120; the editor renders it at 160 x 120. The bound pinned: 16,384 x 16,384 kept; 16,385, u32::MAX and 0
size nothing. Go-red: the facts reading the stated size only (0 pictures shown: red; restored identical).

`MediaInfo` width / height stay what the track states (0 x 0): the open line reads the container; owed if a person needs
the bitstream's size there.

Rows: BP-handlers-4, BP-handlers-6, BP-handlers-14 kept (no core touched).
