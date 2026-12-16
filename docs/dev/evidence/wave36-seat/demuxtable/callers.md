# DEMUX-READ-TABLE: the callers outside demux_core, and what each must change (for TABLE-CALLERS)

C2: the paged table is taken ONLY through `OpenOptions::paged_table` (default false). No caller outside demux_core sets
it, so every caller below gets exactly today's answers in this arc (the full suites at SR1477, zero test edits).

C1: on a paged open the infallible accessors that hand out the table answer EMPTY (never a window) and `paged()` is
true; their first doc line says so and names the twin. The set is closed by test (the source scan). Census at ea674f0c0
(grep over handlers/, libs/, tools/, unaos/libs (demux_core excluded), unaos/crates; src lines, demux calls only).

| accessor on a paged open | answer | twin |
|---|---|---|
| `samples()` | EMPTY | `try_track_samples(i)` per track (or `try_next_packet` for the merged order) |
| `track_samples(i)` | EMPTY | `try_track_samples(i)` |
| `samples_from(i, t)` | EMPTY | `try_samples_from(i, t)` |
| `keyframe_before(i, t)` | None | `keyframe_at_or_before(i, t)` (index in the TRACK, pts ns) |
| `first_sample(i)` | None (already, on every `_at` open) | `sample(i, 0)` + `read_sample` |
| `position()` / `set_position()` / `rewind()` | WHOLE: the merged index, from memory | none needed |
| `seek()` / `seek_track()` | WHOLE: the keyframe from memory; a read fault (paged ctts, no stss) answers None, cursor kept | none needed |
| `survey()` | WHOLE through `try_survey()`; a read fault answers NO streams | `try_survey()` to name the fault |
| `first_pts(i)` / `pts_range(i)` (SR1486) | WHOLE from memory (no read) | none needed |
| `key::keyframe_ns` / `key::duration_ns` | WHOLE | none needed |
| `Track::sample_count`, `Track::duration_ns`, `duration_ns()` | WHOLE (found at open) | none needed |
| `fill_colour` / `try_fill_colour` | WHOLE (the first sample read through its pages) | none needed |
| `share()` | WHOLE: the tables through an Arc, a fresh cursor | none needed |
| `try_next_packet` / `next_packet` | WHOLE: the k-way merge | none needed |

## Moved (SR1486 / SR1487): correct on a whole and on a paged open

| site | was | now |
|---|---|---|
| unaos/libs/media/audio_core/src/container.rs (`open_mp4` units, `MkvTrack::new`, `PcmSource::new`) | `track_samples(idx)` collected: a paged share decoded NOTHING ("mp4: no samples") | `units_of`: `try_track_samples` on a paged open (a fault is `Error::Io`, the face keeping its words, as SR1426 left it), the table in hand otherwise (an index open: its window, unchanged); held by audio_core tests/paged_door.rs (AAC, MP3, PCM paged == whole block for block; a fault at any call is Io and the same block continues) |
| libs/gneiss_pal/src/dsp/audio_track.rs (`Timing::of`) | `track_samples(idx)` min pts | `first_pts(idx)` (memory; SR1486); an index open keeps its window's min; held by gneiss_pal tests/paged_timing.rs |

## What remains: Stria's callers of an accessor that is EMPTY on a paged open (src only; for the arc that flips the default)

Census at this commit; the host files are in another executor's hands and were not touched here.

| site | call | what it computes | twin |
|---|---|---|---|
| handlers/stria/src/nle.rs:211 | `track_samples(i)` min pts | the reel's origin | `first_pts(i)` |
| handlers/stria/src/media.rs:357, :372, :1165 | `track_samples(..)` min pts | the Player's start shift / origin | `first_pts(i)` |
| handlers/stria/src/media.rs:672 | `track_samples(vi).filter(pts < ns).count()` | frames shown before ns | `try_track_samples(vi)` (fallible) |
| handlers/stria/src/media.rs:985, :1025, :1034, :1037 | `position() >= samples().len()`, `samples()` scan | exhausted / the position after a seek | `try_next_packet`'s `Ok(None)`; `seek_track` + `position()` |
| handlers/stria/src/media.rs:1427 | `track_samples(..)` size sum | a track's bytes | `track_bytes(i)` |
| handlers/stria/src/decode_swap.rs:136-137 | `keyframe_before` + `samples()[key]` | the key sample | `keyframe_at_or_before` + `sample(i, k)` |
| handlers/stria/src/decode_swap.rs:249, :272-273, :285 | `samples().len()`, `samples()` scans | the open's identity; a SetIndex over keyframes | `source_key()` + `Track::sample_count`; `try_track_samples(i)` |
| unaos/crates/kernel/src/video/vplay.rs:618, :922 | `track_samples(..)` min pts | vpts0, a reel's origin | `first_pts(i)` |
| unaos/crates/kernel/src/video/vplay.rs:845 | `track_samples(..).take(8)` | a probe line | `try_track_samples(i).take(8)` |
| unaos/crates/kernel/src/video/vplay.rs:952 | `keyframe_before` | a reel's keyframe | `key::keyframe_ns` (whole on a paged open) |
| unaos/crates/kernel/src/video/vplay.rs:1162, :4820 | `samples_from` | the editor's reads | `try_samples_from` |
| unaos/crates/kernel/src/video/player.rs:1568-1569, :2074 | `track_samples(i)` count, a ctts flag | the kernel Player's facts | `Track::sample_count`, `try_survey().streams[i].reordered` |
| unaos/crates/kernel/src/video/player.rs:1750, :1883, :2175 | `track_samples(i)` units | the kernel Player's units | `try_track_samples(i)` |
| unaos/crates/user-stria/src/main.rs:329 | `track_samples(i)` min pts | vpts0 | `first_pts(i)` |
| libs/gneiss_pal/src/dsp/video.rs:394 | `track_samples(0).nth(1)` | a `#[cfg(test)]` unit test over a Vec open | none (tests keep the whole table) |

Callers that need no change (whole on a paged open): nle.rs:200 `try_fill_colour`, :268 `survey()` (whole; a fault
answers no streams: prefer `try_survey`), :323 / :1259 `key::duration_ns`, :330 `key::keyframe_ns`, :370-371 / :439-440
`share()` + `seek_track`, :2462 `sample_count`; media.rs:527 `survey()`, :620 / :1019 `seek`; media_open.rs:89 / :102
`fill_colour`; audio_core container.rs:250 `sample_count`; play-check main.rs:347 `sample_count`; vplay.rs:118 / :126 /
:747 / :1062 `sample_count`, :612 / :769 / :1475 / :1758 / :4314 `share()`, :620 `seek`, :1310 `fill_colour`;
user-stria main.rs:330-331 `sample_count`, :343 / :347 / :613-615 `share()`, :627 `seek`.

## The rule for TABLE-CALLERS

TABLE-CALLERS may flip `OpenOptions::paged_table`'s default to true ONLY when no caller of an infallible accessor in the
first table (samples, track_samples, samples_from, keyframe_before, first_sample) remains on a path that can hold a paged
open: every row of the second table moved to its twin, each exercised by its own tests over a paged open, and audio_core's
`open_demuxed` already reads its units through `try_track_samples` on a paged open (SR1487); the kernel's and user-stria's
calls are the bench's to move with the host's.
