# For the bench's ring-3 source: RENDERGUARD (SR1400)

The ONE renderer (`timeline_core::render`) now guards every size and count a source states, so the app need not, though
it may keep its own stricter admission if its window wants one. Three things change for the ring-3 source and app:

1. **Two new `render::Error` variants**, which an exhaustive match on `Error` must add:
   `Size { src: Option<SourceId>, w, h, max }` (a side 0 or above `max`; `src` `None` is the caller's raster) and
   `Count { src, what, said, room }` (`what` is `"audio read"`, `"title card"`, `"sequence file"` or `"planes"`: the
   source claimed `said` where its buffer holds `room`). Stria's host words them in `from_core`
   (`handlers/stria/src/nle.rs`): "source 3 states a 70000x2 picture; Stria opens a side of 1 to 65536 pixels",
   "the render size 0x2 is refused; a side is 1 to 16384 pixels", "source 1's audio read claims 1025 where 1024 fit;
   refused".
2. **Two limits**, public: `render::MAX_SOURCE_SIDE` = 65536 (what a source may state: facts, each picture, a sequence
   file; above it is refused by name at `Renderer::new` or at the pull) and `render::MAX_RASTER_SIDE` = 16384 (what the
   renderer makes: the programme raster, `Options::raster`, a title card, a fit's output). A source picture between the
   two is admitted: its conversion is asked of your `Budget` (`Error::Room { what: "picture", need, .. }` when it does not
   fit) and then of the allocator by `try_reserve` (`Error::Room` with `free` 0), never an abort. A programme raster taken
   from such a reel is fitted under 16384 keeping its aspect; an Adopt frame above 16384 is fitted as Letterbox.
3. **`Options::raster` with a zero side is now refused** (`Error::Size { src: None, .. }`). `None` is the only "no
   raster"; `Some((0, 0))` used to mean none silently.

Also: `AudioRun::read` returning more frames than `out.len() / channels` is `Error::Count` (it used to panic in the core);
`Picture::bytes` and `VideoFacts::pic_bytes` are summed saturating (a lie meets your budget, never a wrap);
`Picture::rgba_into` is handed a zero-filled buffer, so a short write leaves zeros (owed RGBA-INTO-COUNT: the trait may
later return the count written).

## RENDERGUARD-PTS (SR1402)
A lying pts no longer reaches arithmetic: `pts - origin` saturates (audio and video), a picture's run time is clamped to
+-2^62 ns, an audio block whose pts lies past what the run asks for is the run's end (silence, no hole grown to it), and a
block before the buffered end is dropped. Nothing changes for an honest stream.
