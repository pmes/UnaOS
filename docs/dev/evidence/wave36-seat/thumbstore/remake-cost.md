# THUMB-REMAKE-COST (SR1593): what a thumbnail costs to make, and whether to store it

A measure, for the seat to rule on. Nothing here is built.

## How it was measured

- **Test:** `handlers/matrix/tests/remake_cost.rs` (ignored, release). The road is the product's: `open_regular`, `thumb_core::make` at `Caps::HOST` (160 x 120), Matrix's own decoders and `ThumbService`.
- **Machine:** 4 cores, Xeon 2.1 GHz, a virtual disk, four other builds running (load 5.8 to 6.4 at the starts). Read the least figure as nearer an idle machine. No UnaOS metal figure exists.
- **Cold:** each file is synced and its cached pages dropped before every run. The host under the virtual disk may still have cached it.
- **Files:** all synthetic, made by `make-fixtures.sh` with ffmpeg's generators: a detailed field with film grain, moving for films, and pink noise with a tone for sounds. The RAW and the progressive JPEG come from the tree's own test writers. Nothing was fetched.
- **Peak:** a counting allocator, above what was held before the call.
- Raw output: `logs/sr1593-m1.txt` to `m4.txt`.

## Per kind (median of 5 cold runs)

| file | size | ms (least-most) | bytes read | peak MB | shows |
|---|---|---|---|---|---|
| JPEG 12 MP (phone) | 2.9 MB | 79 (71-93) | 3.1 MB | 9 | picture |
| JPEG 12 MP progressive | 2.3 MB | 87 (84-90) | 2.6 MB | 40 | picture |
| JPEG 48 MP (phone) | 10.3 MB | 346 (324-349) | 10.6 MB | 36 | picture |
| PNG screenshot 1170 x 2532 | 2.6 MB | 147 (132-206) | 2.9 MB | 28 | picture |
| PNG photo 6 MP | 13.5 MB | 461 (440-547) | 13.8 MB | 72 | picture |
| RAW 24 MP, compressed ARW | 24.4 MB | 1085 (735-1303) | 24.7 MB | 169 | picture |
| RAW 24 MP, uncompressed ARW | 48.5 MB | 0.4 | 0.26 MB | 0.3 | **nothing**: over the 32 MB file cap |
| H.264 1080p MP4, index first / last | 31.9 MB | 111 / 111 (93-165) | 0.46 MB | 18 | poster |
| H.264 1080p Matroska | 31.9 MB | 157 (134-228) | 7.7 MB | 18 | poster |
| H.264 4K MP4 | 27.7 MB | 477 (445-699) | 2.3 MB | 72 | poster |
| VP9 1080p WebM | 5.8 MB | 139 (126-157) | 2.3 MB | 19 | poster |
| AV1 1080p MP4 | 2.0 MB | 451 (367-592) | 0.19 MB | 33 | poster, only with the `av1` feature |
| HEVC 4K MP4 (phone) | 7.9 MB | 1574 (1500-1916) | 0.79 MB | 180 | poster, only with the `hevc` feature |
| WAV 10 min | 105.8 MB | 26 (25-28) | 2.7 MB | 0.2 | waveform |
| MP3 4 min | 5.8 MB | 153 (118-164) | 1.4 MB | 0.3 | waveform |
| M4A 4 min | 5.8 MB | 149 (106-164) | 0.36 MB | 1.4 | waveform |
| FLAC 4 min | 25.7 MB | 28 (23-32) | 4.2 MB | 0.4 | **nothing**: over the 4 MB read cap |
| Opus 4 min | 2.7 MB | 0.1 | 66 KB | 0.1 | **nothing** |
| Text | 0.3 MB | 0.1 | 2 KB | 0 | first 6 lines |
| PDF, a page of text (not built; probe) | 0.2 MB | 17 (16-21) | whole file | 1.2 | page 1 |
| PDF, 1,000 pages of text (probe) | 5.5 MB | 36 (32-67) | whole file | 23 | page 1 |
| PDF, one 12 MP scan (probe) | 2.9 MB | 444 (383-683) | whole file | 136 | page 1 |
| CAD | - | - | - | - | not built: thumb_core has no CAD kind |

## A folder of 5,000 mixed files

62 % 12 MP JPEG, 2 % progressive, 10 % PNG screenshots, 8 % films, 2 % RAW, 6 % sounds, 10 % text; 25.9 GB as named. The names are hard links to 132 separate files, and pages were dropped between screens. The browser asks only for pictures and films: 4,200 of the 5,000.

