# STRIA-CHANNEL-MAP — design (SR1393-SR1394; read at 534b50503, built on the join you send)

## ALIGN
- (a) Stria (CODEX §2 A/V).
- (b) BP-shape-2 / BP-handlers-4 / R104: the rule lives in the ONE renderer, `timeline_core::render` (`render/sound.rs`,
  `render.rs`), so the host, STRIA.ELF and the export (export_core drives `render_all`) all get it. Face lines, each named
  below: the host's source reports its reel's own channel count (`HostAud`), the host's and export_core's refusal wording,
  and export_core's test harness (one method).
- (c) Rows kept: BP-shape-2, BP-handlers-4. Row changed: BP-handlers-14's "only a channel mismatch is refused" becomes the
  map, in place.
- (d) LAWS: §3, §5.

## 1. The project's channel count
**Today (measured):**
- `render.rs` `format_walk` (534b50503:649-681) takes `(rate, channels)` from the FIRST audio step (a run's top layer)
  whose reel has audio, over the range. `Options.rate` (the host's `Sources::set_audio_rate`) replaces the rate only.
  `mix_format` (nle.rs:2542) asks `format_of`, the same walk.
- Any layer whose decoder count differs is refused: the host's `Aud::open` (nle.rs:390) returns `RenderError::Format`.

**New:**
- Rate: unchanged (the first audio reel's, or the set rate).
- Channels: `Options.channels: Option<u16>` (1 or 2: the person's project count, like the rate; NEW, additive; the host and the export pass `None` until a face offers the choice, owed STRIA-CHANNEL-CHOICE) when set, else the WIDEST reel among every layer of the range's audio runs (top and under), capped at 2. Every reel mono
  gives a mono project; any reel with 2 or more channels gives a stereo project.
- Why widest, not first:
  - A rate conversion keeps everything; a channel fold-down throws width away. The first reel being mono must not fold a
    later stereo reel.
  - Every sink takes mono or stereo: the UnaOS mixer is PCM16/2 (BP-audio-14), and the AAC encoder is "mono or stereo
    only" (audio_core aac/enc.rs:311).
  - Range-based like the rate (the seat's lean). A range whose reels all match keeps today's count, so no successful
    render changes.
- `format_of` gains the runs (`format_of(tl, steps, runs, src, rate)`; its one caller, `mix_format`, computes
  `audio_runs`, nle.rs:2542-2548).
- Editors' practice (recalled): a sequence's channel layout is the project's or the person's choice; every editor plays a
  mono clip in a stereo sequence on both sides and folds stereo into a mono sequence.

## 2. The map, in the mix's own units
**Measured, mix_into today:** each term is `to_i16(x) * (gain_q16 * pan_q16 >> 16) * env_q16 >> 32` (floored), summed in
i64, clamped ONCE.

**Measured, pan:** `schedule::pan_mix_q16` is a sine law normalised so CENTRE = 65536 on both sides (unity); hard left =
[92681, 0] (+3.01 dB); mono project = unity.

The map sits on the integer samples (after `to_i16`), inside the one product, at the REEL's count `c` -> the project's `p`:
- **c == p:** today's term, byte for byte (by construction: the same code path).
- **1 -> 2:** the mono `x16` is both channels' sample, at UNITY. This matches the pan's centre (a centred mono source is
  65536 on both sides), so a mono reel at centre sounds as loud as it did alone. Recalled practice: unity at centre is the
  common default; a -3 dB pan law is a setting.
- **2 -> 1:** `(L16 + R16)` in the one product, shifted one more: `((L16 + R16) * k * e) >> 33`, floored like every term.
  It is exact (L + R) / 2 with no intermediate rounding: odd sums floor (+1/-1 LSB cases tested). The clamp stays the one
  clamp. Recalled practice: FFmpeg's default mono fold averages; NLE mono downmix is a -6 dB sum.
- **6 (5.1) -> 2:** ITU-R BS.775 (recalled; the Dolby Lo/Ro and FFmpeg default).
  `L = FL + c*FC + c*BL`, `R = FR + c*FC + c*BR`, `c = 46341` (round(65536 / sqrt 2), Q16), LFE dropped.
  Term `= (Lq16 * k * e) >> 48` in i128 (the Q16 sum can overflow i64 through k and e).
  The decoders hand WAVE order (audio_core aac/mod.rs:13; gneiss_pal audio_track.rs:30 remaps Vorbis), and 5.1 is
  FL FR FC LFE BL BR in AAC config 6, Vorbis 6, FLAC 6 and WAV alike.
- **6 -> 1:** the 5.1 -> 2 pair summed and shifted one more (`>> 49`).
- **Any other count (3, 4, 5, 7, 8, more):** refused by name, `Error::Format { src, rate, channels }`, reading
  `source <id> audio <rate> Hz x<n>: no downmix for that many channels (mono, stereo and 5.1 play in any project)`.
  Their layouts differ by codec at the same count (AAC config 4 = FL FR FC BC, Vorbis 4 = FL FR BL BR; 8 = AAC 7.1 wide vs
  WAV 7.1 sides), so a count alone names no layout. Never silence.
- The map's place: the source (`AudioRun::channels`, at open) says what the decoder actually delivers. The facts (the
  container's count) decide the project count; the run's count decides the map, so an HE-AAC v2 mono-in-container reel
  that decodes stereo maps correctly.

## 3. Its place against the rest of sound.rs
- Rated resample (Sinc), reverse (`reverse_frames`) and kept pitch (Wsola) run at the REEL's channel count on f32 before
  `to_i16`, as today. Today `Aud.ch` is the project's: it becomes the run's own (`AudioRun::channels`), so `Sinc::new`,
  `Wsola::new`, the reverse window and the read block use the reel's count.
- The map is linear per frame and applied after them, at the term. Sinc is per channel and linear, and reverse is a frame
  permutation, so both commute exactly up to the `to_i16` rounding the term already does. Wsola is content-adaptive, so
  the map is stated AFTER it (WSOLA chooses its splice on the reel's own channels).
- Gain, envelope and pan are per OUTPUT (project) channel in the same product. On a mono reel in a stereo project, pan
  pans the mono source by the existing sine law; on a stereo reel it balances, as today; a mono project ignores pan, as
  today. This arc does not change pan.

## 4. Meters and taps
`PcmSink::track` is the same terms per track at the project count, so it carries the mapped signal. `MixMeters` meters
what is sent. Nothing changes in form.

## 5. The source contract
- `AudioRun` gains `fn channels(&self) -> u16` (required): what the decoder delivers.
- `Source::open_audio(src, key_ns, channels)` keeps its signature; `channels` becomes the project's count, a hint. The
  source never refuses on it, and the run delivers its own count.
- Impls:
  - the host's `HostAud` opens through a new `Aud::open_own` (nle.rs: `Aud::open` keeps its refusal for its other caller,
    `peak_at`, which asks its own track's count);
  - timeline_core's test `ARun`;
  - export_core's test harness `tests/common/mod.rs:227`'s `ARun` (one method, `channels`, returning the count it builds).

## 6. Pins that move (old -> new), listed before building
- `handlers/stria/tests/nle.rs:265-279` `only_a_channel_mismatch_is_refused` (mono synth A + a stereo PCM16 reel, both in
  0..10): Format refused -> Ok, `channels == 2`, and every frame
  `L = mono + st_L`, `R = mono + st_R` (unity map, the one clamp), closed form. Renamed
  `a_mono_and_a_stereo_reel_play_stereo`.
- `handlers/stria/tests/nle.rs:6763-6774` `striaimportwav_channel_mismatch_is_refused`: the same; renamed
  `striaimportwav_mono_and_stereo_play_stereo`.
- `unaos/libs/media/export_core/src/drive.rs:39` text: "another channel count than the project's" -> "no downmix for that
  many channels (mono, stereo and 5.1 play in any project)". Its pin `export_core/tests/kat.rs:56` follows, with
  `channels: 4`.
- `handlers/stria/src/nle.rs:130` (RenderError::Format's Display): the same words. No test pins it (grep at 534b50503:
  only nle.rs:130).
- `docs/dev/blueprint/handlers.md` BP-handlers-14 "only a channel mismatch is refused": the map, in place.
- Every other pin is byte-identical: a range whose reels all match takes the c == p path, today's code. The proof is the
  existing suites once (timeline_core, stria nle / nle_export / lib, export_core, nle).

## 7. Tests (timeline_core render::tests, synthetic source; one go-red each)
The synthetic source gets per-source channel counts and a 5.1 option.
| test | closed form | go-red |
|---|---|---|
| mono into stereo | both sides = term(mono) through gain | the map at 0.5 |
| stereo into mono | `((L+R) * k * e) >> 33`; samples picked so L+R is odd, +1 / -1 LSB edges | a `/ 2` before the product |
| mixed project | mono track + stereo track: L = m + sL, R = m + sR, the one clamp | clamp per layer |
| pan on a mono reel in stereo | hard left: L = m x 92681 / 65536 x ..., R = 0 | pan before the map |
| crossfade mono -> stereo | the under / top ramps through `ramp::at` per channel | the map on the top only |
| rated 2x mono into stereo | `Sinc::at` at the reel's count, then duplicated | Sinc at the project count |
| reversed mono into stereo | `reverse_frames` at the reel's count | reverse at the project count |
| 5.1 into stereo | BS.775 with c = 46341, LFE ignored (an LFE-only source is silence) | LFE summed |
| 4 channels | `Error::Format` naming the reel and 4 | silence instead |
| chunk invariance | chunks {1, 7, 1024, whole} byte-equal at a mapped layer | j offset 0 |

## 8. Export
AAC and PCM tracks take the project's count (`render_all`'s format), which is now at most 2, mono only when every reel is
mono. export_core changes no line beyond the drive.rs:39 wording (and its kat.rs:56 pin) and its test harness's `channels`.

## 9. Commit split
- **SR1393** `timeline_core: STRIA-CHANNEL-MAP — mono plays on both sides, stereo folds to mono, 5.1 downmixes`:
  - render (sound.rs map; `Aud.ch` the run's; render.rs `AudioRun::channels`, `Options.channels`, `format_walk` widest, `format_of(.., runs)`);
  - tests;
  - the host's `HostAud::channels` (still opened at the project's count, so the host still refuses: byte-identical);
  - export_core's test `ARun::channels`.
  - Runs: timeline_core by name, no_std.
- **SR1394** `stria: STRIA-CHANNEL-MAP — the host plays every reel's own channel count`:
  - `HostAud` through `Aud::open_own`; `mix_format` passes the runs; RenderError Display; the two tests renamed and
    re-pinned;
  - export_core drive.rs:39 and kat.rs:56;
  - BP-handlers-14; for-peter.md; evidence.
  - Runs once: timeline_core, stria (all), export_core, nle.
- SR1395 is not needed (said here, not used).

## 10. for-peter.md
"A mono clip in a stereo edit now plays in both ears, as loud as on its own. A stereo clip in an edit set to mono is folded to mono
instead of stopping the playback. A 5.1 clip is folded to stereo the way TVs do. Before this,
mixing a mono and a stereo clip made the edit refuse to play or export; clips with other speaker layouts (such as 4
channels) are still refused, and the message names the clip."

## MEASURE: PASS (the seat) and what was built for SR1393
MEASURE: PASS — the map sits on the integer samples inside the one product at the reel's own count, a matching project takes today's code path byte for byte, unity at centre agrees with the pan law already in the tree, and a count with no single layout is refused by name instead of guessed. The PASS covers SR1393 (the core, with the host still opening at the project's count). SR1394 is held for Peter's word.

Built as passed, with two refinements stated here:
1. The project count when every layer reel of the range has ONE count is that count, any count (today's rule, byte for
   byte: a project of only 4- or 6-channel reels renders as it did). Only when the counts differ is it the widest capped
   at stereo. "Capped at 2" alone would have moved every all-5.1 project, against "a project whose reels all match is
   untouched".
2. The map runs only when a reel's count differs from the project's; the supported pairs are 1->2, 2->1, 6->2, 6->1.
   Any other pair is the named refusal `Error::Format { src, rate, channels }`, raised where the layer is mixed.
Beyond the design's harness method, `Options.channels` needs `channels: None` in four `Options` literals: the host's
(nle.rs) and three in export_core's tests (drive.rs:20, common/mod.rs, planes.rs:109).
Condition 3, HE-AAC v2: audio_core's `Asc` carries no PS flag, because parametric stereo is signalled implicitly in the
decoded frames. So the host's source knows only the container's count at facts time. A project of only such reels is
mono and each reel folds 2 -> 1 (test `chmap_he_aac_facts_mono_run_stereo_folds_to_mono`). Owed STRIA-PS-FACTS: a source
that knows the delivered count at facts time (by decoding the first access unit at add) reports it, and the project is
stereo.
Condition 1, a seek across a mono stretch into a stereo one (a new Renderer, another count):
- The host face hands every PCM call through `media::to_stereo` into its stereo output (nle_face.rs:1843-1845), so
  nothing reopens and nothing clicks. A mono stream is duplicated exactly as the map does at unity.
- The ring-3 app opens `SYS_AUDIO_OPEN` once; the UnaOS mixer is PCM16/2 (BP-audio-14). It should open stereo always and
  duplicate a mono stream the same way: no reopen.
- The fix that keeps one count for the whole timeline is owed STRIA-CHANNEL-CHOICE (the person's project count, or the
  widest reel anywhere in the timeline).
