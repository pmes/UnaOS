# SIZECURE: the cloud's share of the reader faults SIZEREAD found, cured

What was wrong is in `docs/dev/evidence/wave36-seat/sizeread/README.md`; this file holds what each cure asks, of what, and before what.
Built on 7ae9afc89 (the cloud trunk c8dbf26a0 merged). Every cure's go-red is in `gored.txt`: the one line of the cure taken out, the
named test seen red, the file put back and compared byte for byte.

| row | place | the number of the file | what it is held to now | asked before | tests |
|---|---|---|---|---|---|
| SR2077 | thumb_core strip.rs `window` | the rate a sound says | `strip::MAX_RATE`, 768,000: past it the windows are shorter in time, 192,000 frames each | the window's buffer | a_window_is_held_to_its_bytes, a_strip_is_drawn_at_any_rate |
| SR2078 | aether net/mod.rs `body_within`, for `network_document`, `post_document_from`, `text_of`, `fetch_bytes_p` | the length a server states, or none | `MAX_BODY`, 10 MiB as before | a stated length before the first byte; every piece before it is kept (a piece is 16 KiB decoded, 16 wait in the channel) | sizes_net.rs, 9 |
| SR2080 | hevc_core decoder.rs `start_picture` | a picture's width by height | `Budget::max_pixels`, 142,606,336 | the scans, the planes and every per-block list | a_picture_past_every_level_is_refused, an_8k_picture_is_decoded_by_default |
| SR2080 | decoder.rs `start_picture`, `decode_segment`; dpb.rs `ask_missing` | pictures held: references, waiting frames, up to 16 missing references, slices | `Budget::max_bytes`, 4 GiB, over all held at once | each of them | missing_references_are_held_to_the_budget |
| SR2080 | decoder.rs `decode_nal`, `start_picture`, `decode_segment`; ctu.rs `decode` | pictures and slices of a film | `Budget::max_work`, 2^31 samples, and 2^22 more a byte of the film; ONE count from the decoder's making to its end, and once it is out the film is over | each unit, picture and CTB | a_film_of_small_pictures_ends |
| SR2080 | ps.rs `Geometry::new` | explicit tile widths and heights | their sum, in u64, under the picture's CTBs | the row and column lists | a_tile_wider_than_the_picture_is_refused |
| SR2080 | decoder.rs `start_picture`, picture.rs `same_shape` | an SPS of another size, format or depth | the stored pictures are shown and dropped | the reference set | a_reference_of_another_format_is_refused |
| SR2080 | inter.rs `predict_pu` | (none: a VALID grey P picture panicked in every build) | one plane is predicted | - | a_grey_p_picture_is_decoded |
| SR2080 | ps.rs, slice.rs: init_qp, the pcm sizes, merge level, transform-skip size, chroma offset depth and lists, SAO scales, act offsets, slice_qp_delta, num_long_term_pics, chroma weight denominator, abs_delta_rps | each a bare ue or se | the Recommendation's own range | the sum or shift it enters | a_quantiser_past_its_range_is_refused, a_parameter_past_its_range_is_refused |
| SR2080 | decoder.rs `picture_order`; dpb.rs `apply_rps` | PicOrderCntVal, delta_poc_msb_cycle_lt | 2^30 either way, in i64 | every difference of two | a_picture_order_past_every_stream_is_refused, a_long_term_picture_past_every_stream_is_refused |
| SR2080 | decoder.rs `start_picture`, ps.rs `hvcc_reorder_depth` | sps_max_num_reorder_pics, sps_max_dec_pic_buffering | 16 pictures wait at most (a stream that says more is decoded) | the wait | a_reorder_depth_past_the_dpb_does_not_keep_every_picture |
| SR2080 | slice.rs entry points, ps.rs VPS timing sets | 21,120 and 1,024 of them from a few bytes | the end of the bytes | each | a_header_is_not_read_past_its_bytes |
| SR2080 | ctu.rs `next_rice` | StatCoeff | u64 | the product | a_rice_parameter_of_31_has_a_next |
| SR2081 | gneiss_pal dsp/image.rs `heic_tile` | the picture's size in the STREAM, where only the box's was asked | `MAX_PIXELS`, by hevc_core's budget | the first plane (it was compared after the decode) | gneiss_pal tests/sizes_heic.rs, 2 |
| SR2082 | mesh_core threemf.rs `expand` | components, by item and by level | `Budget`: 65,536 parts, 1 GiB of meshes, 2^26 steps (an object visited is 64) | each part, before its mesh is copied | a_part_of_parts_is_bounded, parts_of_nothing_are_counted, a_plate_and_an_assembly_are_read |
| SR2082 | the same | components, one deep in the next | 64 (`MAX_DEPTH`) | the call | a_chain_of_parts_does_not_end_the_stack |
| SR2082 | mesh_core ply.rs `read` | the count of an element with no property | it has no bytes: passed over | the loop | an_element_of_nothing_is_not_counted |
| SR2083 | step_core read.rs `Rd::inst` | names in a shell, a face, a loop, a shape, a spline | `Budget`: 4,194,304 faces, 4 GiB, 2^32 steps and 1,024 more a byte of the text; a visit is 4,096, so once for every four bytes | each instance, by the one door to it | a_list_of_the_same_thing_is_bounded, a_document_is_held_to_each_limit |
| SR2083 | read.rs `bspline`, `guide`, `face` | a spline's control points and degree, by the points taken along it | the same count: points by (control points + degree squared); a degree past 64 is refused | each spline placed, followed or walked | a_long_spline_is_not_followed_by_its_square |
| SR2083 | p21.rs `param` | a typed parameter in a typed parameter | 64, as lists were | the call | a_type_of_types_does_not_end_the_stack |
| SR2083 | read.rs `uv_area` | samples of a loop on its surface's axis | one walk (it looked for a neighbour from each) | - | a_loop_along_the_axis_has_its_area_in_one_walk |
| SR2084 | still_core tiff.rs `decode` | TileWidth, TileLength | the rows the picture shows; `Budget` (pixels, `holds`, bytes gone over) | each tile; the picture's memory | a_tile_is_not_sixty_million_times_the_picture, a_picture_is_held_to_each_limit |
| SR2084 | tiff.rs `Plan::of` | StripByteCounts, many naming the same bytes | their sum: four times the file and 1 MiB | the first strip | a_strip_of_one_byte_does_not_inflate_half_a_gigabyte |
| SR2085 | zip_core read.rs `Entry::data` | an entry's uncompressed size | four times its stored bytes to begin with; the caller's room, whole | the buffer | a_stated_size_takes_no_memory, an_entry_is_read_in_its_room |
| SR2085 | read.rs `read` | the directory's count | what the directory's bytes can hold | the list | a_stated_count_takes_no_memory |
| SR2086 | thumb_core heif.rs `tiles` | a grid's tiles, by the size of each, and the pieces each lies in | `Caps::tiled_pixels`, 2^30 over the tiles that are seen; 16 pieces a tile over all | the first tile is read | a_grid_is_counted_before_its_tiles, the_largest_phone_photo_is_made, sizes_a_grids_pieces_are_counted |

