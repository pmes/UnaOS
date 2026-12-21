# NLE-FROM-MEDIA-AT (SR1529) — design as passed, then what was built and measured

## Design (sent to the seat; MEASURE: PASS with five conditions)

ALIGN: (a) Stria (CODEX §2 A/V); the editor CLI tools/nle is a face. (b) The capability is demux_core's, the no_std core
both faces link: Stria's `Sources::add_at` / `add_file` -> `Media::open_at` -> `Demuxer::open_indexed_at` / `open_at`. One
core addition: `demux_core::facts::chapters_at(&dyn ReadAt)`, the SAME `mp4` / `mkv` chapter walks run over a source's
window instead of a slice (no second reader; `chapters_of` stays the slice adapter). Face lines: tools/nle `load` (which
door, the EDL bound) and stria `Sources::from_media_at` (the source twin of `from_media`). The kernel tree untouched.
(c) BP-handlers-6 kept, its DEMUX-READ-SPANS clause gains one sentence in place; BP-handlers-14, BP-shape-2, BP-shape-10
kept (timeline_core untouched, no dependency). (d) LAWS §3, §5, §8 R131.

Before: tools/nle main.rs `std::fs::read(edl_path)` held the file whole, then `Sources::from_media(reel, &bytes, fps)`
copied it again into a memory open (the whole table). After: the file opened once through `stria::file_at`; a media file
(by its first 64 KiB: the probe reads 8 B, the WAV door 12 B, the bare sniff 64 B) goes to `Sources::from_media_at`
(`add_at`, the reels' door, and `chapters_at`); anything else is an EDL.

The seat's conditions: (1) the path-vs-bytes equality covers MP4, Matroska with Cues, cue-less Matroska, WAV and a bare
file, for schedule and export; (2) a read fault in `chapters_at` is carried and named, a Busy asked again within
BUSY_RETRIES; (3) the EDL read gets a size bound, a file neither media nor within it refused by name; (4) the held figures
measured; (5) `from_media(bytes)` stays only with callers, listed.

## Built

- demux_core mkv.rs / mp4.rs: `chapters_in(&mut Fetch)`, the one walk each, returning `Error::Read` from the window as the
  answer and any other refusal as what it found (today's answer). `chapters(&[u8])` is `chapters_in(Fetch::slice(..))`:
  a slice never faults, so every existing caller reads what it read (demux_core's 9 chapter KATs pass). The Matroska walk
  reads the Chapters element as one region and parses its atoms there.
- demux_core facts.rs: `chapters_at(src)`: the default open's `head_max`, the probe, then the walk.
- stria nle.rs: `Sources::from_media_at(reel, src, fps)`: the head (a Busy asked again), the media test, `add_at`,
  `ntsc_adopt`, `chapters_at` through `busy_again` (a fault refuses as `RenderError::Demux` by its words), `lay_whole`.
- tools/nle main.rs `load`: `file_at::open`, `from_media_at`; not media: `EDL_MAX` = 16 MiB (an EDL is text, a line per
  event of about 80 to 300 B: 16 MiB is some 50,000 events and more, past any timeline the editor schedules); over it:
  `<path>: neither media by its head nor an EDL within 16777216 B (<len> B): not read`, nothing read.
- (5) `Sources::from_media(bytes)` keeps callers, all tests: stria tests/spans_host.rs (2), filefacts.rs (3), nle.rs (25),
  media.rs (4), and the new tests/media_at.rs (the equality's bytes side). Its one product caller (tools/nle) moved.

## Measured

(1) stria tests/media_at.rs, through a file on disk vs the bytes: the same `Timeline` (clips, edit list, chapters as
markers), the same schedule, the same export report and exported files byte for byte (RawSequence + WAV), on: MP4 with
`chpl` chapters (51 steps, 3 files, 2 markers); Matroska with Cues (51 steps); Matroska without Cues, pattern video (51
steps); Matroska without Cues with Chapters (sound, 2 markers); WAV stereo 44.1 kHz; bare ADTS a01.aac.
(2) every read call of `chapters_at` faulted in turn on five files (8 to 41 calls each, one with its moov past one read
window: 34 calls): each answers `Error::Read(Gone(..))` by name; each Busy is asked again and answers the chapters.
(3) tools/nle tests/media_edl.rs: a file one byte over 16 MiB refused by name, unread; at 16 MiB read as an EDL.
(4) the 2-hour testkit film (66,021,308 B; 180,000 avc1 frames, 337,500 AAC units), a per-thread counting allocator,
held = live after the open with the result alive and the read bytes dropped:

| door | held | peak | reads |
|---|---|---|---|
| before: `std::fs::read` + `from_media` | 95,006,980 B | 256,025,370 B | the whole file |
| after: `from_media_at` | 113,032 B | 4,379,947 B | 281 calls, 8,743,438 B (the paged open, and the chapter walk's moov) |

## Go-reds (each alone, reverted, sha256 identical; logs/sr1529-go-reds.txt)

- `chapters_at` answering no MP4 chapters: media_at red, "mp4 with chpl chapters: the timeline (clips, edit list,
  chapters as markers)";
- mp4's chpl walk swallowing a moov read fault: red, "mp4 with chpl, its moov past one window call 9 of 34: a fault must
  be the answer, got Ok([])" (on the small MP4 the moov sat inside the head window and the arm was never reached: that
  first run was green and is why the big-moov fixture exists);
- the EDL bound removed: media_edl red (the 16 MiB + 1 file read as an EDL: "line 1: not an EDL line").

## SR1531 NOCUES-EDITOR (answered in the same design message; not built, the seat's ruling)

Today the editor (`Media::open_reel`, `cueless_lazy` off) opens a cue-less Matroska by the whole walk at add (spans_heap,
2 h at 8 Mb/s: 180,001 calls, 5.9 GB read of 7.2 GB, 30.2 MB held; at 1 Mb/s 25,715 calls, 843 MB). A lazy open keeps
exact SEEKS (spans_nocues: every seek lands on the walk's keyframe, packets byte-equal), but the editor's index arms
(`picture_times_in`, `SetIndex::scan`, `held_track`) see only the loaded window and a cue-less lazy open states no index,
so the cadence and keyframe sets of a clip over unvisited Clusters would be wrong (measured for the Player's road in
SR1528: 10 picture times against 50). Recommendation, ruled: keep the whole walk now; NOCUES-EDITOR builds on a
visited-Cluster list in the editor's index arms (a clip's span walked when laid, bounded per tick).
