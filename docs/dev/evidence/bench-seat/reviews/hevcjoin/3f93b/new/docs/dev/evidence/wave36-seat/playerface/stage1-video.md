# PLAYERFACE stage 1 (SR1454): the Player's pictures from the editor's renderer

Host only. A file's Player now takes its pictures from `PlayerRoad`, the editor's ONE renderer over the Player's ONE
open (`Sources::from_opened`, one-clip ns timeline, source cadence, LONGPLAY window 2 s / keep-back 1 s). The sound
still comes from the old pump (SR1455 moves it). A live (MSE) session keeps its own pump until stage 5.

## The gate: the golden, never regenerated (C1)

`playerface_golden_old_player` compares against tests/golden/playerface.txt (recorded from the OLD Player at
07fc7d8d6). It is **equal, all 1000 lines**:
- the frames (ordinal, pts, size, md5);
- the heard PCM;
- the meters;
- the tick sequence of every scenario: the pattern+pcm mp4 and mkv, the video-only file, the mp4v stand-in, each with a
  seek inside a frame, the planes scenarios, and the audio-only fixtures (on their unchanged road).

## What the Player does now, and how each old behaviour is kept

| behaviour | old Player | on the road |
|---|---|---|
| which picture | `Scheduler::decide` over its decoded queue | `Renderer::video(now + EARLY)`: the newest step due, the earlier ones dropped (the same rule) |
| EARLY | `Scheduler::new(500 ms / display_hz)` | `early_ns`, the ONE time bend (D6), pinned by `playerface_early_is_the_only_time_bend`: shown at P − EARLY, not 1 ns before |
| the pts and ordinal a sink sees | the decoded frame's | `RoadSink`: the step's clip `src_at` gives the source time; the covering sample is the picture; its ordinal is the samples before it; its pts is its programme time on the Player's clock |
| seek | reset, reseed, discard, the covering `held` frame | a NEW road from the target over the same parts (LONGPLAY-SEEK); the covering picture is shown first as before |
| seek at/past the last picture | the last frame | the road starts on the last picture (a run has no next picture to hold the last one against; exact for a one-segment 1x reel) |
| planes | `show`: I420 → `present_planes` | RENDER-PLANES-HOST: `HostPic::planes` on the Player's runs only (a `Vid` flag; the export's runs never offer them, so its bytes stay the RGBA road's) |
| a stream that changes size | each frame at its own size | the Player's reel ADOPTS (SR1464 size-follow) |
| a 0x0 track the stand-in draws | 64x48 stand-in pictures | the road's facts state the stand-in's own size (`TestPattern`: sides at least 64x48) |
| `MediaInfo.real_video` / `video_decoder` after a swap | the swapped decoder | the picture presented says which decoder made it (a marker its RGBA/planes set; dropped steps never convert) |
| presented / dropped / repeated (`MediaEnded`) | the scheduler's stats | presented per shown step, dropped from the road's `report.dropped`, repeated by the scheduler's own rule |
| a transient Busy read (C6) | asked again next tick | the Player's runs answer "not yet" (`Video::Waiting`, the cursor kept); a Gone or any other fault still stops by name (`Tick::Stopped`) |
| the open's reseed line | none | a reseed that replays nothing on the decoder in effect writes no line (the road's first run) |

## The decisions (the coordinator's)

**Grid fallback.** Where source cadence refuses a file's edit list (`CadenceRefusal::Speed` / `Reverse`: a 2x or
reversed edit), the road re-lays the list at the stream's own frame rate (`regrid`: sample count over duration, 1..=240,
an NTSC cadence adopted) and plays it on GRID cadence. It does not refuse a playable file.

Pinned on `editmap_file`'s variants (`playerface_edit_list_plays_whole_and_falls_back_to_the_grid`). What a person sees
(the counter on each picture):

| edit list | cadence | pictures |
|---|---|---|
| 1x | Source | 25–34, then 5–14 |
| 2x | Grid | every other frame: 25, 27 … 43, then 5 … 23, at the file's 25 fps |
| reversed | Grid | each segment backwards: 34 … 25, then 14 … 5 |

Every picture's pts is its programme time (0 … 760 ms).

This is also D5 (EDITLISTPLAY): the Player now plays the WHOLE list. The old Player followed its first media edit only,
so this is the one change a person sees on such a file.

**Source duration.** The road's timeline holds the source in whole ns ticks, rounded up: 2 s of pictures is
2.000001 s of programme. The Player reports the SOURCE's duration (`MediaInfo` unchanged): 2 s, and for an edit-list file
2 s rather than the list's 0.8 s. Pinned by `playerface_reports_the_source_duration_not_the_whole_ticks` and by the
edit-list pin.

## The budget (C2): ≤ old +5%, dev and release, measured in ONE session

The profile harness (`playerface_profile`, best of three inside each run) was run on the tree at 1e535c03d (the old
Player) and on this tree (the new Player), alternated, two rounds each, release then dev (budget-1454.txt). Cross-session
figures drift by up to ~7% on identical code, so only the alternated pairs are compared. Figures are ms per frame after
the first, best of the two rounds; ratio = new / old.

| | old RGBA | new RGBA | ratio | old planes | new planes | ratio |
|---|---|---|---|---|---|---|
| **release** | | | | | | |
| pattern 720p | 1.895 | 1.941 | 1.02x | 1.872 | 1.934 | 1.03x |
| pattern 1080p | 4.593 | 3.953 | 0.86x | 4.602 | 3.914 | 0.85x |
| H.264 720p | 12.947 | 12.583 | 0.97x | 6.142 | 6.012 | 0.98x |
| H.264 1080p | 28.973 | 29.249 | 1.01x | 13.641 | 13.712 | 1.01x |
| **dev** | | | | | | |
| pattern 720p | 25.116 | 24.975 | 0.99x | 24.820 | 24.998 | 1.01x |
| pattern 1080p | 56.065 | 56.466 | 1.01x | 55.901 | 56.748 | 1.02x |
| H.264 720p | 111.124 | 110.860 | 1.00x | 80.968 | 79.522 | 0.98x |
| H.264 1080p | 248.900 | 249.822 | 1.00x | 183.416 | 183.383 | 1.00x |

The planes road is now at par: RENDER-PLANES-HOST closed the 2.25x that SR1465 named.

## What this stage deletes, and what it cannot yet

- A FILE's Player no longer holds a video decoder of its own: `on_file_road` drops it once the road is up. The road's
  runs decode; `MediaInfo` keeps the names the open read.
- On the road, the pump reads no video packet into a decoder, and a seek does not reset or reseed one.
- The old video arm (`route`'s decode, `insert_frame` / `release_held`, the queue under `Scheduler::decide`, `show`) now
  serves a LIVE session only. Live goes through the same `open_from` and moves at stage 5, which deletes the arm whole.

## Owed, named

- **RENDER-SIZE-FROM-PICTURE:** a 0x0 track that a REAL decoder sizes from its bitstream is refused by name on the road
  ("no video source to size the frame"). The stand-in case is handled.
- **The edit-list clock:** an edit-list file's clock still starts at its earliest sample, where the old audio path places
  the sound. The list's first picture shows when the clock reaches programme 0, as the old Player's first-edit frame did.
  SR1455 (the sound from the same road) moves the clock to the programme's start.
