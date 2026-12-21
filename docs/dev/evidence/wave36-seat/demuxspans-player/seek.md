# The bare seek's accuracy contract (C4; DEMUX-READ-SPANS-PLAYER, LEDGER SR1437)

Today (before SR1437) a seek in a bare audio file reopened it and decoded from sample 0 up to the target: EXACT for every
format, its cost the distance (and, read through a source, every byte up to the target). SR1437 keeps the contract and
drops the cost where audio_core restarts sample-exactly: `BareSrc::open_at_sample(target)` asks FILEFACTS's ONE predicate
(`nle::bare_seeks`) and lands through `Decoder::seek_sample` only on an `exact` point, else decodes from the top as before.

Measured (stria `tests/spans_player.rs::a_bare_seek_is_sample_exact_for_every_format_and_states_its_route`; targets 7,919,
a third and two thirds of the file; 4,096 frames from the landing compared bit-for-bit with `audio_core::decode_all`):

| format (vector) | codec | route | accuracy |
|---|---|---|---|
| WAV (test-made, 48 kHz stereo s16) | PCM | seek (table) | exact |
| AIFF (test-made, 48 kHz stereo s16 BE) | PCM | seek (table) | exact |
| FLAC (audio_core a01.ref.flac) | FLAC | seek | exact |
| FLAC (Chromium sfx.flac) | FLAC | seek | exact |
| Ogg Vorbis (audio_core v01.ogg) | Vorbis | seek (bisection, one packet of pre-roll) | exact |
| ADTS (audio_core a01.aac, AAC-LC) | AAC | seek (header walk, one frame of overlap) | exact |
| MP3 (Chromium sfx.mp3) | MP3 | seek (MP3-FAST's walk table, SR1440) | exact |
| HE-AAC (implicit SBR) / Ogg Opus | AAC / Opus | from the top (the predicate: not proven exact) | exact, as before (no in-tree Ogg Opus file: stated, not run) |

Every row is pinned: a landing is either the target itself or the top, never between, and the samples from it are the
whole decode's own. A point audio_core marks inexact (an estimate) is never used: the route falls back to the top.

Cost (`a_late_bare_seek_reads_what_the_restart_needs_not_the_file_up_to_it`, a counting source):
- WAV 1,152,044 B (6 s), seek to sample 240,000 (5 s): 65,536 B read, landed on 240,000 (bound pinned: under 1/8 of the
  file). Before: every byte up to the target.
- Ogg Vorbis v01.ogg 26,793 B, seek to sample 88,200: 55,676 B read (the bisection re-reads pages; a file this short shows
  no saving; printed as measured, not bounded; a long Ogg's cost is owed a measurement, there is none in the tree).
Go-red: the route forced to the top: the exact/route test and the cost test red.

MP3-FAST's count loop at open (media.rs, "no stated length") is untouched; its decoder comes from the Reader (C4).
