# FILEFACTS (SR1416): cost at open, and of a mid-file run (C4), measured once
`cargo test -p stria --test filefacts -- --ignored --show-output --test-threads=1` (dev profile; audio_core is a workspace
member, so it is unoptimised here), logs FF-cost:

| file | bytes | audio | how the length is known | open | peak RSS before -> after |
|---|---|---|---|---|---|
| ADTS, a01.aac repeated to 2 h | 117,767,120 | 7200 s | the decoder's header walk (`Decoder::seek` past the limit) | 0.24 s | 124,692 -> 125,448 kB |
| MP3, untagged, 2 h of built frames | 115,092,000 | 7209 s | a counting decode (4096-frame buffer) | **437.18 s** | 125,528 -> 125,528 kB |

- **Memory stays bounded.** The peak resident set is the file itself; the whole PCM would be 2.5 GB at 2 h stereo f32.
- **The count is bounded in time** by the caller's limit. The decode stops past it and the file is refused by name
  (`filefacts_counted_length_stops_at_the_callers_limit`, a 1 s limit).
- **A mid-file run on the from-the-top road** (MP3, Opus, HE-AAC) costs a decode of the distance: about 0.061 s of dev
  decode per second of audio, so a run opening 1 h into an MP3 decodes for about 218 s in a dev build.
- **The two 2-hour tests are `#[ignore]`** (over 60 s in a dev build): the figures above are their one run.
- **Owed:** MP3-EXACT-SEEK and BARE-COUNT-BY-HEADER (design.md). Until they land, a long untagged MP3 is the slow road, and
  says so here.
