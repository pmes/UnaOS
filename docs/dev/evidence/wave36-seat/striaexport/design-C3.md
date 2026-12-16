# STRIAEXPORT C3 (SR1377) — the host export onto drive and the one streamed mux (the addendum and the seat's answers)

Built on 0b6dc5a11 (the joined Stria line merged); the addendum was sent to the seat at 3aef127d2.

## What changed
- `handlers/stria/src/nle.rs`, the seat's grant, visibility and the moved opening only:
  - `render`'s opening (the Host, the Options, `Renderer::new`) is MOVED into one
    `pub(crate) fn core_render(tl, sources, range, proxy) -> Result<(Host, Renderer<Host>), RenderError>` (file tail);
    `render` calls it, so the opening exists once. `proxy` is a parameter: `render` passes `sink.proxy()`, and the
    export passes false.
  - `from_core` is `pub(crate)`. `Host` was `pub(crate)` already; `SeqRated` is used only inside the door.
- `handlers/stria/src/nle_export.rs`: `export_as_with` opens the render through `core_render` on the playing view and
  walks it with `export_core::drive` into `export_core::Export<HostFiles>`. The face's progress `Err` stops it and is
  returned. On success: `finish`. Otherwise: `Export::stop(why)`. `ExportSink` and `Ticked` (the `RenderSink`
  adapter) are gone.
- `export_core`: `Mux::AtFinish` deleted (its arm, the held units, the held PCM, `aac_track`, `Options::mux`): one file
  road, `build::MuxStream`. `abandon` is replaced by the seat's ONE rule, `Export::stop(Why) -> Left`.
  `finish(&mut self)`, so a refusal at finish is stopped by its cause too. `DriveFail::why`; `Left::words`.
- The PCM no longer takes the f32 round trip: `drive` hands i16. `to_i16(i / 32768) == i` is pinned for all 65,536 i16
  (render.rs tail).

## The rule (seat, the same on both faces)
| why | left | removed |
|---|---|---|
| Cancelled (the person) | every file whole as it stands: finished PNG frames, the raw / I420 / Y4M file of whole frames, the WAV | the muxed movie (MP4 without moov; Matroska without Tracks) |
| Failed (a codec / the container) | as Cancelled | as Cancelled |
| WriteFailed (the volume) | nothing | everything the export created; the host's refusal ends `; nothing was left` (R139) |

THE WAV, measured: demux_core's reader runs a `data` size of 0 to the end of the file (`wav.rs:100`, STRIAIMPORTWAVWIDE
SR920). So a WAV whose header was never patched opens with every whole frame it holds. Test
`striaexport_stop_leaves_the_whole_files` opens it through `Demuxer::open_wav` with its frames > 0. It is whole as it
stands and is LEFT, as today.

## Host behaviour, old -> new (no host pin moved)
- Cancel (the pinned `nlefaceexport_busy_then_esc_cancels_with_the_partial_files_named`, PNG): finished frames left,
  the WAV left: unchanged. A cancelled H.264 export: old, no movie file (the mux never ran); new, the begun movie is
  removed. The same on the volume.
- A failed write: old, the partial files stayed; new, everything this export created is removed and the refusal says
  `nothing was left`. The one pinned io refusal, `starts_with("io: <dir>: ")` (nle.rs:1184), still holds.
- The muxed files' bytes: the streamed layout (design §5). No test pins them: nle_export 41 of 41 and nle unchanged in
  the final run.
