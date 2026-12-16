# FILEFACTS (SR1416): what changed

| file | change |
|---|---|
| unaos/libs/media/audio_core/src/lib.rs | `pub fn bare_format(d) -> Option<Format>` beside `sniff` (11 lines, additive): the one predicate, the five formats, no MP3 guess |
| handlers/stria/src/nle.rs | `Media.bare`; `Media::open` -> `open_limited`, the third door first; `Sources.bare_max_secs` and `set_bare_max_secs`; the import gate takes bare files; `SourceIndex` duration and keyframe of a bare source; `Aud` and `HostAud` read through one `Feed` (the demuxer's packets as before, or a `BareRun`); `byte_len` and the summary's bit rate read the bare file; tail block FILEFACTS (`BARE_*` limits, `bare_of`, `Bare`, `ArcReader`, `bare_seeks`, `adts_rate`, `Media::open_bare`, `bare_table`, `Feed`, `BareRun`) |
| handlers/stria/tests/filefacts.rs | new: 12 tests + 2 `#[ignore]` cost tests; FLAC, AIFF and MP3 built in-test |
| docs/dev/LEDGER.md | row SR1416 |

media.rs (the Player's `open_audio_file`) unchanged. No kernel file, nothing under unaos/crates. Cargo.lock unmoved.
