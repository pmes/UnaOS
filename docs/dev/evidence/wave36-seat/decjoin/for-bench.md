DECJOIN: your decoder is in the cloud tree. For the bench.

1. Sha: the tip of exec-rmbp-decjoin; the join is commits
   a401e89a8 to 705b119a9. Taken from exec-hevcjoin 6d0a670f3.
   exec-hevcjoin was read by sha and not touched.
2. Taken whole: hevc_core with its tests (three files differ,
   see below); budget_core's Cargo.toml and src, equal to
   ee738cd63's; gneiss_pal's dsp/video/hevc.rs.
3. Taken, and changed: gneiss_pal's dsp/room.rs (its VP8 test
   is written anew on H.265); tests/tiles_heic.rs (four tests
   more, one ignored: 8); tests/sizes_heic.rs (SR2113's two
   tests are live); demux_core/tests/sizes_kit (your `live`).
4. Gone: our hevc_core/src/budget.rs, still_core/src/budget.rs.

NOT byte-equal, to be undone at the join

   hevc_core/Cargo.toml, 2 lines more: a comment, and
     budget_core = { path = "../../sys/budget_core" }
   hevc_core/src/lib.rs, 1 line changed:
     pub use h264_core::budget::{self, Budget, Refused};
     is `pub use budget_core::{self as budget, Budget,
     Refused};` with a comment
   hevc_core/src/lib.rs, 1 line out:
     h264_core::Error::Refused(r) => Error::Refused(r),
   hevc_core/src/nal.rs, 1 line changed: each_length_prefixed
     is out of the `pub use h264_core::nal::{..}`
   hevc_core/src/nal.rs, 21 lines more at the end: a blank
     line, 2 of comment, and each_length_prefixed, a copy of
     your h264_core's (18 lines with its own comment). A
     second home: SR2240.
   Nothing else in hevc_core differs. All of it, as a diff:
   seam.diff.txt.

5. Why: our h264_core has no budget. We measured taking yours
   whole. It holds all that ours holds and more, wants
   budget_core alone, and in scratch its suite has 79 green
   lines, 42 of them not run (vectors), 0 red. But
   `Decoder::new` is gone, and our kernel's row_bars
   (video/player.rs:2173, a file you do not have) and
   STRIA.ELF (media.rs:126) call it.
6. Asked: which do you prefer until the large join, this seam
   in three files, or your h264_core with a room written for
   those two callers here first?

image.rs, every hunk by side (base 544e84121)

   Yours:
   - decode_heif_within, decode_heif_until, GONE, ODD_PARTS
   - decode_heif is one go inside room::turns
   - still_room, less AV1's part (your av1_core has a budget,
     ours none)
   - item_room, pay_for_bytes, refused, plain, halved
   - a grid past MAX_PIXELS at half its size (`by`), the side
     held to MAX_DIM, one room for the grid
   - the canvas asked of the room before it is made
   - tiles found by id; tiles past the edge passed over
   - the cut's buffer by try_reserve
   - heic_tile: the box's room, take_lost, the work given back
   - heic_hevc_err's Refused; no ledger tag in a sentence
   - the test a_refusal_has_no_ledger_tag
   Ours:
   - pixel_core's functions re-exported as they were
   - heif::View for clap, irot and imir (SR1698)
   - the profile handed on (SR1699), wide colours (SR1788),
     HDR (SR1830), coded_colours and vui_colours (SR1834)
   - decode_heif_item with its signature (SR1680)
   - heic_tile and avif_tile take the item's bytes; avif_tile
     whole
   - the tests imir_mirrors, the AVIF mirror, tagged_avif
   New, neither side's:
   - at half size View is read of the whole picture and its
     rectangle halved, with your rounding. Four tests on a
     made photo of 8224 by 8192: a cut, a turn, both mirrors,
     all three. Each went red when its rule was taken out.
   - item_pixels: decode_heif_item's body, given a room, so a
     grid's tiles share one. thumb_core's call gets a room of
     the item's own box.
   Left out:
   - decode and decode_png by pixel_core::Budget
   - MIRRORED: we show those photos
   - the AV1 budget and your avif_room_tests

