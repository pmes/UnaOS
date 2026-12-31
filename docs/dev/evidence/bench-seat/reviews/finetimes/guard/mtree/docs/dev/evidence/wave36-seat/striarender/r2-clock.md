# STRIARENDER — R2: the clock (as built at C2)

`Renderer::video(src, now, sink)` takes `now: Option<i64>` in timeline ticks and is indifferent to its origin.
With sound (`format()` is `Some((rate, ch))`), the face derives it from played frames: `now = played x tb.den / (rate x tb.num)`.
With `format()` `None` (no audio track in the range), it uses the wall clock: `now = elapsed_ms x tb.den / (1000 x tb.num)`.
`None` is offline (`render_all`): every step, no drop.

- Late picture: the NEWEST step with `out_t <= now` is shown. Each earlier unshown step is DROPPED: its runs advance (the
  decoders pull), nothing is converted, graded, mixed or presented, and `Report::dropped` counts it. No step due:
  `Video::NotDue`, nothing presented (the glass keeps its last frame).
- Sound underrun: `Renderer::sound(src, sink)` writes from the next unsent frame. A sink that takes 0 leaves the pending
  frames as they are (`Sound::Full`), never skipped or repeated. An underrun is the device's silence; the played-frame clock
  stalls with it and the pictures wait.
- Gaps inside the range are silent PCM, so the played-frame clock runs through them.
- Budget: a live drop (a stack layer, a mix) is a named `Refusal` the face shows; under `render_all` any drop is `Error::Room`.

Tests (timeline_core `render::tests`):
- `striarender_r2_clock_drops_to_the_newest_due`: shown 0; at now = 5 shown 5 with dropped 4 and the picture f(src, 5);
  NotDue again; offline next is 6; a video-only range has `format() == None` (the wall rule).
- `striarender_sound_reverse_and_r2_underrun_and_chunks`: a sink taking [0, 0, 7, 1024, 0, 1] frames per offer gets the
  offline stream byte for byte, `pcm_frames == 400`.
