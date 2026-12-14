# STRIARENDER — memory (what the renderer holds, counted against the caller's Budget; C2, updated by C5 SR1385)

Worked case: a 3-track 1080p timeline (V1 + V2 opacity + V3 stack, a transition on V3; A1 + A2). The worst step holds 4
runs (`SLOTS` = 2 + `STACK_UNDER` 2), each holding a peeked and a last picture: 8 pictures. Working rasters: the own
frame, the outgoing (mixed in place), one stack layer: 3.

Since C5, `Options.raster`: with `Some((w, h))` each run fits every picture into the `w x h` box AS IT IS PULLED (one
transient full-size conversion, then the source picture is dropped) and holds the fitted RGBA. With `None` a run holds
the source's pictures as before.

## Three separate numbers

| | raster 640x360 (`Some`) | raster `None`, 1080p programme | raster `Some((1920, 1080))` |
|---|---|---|---|
| 1. the renderer holds: 8 pictures + 3 working rasters | 8 x 921,600 + 3 x 921,600 = **10,137,600 B (9.7 MiB)** | 8 x 3,110,400 (I420) + 3 x 8,294,400 = **49,766,400 B (47.5 MiB)** | 8 x 8,294,400 + 3 x 8,294,400 = 91,238,400 B (87 MiB): RGBA is larger than I420, so a full-size render passes `None` |
| 2. the one transient (a pull's full-size conversion) | 8,294,400 B (1080p RGBA), freed at once | none (the conversion is at show, inside 1.) | 8,294,400 B |
| reverse cache (when a clip plays backwards), depth clamped to the budget | 16 x 921,600 = 14,745,600 B | 16 x 3,110,400 = 49,766,400 B | 16 x 8,294,400 |
| 3. NOT the renderer's: decoder reference frames per live run (the app's and the window's) | H.264 1080p about 5 x 3,110,400 = 15.6 MB (4-frame DPB + current); VP8 4 x 3,110,400 = 12.4 MB (last, golden, altref + current); AV1 / VP9 up to 8 + 1 references | same | same |

Item 3 comes from each codec's reference structure, not from a run on the metal. Four live 1080p runs are 50-62 MB
of decoder state before the renderer holds anything: three 1080p layers do not fit a 64 MiB window by any raster.

## Advice (one line each)
- **Preview:** `raster` = the window's size (the renderer holds ~10 MB at 640x360).
- **Stacked layers:** open proxies (`Options.proxy`, `open_video(.., proxy)`) when the live runs' decoder references do not
  fit; the core fits a proxy's pictures like any other.
- **Export:** full pictures at the person's raster; a 1080p export passes `raster: None`. A smaller export passes its
  raster, which is exact (the same fit as a preview, never a shortcut). Any budget drop is `Error::Room`.

## Rules
- A frame never leaves the raster: Adopt fits as Letterbox.
- Odd sizes and another aspect: `SizePolicy::place` (yuv_core::scale's integer `fit`, floor, centred) then yuv_core::scale's
  ONE `nearest_rows`. Output column `c` reads source column `floor(c * sw / dw)`; bars are `FIELD`.
- A grade is applied to the picture's rect only, so the bars stay `FIELD`.
- Titles are drawn at the raster: the line is h/10 (by its look) of the raster's height, at least 8 px
  (`view::title_fit_styled`'s floor).

## Owed
**RESAMPLE-AREA:** nearest sampling aliases at a large downscale (1080p -> 640x360 is 3:1: one source pixel in nine is
kept), so a preview of fine detail shimmers from frame to frame. An area-average downscale in yuv_core (a box mean per
output pixel, the shape `yuv_core::scale::area_rows` already has for planes) used by `Canvas::blit_policy` would change
every downscaled preview and export pixel, and every pin that fits a frame of another size.