| | time |
|---|---|
| First screen, list 280 x 600 (20 pictures): first picture / all | 0.10-0.16 s / 3.0-3.2 s |
| First screen, grid 960 x 600 (41 pictures): first picture / all | 0.11-0.14 s / 6.0-8.2 s |
| The same screen while still held | under 0.05 ms |
| Every picture, a screen after another | 500 s (4,200 pictures, 119 ms each) |
| Back to the first screen afterwards | **5.2 s: 0 of 41 came from memory** |

The memory cache is 8 MB. A card picture is 76.8 KB, so it holds about 109 of them. In a big folder, every visit remakes everything.

## Remake or store, per kind

The test: a grid screen is about 41 pictures made by one worker. To fill it in about a second, each may cost about 25 ms.

| kind | remake each visit? | recommendation |
|---|---|---|
| Text, WAV | yes | remake |
| PDF of text | nearly (17-36 ms) | remake at first; decide in THUMB-PDF |
| MP3, M4A | not needed on a grid (a sound shows a symbol there) | remake for the card: 0.15 s for one is fine |
| JPEG, PNG | no: 3 to 14 s a screen | store |
| Films | no: 5 to 20 s a screen; HEVC 4K over a minute | store |
| RAW | no: about 45 s a screen, though the preview road below may change that | cheaper road first, then store |
| PDF scan | no | store |

**Recommendation: store pictures and film posters with the file; remake text and sounds. Do the two cheaper roads first.** They help whether or not anything is stored:

1. **RAW from its embedded preview.** thumb_core develops the full RAW today (`decode_first_frame` reaches `raw::decode`, which develops when a strip is present), although `picture.rs` says a RAW's preview is used. pixel_core already has `decode_preview`. It would also give the uncompressed RAW a picture. Expected near a small JPEG's cost; not measured.
2. **A photo's own small picture.** Cameras and phones usually write a small JPEG inside the photo's EXIF block, near the start of the file. Nothing in pixel_core or thumb_core reads it. The gain needs real photos to measure; the synthetic ones have none.

## What a stored thumbnail could hang on in UnaFS

Read at 1272959a1; nothing was built against it, and the bench says it will move.

- **An attribute on the file fits.** `set_attribute(inode, key, Blob)` writes a value over 256 bytes to its own blocks. A raw 160 x 120 picture is 76.8 KB, 19 blocks. For this folder's 4,200 pictures that is 323 MB, 1.2 % of 25.9 GB. An encoded picture would be smaller; its size was not measured.
- **It must carry the identity of the contents it was made from.** `replace_data` keeps every attribute, so after a save the old thumbnail is still there. Size and modification time is what the memory cache uses today; whatever UnaFS offers as a change number for contents would be better.
- **`replace_fresh` drops it.** The new inode has exactly the attributes the caller passes. That is safe (no picture, remade), but an editor that saves this way loses the thumbnail on every save.
- **Kept versions carry none.** A version records its number, time, size and blocks. A picture for an old version would need a new field, so version thumbnails are remade.
- **It is a commit, and it goes through the attribute index.** `set_attribute` calls `index_apply` with the value. A thumbnail should be left out of the index, and many should land in one commit.

## For the seat to rule

1. Store or not. Today's stated rule is that nothing is written, so that looking at a disk does not change it (AMBERTHUMBS). Storing changes that. My proposal: the thumbnail is written when the file itself is saved or copied, or by an idle job, never because someone looked.
2. A disk that is not UnaFS (a camera card, a USB stick, a host folder) gets no stored thumbnails: nothing is written onto it. A larger memory cache is the only help there; 32 MB would hold about 430 pictures.
3. An encrypted volume or another person's file: the thumbnail is contents, so it needs the same key and the same permission as the file. An attribute on the same inode is the simplest way to have that; not checked in the code.

## Found on the way (owed)

- THUMB-RAW-PREVIEW: item 1 above.
- THUMB-EXIF-SMALL: item 2 above.
- THUMB-PDF: its own arc, by the seat's ruling. The cost is in the table. It needs fallback fonts from the face, and the scan needs a decode at a smaller size.
- THUMB-SOUND-CAPS: a 4-minute FLAC runs out of its 4 MB, and Opus shows neither length nor waveform. Real FLAC files often carry a seek table, which this one may not; not checked.
- THUMB-HOST-CODECS: Matrix alone links no HEVC or AV1 decoder, so a phone's HEVC film shows no picture unless something else in the same program turns the features on (Stria does).
- THUMB-HEIC: type_core has no `.heic` or `.avif` row, so a phone photo saved as HEIC gets no picture, although Facet opens one.
- THUMB-MKV-READ: a Matroska poster read 7.7 MB where the same film as MP4 read 0.46 MB.
