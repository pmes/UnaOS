# For the bench's ring-3 source: SOURCEINDEX-ONE (SR1401)

Your `SourceIndex` over a demux_core `Demuxer` (source.rs:192-205 on your tree, as you described it) is the fourth copy of
lines that now live once in `demux_core::key` (additive pub fns; demux_core is no_std + alloc and already linked by every
face: no new dependency edge). Replace the body with three calls and keep what is your own (your stream map, origins,
sequences and titles):

- `duration`: `demux_core::key::whole_ticks(tb, demux_core::key::duration_ns(&demux, &[video, audio indices])?)` — the
  longest stream, in whole ticks with the 1 us slack (the same arithmetic as yours, now saturating on an absurd header).
- `keyframe_ns`: `demux_core::key::keyframe_ns(&demux, track, origin + t_ns).map(|p| p - origin)`. This ADDS what your
  copy lacks: an indexed reel (`Demuxer::open_indexed`) reads the span holding `t` into a share before asking for the key.
  Without it an indexed reel whose loaded window does not hold `t` answers no keyframe or an earlier one than the file's
  (tests/key.rs shows the window-only answer differing from the file's). The caller's demuxer is untouched.
- A sequence answers no audio keyframe (the host's rule: it has no audio stream); the kernel's copy answered `Some(t)`.

The kernel's `vplay::Reels` (vplay.rs:940-953) is not edited here; it retires with your source.