## Who asks again, and where the answer is kept

- SR2077: Matrix redraws thumbnails; `thumb_core::Cache` keeps every answer, a refusal too, by the file's identity (cache.rs
  `NOTHING_BYTES`), so a file is read once until its contents change.
- SR2078: a page asks for each of its sheets, scripts and fonts once a load, and never again at a redraw (the loader's deduplication);
  only a person's reload asks again, and each refusal then costs 10 MiB at most. Nothing is remembered between loads: what a server
  answers next is not known from what it answered last.
- SR2080: a player goes on to the next packet after a refusal; a picture past the pixels or the bytes is refused again at once, before
  anything is made, and a film past its work is refused at every packet after. Thumbnails: the cache of SR2077. Facet decodes a file once when it is opened.
- SR2082, SR2083: nothing reads a 3MF or a STEP file but tests today (Vug writes both), so no person sees these refusals and nobody asks
  twice. vugface_core's words for a STEP refusal name the new kind with the reader's others, which the writer cannot give.
- SR2084: Facet decodes a file once an opening; Matrix keeps the refusal. SR2085: its one caller is the 3MF reader above.

- SR2086: Matrix, as SR2077.

## Seen in Aether and not cured here

- SR2079, `handlers/aether/src/api/fetch.rs` with `js/net.rs`: the page's own `fetch()` streams its answer piece by piece and keeps none
  itself (a body checked by `integrity`, and a synchronous request, stop at 64 MiB as they come: right). Nothing waits for the reader: an endless
  answer that the page never reads took 192 MiB in under a second. Test: `handlers/aether/tests/sizes_fetch.rs`, ignored, with a control.
  The road, for who takes it: `spawn_http`'s thread reads `resp.chunk()` and calls `Poster::post("data", ..)`, which sends into the page's one queue,
  `NetState::new`'s std `channel()`. That queue has no bound in messages or bytes. `js::net`'s turn takes up to 512 messages and dispatches each to the
  prelude, which enqueues it into the response body's ReadableStream whether or not the page has a reader, so the second, unbounded queue is the
  stream's own. Two bounds are missing. (1) Bytes posted and not yet taken by the page, for each operation: the thread adds them before it posts, waits
  while they are over a mark (the network's own channel holds 16 pieces of 16 KiB) and looks at `cancelled()` while it waits; the page's turn takes them
  off. (2) That turn must take them off only when the STREAM wants more: `controller.desiredSize` above 0, or its `pull` called. All a page has to do is
  what it does: read the body, or `abort()` it, or go away. `res.text()` of an endless answer grows by the page's own wish and is another matter. XMLHttpRequest's
  asynchronous road runs on the same thread and queue, and it has no reader to wait for: it needs a cap instead.
- The cap of 10 MiB is what it was. A whole Chinese or Japanese font can be larger; the cap is Aether's to set, not this cure's.

## hevc_core's room, and what was read

No default: `Decoder::new(Budget)`. Who states what: gneiss_pal `HevcDecoder::new` and `hvcc_ptl` (Stria's and Matrix's films, the info line)
`Budget::for_host()`; gneiss_pal `heic_tile` (Facet, Matrix, Aether pictures) `for_host()` with `max_pixels` its own `MAX_PIXELS`, 67,108,864; play-check's
tests `for_host()`. No kernel and no ring-3 program links the crate.

8K at 4:2:0 and ten bits is 5.6 bytes a sample held (two a sample of the planes, 41 a 4x4 block): 0.2 GB a picture. The room is 4 GiB
over everything held: five times a phone's three pictures, over twice the seven of level 6.2's DPB; so the four-times rule holds for a phone's or a
camera's own file and not for an 8K stream with every reference the level allows. HEVC has no reduced decoding to serve a larger picture by.

Read line by line for item 7: cabac.rs, ctu.rs, palette.rs, intra.rs, inter.rs, transform.rs, deblock.rs, sao.rs, and the rest of the crate with
them. What they index is bounded by the parameter sets' ranges above, the picture's own block grid, and the availability process; an
entropy decoder past its bytes is caught at every coding unit (`finish_cu`). Not bounded in number, and small: the notes of generated pictures and of
hash verdicts (4 to 24 bytes a picture) grow until they are taken. The bit reader, the arithmetic decoder and the NAL framing are h264_core's.

## Decode, then check: seen in gneiss_pal's dsp/image.rs (the bench's file now)

- `heic_tile`: cured (SR2081). `avif_tile`: the bench's.
- `decode_heif`'s grid, not cured: a tile is held to `MAX_PIXELS` and the canvas is, but a tile may be any number of times the canvas, and each of up to
  65,536 is decoded whole and cut. 65,536 names of one 100-byte tile of 8,192 by 8,192 are 4 x 10^12 samples (read, not run). Cure: refuse a grid
  whose last column or row lies outside the output (ISO/IEC 23008-12 has none), once the first tile's size is known: tw (columns - 1) >= width.

- thumb_core heif.rs `decode`: a tile whose stream is larger than its box is decoded within hevc_core's room (67,108,864 pixels) and then refused, so ONE
  such tile may hold more than `Host::hold` was told. Bounded, once a file; not cured.

thumb_core was read whole again after the cures: lib, picture, heif, page, poster, strip, about, read, scale, cache, store. SR2086 is what it gave.

## The CAD readers' room

No default: `threemf::read(bytes, &Budget)` and `step_core::read(text, tol, &Budget)`; their callers are tests, which say `for_host()`. PLY takes none: every
record that is read is a byte of the file at least. The largest named: an assembly of 10,000 parts and a plate of a hundred copies of 99,458 triangles
are read in the host's room by test; half a gigabyte of STEP is counted on paper (a visit for fifty bytes against one for four), not run.
Linear and left as it is: a STEP file's table is some twenty bytes a byte of text, a PLY's faces up to sixteen.
