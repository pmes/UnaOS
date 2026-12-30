# SIZEREAD2: sizecure's cures read again by another hand

Read at 85efe9355 (0763d2567 with the cloud trunk 68394246d merged). The reader did not write the cures. Every finding has a test, run sealed (a network
namespace with loopback alone); the ones that are red are ignored under their row. "Every build" means seen with overflow checks and
without them at opt-level 2.

## The verdicts

| row | cure | verdict |
|---|---|---|
| SR2077 | a sound's window at most 768,000 frames a second | HOLDS |
| SR2078 | Aether's bodies counted as they come | HOLDS on its four roads, redirects included; seven roads it did not visit: SR2106 |
| SR2080 | hevc_core's budget and ranges | HOLDS; the frames the adapter keeps are outside it (SR2108), two picture orders may differ by 2^31 (SR2109) |
| SR2081 | a HEIC's coded picture asked before it is decoded | HOLDS against MAX_PIXELS; not against its own box (SR2114); the grid around it (SR2113) |
| SR2082 | a 3MF's parts, bytes and steps; an empty PLY element | HOLDS for components, cycles, depth and counts; the XML before them is not counted, and refuses good models (SR2111) |
| SR2083 | STEP's visits, splines, depth | HOLDS for work and depth; the walk of a curved face holds 2 KB where 64 bytes are counted (SR2112) |
| SR2084 | a TIFF's padding and shared strips | HOLDS for tiles and strips; two costs a tile are not counted, both hang (SR2107) |
| SR2085 | a zip's stated sizes and counts | HOLDS for deflated entries, data descriptors and ZIP64; a stored entry is copied first (SR2110) |
| SR2086 | a photo's tiles counted together | HOLDS (its bytes are held by thumb_core's one counted door besides) |

## What was cured after the read, and what it is held to

Each cure's go-red is in `gored.txt`.

| row | cure | asked before | tests |
|---|---|---|---|
| SR2106 | net/mod.rs `read_within`: a sheet 10 MiB, a script 4, a saved part 10, a picture 64; media/leave.rs `pieces`: a film's part to its own end and the film cache's 1 GiB, on disk; a text track 10 MiB | a stated length before a byte, each piece before it is kept | sizes_roads.rs, 13; chrome/host.rs, 1 |
| SR2107 | tiff.rs: the JPEG tables are work once a tile; three tags read once | the first tile | sizes_still.rs, 2 and a control |
| SR2108 | hevc.rs: no queue in the adapter, `HevcDecoder::within` | the next picture | sizes_heic.rs, 2: 27 pictures in, 27 out in order |
| SR2109 | dpb.rs `MAX_POC` 2^29 | the picture | sizes_hevc.rs, 16,388 pictures |
| SR2110 | read.rs: lengths compared | the copy | sizes_zip.rs, 1 |
| SR2112 | `Meter::fits`, 8,192 bytes a co-edge, one face at a time; the worst loop holds between 5,120 and 6,144 | the walk | sizes_step.rs, 3 |
| SR2114 | `heic_tile`: (w + 64)(h + 64) pixels of the box, 48 bytes each | the first plane | sizes_heic.rs, 2 |
| SR2115 | `Thumb::Strip::window_us` | - | sizes_thumb.rs |
| SR2116 | words.rs lists `Over` | - | words.rs |

