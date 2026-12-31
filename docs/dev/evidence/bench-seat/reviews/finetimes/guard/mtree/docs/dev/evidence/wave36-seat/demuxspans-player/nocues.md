# DEMUX-MKV-NOCUES (LEDGER SR1474 / SR1475): a Matroska without Cues opens by its head

MEASURE: PASS by the seat with conditions C1-C7 (both arcs) for (A). This is the record as built.

## C3: the decision is OPT-IN, and the editor's switch is owed by name

- The head-only open is taken only through `OpenOptions::cueless_lazy` (default false, today's whole walk).
- No `_at` caller changes behaviour: stria, audio_core, gneiss_pal and the kernel open exactly as before, with zero edits.
- Proving every editor path over a growing index *through stria* is not done in this arc: import, the facts line, renders
  from 20 points, peaks, proxy attach. So the editor's switch is owed: **NOCUES-EDITOR**.
- That arc opts the editor in, and carries those stria tests against the same reel opened by the whole walk.

## C1: accessors whose answer would be partial on the new open, and what each caller gets

No caller outside demux_core gets a cue-less head-only open today (it is opt-in), so every caller's answer is unchanged.
For the opted-in open:

| accessor | on a cue-less head-only open | callers outside demux_core (all on whole or Cues opens today) |
|---|---|---|
| `index()` | **empty**: the file states no index. The Clusters it has visited are internal, never handed out as an index. | stria nle.rs (editor) |
| `samples()`, `track_samples()`, `samples_from()`, `keyframe_before()` | the loaded window: `open_indexed`'s documented contract, the same as a Cues open today | stria media.rs / nle.rs / decode_swap.rs (SetIndex scan), gneiss_pal audio_track.rs, audio_core container.rs, kernel vplay / player, user-stria |
| `Track::sample_count` | 0 = unknown (the indexed rule) | nle.rs, play-check, kernel vplay, user-stria, audio_core container.rs |
| `survey()`, `key::duration_ns` / `keyframe_ns` | over the loaded window | stria media.rs / nle.rs |
| peaks / waveform, proxy, edit-list lay | stria-level readers of the above | stria nle.rs |

NOCUES-EDITOR's rule:
- Each of these editor readers either moves to the window-aware calls it already makes for Cues opens (`load_at`,
  `try_next_packet`), proven by test;
- or takes the whole answer by an explicit, named call: the whole walk, `Demuxer::open_at`. Its cost is measured in
  costs.md: 180,001 calls / 5.9 GB at 8 Mb/s for a 2-hour film.
- Never a shorter slice that looks complete.

## The rule (as built: demux_core src/mkv.rs tail block, src/lib.rs tail block)

1. **Open.** The EBML header, Segment, SeekHead, Info and Tracks, then the first Cluster, validated; nothing else is read.
   2 calls / 33,280 B for the 2-hour film at any bitrate, against 25,715 / 180,001 / 540,001 calls for the whole walk.
2. **Play** (`try_next_packet`). The next Cluster is found by the Segment's own sizes (one header read: Cues, Tags and
   Void skipped), read alone, and appended.
   - Each track's last sample in a Cluster takes the whole walk's duration: the next Cluster's first block per track is
     peeked (at most 64 blocks).
   - The last Cluster takes the declared Duration's rule.
3. **Seek** (`seek_track` → `load_at`, `mkv::probe_find`).
   - A neighbour is reached by its size.
   - A far Cluster is reached by one interpolated probe (bytes per tick seen so far), then bisection; each probe resyncs
     forward on a validated Cluster.
   - The window then widens back Cluster by Cluster until it holds the reference track's keyframe at or before the
     target: the keyframe the whole walk's seek lands on.
   - Every Cluster validated on the way is kept, so the visit list grows as the film is visited.
4. **Validation (C4)**: `mkv::cluster_at`, all required:
   - the Cluster ID;
   - a well-formed size inside the Segment, or unknown;
   - a Timestamp (1-8 bytes) as the first child after any CRC-32 / Void / Position / PrevSize;
   - the first SimpleBlock, or BlockGroup's Block, parses and names a declared track number;
   - for a known size ending before the Segment's end, a Segment-level ID right at the claimed end.
5. **Timestamps.** A validated Cluster whose Timestamp goes back makes the load fail with `CLUSTERS_OUT_OF_ORDER`, and
   `index_trusted()` turns false. The recourse, as today, is to reopen whole.
6. **Duration.**
   - Info/Duration when stated: today's rule.
   - Else the end of the last Cluster: a backward scan of `last_scan` (default 8 MiB) for the last validated Cluster;
     if none is within it, the seek's own search to the last Timestamp finds it (C6).
   - Either way duration_ns equals the whole walk's (pinned, including with `last_scan` 16 B).

## Residual false-hit odds (C4), per byte position of random payload

- **Known size.** The odds are about 2^-32 (the ID) × ~2^-3 (a size that fits) × 2^-8 (a 0xE7 Timestamp) × ~2^-7 (a block
  ID) × ~2^-7 (a declared track number) × ~2^-29 (a Segment-level ID at the claimed end): about 2^-86. That is nil over
  any file.
- **Unknown size.** There is no end check. The odds are 2^-32 × 2^-8 (the one-byte 0xFF unknown size) × 2^-8 × 2^-7 ×
  2^-7: about 2^-62 per byte, about 2^-29 over a 7.2 GB file. Each resync scans a few MB, so this is negligible.
