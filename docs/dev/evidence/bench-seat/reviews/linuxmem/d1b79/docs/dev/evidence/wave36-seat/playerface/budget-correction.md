# PLAYERFACE budget (C2/C3): a correction, and the cumulative measure done right

## What was wrong

The "old vs new, alternated in one session" budgets were all invalid: SR1454 (budget-1454.txt), SR1455
(budget-1455-sound.txt, budget-1455-video.txt and callgrind-1455.txt, its "identical instructions"), SR1456
(budget-1456-seek.txt) and SR1457's first live run. They compared the new Player with ITSELF.

The seat's runner (`cargorun.sh`) ran `cd /home/user/exec/striahostroads` before every cargo command. So each "old tree"
run built and ran the worktree. A first fix (a `CARGO_DIR`) still failed for a second reason. Both trees build into the
brief's ONE target dir at the same artifact paths, and cargo's dep-info names the other tree's files, so a switch of tree
was judged fresh and not rebuilt.

Found by callgrind instruction counts that were identical where the code was not, then confirmed from the logs: only the
first run of each batch had compiled `stria`, and from the worktree.

**Unaffected:**
- SR1465's profile: the old Player against the road inside ONE binary, before any cut.
- Every correctness gate: the goldens, the pins, the suites.

## The cumulative measure, done right (budget-cumulative.txt, budget-cumulative-raw.txt, budgetall.sh)

- **Trees:** 1e535c03d (the Player before any cut) against the worktree (SR1454 + SR1497 + SR1455 + SR1456 + the LIVEPLAY
  merge + SR1457's build), alternated, two rounds each, release then dev.
- **Each run rebuilt from its own tree:** before each run both trees' sources are touched (mtimes only). Every log names
  the tree `stria` was compiled from, and each run's path was checked.
- **Profiles:** pictures (`playerface_profile`, the Player's column), sound (`playerface_sound`), seek (`playerface_seek`),
  live (`playerface_live_profile`).
- Each figure is the best of the two rounds.

| release | old | new | new/old |
|---|---|---|---|
| pictures, pattern 720p (RGBA / planes) | 1.696 / 1.701 | 1.680 / 1.676 | 0.99x / 0.99x |
| pictures, pattern 1080p | 5.340 / 5.138 | 4.045 / 3.977 | 0.76x / 0.77x |
| pictures, H.264 720p | 12.539 / 5.660 | 12.750 / 5.969 | 1.02x / **1.05x** |
| pictures, H.264 1080p | 27.832 / 13.053 | 29.989 / 13.746 | **1.08x / 1.05x** |
| live, video 640x360 | 10.320 | 9.895 | 0.96x |
| live, video + pcm | 3.970 | 4.276 | **1.08x** |
| seek, 60 s mp4 / 720p / H.264 | 1.871 / 11.432 / 55.476 | 0.889 / 8.827 / 42.111 | 0.48x / 0.77x / 0.76x |
| sound, wav 48k / 44.1k | 0.845 / 0.778 | 1.207 / 1.109 | **1.43x / 1.43x** |
| sound, pattern + pcm mp4 / mkv | 3.860 / 3.875 | 3.992 / 3.994 | 1.03x / 1.03x |

| dev | old | new | new/old |
|---|---|---|---|
| pictures, pattern 720p | 23.708 / 23.603 | 27.103 / 26.955 | **1.14x / 1.14x** |
| pictures, pattern 1080p | 55.831 / 56.244 | 60.263 / 62.461 | **1.08x / 1.11x** |
| pictures, H.264 720p | 110.322 / 76.729 | 116.687 / 85.903 | **1.06x / 1.12x** |
| pictures, H.264 1080p | 249.334 / 173.687 | 266.857 / 192.664 | **1.07x / 1.11x** |
| live, video / video + pcm | 163.343 / 64.548 | 159.435 / 66.372 | 0.98x / 1.03x |
| seek, 60 s / 720p / H.264 | 34.140 / 221.600 / 700.849 | 10.858 / 156.591 / 536.094 | 0.32x / 0.71x / 0.76x |
| sound, wav 48k / 44.1k | 10.640 / 9.573 | 13.404 / 12.330 | **1.26x / 1.29x** |
| sound, pcm mp4 / mkv | 62.638 / 62.838 | 65.781 / 65.619 | 1.05x / 1.04x |

## What it says

- **The seek** (C3) is far below today's: a road opens faster than the old Player's decoder reset and its demux walk.
- **The pictures** are over budget in dev everywhere (6–14%) and in release on H.264 (5–8%).
  - Within the new binary, the bare road and the Player match (budget-cumulative-raw.txt: "road" ≈ "old" columns in the
    new runs), so the excess is the road's own per-frame work against the old Player's direct decode-and-convert.
  - SR1465's in-binary measure had the road's RGBA at par in release (0.97x–1.05x), but that was the road before SR1454's
    per-picture additions (the `RoadSink` mapping, the planes marker, the size-follow).
- **The sound** is over budget where decoding is nearly free (WAV: +43% release, +26–29% dev). There the float mix and
  its chunking dominate, and the old pump copied PCM straight to the device. A container's sound is at +3–5%.
- **Live** follows: its video is under budget; with sound, +8% release.

C2 is therefore NOT met for the cut as built. The stages' correctness stands (every golden equal). The terms to profile
next are the float mix on a single unity layer (WAV) and the per-picture road work in dev. These are named for the
coordinator's ruling; no fast path has been built on a guess.
