# THUMB-HEIC (SR1645): a phone's own photo format as a thumbnail

A design with its costs. Nothing was built. There is no phone photo in the tree and none was fetched: the file measured was made here, so what a real phone writes is marked where it is not from the tree.

## The answer in short

Show the small picture the phone keeps inside the file. A HEIC names it (`iref` of type `thmb`), it is one small HEVC picture, and it decodes in about 11 ms. The photo itself is 48 separate pictures and takes 1.5 to 1.9 s, so it is made only when the small one is missing or will not do.

## What a phone's file is

| part | what | in the tree today |
|---|---|---|
| boxes | `ftyp` heic, then `meta`: the list of items, where each lies, its properties, who refers to whom | `demux_core::heif::parse_heif`, all of it, `thmb` references included; from the whole file in memory |
| the photo | a `grid` item over tiles of 512 x 512 (48 for 12 MP), each one HEVC intra picture | hevc_core decodes them; `gneiss_pal::dsp::image::decode_heif` lays them out |
| its small picture | one `hvc1` item, 320 x 240 for a 4:3 photo (from general knowledge, not from a file here) | the item is parsed; nothing asks for it |
| turning | `irot`, sometimes `clap`; a mirror `imir` is rare | `irot` and `clap` done; `imir` refused by name |
| extras | a gain map, a depth map, EXIF | not the primary item, so never shown |

## Measured (scratch probe, release, load 3.8)

| file | bytes | time | held |
|---|---|---|---|
| 12 MP, 48 tiles, turned by `irot`, made with libx265 at CRF 24 and demux_core's own HEIF writer; ImageMagick opens it | 705 KB | 1,529 / 1,865 / 1,874 ms | 98 MB |
| one 320 x 240 HEVC picture in the same wrapping | 6.8 KB | 10.5 / 10.8 / 11.4 ms | 1.1 MB |

One tile is 32 to 39 ms. A grid of 48 such photos: about 0.2 s by their small pictures with three makers, about 28 s by the photos themselves.

## What to build

1. **type_core: rows for `.heic`, `.heif` and `.avif`.** Without them the file has no kind and nothing asks for a picture. The kernel reads this table too, so this is three rows in a file the wall measures.
2. **demux_core: the boxes from a source.** `parse_heif_at(&dyn ReadAt)` reads `ftyp` and `meta` (a few KB at the front) and `data_at` one item's bytes, over the reader the MP4 road has. The slice version becomes its call. For the photo above that would be the boxes (a few KB) and 7 KB of picture, not 705 KB.
3. **thumb_core: a third road in picture.rs**, beside the JPEG's and the RAW's:
   - the item that refers to the primary by `thmb`, if it covers the box and has the photo's shape within 2 %: the test SR1609 uses for a JPEG's own small picture, turned by the PRIMARY's `irot`;
   - else the primary, tile by tile: each is decoded, averaged down by a whole factor and put in its place, so one tile (1 MB) and the small canvas are held, never the 48 MB one. `clap` and `irot` are applied to the small canvas.
   Which of the two is the FINAL answer is the seat's: the small picture can be older than an edited photo, as a JPEG's can, and there we always replace it. At 1.5 s and more a photo I would let `thmb` stand and say so.
4. **`Host::still(codec, config, data, colour)`**: one coded picture to RGBA, answered on the host by what `heic_tile` and `avif_tile` do today, as `Host::video` is answered. thumb_core keeps no decoder, and `decode_heif` becomes a caller of the same two.
5. **`Host::hold`**: for a tile about 24 bytes a pixel (the film's figure) and the canvas, 7 MB.

About 250 lines and their tests, no new crate: hevc and av1 are already on in Matrix (SR1643).

## Not known until there is a real file

Whether every phone writes `thmb`, and its size; how often `imir` or an overlay is the primary; whether 10-bit tiles are common (hevc_core decodes Main 10). Two or three photos of Peter's would answer all of it.

An AVIF seldom has a `thmb`. It takes the second road through av1_core; not measured.
