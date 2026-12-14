DESIGN — RENDERGUARD (SR1400) + SOURCEINDEX-ONE (SR1401), base c14639468, executor striarender

== MEASURED FIRST: the lying source on today's core (render/lies.rs, 18 tests, debug: overflow checks ON) ==
PANIC inside the core (8):
  audio read claims > out.len()      sound.rs:115:46   slice `block[skip..frames*ch]` out of range
  facts.pic_bytes = usize::MAX       video.rs:200:53   `cx.raster() + pic_bytes` add overflow
  facts u32::MAX x u32::MAX          render.rs:325     `black` repeat: capacity overflow
  Options.raster u32::MAX^2          render.rs:325     same
  picture u32::MAX^2 (facts 4x2)     video.rs:140:48   Shot::rgba `w*h*4` mul overflow
  Picture::bytes()=MAX, reversed     video.rs:39/117   Run::held / Runs::held `.sum()` overflow
  sequence file u32::MAX^2           view.rs:255:71    blit_policy `sw*sh*4` (reached from reel_rgba)
  title card u32::MAX^2              view.rs:255:71    same
ADMITTED silently (9): facts 4x0 · facts 16385x2 · picture 16385x2 · picture 4x0 · one bytes()=MAX held ·
  Options.raster 16385x2 · rgba_into writes 8 of 32 bytes · title card 7 bytes for 4x2 · sequence file 7 bytes for 4x2.
Correct (1): facts 16384x2 admitted.  In release (no overflow checks) the four products above WRAP: the bench's bug.

