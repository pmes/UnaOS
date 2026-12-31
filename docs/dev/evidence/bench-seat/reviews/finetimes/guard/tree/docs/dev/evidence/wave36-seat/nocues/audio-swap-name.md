# AUDIO-SWAP-NAME-ROAD (LEDGER SR1537): the Player names the decoder its sound comes from, as it names the picture's

MEASURE: PASS (design.md "SR1537 PLAYER-OWED" item 1, recommended and passed). Wrong before: `MediaInfo.audio_decoder`
stayed the open's name while the road's audio run played the stand-in after a refused packet.

## As built (handlers/stria)

- nle/engine.rs `HostAud.shown`: the Player's audio runs store which decoder made each block (1 real, 2 stand-in; the
  Feed's own `stood_in`), as its video runs do (`Vid::shown`).
- nle/road.rs: `OwnedHost.sound_shown` lent to every audio run it opens; `PlayerRoad::sound_real()` (the twin of
  `shown_real`).
- media/road.rs `pump_road`: after each sound call, `MediaInfo.audio_decoder` is the open's name (kept at open,
  `Player.audio_real_name`) or `stand-in`.

## Test (tests/audio_swap_name.rs)

A pattern + PCM16 MP4 whose packets 80..100 are cut to 1,001 B (the PCM decoder refuses: "not whole 2-byte frames"; AAC and
Opus conceal a damaged packet by design, measured: no swap on six junk patterns): played to its end, the names MediaInfo
showed are `pcm`, `stand-in`, `pcm` (the log's `swapped to stand-in` and `swapped back at 2000000000`); a clean stream
shows `pcm` only. Go-red: the name not read (red; restored identical, logs/sr1537-gored-name-not-read.txt).

WAV unity pass-through: NOT built (the brief). Owed with its figures (design.md): WAV sound 1.43x-1.46x of the old Player
in release, 0.08% -> 0.12% of a core; `mix_into_f` 4.88 G of 76.64 G instructions (SR1504 callgrind).

Rows: BP-handlers-6 kept (no reader moved), BP-handlers-4, BP-handlers-14, BP-shape-2 kept.
