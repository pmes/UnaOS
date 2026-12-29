# SIZEREAD: a number of the file that sizes a buffer, a loop, an index or a sum

A read of the media and file readers at 042fd5a6d for the shape of the bench's B15 and B16, with tests. No product code is changed.
Every fault below is an ignored test naming its row. A test builds the file from bytes and reads it in a child process under a memory
ceiling and a clock (`unaos/libs/media/demux_core/tests/sizes_kit/mod.rs`), so an abort or a hang is a red line and nothing else.

Run: `cargo test -p demux_core --test sizes_demux -- --ignored`. Red as committed: `demux-red-dev.txt` (13 of 13). With overflow checks off
and opt-level 3, which is how the kernel and the ring-3 programs are built (`--release`): `demux-red-release-like.txt` (12 of 13, the clap
product alone wraps quietly). "HANG" means stopped at 10 s; how long it would have run was not measured. No kernel was run: what a program
reaches is read from the source.

## demux_core

Places are under `unaos/libs/media/demux_core/src/`. "File" is the size the test builds, not a proven minimum.

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2060 | mime.rs:125, sliced at :131-132 | 64-bit box size | 32 B | 16 MiB | panic, release too | a_box_size_that_wraps_is_not_a_slice |
| SR2061 | mp4.rs:964-1004 | trun sample_count | 256 B | 256 MiB | abort, asked 560,000,000 B | a_run_of_ten_million_empty_samples_is_refused |
| SR2061 | fragment.rs:150 (`frames_of`), mkv.rs:381 | ContentCompSettings, copied per lace | 276,310 B | 256 MiB | abort | a_stripped_prefix_is_not_multiplied_by_empty_laces |
| SR2061 | mp4.rs:1354-1362 (`qt_chapters`) | stsz count, stco offsets | 145,897 B | 256 MiB | abort | chapters_over_the_same_bytes_are_bounded |
| SR2062 | heif.rs:411-419 | iloc extent_count at offset and length size 0 | 52,144 B | 256 MiB | abort | extents_that_take_no_bytes_are_bounded |
| SR2062 | heif.rs:248-251 | iloc extents, each the whole file | 65,698 B | 256 MiB | abort | an_item_is_not_the_file_65535_times |
| SR2062 | heif.rs:527 | ipma associations | 5,226,466 B | 64 MiB | hang | a_property_is_not_copied_per_association |
| SR2063 | mp4.rs:770 | stsc count by stco count | 6,400,208 B | 64 MiB | hang | a_chunk_does_not_search_every_run |
| SR2063 | mkv.rs:497 | TrackEntry count by BlockGroup count | 2,600,062 B | 256 MiB | hang | a_block_group_does_not_list_every_track |
| SR2063 | wav.rs:96, :180 | ds64 table by chunk count | 3,000,048 B | 64 MiB | hang | a_ds64_table_is_not_read_per_chunk |
| SR2064 | vtt.rs:69 | cue hours | 29 B | 16 MiB | panic in dev, a wrong time in release | a_cue_of_endless_hours_is_not_a_time |
| SR2064 | fragment.rs:466 (also :678, :690, :722, :774, read, not tested) | Cluster Timestamp | 155 B | 16 MiB | panic in dev, a range that ends before it starts in release | a_frame_at_the_end_of_time_has_an_end |
| SR2064 | heif.rs:91 | clap offset denominator | (direct call) | 16 MiB | panic in dev only | a_clap_of_a_large_denominator_is_refused |

### SR2060: the 32 bytes, and the road into the kernel

```
00000010 66747970 69736f6d 00000000    size 16, ftyp, isom
00000001 6d6f6f76 ffffffff fffffff0    size 1 (64-bit size follows), moov, 2^64 - 16
```

At p = 16, `p + size` is 2^64, which wraps to 0. `0 > b.len()` is false, so `&b[32..0]` is taken: "slice index starts at 32 but ends at 0".

Since when: `git blame` gives every line of the walk (mime.rs:120-140) to d2683b2c7, 2026-10-05, the commit that brought `mime_of`.
`git log -S` finds no other commit. This clone is shallow; that commit is inside it.

As read in `unaos/crates/kernel/src/` (not run):

1. fs/filetype.rs:75 `sniff_strength` calls :76 `sniff_core`, whose :96 asks `type_core::container_head` (true: bytes 4..8 are `ftyp`), and
   :97 calls `demux_core::mime::mime_of` on the bytes. :81 calls it again for a head that is neither text nor known.