== DECODER LIMITS (measured) ==
  h264_core 16384 (ps.rs:306) · h264enc_core 16384 (lib.rs:510, so no export can encode past it anyway)
  hevc_core 16888 (ps.rs:753, level 6.2 Sqrt(8 MaxLumaPs)) · vp8 16383 (14-bit syntax)
  av1_core, vp9_core: no tree limit, 65536 by 16-bit syntax · pixel_core 65536 a side, 2^26 px (stills, sequences,
  panoramas) · raw_core 65536, 2^29 px.  LEGITIMATELY OVER 16384: an HEVC 6.2 picture up to 16888 wide, an AV1/VP9
  stream, a panorama still or sequence file. Kept at 16384 (the bench's, h264's and our encoder's); such a reel is
  refused at Renderer::new BY NAME, never later.

== SR1400 RENDERGUARD (timeline_core render*.rs; new render/guard.rs) ==
1. `pub const MAX_SIDE: u32 = 16384`. THE BOUND, stated once: MAX_SIDE^2 * 4 = 2^30 < 2^32, so a w*h*4 of checked sides is
   computed in u32 and never overflows u32 or a 32-bit usize (`const _: () = assert!(usize::BITS >= 32)`; no 64-bit assumed).
   The type carries it: `pub(crate) struct Dims { w: u32, h: u32 }`, built ONLY by `Dims::new(src, w, h) -> Result<Dims, Error>`
   (0 < side <= MAX_SIDE), with `rgba_len(self) -> usize` = (w*h*4 in u32) as usize. Every RGBA length in render*.rs comes from it.
2. Errors (public enum, two additive variants):
   `Size { src: Option<SourceId>, w: u32, h: u32, max: u32 }` (src None: the caller's raster), and
   `Count { src: SourceId, what: &'static str, said: usize, room: usize }` (what: "audio read", "title card",
   "sequence file", "planes"): a source handed a count its buffer does not hold.
   The core has no Display (none today); the host words both in `from_core` (two arms, needed: its match is exhaustive):
   "source N picture WxH is larger than 16384 on a side" / "the raster WxH is ..." / "source N audio read: S claimed, R held".
   THIS TOUCHES nle.rs OUTSIDE the SourceIndex body (from_core only). The bench's ring-3 match needs the same two arms.
3. Applied:
   a. Renderer::new: every SCHEDULED reel's facts (step src, mix src, stack layer srcs; video and seq facts) -> Size{Some(id)};
      facts (0,0) is the trait's "the container states none" and stays admitted (title_size already skips it); ONE zero side
      is refused. Then the programme raster (from facts, title rule or Options.raster) through Dims -> Size{..}.
      Options.raster Some with a zero side: TODAY silently None; PROPOSED refused as Size{None} (your "zero side is the same
      refusal"). Host passes None: unchanged. Say if the ring-3 app passes Some((0,0)) meaning "none" and I keep today's.
   b. every picture at pull (`pull`, the one road all runs take): size through Dims -> Size{Some(src)} before any index.
      DEPARTURE: a picture whose size DIFFERS from its facts is NOT refused: the mid-stream size switch (Event::Size switch)
      and a proxy's own track size are features the host pins. Refused: zero side or over MAX_SIDE only.
   c. title card: Still's w,h through Dims, rgba.len() == rgba_len else Count{"title card"}.
   d. sequence file (seq_read and seq_kept): same, Count{"sequence file"}; seq facts checked at new (3a).
   e. planes(): w,h == the picture's size, strides >= w (uv >= ceil(w/2)), y.len() >= y_stride*(h-1)+w, u/v likewise at
      4:2:0 -> else Count{"planes"} (today handed to the sink unchecked).
   f. audio read: frames > block.len()/ch -> Count{"audio read", said: frames, room}. Never sliced.
   g. Picture::bytes() and facts.pic_bytes are COST estimates, not buffer counts: summed and added SATURATING (Run::held,
      Runs::held, own/own_planes/mixed/stack needs). A liar then meets a bounded budget's Room or nothing (unbounded):
      never a panic, never a wrap. Not refused: a decoder's real held cost may exceed w*h*4.
   h. rgba_into writing fewer bytes: undetectable without changing the trait (it returns ()). The core's buffer is
      zero-filled before the call, so a short write shows zeros, never stale or uninitialised bytes; a test PINS that.
      Alternative `rgba_into -> usize` breaks every face again right after SR1393: not chosen; say if you want it.
4. Products touched (file:line at c14639468): render.rs:325 black (Dims) · video.rs:39 Run::held (saturating) ·
   video.rs:81 fit_pic full (Dims) · video.rs:117 Runs::held (saturating) · video.rs:140 Shot::rgba (Dims) ·
   video.rs:170 Cx::raster (Dims of the programme raster) · video.rs:189 pic_bytes fallback (Dims) ·
   video.rs:200/221/500 raster()+pic_bytes (saturating_add) · video.rs:236 black of a mix (Dims) ·
   video.rs:259 stack need sum (saturating) · video.rs:448-449 the grade rect index (bounded: dst inside the checked raster;
   comment) · sound.rs:92-93 CHUNK*ch (bounded: ch <= u16::MAX, 1024*65535 < 2^26; comment) · sound.rs:115 (checked, 3f) ·
   seq.rs:32 Shot::Rgba (3d). budget.rs is already saturating. view.rs:255 (outside render*.rs, not edited) is reached only
   with checked sides after this arc.
5. Tests (render/lies.rs, the liar above turned into named refusals; each with a go-red, by name): facts 0 side, 16384
   admitted (16384x2 and 2x16384; 16384^2 through Dims::new alone: a 1 GiB black is not allocated in a test), 16385 refused by
   name, u32::MAX^2 facts, picture over limit / zero / u32::MAX^2, bytes()=MAX straight and reversed, rgba short (zeros
   pinned), audio read over, raster option 16385 / u32::MAX / zero, title short / huge, sequence short / huge, planes short.
   All under `cargo test` debug (overflow checks on): "no panic anywhere" is each test ending in Ok or the named Err.
   None => host bytes unchanged: the stria and export_core suites, whole, once.
OWED (seen, not in this arc): a lying PTS. `samples(p - origin)` (sound.rs:101), `f.pts_ns() - r.origin` (video.rs:348)
   overflow on i64::MIN, and a far-future audio pts resizes a silence hole to it (sound.rs:111): RENDERGUARD-PTS.

== SR1401 SOURCEINDEX-ONE ==
The four copies (host nle.rs:278-299 + :1209-1212, kernel vplay.rs:940-953 @a764e87ca, ring-3 source.rs:192-205 per the bench):
  duration: all max(track duration_ns over the reel's video/audio) then whole ticks with 1 us slack; IDENTICAL arithmetic,
    written 4 times (the host twice: duration and media_video_ticks).
  keyframe: host: indexed() -> share(), load_at(i, t), keyframe_before; else keyframe_before. Kernel and ring-3: keyframe_before
    only. RIGHT: the host. On an indexed reel whose loaded window lacks t the others answer None (no seek) or a key inside the
    window (an earlier key than the true one): a longer run-up or a refused clip.
  sequences (not demux): host answers an audio keyframe of a sequence None, kernel Some(t). RIGHT: the host (no audio stream).
WHERE: demux_core, a new `pub mod key` (additive pub fns only; demux_core is no_std+alloc and every face already links it:
  ZERO new dependency edges):
    `pub fn duration_ns(d: &Demuxer, tracks: &[usize]) -> Option<u64>`          the max over the reel's streams
    `pub fn keyframe_ns(d: &Demuxer, track: usize, t_ns: i64) -> Option<i64>`   at or before, the indexed() load included
    `pub fn whole_ticks(tb: Timebase, ns: u64) -> i64`                          the 1 us slack rule (Timebase is demux_core's)
  NOT a timeline_core render::DemuxIndex: it would sit behind `render` (the kernel builds without it) and still need each
  face's reel table (stream map, origins, sequences, proxies), so it would wrap only these same two calls.
Host: Sources::duration, Sources::keyframe_ns and media_video_ticks bodies call them; every pin byte-identical (whole
  stria suite). Kernel not edited. Bench note (evidence renderguard/bench-sourceindex.md): call key::keyframe_ns (which
  adds the indexed load your copy lacks) and key::duration_ns + key::whole_ticks; keep your sequence and title arms.
Files: timeline_core render.rs, render/{video,sound,seq,guard,lies}.rs; demux_core src/key.rs + one `pub mod key;` line;
  nle.rs (SourceIndex bodies, media_video_ticks body, from_core's two arms); LEDGER SR1400, SR1401; evidence renderguard/.
Commits: SR1400 then SR1401, each with whole timeline_core / export_core / stria (+ demux_core for SR1401) once.
