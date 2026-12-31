# `CARGO_BUILD_JOBS=4 ./arroyo check` on 336ba82a5 (clean tree), whole, to its end

The run on c870661f6 was killed by the machine's out-of-memory reboot. It is truncated and is not a result. This
one is the only whole check of the R13 tip. No other build of this seat ran beside it.

- rc=1 (the log's last line).
- Kernel: `✅ kernel cfg coverage OK (98 legs)` (witness census: legs ON 84 / OFF 14; OFF: aarch64 7, x86_64 7).
  `check roots` and `spec roots` are OK. The charter, arch, k8reach, image-line, knob-parity, mbench and specscore
  gates are green. `GATES: 25 run 24 green -> FAIL`.
- Red, each with its own line, both the same as on 34dac8f03:
  1. `gate=deps rc=1 deps-audit --check (policy any): 90 crates, 25 failing`. This gate was already red at the cut.
  2. `❌ a root-workspace host test suite FAILED`: `gneiss_pal dsp::video::tests::vp8_webm_decodes_to_chromiums_frames`
     panicked at libs/gneiss_pal/src/dsp/video.rs:421, because a media fixture
     (`test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm`) is not cached in this worktree. That is the environment.
     109 of 110 passed. This branch touches no file in gneiss_pal.
- The full log stays in the executor's scratch (`check3.log`).
