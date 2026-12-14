# VUG exit (CHEAP-EXITS A [R2]) — what ran on `exec-cubecut`, and what did not

Branch `exec-cubecut`, cut from `3b06dbf7f`. Commits: A-0 `51e7fb236` (GATE-RASTLIB), A-1 `eac8d91e2` (the cut),
A-2 `7181371e5` (sheets, anchors), `babdb8a9a` (env-knobs.md restored, QUEUE ENVKNOBSREGEN), then this docs commit.

## What ran (once each, at `7181371e5`; the later commits are docs only and were not re-run)

- `./arroyo check` in unaos/: rc=1. 98 cfg legs, each `rc=0` (`x86-all` and `x86-all-nowitness` included);
  `✅ rast (no_std, both kernel targets) OK`; `✅ bootloader OK`; `GATE-ROOTS: OK — 23 binary targets, every one
  named by a leg of check_both`; `✅ knob→builder wiring OK`; `gate=blueprint rc=0`. The design's matrix one-liner
  printed `88 0`.
- `./arroyo gates`: rc=1, `GATES: 26 run 25 green -> FAIL`, the one red `gate=deps`.
- `python3 unaos/scripts/blueprint-check.py`: rc=0, `BLUEPRINT: sheets=16 ids=306 anchors-checked findings=0 -> PASS`.

## The two reds in the check log, verbatim (read with awk from the executor's scratch `check.log`)

```
⚡ Host tests: every green host-runnable suite (GATE-HOSTTESTS)...
test dsp::video::tests::vp8_webm_decodes_to_chromiums_frames ... FAILED
---- dsp::video::tests::vp8_webm_decodes_to_chromiums_frames stdout ----
thread 'dsp::video::tests::vp8_webm_decodes_to_chromiums_frames' (1187979) panicked at libs/gneiss_pal/src/dsp/video.rs:421:17:
test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm: not cached with sha256 032d3fd8d1a0301820f5531d58477f9d54c42e2c43d4738fef97035b43ca5df0 in /home/pmes/src/github.com/pmes/exec/cubecut/libs/gneiss_pal/../../target/media-vectors and UNAOS_VECTORS_OFFLINE=1 (GATE-HOSTTESTS downloads nothing), so nothing was tested. Fill the cache once: run `cargo test -p gneiss_pal --lib vp8_webm` without UNAOS_VECTORS_OFFLINE (or demux_core's tests), or put test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm from https://raw.githubusercontent.com/web-platform-tests/wpt/master/media/test-av-384k-44100Hz-1ch-320x240-30fps-10kfr.webm in that directory or in a directory named by UNAOS_MEDIA_VECTORS
    dsp::video::tests::vp8_webm_decodes_to_chromiums_frames
test result: FAILED. 109 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.18s
  ❌ a root-workspace host test suite FAILED
gate=deps rc=1 deps-audit --check (policy any): 90 crates, 34 failing
GATES: 26 run 25 green -> FAIL  (logs: target/gates/)
❌ check FAILED — a host gate is red or missing (./arroyo gates rc=1; see target/gates/<name>.log)
```

1. **GATE-HOSTTESTS:** a root-workspace host suite failed. The suite is `gneiss_pal`, and the failing test is
   `dsp::video::tests::vp8_webm_decodes_to_chromiums_frames`. Its webm vector is not cached under `target/media-vectors`, and
   `UNAOS_VECTORS_OFFLINE=1` lets the gate download nothing. This cut does not touch `libs/gneiss_pal`.
   **This suite was not run at base `3b06dbf7f`**, so whether it is red there was not measured.
2. **deps:** all 34 findings are BEHIND (a lock or requirement older than the latest published crate). This cut
   changed no version requirement; `unaos/Cargo.lock` only lost `"rast",` from unaos-kernel's dependency list. Not
   run at base either.

## The design's named tests A5 items 3–7: NOT RUN on this branch, owed at the merge

Only `check` and `gates` ran (no QEMU lane, no metal, by the executor's orders). Owed:

3. x86 ring-3 3D: `./arroyo test-fat sf`, scored by `scripts/specs/x86-fat.spec` (WINX-8 VUG.ELF row).
4. x86 compositor lane: `UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_FTDIRX=1 ./arroyo test`, scored by `x86-wc.spec` (WINX-8 `teardown clean`).
5. Pi desktop: `./arroyo kernel8-test --desk 300`, scored by `pi4-regression.spec` (UVUG row) and then `pi4-desktop.spec`.
6. Pi BAREXEC typed lane: `UNAOS_K8_SCRIPT=scripts/specs/pi4-barename.inject ./arroyo kernel8-test 300`, scored by `pi4-barename.spec:66`.
7. Pi line of record: `./arroyo kernel8` with `scripts/image-line-pi.env` sourced; then
   `LC_ALL=C grep -a -o -F ':: RAST' target/aarch64-base/release/unaos-kernel | wc -l` must print 0 and the same count
   for `BAREXEC` must be >= 1.

## Owner citation

The ledger rows (orin A66, A67; pi PI23) cite `Peter's answer "1 ok" (the Pi boot cube window goes), bench session,
December 2026`. The A-1 commit message `eac8d91e2` carries the design's dated wording ("Peter, 2026-12-15"), and the
seat cannot vouch for that day; the commit message was not rewritten.
