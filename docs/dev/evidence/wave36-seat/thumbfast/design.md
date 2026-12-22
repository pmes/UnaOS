THUMBFAST design, SR1608-SR1611 (one message, steps 1-4) - exec-rmbp-thumbfast @ 49f614e92

ALIGN
(a) CODEX: Matrix = Files ("Finder"). What a file shows is thumb_core's; the decoders are pixel_core's / raw_core's; Matrix's service schedules.
(b) BP-shape-2, BP-handlers-4, R104: every capability lands in a no_std core (pixel_core, raw_core, thumb_core, usage_core). Callers: Matrix on the host; the UnaOS face links the same cores (its thumb face is still owed, as at SR1483). Host-only lines, all in handlers/matrix/src/thumbs.rs: threads, open/lstat, ctime, the memory gate's condvar.
(c) Kept: BP-shape-2, BP-shape-10 (no new dependency), BP-handlers-1, -2, -4, -9. Changed: none.
(d) LAWS 0 (scope), 3 (deps), 5 (execution, go-red), 8 (R131).

MEASURED TODAY (re-run at this tip, load 3.7-5.6)
- list first screen 2.18 s (20 pictures), grid 4.65 s (41), back to it 4.75 s with 0 of 41 from memory, every picture 417 s (4,200).
- The grid screen is one file after another: 30 JPEG 1.92 s + 2 RAW 1.48 s + 5 PNG 0.59 s + 3 films 0.26 s + 1 progressive 0.08 s = 4.33 s. Reading is not the cost: 3 ms of a photo's 64, 2-5 ms of a screenshot's 117. Queue order and cache lookups cost nothing measurable.
- JPEG 12 MP: entropy decode 45-49 ms (every AC coefficient decoded, then thrown away at 1/8), rebuild 12, box 1.
- PNG screenshot: inflate 83-94 ms of 117; PNG 6 MP: 349-472 of 440-560. The ONE inflater reads one bit at a time (its header says so) and CRCs every byte even for zlib.
- RAW: preview from its span 7.5 ms, against 739 ms and 169 MB developed.
- Workers, 48 files, this load: JPEG 3.09 / 1.54 / 1.20 / 1.29 s at 1 / 2 / 3 / 4; PNG 5.93 / 2.81 / 1.85 / 1.91. Three is the best here; a fourth adds nothing.
- Found: browse::asks takes 64 of ALL visible items, answered or not, so a 1920 x 1000 grid (153 cells) never shows more than 64 pictures.

SR1608 THUMB-FIRST-SCREEN
1. pixel_core inflate.rs: the same one inflater, table lookup in place of bit by bit. It still pulls a source byte only when the next code needs it (git packs and HTTP bodies continue past the stream), same errors, same byte counts, same order. CRC only for gzip. Sink gains push_slice with a default body, so no other sink changes.
2. pixel_core jpeg.rs: the scaled baseline road, for a block whose IDCT reads only DC, steps over AC codes (length from a table) and stores nothing; the bit buffer refills by 8 bytes when no 0xFF is in them; a direct 1x1 rebuild. Bad streams refused as today.
   Output byte-identical for 1 and 2: held by the existing digests plus a differential test against the old code kept in tests/ as the oracle (random, truncated and corrupted streams).
3. matrix: 3 makers (Config::workers; default cores - 1, within 1..=4). MEMORY IS NOT 3 x: thumb_core says what a job will hold once its head is read (Host::hold(bytes), default no-op) and the service admits jobs against ONE budget, Caps::HOST.peak_bytes() (320 MiB), the bound one worker has today. A job over the budget runs alone.
4. One "looker" thread answers what needs no decode (gone, not a file, in the cache, text, item SR1609) so a cached or embedded picture never waits behind a film. It hands its open file to the maker: still one open a file.
5. Order: as stated on ThumbService today (newest pass first, nearest first, round robin); asks with nothing on screen before asks that already show a first picture. Dropping on scroll exists and stays. A decode under way still runs to its end; I will measure the overrun.
6. usage_core MAX_ASKS and CLIENT_ASKS 64 -> 1024.

SR1609 THUMB-EXIF-SMALL
pixel_core: `jpeg::embedded(head)` gives the EXIF IFD1 JPEG's span and IFD0's orientation, read by raw_core::parse (the ONE TIFF reader). thumb_core::quick reads the first 68 KB, uses it only when it covers the ask's fitted size and has the main picture's shape within 2 %, turns it by orient_rgba. The real one always follows. usage_core Previews gains `more(&ask) -> bool` (default false) so the face keeps asking until the real one is in. Absent, short, broken or wrong-shaped: the real road exactly as without it. A stale embedded picture of the same shape cannot be told; it shows until the real one replaces it. No real camera file here: tests write their own, and I will say so.

SR1610 THUMB-RAW-PREVIEW
thumb_core: a TIFF/RAW goes to its preview, reading the head and the preview's span only, through decode_scaled at the box size; orientation by preview_of's rule. Develop only when there is no preview, it does not decode, or it is smaller than the box's fit. The 32 MB file cap then binds only the develop road, so the uncompressed 48.5 MB ARW gets a picture. pixel_core::raw::decode (Facet's open) unchanged.

SR1611 THUMB-CACHE
- Key gains `change`: a number the volume moves on every write and a program cannot set. Host: ctime. Same length with the mtime put back is then a new picture (tested). Later: UnaFS's version.
- Size from the room: a picture is 76.8 KB, a 960 x 600 grid screen 3.7 MB, a 1920 x 1000 one 11.8 MB. Default 8 -> 32 MB (about 10 screens of the first, 2.7 of the second); ThumbClient::room(cells) lets a face ask for its last 8 screens, never over Config::cache_max (64 MB). I will sweep 8/16/32/64 MB against going back 1-10 screens and set the numbers from that. A person who walked all 4,200 still remakes the first screen; that is what a stored picture would cure.

PINS old -> new, each named in its commit: max_running 1 -> at most workers where many asks run at once (3 is 2.6-3.2x here); MAX_ASKS / CLIENT_ASKS 64 -> 1024; cache cap 8 -> 32 MB; Key literal gains `change`.
GO-REDS: AC skip that miscounts a run; inflater over-pulling one byte; gate ignored; stale embedded kept after the real one; shape check off; develop chosen over preview; change dropped from the key; looker off (a cached picture waits behind a film).

EXPECTED, not measured: JPEG 64 -> ~30 ms, PNG screenshot 117 -> ~45, RAW 739 -> ~10. First screens at 3 makers: JPEG list and grid under 1 s, mixed grid ~1 s, PNG grid about 1 s and the one I am least sure of. I report what I measure.

FOR THE SEAT
Q1 inflate.rs and jpeg.rs are linked by the kernel (selfhost, Facet). I edit no kernel file, but its decoder's code changes. No kernel build here: the kernel compile is owed at the fold. Fallback if you refuse: only the JPEG and worker gains, PNG grid ~2 s.
Q2 SR1613 (step 6) is likely to replace the wall-clock Watchdog; until then each maker has its own.
