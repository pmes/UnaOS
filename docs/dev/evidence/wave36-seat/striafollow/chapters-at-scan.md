# CHAPTERS-AT-SCAN (LEDGER SR1546): chapters read only where they can lie

MEASURE: PASS — a measured cost: chapters over a source stepped every top-level element (7,261 calls on the 2-hour
film); it now reads only what can hold chapters. (No design round, the brief's line.)

## As built

- demux_core facts.rs: `Chapters { Read(Vec), NotYet { from } }`; `chapters_at(src, clusters_end: Option<u64>)`.
- demux_core mkv/chapters.rs (new child of `mkv`, the Matroska chapters walk moved out of mkv.rs, which would otherwise
  cross the 1,500-line cap): the Segment's head up to the first Cluster (Chapters there, or where a SeekHead entry names
  them; a SeekHead a SeekHead names is read too, four at most); with none found, the top level from where the Clusters
  end: `clusters_end` (the walk record's, `Demuxer::walked_past`) or the last Cluster the Cues name (Cues in the head or
  named by the SeekHead). With neither: `NotYet { from: first Cluster }`.
  GIVEN UP, by name: Chapters written after the Clusters of a file with no SeekHead entry for them and no Cues are found
  only once the file is walked (the answer until then is "not yet", never "none"); Chapters written BETWEEN Clusters are
  found only by the bytes-in-hand walk (`chapters_of`), not from a walk record's end or the Cues' last Cluster.
- mkv.rs: `parse_index`'s SeekHead and CuePoint parses moved unchanged into `seek_entries` / `cue_point` (named tail
  block); the chapters walk reads by them (no second parser).
- mp4.rs: the top level is walked to the `moov` only (`boxes_partial_to`), the moov read ONCE for the `udta/chpl` and the
  chapter-track halves (was walked and read twice); the `moof`s are walked only when the moov names a chapter track
  (STRIACHAPTERSQTMORE's samples in a moof: its KAT has no `mvex`, so the condition is the chapter track, not `mvex`).
- walk.rs: `Demuxer::walked_past()`: the last walked Cluster's end once the walk reached the Segment's end.
- `chapters_of` / `mkv::chapters` over bytes in hand: a "not yet" walks on from the first Cluster (every Cluster is in
  hand), so every slice caller reads what it read (demux_core's chapter KATs).
- stria nle/mod.rs `from_media_at`: `chapters_at(src, None)`; "not yet" lays no markers at the open (owed below).

## Figures (tests/media_at.rs `chapters_at_reads_only_where_chapters_can_lie`, a counting source; logs/sr1546-pins.txt)

| source | before (42323701e) | after |
|---|---|---|
| 2-hour cue-less 8 Mb/s testkit WebM (7,207,178,653 B) | 7,200 calls, 3,718,656 B, `[]` | 1 call, 32,768 B, NotYet at its first Cluster |
| mp4 with chpl chapters | 1, 32,768 | 1, 32,768 (2 chapters) |
| matroska with Cues | 6, 163,921 | 4, 33,442 (none) |
| matroska without Cues, with Chapters | 1, 32,768 | 1, 32,768 (2 chapters) |
| matroska without Cues (pattern video) | 5, 163,840, `[]` | 1, 32,768, NotYet |
| wav / bare ADTS | 1, 32,768 / 1, 13,292 | the same |
| 2-hour fragmented MP4 (mfra) | 14,401 calls, 239,617,053 B (the go-red's figure) | 1, 32,768 |
| 2-hour progressive MP4, moov last | — | 130, 4,203,101 (the moov) |

The 7,261 of nocues/editor.md was `from_media_at` through `file_at`'s chunking; the same walk counted here is 7,200.
The six files: the same chapters as before (the timelines equal through both doors, `a_media_edl_through_its_source...`);
the pattern video's answer is "not yet" where it was an empty list (no markers either way).
Chapters after the Clusters (built in the test): no Cues -> NotYet; walked to the end, `chapters_at(src, walked_past)`
reads them; with Cues -> read at once.

## Go-reds (each alone, seen red, restored sha256-identical; logs/)

- sr1546-gored-walk-on: the head stop removed (walk on from the first Cluster): the six files' pins red, giving exactly the
  old figures (6 / 163,921 and 5 / 163,840).
- sr1546-gored-mp4-past-moov: the MP4 walk not stopped at the moov: fragmented 2-hour film 14,401 calls, red.
- sr1546-gored-notyet-as-none: "not yet" answered as none: the 2-hour film's assert red (`Read([])`).

## Runs

demux_core lib 29, seek_index 18, spans_nocues 6, spans_walk 6 (1 ignored, as at the cut); stria media_at 5; nle
media_edl 2; `cargo check -p demux_core` (no_std) rc=0. Warnings equal to the cut's run.

## Owed (found here, not built)

- CHAPTERS-AFTER-WALK: `from_media_at` lays no markers for a "not yet" answer; once the editor's walk reaches the reel's
  end (`walked_past`), `chapters_at(src, Some(end))` reads them: the editor should lay them then (with the SR1548 census).

Rows: BP-handlers-6 kept, its NLE-FROM-MEDIA-AT clause extended in place; BP-handlers-4 / BP-shape-2 kept (demux_core is
the one no_std core; stria's one line only calls it).
