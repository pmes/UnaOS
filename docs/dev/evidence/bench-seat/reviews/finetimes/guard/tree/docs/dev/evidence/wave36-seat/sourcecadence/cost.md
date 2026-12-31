# SOURCECADENCE (SR1417): memory and cost, measured

`size_of::<Step>()` = **240 bytes** (printed by `sourcecadence_step_size`, which pins it).

## The step list for a 2-hour file at 25 fps (180,000 pictures)

| timeline / cadence | video steps | bytes |
|---|---|---|
| Grid on a 1/25 timeline | 180,000 | 43.2 MB |
| Source on a 1/25 timeline (CFR: equal to the grid, tested) | 180,000 | 43.2 MB |
| Source on an ns timeline (EDITMAP's) | 180,000 | 43.2 MB |
| Grid on a 1/90000 timeline | 648,000,000 | 155.5 GB: unusable, which is why Source exists |
| Grid on an ns timeline | 7.2 x 10^12 | impossible |

- Audio run headers come on top: one per run, a few per clip.
- `MAX_SOURCE_STEPS` default = 1,048,576 steps = 251.7 MB. That is 11.6 hours at 25 fps, or 4.9 hours at 60 fps, in one
  schedule. It is a caller value (`Options::max_source_steps`).

## What `picture_times(src, from, to)` costs a source
- **Progressive file** (the sample table is in memory): a filter over the table. Cost: O(pictures). The returned list is
  8 bytes a picture, so 1.44 MB transient for 2 h at 25 fps. The schedule asks per clip and per range, and sorts in place.
- **INDEXED fragmented file** (a fragment's table is read when it is reached): a whole-range call means loading EVERY
  fragment's table. That undoes the bounded memory INDEXED exists for.

**So a long indexed file needs its schedule built in WINDOWS.** Owed: **SOURCECADENCE-WINDOWED**.
- Shape: `Renderer` extends its step list by window, from `picture_times(src, from, to)` over the next window, as `now`
  advances, and drops shown steps as `video(now)` already does.
- Nothing in SR1417's signature has to change for it: `picture_times` already takes a range, and `schedule_cadence` already
  takes one.

## The audio walk
`audio_runs` walks per tick. On an ns timeline that is 7.2 x 10^12 iterations for 2 h, so Source cadence with an AUDIO
track on an ns timeline is not usable today. On a 1/fps timeline it costs what the grid costs. Owed: **AUDIO-RUNS-BY-EDGE**
(walk clip edges, not ticks).

## Order owed
**PLAYERFACE (step 5) must not land for long files before SOURCECADENCE-WINDOWED and AUDIO-RUNS-BY-EDGE.** Also owed:
SOURCECADENCE-HOST, the host Source implementing `picture_times` (origin subtracted), measured against the Player's frame
list on a VFR file.
