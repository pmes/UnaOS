# RENDER-PCM-FLOAT (SR1466): the live mix before the one quantisation, for the Player

On SR1464. MEASURE: PASS, as proposed, with conditions (a) to (d).

## Measured first
The mix is FIXED-POINT and quantises each layer at its INPUT (`to_i16(x)` times gain, pan and envelope in Q16, floored
per term, summed in i64, clamped once). So the float road is a second accumulator over the SAME layers, not "the mix
before the clamp".

## The hunks, named
- **timeline_core render/sound.rs:**
  - `Mix.float` / `Mix.out_f`: when float, `mix_chunk` mixes into `out_f` ONLY, so the i64 accumulator costs nothing;
  - `mix_into_f`: the term `x * k * e / 2^32` with the same Q16 k (gain x pan) and e (envelope), the source sample
    unrounded;
  - `sides_f`: `sides_q16`'s layout in f64 (c = DOWNMIX_Q16 / 65536, BC/2).
  - Never clamped. No taps on the float road.
- **timeline_core render.rs:**
  - `PcmSink::takes_float` (default false) and `PcmSink::write_float` (default 0). This deviates from the proposed
    `write_float -> Option<usize>`: `sound()` must know before mixing a chunk, exactly as planes do with
    `takes_planes` / `present_planes`.
  - `SoundState.float` / `pending_f`.
  - `sound_chunk` takes float only on the live road (`live`); `sound()` decides float per chunk before making it, and
    writes a float chunk only through `write_float` and an i16 chunk only through `write`.
  - The offline `render_all` stays i16 (the export's bytes untouched).
- **timeline_core render/tests.rs:** the `pcmfloat` module.

## Conditions
- **(a) The oracle:**
  - (i) Unity (0 dB, centred, no fade): k e = 2^32, so each term is the source sample itself, and to_i16(float) == the
    i16 road byte for byte. Asserted on stereo and on mono -> stereo, through irregular takes
    (`pcmfloat_unity_is_the_i16_road_byte_for_byte`).
  - (ii) Editor mixes, the measured max |to_i16(float) - i16| against the derived bound (one LSB per layer, + 1 for a
    mapped downmix's single floor):

    | case | measured | bound |
    |---|---|---|
    | gain -6 dB | 1 | 1 |
    | pan hard left | 1 | 1 |
    | 5.1 -> stereo | 1 | 2 |
    | 7.1 -> mono | 1 | 2 |
    | crossfade (2 layers) | 2 | 2 |

  - (iii) Float against the old Player's golden f32: proven at PLAYERFACE stage 3 (SR1455), where the Player takes this
    road.
- **(b) Never clamps:** `pcmfloat_never_clamps`: 7.1 -> stereo at +24 dB carries samples past 1.0 exactly where the i16
  road clamps them to +-32767/32768. The Player's device stage TODAY has no clamp in Stria or resonance:
  `AudioOut::push` hands f32 to resonance's ring, and `write_output_f32` copies the graph's samples into cpal's F32
  output, so a sample past +-1.0 reaches the OS's f32 stream, which clips it. Pinned on the Player at SR1455.
- **(c) A float-taking sink gets only float for a chunk:** asserted (`i16_frames == 0` through irregular takes). The
  offline road gives such a sink only i16 (`pcmfloat_offline_stays_i16`).
- **(d) Cost:** the second accumulator runs only when taken. Measured: 20 x 100 ticks of 5.1 -> stereo, i16 road
  25.087 ms, float road 19.261 ms (0.77x). The float road skips `to_i16` and the i128 arm.

## Go-red
The float road clamping its output turns `pcmfloat_never_clamps` red. Restored.

## Suites
By name: pcmfloat 5 (with chmap 13 and size_follow, 18 + 1). Then timeline_core, export_core, stria and nle once
(suites-1466.txt).