2. fs/filetype.rs:67 `sniff` calls `sniff_strength`. video/quarry/columns.rs:359 (`listing_mime`) calls `sniff` on the first 512 bytes of a
   file that has no stored type and an extension the table does not know: SHOWING THE FOLDER in Quarry is enough for such a file.
3. fs/filetype.rs:118 `type_of_in` reads the first 512 bytes (:132-133) and calls `sniff_strength` at :134, before the extension is asked.
   A file with no stored type and ANY name reaches it from: video/quarry/live.rs:742 (open), quarry/quicklook.rs:213 and :409,
   quarry/openwith.rs:47, quarry/dragdrop.rs:640, dock.rs:4646, dnd.rs:323 and :655, launcher.rs:926, player.rs:967, soundopeners.rs:73,
   drivers/hda_play.rs:1517, fs/attrfacts.rs:211.

The kernel's own `iso_walk` (filetype.rs:405) reads the same header with `checked_add` and is right.

Smallest cure: in `mime_of`, `(p as u64).checked_add(size)` and stop when there is none or when the end lies before `p + hdr`.

## pixel_core, raw_core (linked by the kernel), still_core (not linked by the kernel)

Run: `cargo test -p pixel_core --test sizes_pixel -- --ignored`, `-p raw_core --test sizes_raw`, `-p still_core --features tiff --test sizes_still`.
Red as committed: `picture-red-dev.txt` (9 of 9). Release-like: `picture-red-release-like.txt` (6 of 9: the three
sums wrap quietly, and the raw frame without bytes is no hang there but is still answered with a whole picture).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2065 | pixel_core jpeg.rs:773 | count of SOS segments | 500,109 B | 1,200 MiB | hang (stopped at 10 s) | empty_scans_do_not_walk_the_picture_each |
| SR2065 | pixel_core gif.rs:28 (png/decode.rs:101 and webp.rs:94 read the same) | count of frames, by the canvas | 3,020 B | 256 MiB | memory runs out; the answer is OutOfMemory, no cap spoke | frames_times_the_canvas_is_refused_by_name |
| SR2065 | pixel_core jpeg.rs:954 | successive approximation bit | 131 B | 16 MiB | panic in dev | a_refined_coefficient_stays_in_its_type |
| SR2066 | pixel_core lib.rs:372 through still_core tiff.rs:153 | strip offsets | 3,266,119 B | 64 MiB | hang (stopped at 10 s) | a_strip_of_one_byte_does_not_inflate_half_a_gigabyte |
| SR2066 | still_core tiff.rs:120 | TileWidth, TileLength | 438,889 B | 64 MiB | memory runs out, no cap spoke | a_tile_is_not_sixty_million_times_the_picture |
| SR2067 | raw_core decode.rs:108 | SOF3 width, height | 47 B | 16 MiB | hang (stopped at 5 s) | a_frame_without_bytes_is_truncated |
| SR2067 | raw_core cr2.rs:249 | CR2 slice count | 131,119 B | 64 MiB | memory runs out, no cap spoke | a_slice_does_not_hold_a_window_each |
| SR2067 | raw_core cr2.rs:224 | difference category 16 in every row | 47 B | 16 MiB | panic in dev | a_prediction_stays_in_its_type |
| SR2067 | raw_core tiff.rs:283 (nef.rs:150 read the same) | SONY_BLACK, four LONGs | 42 B | 16 MiB | panic in dev | four_large_black_levels_have_a_mean |

An allocation that runs out here is answered, not aborted; on a Linux host with overcommit the memory is really taken first.
Nesting: none of these readers recurses into the file's own structure (raw_core's IFD queue is held to 16).

icc_core was read whole: every count is held to the tag's bytes, tags to 100, a CLUT to 2^24 entries, and nothing recurses. No finding.

## font_core (linked by the kernel), type_core

Run: `cargo test -p font_core --test sizes_font -- --ignored`. Red as committed: `font-red-dev.txt` (8 of 8), `font-red-release-like.txt` (7 of 8).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2068 | glyf.rs:234 (`load_raw`, :369, the same) | components a glyph, by level | 2,272 B | 64 MiB | hang | a_compound_of_compounds_is_bounded |
| SR2068 | ot.rs:634 (`apply_records`), :338 | LookupRecord count, by level | 1,122 B | 64 MiB | hang | a_lookup_that_calls_itself_is_bounded |
| SR2068 | ot.rs:377 | Sequence glyphCount, by lookup | 2,332 B | 256 MiB | hang (each splice moves the whole run), then memory | one_letter_does_not_become_a_billion_glyphs |
| SR2068 | raster.rs:110 | points, by rows | 195,238 B | 64 MiB | hang | a_zigzag_of_small_units_is_bounded |
| SR2069 | layout.rs:195, :287 | featureIndexCount by lookupIndexCount | 131,392 B | 256 MiB | abort | a_feature_named_twice_is_listed_once |
| SR2069 | cmap.rs:84 (`for_each`) | numGroups by range | 60,224 B | 256 MiB | abort | overlapping_cmap_groups_are_listed_once |
| SR2069 | name.rs:64 | name count by length | 96,202 B | 256 MiB | abort (release-like), hang (dev) | names_over_the_same_bytes_are_bounded |
| SR2069 | raster.rs:302-305, :327-330 | a path's box | (direct call) | 16 MiB | panic in dev only | a_path_past_the_integers_has_no_bitmap |

