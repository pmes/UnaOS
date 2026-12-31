# PLAYERFACE stage 2 (SR1455): the Player's sound from the editor's renderer

Host only. A file's Player now takes its sound from the same `PlayerRoad` as its pictures, through RENDER-PCM-FLOAT's
float road. That is the mix before the one quantisation, stereo, at the source's own rate.

The road's chunks go into the Player's ONE `queue_audio` at the programme's start plus their frame. So the meters
(METER-FRAME-TIME, SR1497), the gap and drop rules, the WSOLA stretch, mute, volume and the device stage are unchanged.
A live (MSE) session keeps its pump until stage 5.

## The gate: the re-recorded golden (C1)

`playerface_golden_old_player` against tests/golden/playerface.txt, re-recorded from the OLD Player at SR1497
(b45e86cab): **equal, all 1000 lines**. That covers the frames, the heard PCM (md5 per second), the meters and the tick
sequences of every scenario: the pattern+pcm mp4 and mkv, the video-only file, the stand-in, wav 44.1k, aiff 22.05k (bare),
ogg vorbis (bare) and adts aac (bare), each with a seek, and the planes scenarios.

## What changed, and how each old behaviour is kept

| behaviour | old Player | on the road |
|---|---|---|
| the samples | its own decoder (`AudioSrc::Track` / `File`) through `to_stereo` | the road's float mix (unity: the decoder's samples exactly; mono duplicated; 3-8 channels by SR1463's map) |
| what reads the file | the pump's packet loop / the bare decoder | nothing of the Player's: `AudioSrc::Road` (the decoder dropped); a file wholly on the road reads no packet of its own (`road_file`) |
| how far ahead | `AUDIO_AHEAD_NS` of decoded blocks | `pump_road`: `road.sound` up to `AUDIO_AHEAD_NS` |
| a seek | demux seek (audio-only: 100 ms before), reset, drop to the target | a new road from the target; a container's audio opens `PLAYER_AUDIO_PREROLL_NS` (100 ms) before and discards (the old rule; Opus / AAC re-converge); a bare file restarts at the sample, as before |
| the end | the decoder's EOF | the run's real last sample: past it the Player's runs end SOFTLY (silence to the clip's stated end, so the core mixes the real tail, which `Short` would otherwise drop with its partial chunk); the Player queues nothing past the real end (`sound_end`), so a stream that decodes out before its stated length (Opus's end trim) ends where its samples end |
| a transient Busy read (C6) | asked again next tick | the Player's audio runs answer "not yet" (`FeedError::Busy` kept apart); Gone still stops by name |
| a bare file's read fault | "demux: read failed: ..." | the same words: `BareRun` asks its source for the fault (no longer "decode: read error") |
| the open-time audio stand-in line | said once at open | said once: the road's runs open quietly (`AudioSwap::open_said`, `Sources::player_said`) |
| an edit-list file's clock | from its earliest sample (a lead-in before the first edit) | from the programme's start: the list's first picture on the first refresh (pinned) |

## RENDER-PCM-FLOAT (b): past full scale, unclamped

Neither the road's float mix nor the Player's device stage clamps anything. The stage is `queue_audio` → `pending` →
`feed_audio` (volume ×, mute zeros, WSOLA) → `AudioOut::push` → resonance's ring → cpal's F32 output, where the OS clips.

Pinned by `playerface_a_sample_past_full_scale_reaches_the_device_unclamped`: a float WAV at ±1.5 is heard by the device,
every sample the file's own. Go-red: a clamp in `pump_road` turns it red.

## The budget (C2): ≤ old +5%, dev and release

The sound's cost is measured by `tests/playerface_sound.rs`, which uses only the public API. The same file ran on the
tree at b45e86cab (the old sound) and on this one, alternated, two rounds each (budget-1455-sound.txt). The figure is ms
of work per second of media, the whole play to Ended with a device fed; best of the rounds, ratio new / old.

| | release old | release new | ratio | dev old | dev new | ratio |
|---|---|---|---|---|---|---|
| wav stereo 48k | 1.266 | 1.257 | 0.99x | 14.122 | 13.773 | 0.98x |
| wav stereo 44.1k | 1.156 | 1.150 | 0.99x | 12.405 | 12.456 | 1.00x |
| pattern + pcm mp4 | 4.035 | 4.021 | 1.00x | 64.329 | 65.132 | 1.01x |
| pattern + pcm mkv | 3.985 | 3.998 | 1.00x | 64.759 | 65.886 | 1.02x |

The video profile ran on both trees too (budget-1455-video.txt). Its 720p test-pattern figure drifted 1.68–1.98 ms on
BOTH trees by period, so callgrind settles it deterministically (callgrind-1455.txt):

| inclusive Ir (dev, 720p pattern, no sound) | b45e86cab | SR1455 |
|---|---|---|
| the Player (`old_player`) | 20,981,048,398 | 20,981,048,398 (identical) |
| the bare road | 20,987,869,879 | 20,987,869,879 (identical) |

A file without sound runs the same code.

## What this stage deletes

A file on the road holds no audio decoder (`AudioSrc::Road` replaces it at open) and reads no packet of its own: the
pump's packet loop, `route`'s audio decode and the bare file's read and seek arms serve live sessions only. Stage 5
deletes them when live moves.

## Go-reds (each red, then restored)

- A clamp in `pump_road` → the full-scale pin.
- No clock move → the edit-list pin.
- No soft end → `audio_only_opus_webm_plays_stereo_exact_with_meters_and_ends`.
- No pre-roll → `seek_flushes_the_ring_so_the_target_sample_plays_next` (6.4 dB post-seek SNR).
- The audio runs not waiting on Busy → both Busy tests.
