# STRIARENDER — design (executor striarender, cut 672feab4d, branch exec-rmbp-striarender)

## ALIGN

(a) CODEX handler: **Stria** (CODEX §2, A/V, "Premiere, VLC": the Studio, a DSP graph, playback). The EDL render engine is
how Stria's editor plays and exports a timeline. Seam: `shared-core`.

(b) BP-shape-2 / BP-handlers-4 / R104: the engine becomes ONE no_std + alloc module, **`timeline_core::render`** (the
editor's core already, BP-handlers-14), behind a new timeline_core feature `render`. Two callers:
(1) the host face `handlers/stria` (`nle.rs` `render` becomes an adapter over it; `nle_export.rs`, `MixMeters`, loudness
and the face keep calling `nle::render` unchanged);
(2) the UnaOS ring-3 app STRIA.ELF (`unaos/crates/user-stria`, wired by the bench's STRIAHOME; §6 below is its call table).
Lines that stay outside the core, each face-only:
- reading a reel (file / VFS / pieces), demuxing it, the decoders, decoder-or-stand-in swap and decoder parking
  (`Vid::open`, `DecodeSwap`, `ReelPark`, `media::AudioSwap`): platform file access plus the decoder crates the core may
  not name;
- the picture's YUV->RGBA conversion (`src_rgba`, yuv_core through the decoder's own frame type);
- the title card's glyphs (text_host on the host, font_core on ring 3);
- the sequence file read and stat (`std::fs` / `SYS_PATH_READ`);
- the clock source, the window present and the audio device write (the sinks).
The kernel keeps its own engine untouched until the bench retires it; no file under `unaos/crates` changes.

(c) Rows kept, each checked against the diff planned in §5:
- BP-shape-2: the module is in the shared core; both callers link it.
- BP-shape-10: no new third-party crate; audio_core is in-tree.
- BP-handlers-4: timeline_core stays the editor's one core; it gains in-tree `audio_core` only, as an optional dep under
  `render`.
- BP-handlers-6: Stria reads through demux_core only; the reads stay on the source side, unchanged.
- BP-ring3-9 and BP-audio-14: no kernel line changes.

Row changed: **BP-handlers-14**, one clause in place: "the render is `timeline_core::render` (both faces); Stria's
`nle::render` is its host adapter". It is anchored at `unaos/libs/media/timeline_core/src/render.rs` and edited in the
commit that switches the host (C3).

(d) LAWS: §0 (charter before code: the module's first doc line is `CHARTER: Stria — shared-core`), §3 (one arc, commit on
my branch, ledger rows, never stash, dependencies in-tree first), §4 (the executor proves its own fixture, Opus), and §5
(go-red by mutation; `cmd > log; echo rc`, never a pipe on a verdict; counts with the sha).

## 1. Measured inventory

Kernel at a764e87ca (`unaos/crates/kernel/src/video/vplay.rs` unless named); host at 672feab4d.

### 1a. Kernel fn -> core
| kernel fn (line) | becomes |
|---|---|
| `Reels`, `Reel`, `origin`, `SourceIndex for Reels` (913-954) | face: the source impl (`render::Source`, which extends `SourceIndex`) |
| `is_edl`, `EdlReport`, `NLE`, `edl_report`, `shown` (906-1005) | face (wire / report); the counters become `render::Report` |
| `edl_task` (1007) | face (job, clock, queue) |
| `edl_run` (1044) step walk | `Renderer::new` (schedule + audio_runs over `tl.playing()`) + `Renderer::video` |
| `EdlRun`, `edl_frame` (1132-1193) | `render/video.rs` `Run` + `frame_at` (the open-or-continue) |
| `edl_take`, `edl_hand_on` (1197, 5650) | `frame_at`'s slot handling over `vmix::hand_on` / `take_outgoing` / `take_stack` (host order) |
| `edl_mix` (1212) | `render/video.rs` `mixed` (the host's `vmix_frame` body) |
| `slot_room`, `slot_room_out`, `heap_room` (1266, 5257, 5216) | `render/budget.rs` `Budget::ask` (caller's budget, not the kernel heap) |
| `edl_refuse`, `refuse_words`, `mix_what`, `layer_refused_line`, `layer_exit`, `fit_exit` | `Report` counters + `Refusal { what, why }` the face prints |
| `unpack`, `pack`, `frame_fnv_rgba`, `coded` | face (0RGB is the kernel's pixel; the core is straight RGBA) |
| `open_colour`, `bitstream_colour`, `colour_rgba_*` (1308-1341) | face (source picture conversion) |
| `mod snd` (1372-1919) whole | `render/sound.rs` (one stream, the host's arithmetic; see D-A1..A6) |
| `snd_pan`, `snd_pan_ramp` (3535, 5328) | `sound.rs` `mix_into` (the host's per-frame pan x gain x env, one clamp) |
| `meter_feed`, `meter_open` (4353-4382) | face (a `PcmSink::track` tap, as the host's `MixMeters`) |
| `edl_graded`, `edl_grade` (3340-3353) | `video.rs` through `Grade::apply` (the host's `graded`) |
| `crop_rgb`, `crop_own`, `out_crop` (3456-3498) | `video.rs` `cropped` (the host's rule, D-V3) |
| `EdlHeld`, `edl_held`, `edl_keep` (3545-3580) | gone: the pts pick holds by itself (D-V1) |
| `speed_note`, `edl_rated`, `edl_tick`, `edl_out_slow` (3654-3711, 5534) | gone: the pts pick (D-V1); the speed line is face wire |
| `title_card`, `card_style`, `card_face` (4304) | core asks `Source::title(text, style, w, h)`; glyph raster face |
| `SeqReel`, `seq_open`, `seq_facts`, `seq_frame`, `seq_skip` (4641-4820) | pick / hold / kept in `render/seq.rs` over `Source::seq_*`; directory scan face |
| `seq_stamp`, `seq_kept_get/put`, `SEQ_KEPT` static (4759-4810) | `render::Cache` (a value the face owns; no static) |
| `seq_hold_frame`, `seq_file_frame`, `seq_hold_bad`, `seq_hold_pick` (5470-5600) | `seq.rs` over `seq::hold_next` |
| `stack_refuse`, `edl_stack` (4829-4892) | `video.rs` `stacked` over `vmix::stack_composite` (host order: fitted, not refused on size) |
| `BackPic`, `edl_back`, `back_serve` (5117-5214) | `video.rs` `back` over `back_step / back_pick / back_keep / back_span` (host shape) |
| `mix_fit` (5239) | `video.rs` `fitted` (the host's `reel_rgba` fit, D-V2) |
| `export_frame` (2570), `place_rgba`, `fit_rgba` (3165-3186) | face (encoder planes path), and `video.rs` `fitted` for the RGBA fit |
| `stack_paint`, `face_preview`, `thumbs_wait`, `shuttle_sound`, `job_sched`, `edit_seed` | face |
| `export.rs` `bus` (351+) offline Mix | gone: the core's stream IS the export's sound (§7) |

### 1b. Host fn (`handlers/stria/src/nle.rs`) -> core
| host fn (line) | becomes |
|---|---|
| `render` (494) | adapter: `Renderer::new` + `render_all` into a `RenderSink` bridge (one `pcm` call per run, as today) |
| `RenderSink`, `RenderReport`, `RenderError` (59-137) | stay (host types); core `Report` / `Error` map 1:1 |
| `Media`, `Sources` (140-299) | stay; `impl render::Source for Sources` |
| `Vid::open`, `Vid::pull` (331-370) | face: `VideoRun` impl (decoder, swap, park) |
| `Vid::show` (373) | core `video.rs` `pick` (pts within tol, hold the last; byte for byte) |
| `Aud::open` (414) | face: `AudioRun` impl (decoder or silent stand-in, channel check) |
| `Aud::take/fill/seat/drain`, `take_at` (428-570) | core `sound.rs` `Buf` (the buffer arithmetic) over `AudioRun::read` |
| `mix_run`, `mix_into`, `to_i16`, `out_f32`, `pan_frame`, `tap_tracks` (576-638, 765-776, 1934) | core `sound.rs` (`out_f32` stays in the adapter: i16 / 32768) |
| `take_rated`, `take_reversed`, `reversed_layer` (1180, 2159-2190) | core `sound.rs` |
| `take_kept`, `Kept`, `kept_q16`, `kept_map`, `KEPT_CHUNK` (2983-3073) | core `sound.rs` (audio_core `stretch::Wsola`) |
| `vid_frame`, `vmix_take`, `vmix_frame`, `vmix_rgba`, `stack_rgba`, `xformed`, `shows_alone` (661-728, 1585, 2067, 2445) | core `video.rs` |
| `reel_rgba` fit / grade / size-line, `reel_fit`, `proxy_fit`, `cropped`, `graded` (891-928, 1194, 1266, 1660) | core `video.rs`; the size-switch log line becomes a `Report` event the adapter logs with the same text |
| `src_rgba` (875) | face (`Picture::rgba`) |
| `vid_back` (2103) | core `video.rs` `back` |
| `title_size`, `title_frame`, `titled` (1126-1155) | core (size rule, `run` drop) + `Source::title` (the cached raster stays in `Sources`) |
| `format_walk`, `mix_format` (3195-3233) | core `Renderer::format` (`mix_format` calls it) |
| `seq_frame`, `seq_frame_hold`, `seq_file`, `Seq::frame_in`, `held_frame`, `keep`, `own_file`, `present`, `hold_step`, `upfail` | pick, canvas index, hold walk, kept set -> core (`frame_in` -> `timeline_core::seq::frame_in`, pure); path, read, stat, skipped set and refusal wording -> `Sources` (source side) |
| `scan_peaks`, `peak_*`, `loudness*`, `MixMeters`, `LoudnessSink`, proxy, relink, doc paths, `synth_source`, `from_media` | stay host (consumers of the render, or file work) |
`nle_export.rs` (its `RenderSink` at :484, `render` at :730) and `media*.rs` (the single-file Player, `AudioSwap`): no change. Measured: they reach the engine only through `nle::render`.

### 1c. Where host and kernel differ (each with the verdict and its reason)
- **D-V1 frame pick.** Host: pts. The first frame within tol of the target is shown, earlier frames are decoded unseen,
  and a later frame holds the last. Kernel: one picture per tick (`at += 1`), with hold and decode-forward patches.
  Verdict: HOST; the kernel's own comment names its rule `NLE-SPEED-KERNEL-FPS owed`. EdlHeld and edl_rated go.
- **D-V2 raster.** Host: every frame is fitted into the programme raster by its reel's policy (`reel_box`,
  `blit_policy` over `FIELD` = opaque black) before mix and crop. Kernel: source size, the outgoing fitted to the
  incoming's size, and the fit done at present. Verdict: HOST; the kernel's own export places each frame into one raster
  too.
- **D-V3 crop under a placement.** Host skips `cropped` when the clip has an `Xform`, because `place_step` crops itself
  (`lib.rs:3975`). Kernel `crop_own` crops, then `place_step` crops again. Verdict: HOST (kernel double crop).
- **D-V4 kept opaque tick (`MixFor::OpacityRun`).** Host hands its own frame on unmixed (`shows_alone`). Kernel mixes at
  full weight. Verdict: HOST.
- **D-V5 stack layer of another size.** Host fits it. Kernel refuses it. Verdict: HOST (the fit rule SR9117 the kernel
  itself adopted for the mix).
- **D-A1 rate.** Host: one stream at the project rate, each layer through `Sinc::at`. Kernel: each track at its first
  reel's rate, converted by the mixer. Verdict: HOST.
- **D-A2 gain.** Host: Q16 gain x Q16 envelope x pan on the rounded i16, i64 sum, one clamp. Kernel: i32 >> 16
  truncation, then a Q8 mixer ramp; it names the gap `NLE-PAN-KERNEL-HEADROOM`. Verdict: HOST.
- **D-A3 reversed and rated together.** Host: through `take_rated`. Kernel: plays at 1x, `NLE-REVERSE-RATED-SOUND-KERNEL`
  owed. Verdict: HOST.
- **D-A4 kept pitch.** Host-only (Wsola). Moves into the core.
- **D-A5 crossfade under layer.** Same model on both (`AudioRun::under`): a second slot summed. HOST arithmetic.
- **D-A6 channel mismatch. SEAT DECIDES.** Host refuses the whole render (`RenderError::Format`, pinned by tests/nle.rs
  "the channel refusal"). Kernel plays that reel silent with a line. I cannot tell which is right. Plan: the core keeps
  the HOST refusal (host byte identity), and the ring-3 face inherits it. Alternative for the seat: a per-layer silent
  refusal in the core, which changes host tests.

## 2. The traits (closed contracts)

```rust
pub trait Picture {                       // a decoded picture, owned by the source until converted
    fn pts_ns(&self) -> i64;              // presentation time on the reel's clock (origin NOT subtracted)
    fn size(&self) -> (u32, u32);         // > 0 both
    fn bytes(&self) -> usize;             // what holding it costs (counted against the budget)
    fn rgba(&self) -> Vec<u8>;            // straight RGBA, w*h*4, its own size, the track's colour applied
    fn stood_in(&self) -> bool { false }  // drawn by a stand-in decoder (counted, never refused)
}
pub trait VideoRun { type Pic: Picture + Clone;
    fn pull(&mut self) -> Result<Option<Self::Pic>, SourceError>; }   // next picture in presentation order; None = end
pub trait AudioRun {
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(i64, usize)>, SourceError>; }
    // the next decoded block, interleaved at the source's own rate and channels, written into `out` (at most out.len());
    // returns (pts_ns of its first frame, frames written); None = end. Blocks are in order; a pts gap is a hole (silence).
pub trait Source: crate::SourceIndex {    // duration() + keyframe_ns() as today (at or before)
    type V: VideoRun; type A: AudioRun;
    fn facts(&self, src: SourceId) -> Option<Facts>;  // origin_ns per stream, (w, h), (rate, ch), Kind::{Media, Sequence{first,last,hold}, Title}
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Self::V, SourceError>; // at a keyframe key_ns
    fn open_audio(&mut self, src: SourceId, key_ns: i64, ch: u16) -> Result<Self::A, SourceError>;   // Err(Format) on channels
    fn seq_present(&self, src: SourceId, n: u64) -> bool;
    fn seq_read(&mut self, src: SourceId, n: u64) -> Result<SeqImage, SourceError>; // decoded upright, every canvas, with its stamp
    fn title(&mut self, text: &str, style: &TitleStyle, w: u32, h: u32) -> view::Still; // w x h opaque card
}
pub enum SourceError { NoStream(Kind), Format { rate: u32, channels: u16 }, Short, Decode(String), Read(String) }
```
SourceError's strings are the source's own words, carried verbatim; the core adds no words to them.

Sinks:
```rust
pub trait FrameSink { fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]);
    fn wanted(&mut self, _out_t: i64) -> bool { true } fn stop(&self) -> bool { false } }
pub trait PcmSink { fn write(&mut self, at: u64, pcm: &[i16]) -> usize;  // frames taken (0 = full); `at` the stream frame
    fn taps(&self) -> bool { false } fn track(&mut self, _at: u64, _track: usize, _pcm: &[i16]) {} }
```

Renderer:
```rust
Renderer::new(tl, range, &src, Budget, Options { raster: Option<(u32,u32)>, rate: Option<u32>, proxy: bool }) -> Result<Renderer, Error>
.format() -> Option<(u32, u16)>   .size() -> (u32, u32)   .report() -> &Report   .refusals() -> &[Refusal]
.video(&mut src, now: Option<i64>, &mut dyn FrameSink) -> Result<Video, Error>   // Video::{Shown(out_t), NotDue, End}
.sound(&mut src, &mut dyn PcmSink) -> Result<Sound, Error>                       // Sound::{Wrote(n), Full, End}
.render_all(&mut src, &mut dyn FrameSink, &mut dyn PcmSink) -> Result<(), Error> // offline: the host's step order, no clock
```
`Cache` (the sequence kept set and skipped set) is a value the face owns and lends: `Renderer::new(.., &mut Cache)`.
There is no thread, lock, static or std in the module, and no decoder crate: deps are demux_core types, pixel_core,
yuv_core and audio_core.

## 3. Memory

The renderer counts what it holds: source pictures (`Picture::bytes`), raster RGBA buffers, the back cache, kept
sequence frames, and audio buffers. It does NOT count file bytes or decoder reference frames (source-side): the face
gives `Budget::bytes(window - image - source reserve)`.

3-track 1080p (V1 + V2 opacity + V3 stack, a transition on V3, A1 + A2). The worst step holds 4 runs (`SLOTS` = 2 +
`STACK_UNDER` 2).

| item | at a 1920x1080 raster | at a 640x360 preview raster |
|---|---|---|
| runs: 4 x (peeked + last) source pictures, I420 8-bit 3,110,400 B each | 24,883,200 B | 24,883,200 B |
| working RGBA: own frame, outgoing (mixed in place), one stack layer | 3 x 8,294,400 = 24,883,200 B | 3 x 921,600 = 2,764,800 B |
| audio: 2 tracks x 2 slots x (1024 + Sinc span) x 2 ch f32, plus the i64 chunk acc | under 0.1 MiB | same |
| **forward peak** | **47.5 MiB** | **26.4 MiB** |
| back cache (reverse), raster RGBA, `BACK_CACHE` 16 | 132,710,400 B (depth clamped) | 14,745,600 B |
| sequence kept set | min(`seq::KEPT_BYTES`, free / 2) | same |

Staying inside the budget, before any allocation of a step:
1. The renderer computes the step's need.
2. If it does not fit, it drops in this order, each a named `Refusal`, and the step still shows: stack layers (`stack`),
   then the mix (`transition` / `opacity`: the incoming shows opaque).
3. The back cache depth becomes min(16, free / raster bytes). A shallower cache changes only how often it refills, never
   a pixel; below 1 it is `Error::Room { what: "reverse", need, free }`.
4. A reversed audio run reads ahead in chunks of min(run, free / (ch * 4)) (§R1).
5. Only the top layer itself not fitting is `Error::Room { what: "picture", need, free }`.

Nothing aborts. The host passes `Budget::UNBOUNDED`, so it never refuses and stays byte-identical.

## R1. Decoder source from ring 3, in pieces (bench requirement 1)

The renderer never sees bytes. It asks only through §2, in this pattern:
1. `facts`, `duration` and `keyframe_ns(src, kind, t)` (an index lookup: the MP4 `stss` / Matroska Cues
   `open_indexed` keeps). These are asked at `new`, at every seek and at every run open.
2. `open_video(src, key)` at a keyframe at or before the target, then `pull` FORWARD ONLY, one picture past the target
   at most (`peeked`). No run ever reads backward. Going back is always a new open at a keyframe.
3. `open_audio(src, key)` at a keyframe at or before (target - lookbehind), then `read` forward only.
4. `seq_present` / `seq_read(n)`: one file per call.

Largest reach:
- **Video lookbehind:** one GOP. The keyframe at or before the target, for a seek and for each reverse refill (one
  refill per back-cache depth of backward steps).
- **Video lookahead:** one picture plus the decoder's own reorder delay (source-side).
- **Audio lookbehind:** the Sinc delay (`Sinc::delay()`, 16 x from/to frames going down, e.g. 32 frames at 96k->48k).
  Kept pitch adds up to 1 s + 40 ms (`take_kept`'s anchor to the whole second, `pre` = rate/25 x q).
- **Audio lookahead:** the Sinc delay + 1. Kept pitch reads in blocks of `KEPT_CHUNK` = 4096 frames.
- **Reversed audio:** reads the run forward from its lowest tick. The renderer reads it in chunks from the run's high
  end down, each chunk a reopen at the keyframe at or before (chunk start - lookbehind). The host's unbounded budget
  takes the whole run in one chunk (today's bytes). Under a tight budget a lossy codec can differ inside its pre-roll at
  a chunk seam; PCM is exact.

No render job needs a whole reel. The whole-file reads today are source-side: `Demuxer::open(Vec<u8>)` (the source's
choice), the waveform scan and the export mux. The gap a ring-3 piecewise source must close is demux_core's window
(DEMUXSEEK-WINDOW: `open_indexed` spans only grow), not the renderer's.

## R2. The clock (bench requirement 2)

The renderer takes `now: Option<i64>` in timeline ticks and is indifferent to the clock's origin. With sound, the face
derives it from played frames: `now = played * tb.den / (rate * tb.num)`. With `format() == None` (no audio track in
the range), the face uses the wall: `now = elapsed_ms * tb.den / (1000 * tb.num)`. `None` is offline: every step, no
drops.

- **Late picture: drop to the newest due.** At `video(now)` the renderer shows the newest step with `out_t <= now`.
  Each earlier step not yet shown is DROPPED: its pictures are pulled (decoders must advance) but never converted,
  graded, mixed or presented, and `Report.dropped` counts them. When no step is due it returns `NotDue` and presents
  nothing; the hold is the glass's (the sink keeps its last frame). Rule taken from user-stria's (a frame past its slot
  is decoded, counted, never converted) and the kernel `present`'s (the newest due wins).
- **Sound underrun: the renderer does nothing.** The stream is sample-exact and continuous. `sound()` writes from the
  next unsent frame. A sink that took 0 leaves the renderer's pending frames as they are (`Full`), never skipped or
  repeated. An underrun is the device's silence; the played-frame clock stalls with it, so the pictures wait (A/V stays
  locked) and the face counts the underrun.
- **Gaps** inside the range are silent PCM, so the played-frame clock runs through them. Only a range with no audio
  track at all has no sound to clock from (the wall rule above).

Closed-form tests:
- **clock_drop.** A 10-tick synthetic timeline: `video(Some(0))` shows 0; `video(Some(5))` shows 5 with
  `dropped == 4`; the presented RGBA == f(src, 5); `video(Some(5))` again is `NotDue`.
- **clock_underrun.** A PcmSink taking sizes cycling [0, 0, 7, 1024, 0, 1] concatenates byte-equal to `render_all`'s
  stream, and its frame count equals `ticks x rate / fps`.
- **clock_silent.** A video-only timeline has `format() == None`; wall ticks drive `video(Some(t))` and show exactly the
  steps `<= t`.
- **clock_offline.** `render_all` presents every step, `dropped == 0`.

## R3. What STRIARENDER needs from audio_core::mix (bench requirement 3; send as is)

**Nothing.** The render engine mixes its tracks itself into ONE PCM16 stream at the project rate, with audio_core as it
stands at 672feab4d:
- `ramp::at(e0, e1, j, n) -> i64`
- `ramp::gain_q16(cdb) -> i64`
- `resample::Sinc::{new(from, to, ch), at(&[f32], first, out_first, n) -> Vec<f32>, delay(), rates()}` and
  `resample::linear_pos`
- `stretch::Wsola::{new(rate, ch), set_rate, push, pull}`

Each face writes that one stream to one output: on UnaOS one `SYS_AUDIO_OPEN/WRITE` stream (ONE mixer source per
program), and in an export the encoder. So the EDL needs no per-track mixer sources, no `set_gain_ramp`, no `align` and
no offline `Mix`.

Consequence for the bench's `audio_core::mix` design: the kernel mixer's `videoplayer` parts (`set_gain_ramp`,
`gain_at`'s ramp queue, `align`, the `tap`, `export::bus`'s offline capture) serve only the kernel EDL mode, and retire
with it. The mix engine needs only what every program source already uses (open at a rate, write, end, state, the
per-period saturating sum and master). Stria asks for no new signature.

## 4. Proof plan

Synthetic `Source` in `timeline_core/src/render/tests.rs`:
- **Picture:** a constant w x h RGBA = `[src*40, t & 255, t >> 8, 255]`, where t is the source tick (pts = t x tb).
- **Sound:** sample i = `(src*1000 + i % 997) as f32 / 32768.0` (exact in f32).
- **Keyframes:** every 10 ticks.

Expected values, closed-form per test (one go-red each, by a named one-line mutation):
| test | expected | go-red mutation |
|---|---|---|
| cut | t < c: f(A, in_A + t); t >= c: f(B, in_B + t - c) | `pick` tol +1 tick |
| dissolve d ticks | per channel: blend of f(A) and f(B) at weight (k+1)/(d+1) by pixel_core's nonpremult formula written out in the test | weight k/(d+1) |
| opacity p% over V1 | same formula at p/100 | swap layer order |
| stack (3 layers) | nested formula bottom-up | drop stack composite |
| speed 2x / 0.5x | f(src, in + 2t) / f(src, in + floor(t/2)) | hold off |
| reverse | f(src, in + len - 1 - t) | back_pick oldest |
| crop / grade / fit | crop bars FIELD; `Grade::apply` per pixel; letterbox rows | crop twice (D-V3) |
| gain -6 dB | `clamp(round(g_i x gain_q16(-600)) >> 16)` | drop round |
| crossfade | top x (n-j)/n + under x j/n through `ramp::at`, one clamp | clamp per layer |
| pan hard L | R channel 0, L = `pan_mix_q16` x sample | pan index swap |
| rated sound 2x | `Sinc::at` of the source at `rated_hz` (the test calls Sinc directly as the oracle) | rate 1x |
| reversed sound | `reverse_frames` of the forward samples | no reverse |
| chunk invariance | sound in chunks {1, 7, 1024, whole run} byte-equal | j offset 0 per chunk |
| budget | budget under the stack need: `Refusal{stack}`, top two shown; under the mix need: incoming opaque; under one picture: `Error::Room` | refusal order swapped |
| R1 read pattern | a logging source: every open at a keyframe <= target, pulls forward only, max lookbehind <= one GOP / Sinc delay (+ kept 1.04 s), no byte request | open at target, not key |
| R2 clock | the four tests in R2 | drop counted 0 |

Host byte identity, with NO test file edited:
- `cargo test -p stria --test nle` (1,393 tests, incl. `NLE6UTP1_NLE_PIN` 0xfe2954c3c76508b4, the NLE4 sample KATs, the
  channel refusal, STRIACOLORLIFT's pinned EDL+fnv)
- `--test nle_export` (41, incl. `NLE6UTP1_NLE_EXPORT_PIN` 0xe1498435238bff8e, `H264ENCTWOPASS*` pins)
- `--lib nle_face` with `tests/face_goldens.txt` (24 goldens)
- `--test audio`, `media`, `onekeys`, `wordroad`
- `cargo test -p nle`

Host go-red: mutate the core's `to_i16` rounding to truncation and `stria --test nle` goes red; mutate `pick`'s hold and
nle goes red. Both are run and quoted, then reverted. The no_std check is `cargo build -p timeline_core
--no-default-features --features render`, with a go-red (a planted `use std::vec::Vec;` in render.rs fails to build).

## 5. Commit split (SR1359 onward; each leaves timeline_core + stria green except the known font red, no_std passing)

**C1 SR1359 — `timeline_core: STRIARENDER — the render core's video road`.**
- New: `render.rs` (Renderer, traits, Report, Error), `render/video.rs`, `render/budget.rs`, `render/seq.rs`,
  `render/tests.rs`.
- `lib.rs`: one line `#[cfg(feature = "render")] pub mod render;`.
- `seq.rs`: `frame_in` added (pure).
- `Cargo.toml`: feature `render` (default on; the kernel's `default-features = false` leaves it off).
- Video tests, R1 video and R2 clock.

**C2 SR1360 — `timeline_core: STRIARENDER — the sound road`.**
- `render/sound.rs`.
- `Cargo.toml`: `audio_core = { path, optional }`, with `render = ["dep:audio_core"]`.
- **Lock lines (GRANT ASKED):** root `Cargo.lock` gains `audio_core` in timeline_core's dependency list; `unaos/Cargo.lock`
  gains the same line (measured: the two locks that pin timeline_core; user-stria's does not). If the seat refuses, I
  STOP: no core-free alternative.
- Sound, chunk and R1 audio tests.

**C3 SR1361 — `stria: STRIARENDER — the host video road onto timeline_core::render`.**
- `nle.rs`: `impl Source for Sources`, the VideoRun over `Vid`, `render` as the adapter; the moved fns deleted.
- `Cargo.toml` (stria): timeline_core `features = ["render"]` if not default.
- Sound still host this commit: the adapter takes the core's video and the host's existing `mix_run` for runs.
- BP-handlers-14 clause in handlers.md; evidence dir.

**C4 SR1362 — `stria: STRIARENDER — the host sound road onto timeline_core::render`.**
- `nle.rs`: the AudioRun over the host decoder; `mix_run`, `take_*`, `Kept` and `mix_into` deleted.
- Evidence: `docs/dev/evidence/wave36-seat/striarender/` (design.md, gates.log, cargo logs).

Each commit carries its own ledger row at the END of `docs/dev/LEDGER.md` (7 cells, owner `rmbp (Stria)`, status
`fixed-unflown`). `./arroyo gates` and ledger-check run before each commit. No touch of `face.rs`, `face/*.rs` or
`nle_face.rs` (STRIAHOSTROADS's): measured, the adapter keeps `nle::render`'s signature, so nle_face needs no line.
FILE CAP: every new file is under 1,500 lines; `nle.rs` shrinks.

## 6. UnaOS call table (STRIA.ELF, `timeline_core = { default-features = false, features = ["render"] }` + alloc)

| when | call |
|---|---|
| open EDL | `EditorState::open(text, fps)`; `Renderer::new(&tl, t0..tl.end_playing(), &src, Budget::bytes(B), Options { raster: Some(window), rate: Some(48000), proxy: false }, &mut cache)` |
| sound on | `SYS_AUDIO_OPEN(format().rate, ch)` once; else the wall clock |
| each frame loop | `r.sound(&mut src, &mut AudioOut)` (AudioOut::write = `SYS_AUDIO_WRITE`, returns the frames taken); `now` from `SYS_AUDIO_POS` played frames, else `SYS_GETINFO` ms; `r.video(&mut src, Some(now), &mut WinOut)` (WinOut::present = blit + `SYS_WIN_PRESENT_ROWS`) |
| seek / edit | a new `Renderer::new` at the playhead; `cache` kept |
| refusal | `r.refusals()` -> the band note / serial line |
| export | `Renderer::new(.., raster: None)` + `render_all` into the encoder sink (h264enc_core + `build::MuxStream`, `SYS_PATH_WRITE`) |
| source | `impl Source` over user-stria's demux_core reels and its VP8/VP9/AV1/H.264 decoders; `keyframe_ns` = `Demuxer::keyframe_before`; `seq_read` = `SYS_PATH_READ` + `seq::decode`; `title` = font_core card at `view::title_fit_styled` |

## 7. Not moved, and why
- **Decoders, demux, decoder parking, stand-in swap, colour conversion:** the core names no decoder crate. These are
  the source's.
- **The export's encoder sink** (h264enc_core + MuxStream / the host's `VideoEncoder`): both faces already call the same
  cores. A shared encoder sink would put an encoder crate in timeline_core, so it is a follow-on (owed
  STRIARENDER-EXPORTSINK). The kernel's planes pass-through (`export_frame` handing YUV to the encoder) is lost on ring 3
  until that sink takes `Picture`s.
- **The kernel's offline Mix** (`export::bus`): not needed; the stream is already mixed.
- **Title glyph raster:** a face's font. The core owns its size rule and its run drop.
- **Peaks, loudness, meters, proxy choice, relink, file paths:** consumers or file work, not the engine.
- **The kernel's own engine** (vplay.rs, export.rs, mixer.rs): read-only for this arc; the bench retires it in STRIAHOME.

## 8. MEASURE: PASS and its conditions (the seat, built as stated)
MEASURE: PASS — one renderer in timeline_core that the host switches onto in the same arc, with the source as traits and no decoder, thread, lock or static in the core, is the R104 shape; taking the host's behaviour at every measured difference is right because the kernel's own comments name its side as owed and the host's pinned outputs are the proof.
1. Lock grant: root Cargo.lock and unaos/Cargo.lock, the audio_core line in timeline_core's dependency list only; proof `cargo metadata --locked` from the root, unaos/ and each unaos/crates/user-*/ lock.
2. D-A6: the HOST refusal kept; owed STRIA-CHANNEL-MAP (mono in a stereo project plays both sides, the reverse mixes down), not built.
3. `Picture::rgba_into(&self, out: &mut [u8])` into a buffer the renderer counted (replaces `rgba() -> Vec`).
4. `Facts` carries each audio stream's pre-roll P (0 for PCM); every audio open (a seek, a reversed chunk, a kept-pitch anchor) starts at least P frames before the frame it needs and discards them. Test: a source whose first P frames after any open are garbage; chunked reverse byte-equal to one-chunk for {1 s, 0.1 s, P+1}; go-red P = 0.
5. A budget drop (stack layers, a mix) is a named Refusal the face shows, never silent, and NEVER in `render_all`: offline / export that does not fit is `Error::Room`. Tested both ways.
6. Kernel line measured: `unaos/crates/kernel/Cargo.toml:4036` `timeline_core = { path = "../../libs/media/timeline_core", default-features = false, optional = true }` at a764e87ca and at 672feab4d: `render` default-on leaves the kernel build unchanged.
7. Host wire lines byte-identical, printed by the adapter from Report events; listed in the hand-back.
8. Evidence files (a) R1 (b) R2 (c) R3 (d) ring-3 call table (e) memory table under docs/dev/evidence/wave36-seat/striarender/.
9. Load rule before every cargo run; full stria suites once before C3 and after C3 and C4; timeline_core suite per commit.