"hang" means stopped at 10 s. Who hands it a foreign font, by reading: handlers/aether/src/fonts/webfont.rs:252 and :417 (a page's web font),
unaos/libs/web/pdf_core/src/font/{dict,glyphs}.rs (an embedded font), libs/text_host/src/db.rs (fonts installed on the host),
unaos/crates/kernel/src/video/text.rs:713, :795, :1034 (a face on the volume).

Nesting: compound glyphs 8, lookups 6, CFF and Type 1 subroutines 10 with a count of 100,000 operations. The first two have a depth and no
count, which is the fault above; the last two have both and are right.

Read, slow but not tested: `ItemVariationStore::delta` walks up to 65,535 regions for each glyph's advance; `Gvar::deltas` lets 4,095 tuples of
size 0 read the same deltas. Not read: hint/autofit.rs and hint/cff_hint.rs (4,254 lines), and the Unicode tables.

type_core was read whole: magics, an extension table and text heads over the bytes in hand. No count of the file sizes anything. No finding.

## hevc_core (not linked by the kernel; gneiss_pal, Facet, Stria and play-check link it)

Run: `cargo test -p hevc_core --test sizes_hevc -- --ignored`. Red as committed: `hevc-red-dev.txt` (4 of 4), `hevc-red-release-like.txt` (3 of 4).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2070 | ps.rs:940, :1042, dies at :1087 | column_width_minus1 | 102 B | 32 MiB | panic, release-like too | a_tile_wider_than_the_picture_is_refused |
| SR2070 | ps.rs:753 | picture width by height | 86 B | 512 MiB | abort | a_picture_past_every_level_is_refused |
| SR2070 | inter.rs:575 (dpb.rs apply_rps finds the old picture) | chroma_format_idc of a second SPS | 1,153 B | 32 MiB | panic, release-like too | a_reference_of_another_format_is_refused |
| SR2070 | ps.rs:912 | init_qp_minus26 | 89 B | 32 MiB | panic in dev only | a_quantiser_past_its_range_is_refused |

By reading only: `generate_missing` (dpb.rs:331) makes a whole picture for every missing entry of a reference set, up to 16 short and 33 long
ones, with no hold by the DPB's size, so the 800 MB above can be asked many times over. Every other count of the parameter sets has a stated
maximum. Nesting: the coding and transform quadtrees recurse by block size (at most 64 down to 4), never by the file. The entropy decoder,
deblocking, SAO, intra and transform files were read for sizes only where a parameter-set field reaches them.

## av1_core (linked by the kernel under `videoplayer`, and by STRIA.ELF)

Run: `cargo test -p av1_core --test sizes_av1 -- --ignored`. Red as committed: `av1-red-dev.txt`, `av1-red-release-like.txt` (4 of 4 in both).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2071 | decode.rs:653 | tg_end | 99 B | 32 MiB | panic, index 2 of 2 | a_tile_group_past_the_last_tile_is_refused |
| SR2071 | filmgrain.rs:151 | point_y_value (cb and cr read the same) | 61 B | 32 MiB | panic, divide by zero | grain_points_that_do_not_rise_are_refused |
| SR2071 | decode.rs:29, :174 | frame width by height | 57 B | 512 MiB | abort, 8.6 GB asked | a_frame_past_every_level_is_refused |
| SR2071 | inter.rs:202 by :265 | reference height over frame height | 132 B | 512 MiB | abort, 520 MB for one block | a_reference_of_another_scale_is_refused |

Who reads it, by reading: unaos/crates/kernel/src/video/vplay.rs:191 (the kernel's video player), unaos/crates/user-stria/src/media.rs:123,
gneiss_pal's AVIF and video roads (Facet, Stria, Aether pictures). AVIF checks the container's `ispe` before decoding, not the frame's own size.
A new sequence header drops the references, so SR2070's third fault is not here. Nesting: the partition tree recurses by block size, from 128 to 4.
Read whole: obu.rs, image.rs's decoder, filmgrain.rs's tables; the rest by the fields that size something.

## h264_core, vp9_core, vp8_core (the kernel links h264_core under `videoplayer`, and vp8_core always, for lossy WebP; STRIA.ELF and gneiss_pal link all three or two)

Run: `cargo test -p h264_core --test sizes_h264 -- --ignored`, and the same for vp9 and vp8. Red as committed: `video-red-dev.txt` (4 of 4),
`video-red-release-like.txt` (3 of 4).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2072 | h264_core ps.rs:306, decoder.rs:259 | pic_width by pic_height | 35 B | 256 MiB | abort | a_picture_past_every_level_is_refused |
| SR2072 | h264_core ps.rs:143 | pic_height_in_map_units, doubled | 41 B | 32 MiB | panic in dev only | a_height_past_the_integers_is_refused |
| SR2072 | vp9_core header.rs:368, frame.rs:41 | frame width by height | 94 B | 256 MiB | abort, 8.6 GB asked for the first plane | a_frame_past_every_level_is_refused |
| SR2072 | vp8_core decoder.rs:415 | frame width by height | 74 B | 256 MiB | abort, five buffers of 400 MB | a_frame_is_held_to_its_bytes |

Read and bounded: VP9 refuses a reference past twice or under a sixteenth of the frame, or of another format (what SR2070 and SR2071 lack); H.264
drops the held pictures when the size changes and refuses anything but 4:2:0 at 8 bits; every reference index is looked up, not indexed.
Nesting: none recurses by the file; VP9's partition tree goes by block size. h264_core's mb.rs, cavlc.rs and cabac.rs, vp9_core's modeinfo.rs,
intra.rs and loopfilter.rs and vp8_core's predict.rs were searched for sizes and not read line by line.

## svg_core, pdf_core, thumb_core; mesh_core, step_core; probe_core, trackcolour_core, zip_core

Run: `cargo test -p svg_core --test sizes_svg -- --ignored`, and the same for pdf, thumb, mesh and step. Red as committed: `papers-red-dev.txt`
and `papers-red-release-like.txt` (10 of 10 in both). "hang" means stopped at 10 s (5 s for the PLY).

| row | place | field | file | ceiling | what happens | test |
|---|---|---|---|---|---|---|
| SR2073 | svg_core render.rs:463 (box), :1234 (paint) | use of a use | 2,374 B | 64 MiB | hang | a_use_of_uses_is_bounded |
| SR2073 | svg_core stroke.rs:147 | stroke-dasharray by the path's length | 121 B | 256 MiB | abort | a_long_line_of_short_dashes_is_bounded |
| SR2073 | pdf_core render/mod.rs:638 | form of a form | 2,580 B | 64 MiB | hang | a_form_of_forms_is_bounded |
| SR2073 | pdf_core filters/jbig2.rs:770 | SBNUMINSTANCES | 228 B | 64 MiB | hang | a_text_region_is_held_to_its_bytes |
| SR2073 | pdf_core xref.rs:314 | the word trailer | 2,097,161 B | 256 MiB | hang, the file's length squared | a_trailer_each_eight_bytes_is_linear |
| SR2073 | thumb_core strip.rs:142 | nSamplesPerSec | 1,048,620 B | 64 MiB | abort, 34 GB asked | a_window_is_held_to_its_bytes |
| SR2074 | mesh_core threemf.rs:237 | components | 381 B | 256 MiB | abort | a_part_of_parts_is_bounded |
| SR2074 | mesh_core threemf.rs:256 | components, one deep in the next | 534,211 B | 512 MiB | stack overflow | a_chain_of_parts_does_not_end_the_stack |
| SR2074 | mesh_core ply.rs:137 | element count | 158 B | 32 MiB | hang | an_element_of_nothing_is_not_counted |
| SR2074 | step_core read.rs:661, :676, :736 | the lists of a shell, a face and a loop | 65,846 B | 256 MiB | abort | a_list_of_the_same_thing_is_bounded |

Who reaches them, by reading. svg_core: the kernel under `svg` (UNAOS_SVG, by pixel_core), Aether, Facet. pdf_core: Aether on both faces
(AETHER.ELF links it) and Matrix's previews; a preview is drawn within bounds (a clock, a cap on dashes and on images), and there the watch stops a
form, while the JBIG2 region and the trailers are reached with no watch. thumb_core: Matrix. mesh_core and step_core: Vug. None but svg_core is in
the kernel.

Read and not tested: `svg_core::MAX_DIM` is 16,384 a side, so a 100-byte SVG drawn at its own size asks 1 GB; a PDF's image may be 256 MB decoded, each
time it is drawn; a 3MF's XML may inflate to 512 MB. probe_core (linked by the kernel) was read whole but for frame.rs's accessors: a record's length is held to the bytes before they are
copied. No finding. trackcolour_core and zip_core were read whole: `zip_core` reserves the smaller of the stated size and 64 MiB before a byte is
inflated. No finding tested.
Nesting: XML 256, SVG 48, PDF objects 64, PDF functions 8, colour spaces 8, STEP parameters 64: all have a depth. 3MF components have none (SR2074).
Not read line by line: svg_core's fe.rs, filter.rs, text.rs and css.rs, pdf_core's font, jpx, ccitt, crypt, sig, annots and write files, step_core's
read.rs past its lists; they were searched for loops and allocations sized by a field.

## Aether's network (SR2075)

Run: `cargo test -p aether --test sizes_net -- --ignored`. Loopback only: a server in the child, that states no length. Red as committed:
`net-red-dev.txt`. The ceiling is 128 MiB, the cap a response is measured against 10 MiB, the clock 30 s.

| place | who reaches it | what is asked first | test |
|---|---|---|---|
| handlers/aether/src/net/mod.rs:324 `network_document` | a page whose service worker answered with a redirect that no worker takes | nothing | none: read only; it needs a registered worker |
| :392 `post_document_from` | a form sent by the shell (vessels/aether-shell/src/main.rs:655) | nothing | an_answer_to_a_form_that_never_ends_is_refused_at_the_cap |
| :832 `text_of` | the page loader's sheets (:1045) and scripts (:818) | Content-Length, if it is stated | a_page_whose_script_never_ends_is_opened, a_page_whose_sheet_never_ends_is_opened |
| :849 `fetch_bytes_p` | the page loader's fonts (:1053); `fetch_bytes`, which only tests call | nothing | a_long_response_is_refused_at_the_cap, a_response_that_never_ends_is_refused_at_the_cap |

Not these roads: a document (:214, measured as it comes), pictures (:921, the same), and the page's own `fetch()` (api/fetch.rs, its own cap;
not read here).

## Caps that this wave's cures put in: is each asked before what it guards?

| cap | place | asked before the allocation? |
|---|---|---|
| SR1580, a film's sample table, 256 MiB | demux_core lib.rs:1047 (`Room::take`), mp4.rs:674, :695 | yes; it is a figure and not tied to the file's bytes, which is SR2061 |
| SR1759, pieces of an arc, 2^20 | brep_core tess.rs:85 (`pieces`) | yes; the nodes round a ball's pole at :657 are counted by the same step and do not ask it (read, not tested) |
| the poster's search | thumb_core read.rs:71, poster.rs `max_pixels` | the bytes yes, before each read; the pixels are asked of the container's size, and the decoder allocates by the stream's own (SR2070, SR2071, SR2072) |
| usage_core, 20,000 parts | usage_core model.rs:474-482 | yes; the one "everything else" part of a folder goes in past it, by design |
| Aether, 1 MB of clipboard text | handlers/aether/src/frame_copy.rs:88, js/clipboard.rs:61, :96 | before a paste is passed on and before the clipboard is written; a copy's text is whole in memory by then |
| gneiss_pal's cache, 32 MiB a body | libs/gneiss_pal/src/api/http.rs:258 | it decides what is kept, not what is read |
| Aether, 10 MiB a response | the four places above | no (SR2075) |

## Who links what

From `cargo tree` of each crate under unaos/crates, normal edges only. "By default" is with no feature named.

| crate | the kernel | ring-3 programs |
|---|---|---|
| demux_core | by default | STRIA.ELF |
| pixel_core, raw_core | by default (pixel_core brings raw_core) | AETHER.ELF, UNA.ELF |
| font_core | by default | AETHER.ELF, LUMEN.ELF, MIDDEN.ELF, UNA.ELF |
| type_core | by default | none |
| vp8_core | by default (pixel_core brings it, for WebP) | AETHER.ELF, UNA.ELF, STRIA.ELF |
| av1_core, h264_core | `videoplayer` | STRIA.ELF |
| vp9_core | no | STRIA.ELF |
| svg_core | `svg` | AETHER.ELF |
| icc_core, probe_core | under a feature | icc_core: AETHER.ELF |
| pdf_core | no | AETHER.ELF |
| hevc_core, still_core, thumb_core, mesh_core, step_core, zip_core, trackcolour_core | no | none |
