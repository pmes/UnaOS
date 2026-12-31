# ONEFACE-FRAMESINK step 1 (SR1415): what changed, old -> new

No assertion line of any test changed; every Player pin is byte-identical (the media binary 54 + the new test, audio 7).

The Player and the bus (handlers/stria/src):
- media.rs: `pub trait FrameSink { present(&Frame, ordinal); levels; levels_rms }` deleted. `Player::tick(&mut self, sink:
  &mut dyn timeline_core::render::FrameSink)`; THE RULE stated once on `Player`'s doc (8-bit 4:2:0 frames offered as planes
  to a planes-taking sink, else / declined: `present(pts_ns, w, h, rgba)` with the RGBA by `Frame::to_rgba_colour` under the
  Player's colour and the track's chroma, the bus's call); `Player::ordinal()`, `Player::take_levels()` (filled from the same
  `due_levels` call at the same point of `tick`), `pub type Levels`; `pub use timeline_core::render::{FrameSink, Planes}`.
- media_bus.rs: `BusSink` holds the tick's one frame; `fire_tick` applies the tick's meters as the callback did (audio-only:
  0x0 frames; a video: accumulated, at most 20), then fires the frame with them; `MediaEnded` still after. Same messages, same
  order.

The sinks (sink code and its call sites only):
- tests/media.rs: `RecSink` (present on (pts, w, h, rgba); the ordinal by `tick_rec`, which reads `p.ordinal()` after each
  tick; 7 call sites, lines 61-62, 105, 127, 144, 168, 276, 1709 at the base); `CountSink` (the ordinal after the tick);
  `RmsSink` (the meters by `take`, pulled after each tick, the ending tick's too); `RgbaSink` (the handed RGBA);
  `Av1InBandSwitchSink`, `Av1InBandSizeSink` (the handed RGBA; their `colour` field and its two construction sites, :1127 and
  :1354, gone: the Player makes the conversion they copied); `Vp9InBandSwitchSink` (takes planes: the planes road is `false`,
  RGBA `true`, the pinned vec unchanged). New: `oneface_framesink_player_presents_through_the_render_sink`.
- tests/audio.rs: `Meters` (present on the new signature; the meters pulled in `Rig::step`, now `&mut Meters`); the unused
  `Frame` import gone.
- tools/play-check/src/main.rs (the seat's decision B): `Capture` keeps the handed (pts, w, h, rgba), its ordinal read after
  each tick, the `--frame` picture taken at that ordinal; `decoded_frames` (a direct decode) feeds `compare_yuv` at every
  presented pts; the `--frame` report reads the kept RGBA (the same bytes: it was the bus's call already). Its unit tests
  (main.rs:560-731) unchanged.
- vessels/aether-shell, tools/aethervideo-check: no line changed (built).

The gate: unaos/scripts/oneface.baseline loses `oneface|handlers/stria/src/media.rs|FrameSink` (23 -> 22).
