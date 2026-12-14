# STRIARENDER — R1: the decoder source's read pattern and largest reach (as built at C2)

The renderer never sees bytes and never asks for a whole reel. It asks the face's `timeline_core::render::Source` only:

1. `facts(tl, src)`, `duration(src)`, `keyframe_ns(src, kind, t_ns)` (an index lookup: the keyframe at or before `t_ns`).
   Asked at `Renderer::new`, at every run open and on every refill.
2. `open_video(src, key_ns, proxy)` at a keyframe, then `VideoRun::pull` FORWARD ONLY. A run holds at most one picture past
   the target (`peeked`) and the last shown (`last`). Going back is always a NEW open at a keyframe.
3. `open_audio(src, key_ns, channels)` at the keyframe at or before (target - the stream's pre-roll `AudioFacts::preroll`),
   then `AudioRun::read` forward only, into a buffer the renderer owns (blocks cut to fit carry `pts = None`).
4. `seq_*` (one sequence file per call), `title(...)` (one card per call).

Largest reach:
- Video lookbehind: one GOP (the keyframe at or before the target), for a seek and for each reverse refill (one refill per
  back-cache depth, at most `schedule::BACK_CACHE` = 16, of backward steps).
- Video lookahead: one picture, plus the decoder's own reorder delay (the source's).
- Audio lookbehind: the pre-roll P (0 for PCM) plus, when resampling, the sinc's delay (`Sinc::delay()`, 16 x from/to frames
  going down). Kept pitch adds its anchor: up to 1 s + rate/25 frames x speed before the output frame.
- Audio lookahead: the sinc's delay + 1 frame; kept pitch reads in blocks of 4096 frames.
- A reversed audio layer reads a run forward from its lowest tick. Under a budget it reads windows of
  `free / (channels x 4)` frames from the run's high end down, each a reopen at the keyframe at or before
  (window start - sinc delay - 1 - P). With the pre-roll honoured, every window is byte-equal to the one-window read
  (test `striarender_sound_preroll_makes_reverse_windows_exact`, windows 1000 / 100 / P+1 frames; go-red P ignored).

No render job needs a whole reel. Whole-file reads today are source-side only: `Demuxer::open(Vec<u8>)` (the face's
choice), the waveform scan and the export mux. What a piecewise ring-3 source still needs is in demux_core
(DEMUXSEEK-WINDOW: `open_indexed` spans only grow), not in the renderer.