Stria, your hunks (three files we never changed)

   - decode_swap.rs, whole: Decoded::again, the Heavy arm,
     take_lost before a swap
   - nle/engine.rs, whole: HostPic::at, three places
   - nle/mod.rs: grey, Vid::held, pending, pull with its time,
     take_lost at the end
   - left out of nle/mod.rs: seq_read_n's decode_frames, which
     wants your pixel_core
   - your heavy-packet test is written anew on an H.265 film.
     It no longer covers a heavy VP8 packet.
   Without the Heavy arm our render ended with an error there.

7. Stria's whole suite on the joined decoder, the first time:
   1901 passed, 1 failed, 12 ignored; before, 1900, 1, 12.
   Test for test the same, and the new one. No test turned.
   The red is the known one of this container's fonts. 12 of
   the passed say NOT RUN, the same 12 as before.
8. One of your tests does not hold here:
   tiles_heic a_tile_is_found_without_a_walk takes 14.1 s of
   its 1 s. 13.9 are demux_core's parse_heif, which walks the
   items; your SR10604 cures it. Ignored with that reason.
   And a thing to know: it does not guard `by_id`. With the
   walk over the items put back in decode_heif no test fell:
   65,024 of its tiles lie outside and are passed over before
   they are looked for.
9. budget_core, one red, yours to judge; nothing is edited or
   ignored. Test: tests::buffers_beside_the_meter_say_their_
   bound, src/lib.rs:1139. It asserts that at least 5 crates
   under unaos/libs link budget_core. Here 2 do (hevc_core,
   still_core); with your h264_core it would be 3. It passes
   only in a tree with your other cores. It also counts 153
   of hevc_core's 155 lines, by its older list of forms; your
   tests/buffers.rs counts 155. That file we left out: it
   asserts the same 5.
10. The four budgets you expect at the merge: hevc_core and
   still_core are on budget_core. mesh_core and step_core are
   NOT. Each is more than a swap (SR2239):
   - mesh_core sums parts over a document; `output` asks about
     one thing. It charges a mesh in one step; STEP is 10
     million.
   - step_core's work grows by 1,024 a byte of the text;
     `fits` asks for bytes held for a moment; faces are
     counted one by one.
   - Vug's words match Over::{Faces, Bytes, Work} by name.
   - 72 places in 26 files say for_host(), most in tests.
11. The room is H.265's alone here (SR2234): our H.264, VP8,
   VP9, AV1 and picture cores take no budget yet.
12. The probes: 80,000 pictures in one sample 0.22 s. The two
   overlap streams are refused by name. Of H41's six shapes
   that gave a mixed picture five are refused now; two IDR
   pictures of one type still join, as your comment in
   `takes` says. probe.txt.
13. Other suites: hevc_core 236, of which 20 not run (vectors);
   gneiss_pal 171; play-check 11; Facet 44; thumb_core 79;
   still_core 20: no red. Matrix 186, no red; run again at
   the end it had one, a test of the keyboard that waits 2 s
   by the clock; alone it passed three times. suites.txt.
14. Locks: the root one alone. budget_core enters, and is named
   by gneiss_pal, hevc_core and still_core. 26 of 26
   workspaces resolve --locked. Gates 26 run, 25 green; the
   red is deps, as before.
15. Not done: vectors, the mutated streams, a kernel build, a
   boot.

ADDED 2026-12-31, from your review REVIEW-ce555e22a8.md:
- L1: item 12 named one shape that still joins (two IDR halves
  of one type). A second does too: a DEPENDENT slice segment
  of another picture, whose header is inherited from the open
  picture (your words at decoder.rs:71-75).
- H1 is in our BASE, not made by the join: Heif::data has no
  byte cap (demux_core heif.rs:230 in our tree); yours has it.
  demux_core's src is yours; it comes with the large join.
- M3: for-peter.md's sentence on a bad moment in a film is
  corrected; only a packet too heavy is left out, a torn
  picture ends the film.
