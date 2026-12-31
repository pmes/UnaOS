# SR1504 PLAYERFACE-BUDGET: the absolute cost, the profile, and the gate

The coordinator's ruling after the SR1457 correction: absolute cost first, then profile what matters, then fix only
measured terms. **Outcome: every row passes the gate; nothing needed fixing; no byte changed.**

## The method, so the mistake cannot recur

- The tree at 1e535c03d (the Player before any cut) builds and runs in its OWN directory (`CARGO_DIR`) and its OWN
  target dir (`$S/tgt-old`, the coordinator's direction). The worktree builds in the brief's target dir.
- Every script refuses to print a ratio unless the binaries' build paths differ:
  - `cgpic.sh` and `picsteady.sh` check the old executable is under `tgt-old` and its `stria` was compiled from the old
    tree, and that the new one is not;
  - `picpercpu.py` asserts the same;
  - `budgettable.py` asserts it for every logged test binary of every round.
- The scripts are kept in sr1504/.

## Step 1: the absolute table (sr1504/absolute-from-cumulative.txt)

The coordinator was right that ratios alone mislead.

**Sound and live** (the cumulative run, each tree built from itself), as CPU per second of media at 1x, as a share of one
core:

| | release | dev |
|---|---|---|
| WAV | 0.08% → 0.12% (1.43x) | 1.06% → 1.34% |
| pcm in mp4 / mkv | 0.39% → 0.40% (1.03x) | 6.3% → 6.6% (1.04x–1.05x) |
| live, picture and sound | 0.40% → 0.43% (1.08x) | 6.45% → 6.64% (1.03x) |
| live video | 1.03% → 0.99% (0.96x) | |

**Pictures:** 4%–76% of a core in release and 59%–750% in dev, so they matter. See step 2.

## Step 2: the profile

### (a) Pictures

1. **Callgrind, dev, old binary against new** (sr1504/callgrind-pictures.txt): EQUAL work.
   - Test pattern 720p: 10.470 G against 10.489 G instructions (+0.18%).
   - H.264 720p: 43.378 G against 43.387 G (+0.02%).
2. **Native, the same whole plays:** equal user time (H.264 720p 2.88–2.93 s old, 2.87–2.94 s new), and fewer page faults
   on the road (4,077 against 6,119 for H.264; 7,639 against 10,351 for the pattern).
3. **Why the profile harness said 1.06x–1.14x:** its "per picture after the first" credits the old Player's decode-ahead
   (four pictures, decoded before the first is shown) to its OPEN. The road decodes each picture when it is due. One
   fixture per process (sr1504/pictures-steady-state.txt) shows the same artefact: H.264 1.03x–1.11x per picture, test
   patterns at par.
4. **The measure that counts for a player:** CPU (user + sys) per second of media over the WHOLE play, open included, one
   fixture per process, alternated, median of five (sr1504/pictures-cpu-per-second.txt):

| | release | dev |
|---|---|---|
| test pattern 720p | 5.74% → 5.68% (0.99x) | 69.96% → 65.43% (0.94x) |
| test pattern 1080p | 12.11% → 11.32% (0.93x) | 159.62% → 148.71% (0.93x) |
| H.264 720p | 32.68% → 33.10% (1.01x) | 292.23% → 289.23% (0.99x) |
| H.264 1080p | 76.08% → 76.16% (1.00x) | 747.78% → 752.48% (1.01x) |

### (b) Sound: the float mix and its chunking on WAV

From sr1504/callgrind-sound.txt (dev, instructions, the four sound cases in one run; total 72.08 G old, 76.64 G new):
- **The road's sound:** `Renderer::sound` 11.08 G, of which `mix_chunk` 10.38 G.
  - The float mix (`mix_into_f`) is 4.88 G: one f64 multiply-add per sample of a single unity layer.
  - The run's read (`HostAud::read`) is 4.87 G, of which the WAV decode (`BareRun::next_block` → `Decoder::next`) is
    3.25 G. The rest is the copies: decode buffer → block → rest → output.
- **`queue_audio`:** 10.02 G against the old 11.80 G. The old one held `to_stereo` (1.98 G); the meters (`Meter::push`,
  6.01 G) are the same in both.
- **Named, not built:** the unity pass-through (one clip, 0 dB, centred, no fade: the float mix IS the source samples),
  the audio twin of SR1465. The row passes by the absolute rule, so by the ruling no fix was made.

## Step 4: the gate, row by row

| row | passes by |
|---|---|
| pictures (all four fixtures) | ≤ 1.05x in release AND dev (CPU per second of media: 0.93x–1.01x) |
| seek (60 s mp4, 720p, H.264) | ≤ 1.05x (0.48x–0.77x release, 0.32x–0.76x dev) |
| live video | ≤ 1.05x (0.96x / 0.98x) |
| live, picture and sound | absolute: 0.43% of a core in release (1.08x release, 1.03x dev) |
| sound, pcm in mp4 / mkv | ≤ 1.05x (1.03x release; 1.05x / 1.04x dev); and absolute: 0.40% of a core |
| sound, WAV 48k / 44.1k | absolute: 0.12% / 0.11% of a core in release (1.43x release, 1.26x–1.29x dev) |

## The void files (kept, never deleted; each carries a first line saying so)

- playerface/budget-1454.txt: VOID, both sides built the worktree.
- playerface/budget-1455-sound.txt: VOID, the same.
- playerface/budget-1455-video.txt: VOID, the same.
- playerface/callgrind-1455.txt: VOID, the same (its "identical instructions" was one binary twice).
- playerface/budget-1456-seek.txt: VOID, the same.
- playerface/budget-cumulative.txt: SUPERSEDED IN PART. Built right; its picture rows used the biased per-picture
  steady state and are replaced here; its sound, seek and live rows stand.
- SR1457's first live run (scratch logs only, never committed): void for the same reason.

## Bytes

No source changed in SR1504 (only a test file, `tests/playerface_pic_cost.rs`, and the scripts). Both goldens and every
pin are unchanged.
