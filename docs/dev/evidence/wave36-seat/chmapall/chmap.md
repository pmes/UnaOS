# RENDER-CHANNEL-MAP-ALL (SR1463): 3 to 8 channels downmixed in the core's ONE map; the Player's to_stereo retires into it at SR1455

Built on 98f2c27c8, after the LONGPLAY join. MEASURE: PASS with conditions (a)-(d).

## The hunks, named
- **timeline_core render/sound.rs:**
  - `maps` gains (3..=8 -> 1|2);
  - `sides_q16`, new: THE downmix, documented with the default layout per count;
  - `mix_mapped`'s many-channel arm calls `sides_q16`; 5.1 is unchanged.
- **timeline_core render/tests.rs:** `chmap_four_channels_are_refused_by_name` is replaced by:
  - `chmap_three_to_eight_channels_downmix_by_bs775`;
  - `chmap_nine_channels_are_refused_by_name`;
  - `chmap_full_scale_clamp_count_per_layout`.
- **stria nle.rs:**
  - RenderError::Format's sentence;
  - the bare door refuses AIFF at 4 to 8 channels (condition (a)).
- **export_core drive.rs:** DriveFail's Format sentence.
- **Tests:**
  - export_core tests/kat.rs: 1 pin;
  - stria tests/nle.rs `a_mono_and_a_stereo_reel_play_stereo`: 1 pin;
  - stria tests/filefacts.rs: the 4-channel pin moved, and a new one-hot order proof.

## The rule (the map's doc in sound.rs)
WAVE order. c = 46341 / 65536 (1/sqrt 2), LFE dropped, unnormalised. -> mono is (L + R) / 2 with one floor.

| count | default layout | L | R |
|---|---|---|---|
| 3 | FL FR FC | FL + c FC | FR + c FC |
| 4 | FL FR BL BR (quad) | FL + c BL | FR + c BR |
| 5 | FL FR FC BL BR (5.0) | FL + c (FC + BL) | FR + c (FC + BR) |
| 6 | FL FR FC LFE BL BR (5.1) | today's, byte for byte | |
| 7 | FL FR FC LFE BC SL SR (6.1) | FL + c (FC + SL) + BC/2 | FR + c (FC + SR) + BC/2 |
| 8 | FL FR FC LFE BL BR SL SR (7.1) | FL + c (FC + BL + SL) | FR + c (FC + BR + SR) |

- **(b) Ambiguous counts:** 4 is quad or 3.1, 5 is 5.0 or 4.1, 6 is 5.1 or hexagonal, 7 is 6.1 or 7.0. The rule is the
  default layout above. A container's channel mask is not honoured (owed: CHANNEL-LAYOUT-MASK).
- **More than 8 channels:** still `Error::Format`.
- **A named FIX against the Player's old float to_stereo:** for 7 and 8 channels it read index 4 and 5 as the surrounds
  and DROPPED SL/SR (and, for 6.1, treated BC as a left surround). The core includes them.

## (a) WAVE order BY PROOF, per decoder that can hand more than 2 channels

| decoder | where its order becomes WAVE | proof here |
|---|---|---|
| WAV / PCM in WAV | WAVE order by definition | one-hot, 6 channels (`filefacts_wave_order_one_hot_per_decoder`) |
| FLAC | its spec's channel assignment for 3 to 8 IS WAVE's order | one-hot, 6 and 8 channels |
| AIFF | 3 channels: L R C (AIFF 1.3) = WAVE's | one-hot, 3 channels |
| AIFF 4 to 8 | AIFF 1.3: 4 = quad OR L C R S; 6 = L Lc C R Rc S: NOT provable | REFUSED by name at the bare door: "an AIFF's order for that count is not WAVE's (AIFF 1.3), so it is not mapped" |
| Vorbis | Vorbis I §4.3.9's order remapped: audio_core `vorbis::wave_order` (bare files) and gneiss_pal audio_track (containers): the same table twice | by reading, plus v07.ogg's LFE agreeing with Chromium at 137.9 dB on index 3 (SR1452); no in-tree encoder for a one-hot file |
| AAC | aac/mod.rs: "Output channel order is the WAVE order", mapped from channelConfiguration / the PCE | by reading; no multichannel encoder in the tree |
| Opus | family 0 only (mono/stereo); multistream refused by name (opus/mod.rs:40) | cannot hand more than 2 |
| PCM in MP4 / Matroska (sowt, twos, lpcm, A_PCM) | the stored order is taken as WAVE: today's SR1394 rule for 5.1, now also 3/4/5/7/8 | UNPROVEN for an MP4 whose `chan` box states another layout (the demuxer does not read it). Named, owed with CHANNEL-LAYOUT-MASK. Not refused, because refusing would move SR1394's own 5.1 pins on the same assumption. |

## (c) Full scale
The downmix is unnormalised by design, as 5.1's always was. On a full-scale frame (32767 on every channel), each side's
value before the clamp is:

| channels | L = R before the clamp |
|---|---|
| 3 and 4 | 55,936 |
| 5 and 6 | 79,106 |
| 7 | 95,490 |
| 8 | 102,276 |

The i16 road clamps 2 of 2 sides on every layout (asserted: `chmap_full_scale_clamp_count_per_layout`). SR1466's float
road does not clamp.

## (d) Every moved pin and sentence, old -> new
- stria RenderError::Format:
  - old: "source {} audio {rate} Hz x{channels}: no downmix for that many channels (mono, stereo and 5.1 play in any project)"
  - new: "source {} audio {rate} Hz x{channels}: no downmix for {channels} channels (1 to 8 play in any project)"
- export_core DriveFail Format:
  - old: "... no downmix for that many channels (mono, stereo and 5.1 play in any project)"
  - new: "... no downmix for {channels} channels (1 to 8 play in any project)"
- export_core tests/kat.rs: the Format pin, 4 channels -> 9 channels, with the new sentence.
- stria tests/nle.rs `a_mono_and_a_stereo_reel_play_stereo`: the refused reel, pcm_reel(4) -> pcm_reel(9), with the new
  sentence.
- timeline_core render/tests.rs `chmap_four_channels_are_refused_by_name` -> the 3-8 closed-form test, plus the
  9-channel refusal. The "a project of only 4-channel reels keeps them" clause is kept.
- stria tests/filefacts.rs `filefacts_four_channels_pinned_to_the_map`:
  - old: a 4-channel AIFF played alone at x4, and was refused beside stereo;
  - new: a 4-channel AIFF is refused at the door by name, and a 3-channel AIFF beside stereo downmixes.
- 6 -> 2 and 6 -> 1: byte-identical. `chmap_five_one_downmixes_by_bs775` is unchanged and green.

## Go-red
The LFE folded into 5.1's left side turns 3 tests red: `chmap_five_one_downmixes_by_bs775`,
`chmap_chunks_and_underruns_are_byte_equal` and `chmap_three_to_eight_channels_downmix_by_bs775`. Restored.

## Suites
By name: timeline_core chmap 13; export_core kat 5; stria filefacts 13; the stria nle pin. Then timeline_core whole and
the four crates once (suites-1463.txt).
