# STRIARENDER C5 (SR1385) — `timeline_core: STRIARENDER — the caller's raster` (design, one page; cut ae22e8e9d)

ALIGN: Stria; shared-core `timeline_core::render` (BP-shape-2 / BP-handlers-4 / R104). Two callers: the host adapter
(`handlers/stria/src/nle.rs`, which passes `raster: None`) and STRIA.ELF. The only face lines are the host's
`raster: None` field. Rows kept: BP-handlers-14 (the clause gains "a caller's raster"), BP-shape-2. LAWS §3 and §5.

MEASURED at ae22e8e9d:
- `lib.rs` `reel_box(reel, project)` returns `project` whenever it is set.
- `render/video.rs` `reel_rgba` hands a frame of the programme size on untouched. It fits any other frame into that box
  through `view::Canvas::blit_policy`: `SizePolicy::place` (yuv_core::scale's integer `fit`, centred, floor) then
  yuv_core::scale's ONE `nearest_rows`. Output column `c` takes source column `floor(c * sw / dw)`; row `r` takes
  `floor(r * sh / dh)`. Bars are `FIELD`, opaque black.
- That is the tree's one resampler for pictures. No second one is added.
- `Crop` and `Xform` are in 1/1000 of the frame, and a mix / stack / place runs at the programme `w x h`. A title is
  `Source::title(text, style, w, h)` at the programme size, and its line height is `view::title_fit_styled`'s fraction
  of `h`. A sequence frame goes through the same `reel_rgba`.
- So the programme raster is the ONE place size enters, and the option only has to set it.

CHANGE (each file, one-line shape):
- `render.rs`:
  - `Options.raster: Option<(u32, u32)>` (None: today's rule, byte-identical).
  - In `Renderer::new`, after the existing sizing, a raster with both sides > 0 replaces `(report.width, report.height)`.
  - The Renderer keeps `fixed: bool`, handed to `video::Cx`.
  - The edits sit in the Options struct, `Renderer` fields, `new` and `step`'s `Cx` literal; `video()` and
    `render_all()` are not touched.
- `render/video.rs`:
  - `Cx.fixed`.
  - `reel_rgba`'s Adopt rule: under a caller's raster, Adopt fits as Letterbox (a frame never leaves the raster; Adopt
    already means Letterbox in a mix and for a proxy).
- `handlers/stria/src/nle.rs`: `raster: None` in the one `Options` literal.
- tests (`render/tests.rs`).
- evidence: ring3-call-table.md, memory.md, design-C5.md. LEDGER row SR1385.

RULES:
- Aspect: a raster of another aspect than a reel letterboxes by the reel's policy as today: Letterbox centres with bars
  (`fit`'s floor), Fill crops, Stretch fills.
- Odd sizes: `fit`'s integer floor and centring, `(dw - w) / 2`.
- Titles: the card is asked at the raster, so its line is the same fraction of the height.
- Export: `render_all` with a raster is exact (every frame through the same fit, no preview shortcut, no drop:
  `Error::Room` still applies).

MEMORY, at a 640x360 raster:
- SAVES the working rasters: the own frame, the outgoing and the stack layer, 3 x 8,294,400 -> 3 x 921,600 B.
  The budget's per-layer ask (`raster`) shrinks with it, so a stack refused at 1080p is admitted.
- Does NOT save the source pictures each run holds (peeked + last, 4 runs = 8 pictures, 24.9 MB as I420 1080p) or the
  decoders' own reference frames.
- The bench's question: the raster alone is NOT enough for three 1080p layers in 64 MiB. Decoders must keep full-size
  references: H.264 1080p about 5 x 3.1 MB per run, VP8 4 x 3.1 MB. Four live runs are 50-62 MB before the renderer
  holds anything.
- What the Source contract already allows, with no new trait method:
  (1) a Picture of any size, which the core fits by the reel's policy. The app's `VideoRun::pull` may hand pictures
  already scaled into the raster's box (yuv_core's `fit` + `nearest_rows` on the decoder planes, the same rule), with
  `bytes()` and `VideoFacts::pic_bytes` stating the small size. The renderer then holds 8 small pictures plus 3 rasters,
  about 10 MB at 640x360.
  (2) `Options.proxy` / `open_video(.., proxy)`: a lower-resolution proxy reel, whose decoder references are the
  proxy's. The core already letterboxes a proxied run's Adopt frames.
- The app should pass `raster` = its window, pre-scale in `pull` for preview, and open proxies when a step stacks layers.
  Export runs `render_all` with full-size pictures (no pre-scale) at the raster the person chose.

TESTS (by name, synthetic source; one go-red each):
- `striarender_raster_constant_colour`: 64x48 constant colour at raster 32x24 -> that colour at every pixel.
  Go-red: no fit (raster ignored).
- `striarender_raster_split_at_half`: 64x48, left half colour A (cols 0..32), right B -> at 32x24 cols 0..16 A, 16..32 B
  (col c samples floor(2c)). At 33x24 the fit is 32x24 at x 0, and col 32 is FIELD (`fit`'s floor).
  Go-red: sample `ceil`.
- `striarender_raster_none_is_today`: the existing render tests unchanged, plus raster == the programme size equal to
  None byte for byte.
- `striarender_raster_budget_admits_stack`: a budget that refuses the stack at 64x48 admits it at 16x12 (live, no Refusal).
  Go-red: budget raster from the reel size.
- `striarender_raster_title_fraction`: the card is asked at the raster, and `title_fit_styled`'s size at 32x24 is half
  of 64x48's. Go-red: title asked at the reel size.
- `striarender_raster_adopt_fits`: an Adopt reel at a raster is fitted (raster-sized frame).

Runs: by name while building; no_std build; timeline_core's suite, stria `--test nle` / `--test nle_export` and
`-p nle` ONCE at this commit; gates and ledger-check once.

## MEASURE: PASS and its addition (the seat, built as stated)
MEASURE: PASS — the programme raster is the one place size enters, so one value in Options with the existing fit road and the tree's one resampler is the whole change, and None stays byte-identical.
Addition (built): under a caller's raster a run holds its pictures fitted at pull (one transient full-size conversion
through the same blit_policy fit, the source picture dropped at once), proven equal to the show-time fit byte for byte
(striarender_raster_fit_at_pull_equals_fit_at_show: cut, dissolve, 0.5x hold, reverse, a grade, odd raster of another
aspect). Road (1) of the design (scaling in the app) is withdrawn.
Conditions: memory.md's three numbers and advice lines; owed RESAMPLE-AREA; the changed lines listed in the hand-back.
For STRIAEXPORT: under `fixed` with a raster different from a picture's size, a step never takes the planes path (its
picture is no longer the untouched source picture; the run holds the fitted RGBA).
