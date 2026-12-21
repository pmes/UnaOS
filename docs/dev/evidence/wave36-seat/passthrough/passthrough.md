# SR1465 RENDER-PASSTHROUGH: the profile, and the fast path it asked for

Host only (no kernel, QEMU or metal). The harness is `handlers/stria/tests/playerface.rs` `playerface_profile`
(`#[ignore]`, run with `--ignored --nocapture`, dev and release). Each run plays the same file through:

- **old:** the old Player (`Player::open` + `tick` on a manual 25 fps clock);
- **road:** the renderer's road for the Player (`Player::host()` → `PlayerRoad::open`, source cadence,
  `PLAYER_WINDOW_NS` 2 s, `PLAYER_KEEP_BACK_NS` 1 s).

Each road plays into an RGBA sink and into a sink that takes planes. Both sinks read one byte, so the "sink" term is ~0.
The figures are the best of three runs, with the roads interleaved. The open-to-first-frame time and the per-frame time
after it are reported apart: the budget is about steady play; the open belongs with the seek cost (C3, SR1456).

The fixtures are a test pattern (RGBA codec) at 1280x720 and 1920x1080, and an H.264 (I420) file our own encoder made
from it (`H264Encoder::new(26, 25)`), 50 frames each.

## The terms the profile found (release, road RGBA / old RGBA)

