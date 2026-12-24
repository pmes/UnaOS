# matrixtrash: the designs of items 4 and 5 (44651ab56; only measurements written: tests/film_cost.rs, peak-rig)

ALIGN
(a) CODEX: Matrix = Files; what a film shows small is thumb_core's, drawn by Matrix. R140, R144, Peter's thumbnail words.
(b) BP-shape-2 / BP-handlers-4 / R104: the rule is thumb_core's (no_std), for matrix's makers and the UnaOS face. Outside: nothing new.
(c) Kept: BP-shape-2, -10, BP-handlers-1, -2, -4. (d) LAWS 3, 5; R131. No decoder core, demux_core or icc_core touched.

## 4. FILMS (SR1860)
Measured, release, load 6 to 7 (four other programs building; this process gets about one core in all, whatever the makers):
  film (made up, ffmpeg)   decoder       processor   read             held    shown
  H.264 1080p, 95 MB       h264_core     102 ms      236 KB, 14 reads  26 MB  its first picture
  HEVC 4K                  hevc_core     315 ms      182 KB, 14        96 MB  first
  VP9 1080p WebM           vp9_core       64 ms      137 KB, 9         26 MB  first
  AV1 1080p                av1_core      115 ms       84 KB, 11        29 MB  first
  H.264 fading in, 3 s     h264_core      37 ms       41 KB, 9         25 MB  BLACK (light 0 of 255)
  VP9 720p fading in at 2s vp9_core       41 ms       67 KB, 7         17 MB  BLACK
A folder of 153: 900 x 600, 48 films: the first after 0.2 s, all after 6.9 s (with 4K among them 10.2, only 4K HEVC 15.6); 1920 x 1000: 13.5 (24.5, 39.2). Longest frame of the face
5.2 and 12.6 ms. The most memory 125 MB. It is the decoders' work: 48 by one maker 3.8 s of processor. 4K HEVC is made one at a time, for it says 215 of the 320 MB.
How far in: always the first sample; a decoder that holds pictures back is asked for it (SR1684), so one picture is decoded for one shown.

THE BLACK FIRST PICTURE. The rule, in thumb_core `poster.rs`:
  A film shows its first picture. If nothing can be seen in it (fewer than 1 in 100 of the thumbnail's pixels lighter than 32 of 255) it shows the first of these
  in which something can: the keyframe at or before 1/10, 1/4 and 1/2 of its length. If it has no other keyframe there, the pictures after the first, up to 48.
  If there is none, the first stays: a black film is black.
Each place is one more picture by a new decoder, through the same counted door: the 16 MB, the 2 s and the flag hold for all together, and whatever fails there leaves the first
picture, never none. A film that does not begin dark costs what it did, to the byte. Opened by its index (Matroska) through demux_core's `load_at`; a table by `try_samples_from`.
Pins: the reads of the 7 GB film and the cueless WebM unmoved. RULE GOES 3 -> 4 (a kept black picture must be made again): tests/cache.rs:98 `(RULE, old.rule) == (3, 2)` turns to (4, 3).
NAMED HERE FIRST, as the brief asks. The kernel's copy (vplay.rs poster_task) keeps the old rule: owed with THUMB-POSTER-KERNEL.

ONE MAKER HELD BY A FILM. Measured, told to stop at 10 to 90 % of its time: free after 57 to 116 ms (1080p; AV1 255), 301 ms for 4K HEVC, by the clock under this load.
The flag is looked at before every read, and a film is one read and one decode, so the limit is ONE PICTURE'S DECODE. No decoder core may be touched and no thread is killed: stated,
not cured. With the rule above the flag is looked at between the pictures too, so a film that begins dark holds the maker no longer than another.

## 5. HEIF-STREAM-PEAK (SR1861)
Measured, Chromium 158.0.8127.36 under `unshare -n`, 36 AVIFs of 985 patches; every file's transfer, coded MaxCLL and `clli` read back from the file itself (peak-rig/peak.py):
  A peak of 250, 400 or 1000 nits stated only in the coded picture (AV1's HDR_CLL metadata) changes nothing: 0 of 255 from a photo that says none, 43 to 62 from the box of the
  same figure. Beside a box the box alone counts. Also where the colours themselves are stated by the picture alone, no `colr`: 0.
So Chromium does not follow it, and UnaOS, which does not read it either, already does what Chromium does. NO PRODUCT CODE. A pin: a photo with the metadata in the picture is
decoded, small and whole, to the bytes of the same photo without it, and a `clli` box still moves both. RULE does not move for it. HEVC's SEI: by likeness, no Chromium shows HEIC.

Order: SR1860, SR1861. Files: thumb_core/src/{poster.rs, lib.rs (one doc line), store.rs}, tests/{thumbs.rs, cache.rs, heic.rs}; handlers/matrix/tests/film_cost.rs.

## The seat's verdict: MEASURE: PASS for 4 and 5, with conditions; and two answers later
One budget for the whole search, the multiple stated; real cases pinned; a light film reads the same bytes; the rule number per kind if small; the makers measured, the default kept.
Later: the search through the next pictures is DROPPED (48 of them cost 6 to 34 light films, 8 still up to 6): FILM-DARK-ONE-KEY owed. THREE keyframes stay, 4.5 the bound.
RULE stays 3, so tests/cache.rs:98 did not turn, nor thumbs.rs:338. Turned, granted: thumbs.rs's two stand-ins paint 209 and 207 where they painted 9 and 7, counts and bytes as pinned.
