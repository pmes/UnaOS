# STRIARENDER — the UnaOS ring-3 call table (STRIA.ELF)

Cargo: `timeline_core = { path = "...", default-features = false, features = ["render"] }`, plus alloc.
The `render` feature pulls in-tree `audio_core`.

| when | call |
|---|---|
| open EDL | `EditorState::open(text, fps)`; `Renderer::new(&tl, t0..tl.end_playing(), &src, &src, Budget::bytes(B), Options { rate: Some(48000), proxy: false })` (B = the window minus the image minus the decoders' reference frames) |
| sound on | `r.format()`: `Some((rate, ch))` -> `SYS_AUDIO_OPEN(rate, ch)` once; `None` -> the wall clock |
| each pass | `r.sound(&mut src, &mut AudioOut)`, where `AudioOut::write` = `SYS_AUDIO_WRITE` and returns the frames taken; `now` from `SYS_AUDIO_POS` played frames, else `SYS_GETINFO` ms; then `r.video(&mut src, Some(now), &mut WinOut)`, where `WinOut::present` scales into the window and calls `SYS_WIN_PRESENT_ROWS` |
| refusals | `r.refusals()`: each `(out_t, what, need, free)` named on the band and on serial |
| seek / edit | a new `Renderer::new` from the playhead |
| export | `Renderer::new(.., Options { proxy: false, .. })` + `render_all(&mut src, &mut encoder_sink, Some(&mut pcm_sink))` (owed STRIARENDER-EXPORTSINK: the encoder sink); a budget drop is `Error::Room` |
| source | `impl Source` over user-stria's demux_core reels and its VP8 / VP9 / AV1 / H.264 decoders: `keyframe_ns` = `Demuxer::keyframe_before`, `Picture::rgba_into` = yuv_core's conversion into the renderer's buffer, `open_audio` = audio_core's decoder (`AudioFacts::preroll` its pre-roll), `seq_read` = `SYS_PATH_READ` + `timeline_core::seq::decode`, `title` = a font_core card at `view::title_fit_styled` |
