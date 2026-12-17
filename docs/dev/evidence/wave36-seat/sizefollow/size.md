# RENDER-SIZE-FOLLOW (SR1464): planes at the picture's own size under Adopt, for a lone clip

On c7f51278f (SR1463). MEASURE: PASS, with one condition: the sink contract in words, and every FrameSink checked.

## Measured before (video.rs at 98f2c27c8)
- `reel_rgba` already presents an Adopt picture at its own size, with no caller raster, with one adopted `Event::Size` per
  change.
- `own_planes` offered planes only at the programme's first size, so after a mid-stream size change every frame fell back
  to RGBA conversion.

## The hunks, named
- **timeline_core render/video.rs `own_planes`:**
  - planes are also offered at the picture's OWN size exactly where `reel_rgba` would adopt it: the reel's fit is Adopt
    for a lone clip (`reel_fit(id, shows_alone)`), no caller raster (`!cx.fixed`), at most MAX_RASTER_SIDE, and the
    run's track equal to the reel's;
  - the run's size is recorded, and the same `Event::Size { adopted: true }` is emitted once per change;
  - every other road is unchanged (the condition is false there).
- **timeline_core render.rs, the FrameSink contract in words (`present_planes`' doc):** planes may arrive at a NEW size
  after an adopted Size event. A sink that cannot take a size change returns false for it (its RGBA follows) rather than
  misread the planes.
- **export_core src/sink.rs, the export's planes sink:** it latches the first planes frame's size and DECLINES planes at
  another size (returns false). The RGBA road then fits the frame into the latched size, exactly what the export did
  before SR1464: an mp4 track holds one size.
- **timeline_core render/lies.rs:** `Liar.switch` (a size change at a tick), the adopted sizes its events name, the sizes
  its sink's planes arrive at, and the test.

## Every FrameSink impl in the tree that takes planes, checked
| sink | copes |
|---|---|
| export_core `Export` (src/sink.rs) | declines a size change by its own rule (above) |
| export_core tests/planes.rs | records each frame |
| stria tests/playerface.rs `Plane` | md5s each frame at its own w x h |
| stria tests/media.rs (2 sinks) | Player tests; they read the planes' own w/h |
| timeline_core render/lies.rs `Sink` | records the sizes |

The host Player's bus sink and play-check's capture do not take planes, so they are never handed one.

## Test and go-red
- `render_size_follow_planes_at_the_adopted_size`:
  - under Adopt, planes arrive at (4,2) (4,2) (6,4) (6,4), with no RGBA and one adopted Size event at the switch;
  - under Letterbox, planes arrive only at the programme size, and the switched pictures are letterboxed by RGBA, as
    before.
- Go-red: `follows` forced false turns the test red. Restored.

## Suites
By name: timeline_core render_size_follow (with chmap and pcmfloat, 18). Then timeline_core, export_core, stria and nle
once (suites-1464.txt).
