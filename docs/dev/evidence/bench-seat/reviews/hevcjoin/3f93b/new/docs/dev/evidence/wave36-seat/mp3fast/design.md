# MP3-FAST (SR1439-SR1441): an MP3's length from its frame headers, and a sample-exact seek from the walk's table

Base: dbacb887f (SR1416). MEASURE: PASS with C1-C8. Commits:
- SR1439 d5ee0dce3 (the walk and `length()`);
- SR1440 d5737f211 (the exact seek);
- SR1441 (this evidence; the costs; the suites).

ALIGN: R104 (one capability, one core). audio_core is the one decoder for both faces, the Player's `open_audio_file` and the
SR1416 editor door. The rule is written once, in src/mp3/mod.rs.

## The rule as built
- **One refusal.** `side_of(h, frame)` is factored out of `decode_frame` verbatim. It covers a layer other than III, a frame
  shorter than its header and side info, side info that does not parse, and part2_3 past the main data and its reservoir.
  The decode and the walk call it, so they refuse the same frames by construction.
- **The walk (SR1439).** `take_frame` takes the next frame exactly as `block` does: the SAME `sync` (its in_sync trust, its
  scan, its tag and free-format rules), then `side_of`, with no Huffman decode.
  - It runs lazily, ONCE, on the first `length()` or seek, never at open. The stream position and in_sync are restored.
  - Length = min(stated, accepted x spf - skip0): what `block` delivers. The Xing/Info or VBRI count is a cap, never a
    promise (C1). `info().frames` reports it after the walk.
  - The cap counts samples per channel, as `Info::frames` does: a walk whose frames decode to more stops there and gives
    `None`. The caller sets it through `length(max)` or `set_cap(max)` (C4).
- **The seek (SR1440).**
  - k = (t + skip0) / spf, an ACCEPTED-frame index. Frame k's output depends on the spectra of the two granules before its
    own (MPEG-1: frame k-1; LSF: k-2 and k-1). That is the IMDCT overlap plus the synthesis window, whose 1024-entry V
    (read in a fixed order relative to `v_off`) is the last 16 subband slots.
  - A spectrum is the full decode's when its frame's main_data_begin bytes are in the reservoir, which only ACCEPTED
    frames feed (C2).
  - `collect` reads (offset, main length, main_data_begin) of accepted frames from a table entry. `pick` takes the LATEST
    j at or before the first needed frame such that every frame f from it on has main_data_begin(f) <= the accepted main
    bytes from j to f-1. It checks until the frames after it hold 511 bytes (LSF 255), the most main_data_begin can reach.
  - If no j works, it tries the entry before, down to frame 0, which restarts in the decode's own open state: identical to
    the sequential decode, zeroed granules included (C3).
  - A table frame restarts in sync: it is a known frame start, so junk after it cannot make the restart's sync diverge.
  - t >= length is the named end: table "end", landed = length, nothing more (C5).
  - The seek point is exact, table "frames". A stream past its cap, or unseekable, keeps today's estimate (exact=false,
    "cbr"/"xing"/"vbri"), pinned in `mp3fast_walk_is_lazy_once_and_capped` (C4).
- **The table.** Every 64th accepted frame's offset, held in an `Arc`, so a walk serves every decoder of the same bytes
  through `walked()`/`adopt()`. Offsets only: it is built over the reader, not over bytes, so a ReadAt drops in unchanged.
  2 h is 34,504 bytes.
- **The faces.**
  - media.rs: one hunk (C7). The Player's count loop becomes `dec.length(u64::MAX)`, with the old count kept as the
    fallback for formats that state no length. The Player's seek is now exact.
  - nle.rs: the door takes an MP3's length from `length(cap)`, keeps the walk, and every run adopts it and
    `seek_sample`s. `bare_seeks` takes MP3.

## The measured pre-roll (C2; `mp3fast_seek_is_sample_exact_from_any_point`, k - j over every point that is not the end)

| file | pre-roll frames (count of points) |
|---|---|
| CBR 128k (no reservoir) | 0 x4, 1 x27 |
| CBR + Xing TOC + LAME | 0 x3, 1 x28 |
| VBR (reservoir) | 0 x4, 1 x2, 2 x5, 3 x8, 4 x2, 5 x10 |
| VBR + VBRI | 0 x4, 1 x2, 2 x5, 3 x8, 4 x2, 5 x10 |
| MPEG-2 (reservoir) | 0 x4, 1 x2, 2 x1, 3 x1, 4 x23 |
| MPEG-2.5 mono (reservoir) | 0 x4, 1 x2, 2 x1, 3 x24 |
| maximal reservoir (32 kbit/s, 48 kHz stereo, main_data_begin 511) | 0 x4, 1 x2, 2 x3, 3 x2, 6 x3, 8 x3, 10 x14 |
| maximal reservoir + refused frames (in the window, and directly before the target) | 0 x4, 1 x2, 2 x3, 3 x2, 6 x3, 8 x3, 10 x20 |

- **The rule, as measured:** one frame with no reservoir (the overlap and the synthesis window live in frame k-1). With a
  reservoir, the frames until the accepted main bytes cover main_data_begin: up to 10 at 32 kbit/s, and 3-4 for LSF.
- **Today's "two frames back" was folklore.** With it, the CBR files pass and the first reservoir file goes red (gored.txt).
- **Every point equals the whole decode's slice, byte for byte, exact=true.** That covers frame-aligned points, +-1
  sample, mid-granule, inside the first B frames, the last frame, total-1, total and past the end, on all 8 files.
  Points 0..3 frames are restarts at frame 0 (C3).

## The length (C1; `mp3fast_length_is_what_the_decode_delivers`; length() == the decoded count on every file)
- CBR 69120.
- VBR without Xing 69120.
- Free format 46080.
- MPEG-2 46080; MPEG-2.5 mono 46080.
- Refused frames (5 of 60) 63360.
- Truncated last frame 67968.
- Junk between frames 69120.
- ID3v2 head 69120; ID3v1 tail 69120; APE tail 69120.
- LAME honest 67544.
- LAME count TOO LARGE 68015: the decode, not the stated 125144.
- LAME count TOO SMALL 9944: the stated cap, as the decode stops there.
- LAME delay+padding past the stream 0.
- Xing TOC 69120; VBRI 69120.

## Other formats (by reading; designed nothing here)
- **ADTS** already learns its length by a header walk (`build_index`): SR1416 measured 0.24 s for 2 h.
- **Ogg Vorbis and Opus** learn theirs from the last page's granule when they seek (Opus: less granule_base, pre-skip
  counted). Opus is unmeasured: no fixture.
- **HE-AAC's "decode from the start"** is avoidable only with a measured SBR pre-roll: its envelopes and noise floors are
  time-delta coded, and it carries QMF and HF-generator state.
- Owed: OPUS-FIXTURE, HEAAC-EXACT-SEEK + HEAAC-FIXTURE.

## Owed and named
- **PLAYER-LENGTH-OFF-THREAD (C4).** The Player calls `length()` in `Player::open_from` (media.rs), on the thread that opens
  the file. 2 h takes 0.98 s in a dev build: over 100 ms, so it is named here, not solved.
- **KERNEL-MP3-WALK.** The kernel's `play` (hda_play.rs) seeks through the same `Decoder::seek`. Its first MP3 seek now
  walks the file once, and its `[play] seek` line prints `table=frames exact=1` where it printed `cbr`/`xing` with
  `exact=0`. No kernel line changes or stops compiling (searched at a764e87ca: no kernel `audio_core::Source` impl; the new
  trait methods have defaults). The kernel's walk time is unmeasured: owed to a flight.
