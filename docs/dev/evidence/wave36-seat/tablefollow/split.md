# STRIA-FILE-CAP (SR1530): nle.rs and media.rs split along their own seams

Pure moves, SR1507's method (commit e8a67008c; vugowed's sr1513-split-proof.md): each part moved whole, opening with
`use super::*`; the directory's mod.rs declares each part and re-exports it, so every `crate::nle::...` /
`stria::media::...` path resolves unchanged. A private item that moved into a part and is used by mod.rs or a sibling is
widened to `pub(super)` (the module only), each one counted below. No token of any moved line changed but those words.

| was | now | lines |
|---|---|---|
| handlers/stria/src/nle.rs (4,024) | nle/mod.rs: header, imports, the sink, the sources and reels, the meters, the tail blocks to SR915 | 1,455 |
| | nle/blocks.rs: the named tail blocks SR879 to SR10171 (position, proxies, sequences, loudness, peaks, relink, wave cache) | 1,440 |
| | nle/engine.rs: STRIARENDER (the crate's face of timeline_core::render), the export's opening, a reel through its open file, the bare audio door | 704 |
| | nle/road.rs: the Player's road, its live (MSE) source, the table-callers' reads | 453 |
| handlers/stria/src/media.rs (1,557) | media/mod.rs: the Player | 1,100 |
| | media/info.rs: AudioSwap and MediaInfo's lines (bit rates, summaries, a reel's audio) | 251 |
| | media/road.rs: the Player's pictures and sound from the renderer | 225 |

The cuts are at the files' own section markers (`// ---- NAME (LEDGER SRnnn): ... (named tail block) ----`).

## Proof

- Line multiset (logs/sr1530-split-proof.txt): every non-blank line of the two originals is in the new files; the only
  differences are the 56 widened lines (nle 51, media 5: functions, methods, types, consts and fields named one by one
  there, among them `SeqRated`'s two tuple fields on one line and `Host`'s `s` / `tl`) and the new files' headers and
  module lines.
- `cargo build -p stria`: `stria (lib) generated 7 warnings`, the same 7 as before the split (media/road.rs holds no
  `pub` item, so mod.rs imports it with a private `use`; a `pub use` there would have been an eighth warning).
- The source-scan tests that read these files by path, updated in this commit and nothing else in them:
  tests/spans_host.rs `the_host_readers_of_a_source_reel_use_the_fallible_forms` (reads nle/*.rs) and tests/playerface.rs
  `playerface_r104_one_engine_no_player_decode_schedule_or_mix_path` (reads media/*.rs). Go-reds (each alone, reverted,
  sha256 identical; logs/sr1530-go-reds.txt): `try_next_packet` planted in media/road.rs reds the R104 scan; a
  `first_sample(` planted in nle/road.rs reds the reader scan. tests/nle.rs:2058 reads tests/nle.rs itself (unaffected);
  oneface-check.py's `handlers/stria/src/nle.rs` plant is an in-memory fixture, not the file (unaffected).
- blueprint handlers.md re-anchored: 8 references to nle.rs now name nle/mod.rs (every item they name stayed there);
  `AudioSwap` names media/info.rs, the other 2 media.rs references media/mod.rs. 119 lines; blueprint-check findings 0.
- The suites (stria whole, both playerface goldens among them) run once at this commit: their counts are in
  suites.md (the docs commit after this one).

## Missed in this commit, fixed in the next

The in-crate unit test `striaseqdirnames_lists_the_folder` (nle/blocks.rs) also names `nle.rs` (a src folder walk):
red in the suites at 064588057, fixed in the following commit (suites.md).
