# MP3-FAST: what changed

| commit | file | change |
|---|---|---|
| SR1439 d5ee0dce3 | unaos/libs/media/audio_core/src/mp3/mod.rs | `side_of` factored out of `decode_frame`; `Walk`, `WALK_STRIDE`, `take_frame`, `to_top`, `ensure_walk`, `walk_from_top`; `Source::length`/`set_cap` for `Mp3Stream`; `stated`, `cap`, `walk`, `over` |
| SR1439 | unaos/libs/media/audio_core/src/lib.rs | `Source::length`/`set_cap` (defaulted); `Decoder::length`/`set_cap` |
| SR1439 | unaos/libs/media/audio_core/tests/mp3_fast.rs | new: the builder; tests 1, 3, 4 |
| SR1439 | handlers/stria/src/media.rs | the one hunk: the Player's count loop -> `dec.length(u64::MAX)` |
| SR1439 | handlers/stria/src/nle.rs | the door's MP3 length from `length(cap)` |
| SR1440 d5737f211 | unaos/libs/media/audio_core/src/mp3/mod.rs | `seek_exact`, `collect`, `pick`; `walked`/`adopt`; the old seek kept as `seek_estimate` |
| SR1440 | unaos/libs/media/audio_core/src/lib.rs | `Decoder::seek_sample` (`seek(ms)` calls it); `walked`/`adopt` |
| SR1440 | unaos/libs/media/audio_core/tests/mp3_fast.rs | test 2 (the seek), test 3's seek pins, the 2 h cost test |
| SR1440 | unaos/libs/media/audio_core/tests/seek_kat.rs | `testf_mp3`'s three checks: (xing/vbri/cbr, 1152, false) -> ("frames", 0, true) |
| SR1440 | handlers/stria/src/nle.rs | `Bare.walk`; runs adopt it and `seek_sample`; `bare_seeks` takes MP3 |
| SR1440 | handlers/stria/tests/filefacts.rs | the MP3 seek-point pin; the 2 h cost test times a run from 1 h |
| SR1441 | docs/dev/LEDGER.md, this evidence | rows SR1439-SR1441 |

No kernel file, nothing under unaos/crates, Cargo.lock unmoved.
