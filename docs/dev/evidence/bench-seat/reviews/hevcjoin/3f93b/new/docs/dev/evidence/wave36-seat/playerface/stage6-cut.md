# PLAYERFACE stage 6 (SR1458): the cut

Host only. With stages 1-5, the Player (a file, or a web page's video) plays through ONE engine: the editor's renderer
(`timeline_core::render` through `nle::PlayerRoad`). This stage makes that a test, re-measures the budget by SR1504's
corrected method, runs the suites once, and writes the note for Peter (for-peter.md).

## R104's check, as a test (C7)

`playerface_r104_one_engine_no_player_decode_schedule_or_mix_path` reads media.rs, with the `AudioSwap` block set aside:
it is the engine's ONE audio decoder-or-stand-in, opened by `nle::Aud::open_own_said`.

**What must be absent:**
- `try_next_packet` / `next_packet(`;
- `.decode(` and `.decide(`;
- `schedule::`;
- a frame queue (`VecDeque<Frame>`), `insert_frame`, `fn route(`;
- any call of `to_stereo(` (its definition stays, for the editor's device path).

**What must be there, counted:**
- `road.video(` once, `road.sound(` once.
- The two named exceptions:
  - the open's one length count of a bare file that states none (`.next(&mut`, once);
  - the open asking each stream's decoder for the names `MediaInfo` states (`decode_swap::open` and `AudioSwap::open`,
    once each, dropped at the open).

Go-red: one `.decode(` call added in the Player's own code → red; restored.

## The budget, re-measured (budget-1458.txt; release; old = 1e535c03d in its own dir and target dir)

Sound, seek and live come from `budgetall.sh` (`budgettable.py` refuses a ratio unless every pair's build paths
differ). Pictures are CPU per second of media over whole plays (`picpercpu.py`, the same refusal).

| row | old → new | new/old | passes by |
|---|---|---|---|
| pictures, pattern 720p / 1080p | 6.11% → 5.82% / 18.17% → 14.50% of a core | 0.95x / 0.80x | ≤ 1.05x |
| pictures, H.264 720p / 1080p | 42.86% → 39.53% / 119.80% → 118.79% | 0.92x / 0.99x | ≤ 1.05x |
| seek, 60 s / 720p / H.264 (ms per seek) | 2.279 → 0.906 / 13.861 → 10.930 / 58.588 → 44.718 | 0.40x / 0.79x / 0.76x | ≤ 1.05x |
| live video | 1.18% → 1.10% | 0.94x | ≤ 1.05x |
| live, picture and sound | 0.43% → 0.49% | 1.12x | absolute: 0.49% < 0.5% (close to the line: said plainly) |
| sound, pcm in mp4 / mkv | 0.42% → 0.42% / 0.41% → 0.41% | 0.99x / 0.99x | ≤ 1.05x |
| sound, WAV 48k / 44.1k | 0.09% → 0.12% / 0.08% → 0.12% | 1.44x / 1.46x | absolute: 0.12% < 0.5% |

The machine carried another session's load during this run, which raised absolute figures on both sides alike. Dev was
measured at SR1504 (sr1504-budget.md: pictures 0.93x-1.01x CPU per second of media; seek, live and sound as its table).

## The suites (suites-1458.txt)

- `timeline_core`, `export_core`, `stria`, `nle`, `bandy`: the known container-font red only; 52 binaries green.
- aether `media2` and `media_element`: green.
- Both goldens are equal inside the stria run.
