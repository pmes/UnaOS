# CHAPTERS-AFTER-WALK (LEDGER SR1556): a "not yet" reel's chapters laid once its walk reaches the end

MEASURE: PASS — a regression of SR1546 closed: a cue-less Matroska whose Chapters lie after its Clusters answered "not
yet" and its markers were then never laid; they are laid once the walk reaches the end. (No design round, the brief's line.)

## ALIGN

(a) Stria (CODEX §2 A/V), the editor. (b) The capability is demux_core's (`facts::chapters_at(src, clusters_end)`,
`Demuxer::walked_past`), the one `no_std` core both faces link; it is unchanged. The lines outside it are Stria face
lines that only call it: stria nle/walk.rs (when to ask, and laying the answer through timeline_core's `with_chapters`),
nle/mod.rs (one field, one note at the open), nle_export.rs (the chapters taken after the walk), tools/nle (the sidecar
taken after the export). No new dependency; the kernel tree untouched (its mirror: tablecallers/owed.md
CHAPTERS-AFTER-WALK-KERNEL). (c) BP-handlers-6 kept, its DEMUX-READ-SPANS clause extended in place; BP-handlers-4,
BP-handlers-14, BP-shape-2, BP-shape-10 kept. (d) LAWS §3, §5, §8 (R131).

## Where the markers are read, measured at 8363381b9 (the brief's "check" items)

- The ONE door that opens a media file as the edit is tools/nle `load` -> `Sources::from_media_at` (main.rs:106).
  stria-view opens EDLs only (`load` -> `edl::parse`, reels by `add_doc_reels` -> `add_file`): no face reads a reel's
  chapters there, before SR1546 or after. So no editor face can hold a media-opened timeline, and none is changed.
- The Player's MediaInfo shows no chapters: `Sources::from_opened` reads none ("owed to the stage that shows them") and
  media/info.rs carries no chapter field. Nothing to change there.
- The CLI's only readers of those markers are the export: the container's chapters (`tl.chapter_starts(range)`,
  nle_export.rs, taken BEFORE `walk_first`) and the `chapters.txt` sidecar (`tl.chapters(range)` in tools/nle, taken
  before the export). That was the live regression: `nle export film.mkv` of such a file wrote no chapters although the
  export walks the reel to its end first.
- Until the walk ends nothing claims the file has no chapters: no markers are laid, `nle schedule` prints no markers, and
  no export can run before its walk (it walks first). `Sources::chapters_waiting()` says the reel waits.

## As built

- nle/walk.rs (named tail block): `LateChapters` (per reel `Waiting(src)` / `Asking` / `Read(chapters)` / `Fault(words)`,
  and the count of asks). `from_media_at` notes a "not yet" reel there. `Sources::walk_source_bytes`, the ONE call every
  walk takes (the editor's tick, a batch's `walk_range`, the Player's gate), asks `chapters_at(src, walked_past)` ONCE:
  the first call whose record reports the Segment's end moves the reel out of `Waiting` before reading (a Busy asked
  again by `busy_again`). `Sources::with_walked_chapters(&Timeline)` lays every read answer through the open's own
  `Timeline::with_chapters` (idempotent: a marked tick keeps its marker, as at an open); a fault refuses by its words as
  `RenderError::Demux`, where the file's other faults go.
- nle_export.rs: `export_as_with_layout` and `pass1_stats` take their chapters after `walk_first`
  (`walked_chapter_starts`, named tail block); an ask's fault refuses the export by name before any file.
- tools/nle: the sidecar's chapters taken after the export from `with_walked_chapters`.

## A document saved before the walk ended

What a face could save is an EDL of the open's timeline: the clips and NO marker line (none was laid). Reopened as that
EDL it has none either: an EDL's markers are its own lines, a reel's chapters are not read for it (as before SR1546).
Reopening the MEDIA lays the Cues open's markers once its walk ends (test below). No product face saves a media-opened
timeline today (the CLI writes no EDL from one; stria-view opens EDLs).

## Proofs (stria tests/media_at.rs, named tail block; logs/sr1556-media_at.txt)

- `chapters_after_the_clusters_are_laid_once_the_walk_ends_as_the_cues_open_lays_them`: the fixture of SR1546 (Chapters
  after the Clusters, 193,928 B) without Cues vs the same media with Cues (read at once: (0 Intro), (20 Act 1, len 20)).
  Walked one Cluster a tick: 6 ticks; before the last, no markers and 0 asks at every tick; at it, 1 ask; 20 more ticks:
  still 1 ask and 0 more reads. The laid timeline equals the Cues open's timeline (markers, ticks, names, order, lengths).
- `an_export_of_the_cue_less_media_carries_the_chapters_its_walk_found`: the H.264 MP4 export equals the Cues open's
  export byte for byte, its chapters `Intro`, `Act 1`; the CLI sidecar text equal.
- `a_document_saved_before_the_walk_ended_holds_no_markers_and_the_media_reopened_lays_them`: the EDL (254 B) holds the
  clips and 0 markers; the media reopened and walked lays the two.
- `a_read_fault_at_the_late_ask_is_named_never_no_chapters`: the head faulting after the open: the export refuses
  `render: demux: read failed: gone at 0`, no file written; the lay refuses `demux: read failed: gone at 0`.

## Go-reds (each alone, seen red, the file restored sha256-identical; logs/sr1556-gored-*.txt)

- no-ask (the ask removed): `asked once` red, 0 asks.
- ask-per-tick (an answer left waiting, so every later walk call asks again): `20 more ticks: no second ask, no read` red,
  (21 asks, 80 reads) against (1, 40).
- fault-as-none (a fault read as no chapters): the export ran (`refused: Report { frames: 50 ...`), red.
- export-before-walk (the export's chapters taken before its walk, as at the cut): the exported files differ, red.
