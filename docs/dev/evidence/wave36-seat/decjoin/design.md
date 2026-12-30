# DECJOIN design (6d0a670f3's hevc_core into 671d52ace)

ALIGN: Stria (CODEX A/V) and Facet (Images); seam shared-core. The capability stays in ONE no_std core, hevc_core. Callers:
gneiss_pal (host Stria, Facet, Matrix, Aether) and play-check; no ring-3 ELF and no kernel links hevc_core today (only the root
Cargo.lock has it), so nothing moves there. Kept: BP-shape-2, -10, BP-handlers-4. LAWS 3 (branches, merges), 5.

STOP, the exact need (measured in scratch by building). As it is, 6d0a670f3's hevc_core does not build on our h264_core. Three things:
1. `h264_core::budget` (a re-export of budget_core); 2. `h264_core::Error::Refused`; 3. `h264_core::nal::each_length_prefixed`.
Proposed: h264_core is NOT touched. hevc_core gets a seam of three hunks: `pub use budget_core::{self as budget, ..}` and budget_core
in [dependencies]; the `Refused` arm of From<h264_core::Error> left out; each_length_prefixed, 19 lines, in hevc_core/src/nal.rs. When
the bench's h264_core comes, take their two files back. With it, in scratch: hevc_core 236 green lines (20 of them NOT RUN), 0 red.

(a) From 6d0a670f3 by checkout: hevc_core whole. budget_core Cargo.toml + src (blob-equal to ee738cd63's). Its tests/buffers.rs is
left out: it wants 5 crates that link it, we have one. (src has an older copy of that test: 1 red here for the same reason, frozen,
named as known.) demux_core/tests/sizes_kit/mod.rs (5 lines, a test file; sizes_hevc.rs calls its `live`). gneiss_pal: dsp/room.rs
(its one vp8_core test asks a budgeted VP8 decoder: rewritten on HEVC), tests/tiles_heic.rs, tests/sizes_heic.rs. Goes: hevc_core/src/budget.rs.
(b) gneiss_pal hevc.rs: theirs. video.rs: ours + `Heavy`, `over`, `take_lost`. mod.rs: + room. h264/av1/vp8/vp9.rs: OURS, unchanged:
theirs need budgets our cores do not have. So only HEVC draws on the one room; ledger row.
image.rs, three ways, base 544e84121 (git merge-base; both sides descend from its file):
 theirs: decode_heif_within / _until, GONE, one go in room::turns; still_room (HEVC's work alone), item_room, pay_for_bytes, refused,
  plain; the canvas asked of the room; tiles past the edge not decoded (cures SR2113); tiles found by id; a grid past 64 Mpx at half
  its size; heic_tile's take_lost and work; the ledger-tag test.
 ours: View (clap, irot, imir), icc, wide colours, HDR, coded_colours, vui_colours, decode_heif_item (same signature; its room is
  still_room of the item's box), heic_tile/avif_tile taking `data`, imir_mirrors, tagged_avif.
 by hand: a grid at half size: View::of the full size, then its rectangle halved (their rounding).
 left: pixel_core::Budget decode/decode_png; MIRRORED (we show those); the AV1 budget and avif_room_tests (our av1_core has none):
  AVIF stays as today, but the canvas, the tile count and the bytes copied are asked.
(c) callers: gneiss_pal hevc.rs hvcc_ptl and test: for_host_of(64 << 20). HevcDecoder::new states room::host(). play-check, two test
 lines: for_host_of(64 << 20). thumb_core, matrix, aether: no change. facet: OutOfMemory and "too much work" become sentences
 (2 lines). STRIA must change: a packet past its share is DecodeError::Heavy, which our DecodeSwap would end the film on. So their
 decode_swap.rs, nle/mod.rs and nle/engine.rs hunks (we never touched the files), without the pixel_core one; their VP8 test
 rewritten on an HEVC film. for_host() exists only under budget_core's `std`.
(d) still_core: Budget only, no meter; mechanical (max_pixels -> max_output, its room a named fn): one commit after the green.
 mesh_core and step_core: more than a swap (parts summed over a document, work bought by the text, `fits`, words matched on Over in
 vugface_core, STEP on each charge): LEFT, one ledger row.
(e) root Cargo.lock only: + package budget_core; + its edge in hevc_core and gneiss_pal (and still_core in its own later commit).
(f) 1 budget_core, member, manifests; 2 the lock; 3 hevc_core (gneiss_pal does not build here); 4 gneiss_pal and play-check: builds
 again; 5 stria, facet; 6 still_core and 7 its lock line; 8 ledger, sheet, notes. Evidence commits between.
(g) as the brief, before and after for stria, facet, matrix, thumb_core, gneiss_pal, play-check. MEASURE wanted: PASS or FAIL on the
 seam in hevc_core, on Stria's three files, and on (d).