Open: SR2111 and SR2113 (the bench's files), SR2117 (below), SR2079.

- SR2117, the pictures of one page together: fifty lazy ones, each a file of 6 MiB and 1,024 by 1,024 decoded, on loopback: 877 MiB at the most, 640 kept
  (a second run 910). `request_lazy` starts a thread for each at once, and the store is a map with no end but the page's.
- A HEIC past its box: Facet says "heic: unsupported: a picture larger than the budget's pixels (HEVC-BUDGET)". Recalled, not measured: no phone or program is
  known to write such a file; the box is the picture's size by ISO/IEC 23008-12, and thumb_core and libheif compare the two.
- `Thumb` is in no golden, message or file: `thumb_core::Cache` is memory. Its matches: strip.rs, lib.rs, Matrix's thumbs.rs twice and remake_cost.rs, and the
  crate's own tests; each compiles.
- A good STEP file of 65,538 faces is 94 MB of text and is read in a sixteenth of every limit; a million faces at once was not run.

## The findings, as they were read

| row | severity | where | hostile input | what happens | cure in words |
|---|---|---|---|---|---|
| SR2113 | high | gneiss_pal dsp/image.rs:72 `decode_heif` | 437 bytes: a grid of 64 by 64 in three columns of 64 | panic, every build | the bench's: refuse a grid whose last column or row begins past the output, before a tile is decoded |
| SR2113 | high | the same | 2,056 bytes: 250 rows of a 2,048 by 2,048 tile over 64 rows of picture | each is decoded whole, 249 for nothing | the same line cures it |
| SR2106 | high | images/mod.rs `request_lazy`; css/mod.rs `fetch_css_text`; js/host.rs `fetch_script`, `fetch_worker_script_full`; api/asking.rs `get`; media/mod.rs `fetch_to_cache` (206); chrome/host.rs `fetch_once` | a server that never stops | 130 MiB taken of a 192 MiB room, or an abort; no road but asking.rs counts, and that one to 1 GiB in memory | one counted read for the blocking client, each road with its own cap |
| SR2107 | high | still_core tiff.rs `jpeg` | 17 MB: 65,536 tiles, 16 MiB of JPEG tables | the tables are copied for each tile: a terabyte; over 20 s, every build | the tables are steps of every tile in `Plan::work` |
| SR2107 | high | tiff.rs `one` in `undo` | 8.7 MB: 4,000,000 tiles, 60,000 directory entries | 2.4 x 10^11 entries gone over; over 20 s, every build | the tags read for a tile are read once, in `Plan::of` |
| SR2108 | high | gneiss_pal dsp/video/hevc.rs `ready` | 3 KB a packet: ten pictures in each | nine frames a packet are kept for good, 13 MB a packet at 1,024 by 1,024 | the frames that wait are held to the same bytes |
| SR2112 | medium | step_core read.rs `walk` | 3 MB: one curved face, one loop of 600,000 edges | over 768 MB where 40 MB are counted and 256 are the room | the samples of a loop are held bytes |
| SR2111 | medium | svg_core xml.rs `start_tag` (the bench's), by mesh_core threemf.rs | 448 KB: one tag of 200,000 attributes | each is compared with all before it: over 10 s, every build | the bench's: a bound on a tag's attributes, or a set |
| SR2111 | medium | svg_core xml.rs `MAX_NODES` by threemf.rs | GOOD: 6.5 MB, a model of 1,008,200 triangles | refused, `TooLarge`, whatever the room | the reader takes the caller's nodes, or threemf reads its text without a tree |
| SR2114 | medium | gneiss_pal dsp/image.rs `heic_tile` | 1,455 bytes: a box of 64 by 64, a stream of 2,048 by 2,048 | decoded whole, up to 67 million pixels, before it is compared; the face was told of the box | the decoder's room is the box's |
| SR2110 | low | zip_core read.rs `Entry::data` | an entry stored as it is, 8 MB, that says 1 byte | copied whole past the caller's room, then refused | compare the lengths first |
| SR2109 | low | hevc_core dpb.rs `MAX_POC`, inter.rs `col_mv` | 492 KB: 32,771 small pictures | orders 2^30 and -2^30: i32 overflow, a panic in builds with checks, a wrong vector without | 2^30 itself is past the end |

No kernel and no ring-3 program links hevc_core, still_core, step_core, mesh_core or zip_core today, and nothing but tests reads a 3MF or a STEP file.

## Good input against the rooms

- hevc_core: an 8K film of ten bits with all six references of level 6.2 is decoded in a sixteenth of the room at a sixteenth of the size
  (a_film_with_every_reference_of_its_level_is_decoded), and refused in a 48th: some two times headroom, not four. Phones and cameras
  keep one to three references. The work is not the limit of a good film: a still 8K picture of 34 bytes would be needed. A refused film becomes Stria's
  labelled stand-in; its reason ends in "(HEVC-BUDGET)", which is a name and not a word for a person.
- TIFF: an A3 page at 600 dpi in 16-bit colour (69.6 million pixels) and a 100-megapixel camera's export are refused by pixel_core's MAX_PIXELS
  (67,108,864), which is older than the cure and the bench's.
- Aether: 10 MiB a font. Recalled, not measured: a whole Noto Sans SC or Source Han Sans of one weight is some 8 to 17 MB as OTF or TTF, the
  variable ones more, and some 4 to 8 MB as WOFF2. A site that serves a whole one uncompressed can pass the cap: the page is then drawn in this machine's own CJK face,
  or in boxes where there is none, and only the ledger says `font-fetch-failed`. Sites that cut the font into slices (Google Fonts, about a
  hundred of 20 to 100 KB) are far under it. Chromium has no such cap that the reader knows of.

## By mutation

20,041,346 files, each a small good one with up to four edits, in a build with overflow checks: hevc 657,440 (five formats, P pictures with TMVP), TIFF
1,007,001 (29 seeds: hand-made ones uncompressed, PackBits, LZW, group 3 and 4, in strips and tiles, and the fixtures), STEP 571,338, 3MF text 2,044,841, zip 6,357,872, PLY 9,402,854. No panic; the slowest file took 204 ms.
The runner was not committed.

## Item 2 (the fetch knob)

Both files had it already: hevc_core tests/conformance.rs by h264_core's helper, play-check tests/audio_oracle.rs by its own `may_fetch` (the bench's 5471bbbde). Sealed, without the knob,
`strace -f -e trace=connect,socket,execve`: no socket, no curl; NOT RUN 20 of 38, 1 of 1, 1 of 2 (tests/oracle.rs). The control, with the knob, starts curl.