- **Found while testing: the adversarial residual.** A payload holding a COMPLETE, well-formed one-block Cluster that
  ends exactly where a real Segment-level element begins passes every structural check. My first plant fixture did
  this: a plant straddling the end of a Cluster's last block.
  - No structural rule can refuse it. It is placed only if its Timestamp is at or after the bracketing Cluster's (step 5).
  - Real accidental content cannot do this at the odds above. Crafted content can, and its seek lands on its block. It
    reads as media, so it is never a crash and never an unbounded read.
  - The test fixture now places plants whole inside one block. Each plant passes every check but its target's, and both
    targeted checks have go-reds.

## C5: the resync window, measured (tests/spans_heap.rs, the 2-hour generated WebM, a cold seek = a fresh open)

| bitrate | window | cold seek: mean calls / bytes | worst calls | 1 s of play |
|---|---|---|---|---|
| 1 Mb/s | **32 KiB** | **47 / 677,376** | **50** | 9 calls |
| 1 Mb/s | 256 KiB | 119 / 3,028,480 | 121 | 9 |
| 1 Mb/s | 1 MiB | 356 / 10,791,657 | 362 | 9 |
| 8 Mb/s | **32 KiB** | **144 / 3,807,744** | **185** | 75 |
| 8 Mb/s | 256 KiB | 185 / 5,126,656 | 206 | 75 |
| 8 Mb/s | 1 MiB | 407 / 12,401,152 | 409 | 75 |
| 32 Mb/s | **32 KiB** | **435 / 11,714,048** | **602** | 150 |
| 32 Mb/s | 256 KiB | 486 / 13,377,024 | 639 | 150 |
| 32 Mb/s | 1 MiB | 624 / 17,899,008 | 711 | 150 |

- 32 KiB is fewest at every bitrate, so `RESYNC_WINDOW` is 32 KiB (`OpenOptions::resync_window`).
- The cap `OpenOptions::resync_max` defaults to 16 MiB; past it, the load is refused by name.
- Pinned bounds at 32 KiB: 60 / 220 / 700 calls.

Against today and against Cues, for the 2-hour film:
- **Open:** 2 calls, against 25,715 / 180,001 / 540,001 for the whole walk. A file with Cues: SR1424's head + Cues open
  (the fMP4 + mfra analog costs 12 calls). The generator writes no Cues, so a Cues WebM is not measured on it.
- **Seek:** 47-435 calls mean, against 0 after the whole walk (which holds a 30 MB table) and 3 by Cues (`load_at`).
- **One second of play:** 75 calls at 8 Mb/s, against 54 by Cues. The extra is the per-Cluster duration peek and the
  next-Cluster header.
- **Held:** the visited Clusters (24 B each) and the windows, against the whole walk's 30 MB table.

## C6 / the lying Duration (pinned in tests/spans_nocues.rs)

- **No Duration, no Cluster within `last_scan`.** The search toward the end finds the last Cluster, and the duration is
  the walk's. The editor's "an index open that declares no duration opens whole" therefore no longer fires for such files
  once NOCUES-EDITOR opts in: their duration is never 0.
  - It returns 0 only for a file whose last Cluster the search cannot validate (a corrupt tail), and then the 93 % walk
    comes back. Those are the files the whole walk itself would parse to a truncated end.
- **A lying Duration (3× the film).**
  - `duration_ns()` is the declared value, as the walk says (equality).
  - A seek past the real end clamps to the last keyframe, as the walk's does.
  - Playback ends at the last packet, the walk's.

## C7: a file WITH Cues opens exactly as before

`a_file_with_cues_opens_exactly_as_before`: with the option on and off, the same calls at open and after seeks, the same
index, the same packets. The costs.md pins are unchanged (spans_heap's existing tests are green).

## Equality and go-reds (tests/spans_nocues.rs, 5 tests; the whole walk is the oracle)

**Fixtures:**
- 10 s, 25 fps pattern + 48 kHz PCM.
- Variants: plain; unknown-size Clusters; unknown-size Segment; BlockGroups; laced audio; no Duration; 7-block and
  120-block Clusters.
- Each runs at `last_scan` 16 B, and at 32 KiB / 256 KiB / 1 MiB windows.
- The planted IDs (known-size, unknown-size, noise; known- and unknown-size Clusters; 40 fresh-open seeks each).
- A lying Duration, and Cues present.

**Compared:** every packet from the start (track, pts, dts, duration, keyframe, discard, bytes); every seek's landing
and the 60 packets after it.

**Go-reds, each red on its own:**
| go-red | what broke | result |
|---|---|---|
| G1 | the claimed-end check removed | the known-size plant is taken; red |
| G2 | the track check removed | the unknown-size plant is taken; red |
| G3 | the duration peek removed | the packets' durations differ; red |
| G4 | the widen-back removed | the seeks land wrong; 3 red |
| G5 | the search reduced to "the first Cluster" | 3 red |

**Limits (today's Cues rule):** decode times derived per loaded Cluster, so a reorder depth above 0 extrapolates the
first d at each Cluster (all fixtures here are depth 0). A track with no block in the next Cluster takes the fallback
duration for its last sample there.