| step | pattern 720p | pattern 1080p | H.264 720p | H.264 1080p |
|---|---|---|---|---|
| first measure (open inside the timing) | 1.48x | 2.10x | 1.07x | 1.14x |
| + `Picture::rgba_owned` (the zeroed buffer and the copy into it gone) | 1.32x | 1.98x | 1.04x | 1.20x |
| + `HostPic` frame behind an `Arc` (the run's `back` / `last` clones copied the decoded frame whole, twice a frame) | 1.14x | 0.85x | 1.02x | 1.11x |
| open timed on both roads, steady state split from the open | 1.23x | 0.88x | 1.04x | 1.12x |
| + `step`: a step with no mix hands `own`'s RGBA on (`mixed` returned `b.to_vec()`, a whole-frame copy) | **1.05x** | **0.75x** | **1.03x** | **0.97x** |

Raw lines: profile-steps.txt (each step) and profile-final.txt (the last row, dev and release).

How the third term was found: road RGBA and road planes do identical work for an RGBA-codec file (the road offers no
planes; both end in `present`), yet they measured 1.92 vs 1.63 ms. A sink that `takes_planes` goes through
`plain_step`, which never calls `mixed`; the RGBA sink went through `step`, whose `mixed` copied the frame when there was
no mix. With the fix in place, the two sinks measure 1.613 vs 1.615 ms.

## The profile table (ms per frame after the first; derived terms)

- decode ≈ old planes (the old Player hands planes, so no conversion);
- convert = old RGBA − old planes;
- fill = a `w*h*4` zeroed Vec, alone;
- guard + step = road RGBA − old RGBA (the sinks are ~0).

| | decode | convert | fill | guard+step | old RGBA | road RGBA | ratio | old planes | road planes | ratio |
|---|---|---|---|---|---|---|---|---|---|---|
| **release** | | | | | | | | | | |
| pattern 720p | 1.538 | ~0 | 0.125 | +0.077 | 1.536 | 1.613 | 1.05x | 1.538 | 1.615 | 1.05x |
| pattern 1080p | 4.788 | 0.073 | 0.290 | −1.196 | 4.861 | 3.665 | 0.75x | 4.788 | 3.678 | 0.77x |
| H.264 720p | 5.273 | 6.368 | 0.152 | +0.403 | 11.641 | 12.044 | 1.03x | 5.273 | 11.860 | **2.25x** |
| H.264 1080p | 12.110 | 15.644 | 0.491 | −0.788 | 27.754 | 26.966 | 0.97x | 12.110 | 27.640 | **2.28x** |
| **dev** | | | | | | | | | | |
| pattern 720p | 23.812 | 0.148 | 0.163 | +1.542 | 23.960 | 25.502 | 1.06x | 23.812 | 25.955 | 1.09x |
| pattern 1080p | 56.570 | 0.249 | 0.526 | +1.171 | 56.819 | 57.990 | 1.02x | 56.570 | 57.611 | 1.02x |
| H.264 720p | 71.996 | 28.701 | 0.129 | +6.751 | 100.697 | 107.448 | 1.07x | 71.996 | 104.018 | **1.44x** |
| H.264 1080p | 165.742 | 66.000 | 0.359 | +8.827 | 231.742 | 240.569 | 1.04x | 165.742 | 245.414 | **1.48x** |

Open to the first frame (ms, old / road), release:

| | old | road |
|---|---|---|
| pattern 720p | 5.35 | 1.81 |
| pattern 1080p | 22.86 | 9.22 |
| H.264 720p | 25.78 | 9.20 |
| H.264 1080p | 63.25 | 23.94 |

The road opens 2.6–3x faster, and its time also includes a `Player::open` it does not use.

### Dev: the road executes what the old Player executes

On the dev build, `playerface_profile_one_each` (one old run and one road over the 720p test pattern) was run under
`valgrind --tool=callgrind` (callgrind-dev-720p.txt):

| inclusive Ir | instructions |
|---|---|
| road | 20,987,741,665 |
| old_player | 20,959,432,714 |
| difference | +0.14% |

99.05% of both is the test pattern's own decode (`demux_core::build::test_pattern_rgba`). The dev wall-clock excess
(1.06x and 1.07x on two fixtures) is therefore not code the road runs. It is within the spread measured between two sinks
doing identical work in the same run:

- road RGBA vs road planes, pattern 720p dev: 25.50 vs 25.96 ms (1.8%);
- H.264 1080p dev: 240.6 vs 245.4 ms (2.0%).

The stage budget (C2) is measured again at SR1454 against the stage's own old path.

## What stays open: the planes road (RENDER-PLANES-HOST, owed to SR1454)

`HostPic` has no `planes()`, so a sink that takes planes gets RGBA from the road. Where the old Player hands planes
(H.264), that sink costs 2.25x/2.28x (release) and 1.44x/1.48x (dev). The old Player offers planes today
(media.rs:1102), and stria's own tests/media.rs pins it (two planes sinks).

So SR1454, which deletes the old video path, must give the road planes. `HostPic::planes()` must not change the
export's bytes: the export sink takes planes and is fed RGBA through the host today. It is not in SR1465, which is the
RGBA road's fast path the profile asked for.

## Conditions (SR1465)

**(a) No `unsafe`, and no uninitialised byte reachable.** The owned buffer is the host's own conversion (initialised by
it: `to_rgba_colour` builds `vec![0; n]` and writes it, or clones an RGBA frame).
- Its room is asked first: `guard::rgba_room`, the budget then `try_reserve_exact`, the same question `rgba_buf` asks.
- Its length is checked exactly (`Error::Count`, by name).
- Tests (lies.rs, `render_passthrough_*`):
  - every frame the owned road shows is its own picture's bytes whole, never a previous frame's, and equal to the
    zeroed road frame for frame;
  - a short (8) or long (40) owned conversion is refused by name;
  - a 65536² picture is the same named `Room` (unbounded: the allocator's; bounded: the budget's) before the host
    would convert.
- Go-red: drop the `rgba_room` question → `render_passthrough_the_room_is_asked_before_the_host_converts` red
  (capacity overflow panic); restored.

**(b) The profile table:** above, dev and release, old Player vs the road.

**(c) Byte-identical roads:**
- the owned road vs the zeroed road, frame for frame (lies.rs);
- the `step` no-mix arm returns the very buffer `mixed` copied, so it has the same bytes by construction;
- every render test in timeline_core is green with all three changes (suites-1465.txt).

The old Player vs the road, byte for byte on the golden, is SR1454's gate (the golden is never regenerated from the
new path, C1).
