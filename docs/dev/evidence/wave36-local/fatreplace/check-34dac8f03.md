# `CARGO_BUILD_JOBS=4 ./arroyo check` on 34dac8f03 (clean tree), whole, to its end

- rc=1 (the log's last line).
- Kernel: `✅ kernel cfg coverage OK (98 legs)` (witness census: legs ON 84 / OFF 14; OFF: aarch64 7, x86_64 7);
  the x86_64 and aarch64 syntax checks are OK; the userspace legs for both arches are OK; `check roots` is OK.
- Red, each with its own line:
  1. `gate=deps rc=1 deps-audit --check (policy any): 90 crates, 25 failing`. This gate was already red at the cut.
  2. `❌ a root-workspace host test suite FAILED`. The one failure is
     `gneiss_pal --lib dsp::video::tests::vp8_webm_decodes_to_chromiums_frames`, which panicked at
     libs/gneiss_pal/src/dsp/video.rs:421 with `test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm: not cached with
     sha256 032d3fd8…`. A media fixture is missing from this fresh worktree's test cache. That is the environment;
     this branch touches no file in gneiss_pal. The other 109 tests of that suite passed.
  The check's final line reads `❌ check FAILED — a host gate is red or missing (./arroyo gates rc=1)`.
- The full log stays in the executor's scratch (`check.log`). The lines above are quoted from it.
