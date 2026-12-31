# STRIARENDER — the owed encoder sink (STRIARENDER-EXPORTSINK), for the bench's arc cut from the C2 tip

**What it takes.** The render core's offline road, `Renderer::render_all(src, frames, Some(pcm))`, with:
- one `FrameSink` per picture: `(out_t, w, h)` plus the picture;
- one `PcmSink` taking the ONE mixed PCM16 stream at the project rate (the export's sound, with no mixer in between).

To avoid the RGBA round trip, the sink trait should take the step's picture itself when nothing was mixed, as planes:
an unmixed 8-bit 4:2:0 frame goes to the encoder as `h264enc_core::Yuv420` with its colour. That is the kernel's
`export_frame` rule, vplay.rs 2560-2583. A mixed, graded, cropped or fitted frame stays RGBA.

The core change it needs is one optional method on `FrameSink`:

    fn present_planes(&mut self, out_t, w, h, p: &dyn Planes) -> bool

The renderer calls it first for a frame it would hand on unconverted; `false` means "send RGBA". `Planes` is a
`Picture` capability the source implements.

**Crates it names.** `h264enc_core` (`RgbaEncoder` / `Encoder`, `Config.rate` CBR, B pictures) and
`demux_core::build` (`MuxStream`: `Mp4Stream` / `MkvStream`, `Container::of` by extension, `coded_video_track`,
`pcm16_track` / `mp4a_track` + `mp4a_edit_list`, `Mp4Extras` chapters and colour). For AAC it also names `audio_core`'s
`aac::enc::Encoder`.

**Where it lives (proposal).** A sibling core, `unaos/libs/media/export_core` (no_std + alloc). It implements
`timeline_core::render::{FrameSink, PcmSink}` over a byte-writer trait (`write_at(offset, bytes)`, `len()`) that each face
supplies: std file on the host, `SYS_PATH_WRITE` on ring 3. It depends on timeline_core (render), h264enc_core,
demux_core and audio_core, so timeline_core names no encoder.

**What the two exports do differently today.**
- Host `handlers/stria/src/nle_export.rs`:
  - a `RenderSink` over `nle::render`;
  - a `VideoEncoder` seam: `PngSequence` (pixel_core), `RawSequence` (+ `video.json`), `H264Encoder`, the last fed RGBA
    through `yuv_core::from_rgba`, every frame (no planes path);
  - audio as a streamed WAV, an audio-only `sowt` MP4 or AAC;
  - muxes ONCE at `finish` (`build::mp4` / `build::mux`, `Layout::Mp4`), holding the coded units in memory;
  - two-pass rate options (`H264ENCTWOPASS*` pins);
  - progress ticks and stop.
- Kernel `unaos/crates/kernel/src/video/export.rs` (at a764e87ca):
  - rides vplay's EDL job (`Sink::Encode`);
  - unmixed frames go to the encoder as planes (`export_frame`), mixed ones as RGBA;
  - streams the mux unit by unit through `build::MuxStream` and the VFS writer (`put_file` / `write_all_at`);
  - captures sound through an OFFLINE `audio::mixer::Mix` (`export::bus`); the render core's one stream replaces it;
  - `--bitrate` CBR, `--aac`, container by extension, colour primaries from the reels (`set_reels`), chapters
    (`set_extras`).

The shared sink should take the kernel's STREAMED mux (bounded memory: the ring-3 window) and the planes path, plus the
host's encoder choices (PNG / raw / H.264, two-pass) as encoder options.
