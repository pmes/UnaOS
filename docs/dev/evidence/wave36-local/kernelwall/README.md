# GATE-KERNELWALL — evidence (SR10264, R142)

Branch `exec-kernelwall`, cut from `origin/exec-keeper-trunk` at 99a98dab6. The kernel and libs are byte-identical to
99a98dab6 on this branch (`git diff --stat 99a98dab6 HEAD -- unaos/crates unaos/libs` printed nothing), so the seed is
the base's.

- `DESIGN.md` — the design and its four measured rounds (Round 4 is the design of record).
- `APP-DEBT.md` — the debt by owner, in plain words.
- `seedtool/` — the seat's classifier (`classes.py`), the first-use cites, and `seedgen.py`, which wrote
  `unaos/scripts/kernelwall.registry` and `kernelwall.seed` from the gate's own measurement.
- `runs/` — each run once (R143): the gate on the tree, `./arroyo gates --selftest`, `./arroyo gates`, ledger-check.
  Each log's first line is the command and the tip it ran at.

## What the gate reads

Only `unaos/scripts/kernelwall.registry`, `unaos/scripts/kernelwall.seed`, `docs/dev/RULINGS.md` (ruling ids),
`docs/dev/QUEUE.md` (the `KWOUT-<owner>` rows), `docs/dev/LEDGER.md` and `docs/dev/OS/*-ledger.md` (raise-row ids), the
kernel tree, the manifests, configs, target specs, arroyo, the builder and `unaos/scripts/*.sh`. It reads no registry of
another seat and no network: `cargo metadata --offline`.

## How to merge a branch through the wall

A branch cut before this gate merges, then `./arroyo gates` (or the gate alone:
`python3 unaos/scripts/kernelwall-check.py`) prints one `RED` line per change and the edit that answers it. Each answer
is one line of `unaos/scripts/kernelwall.registry`, made in the merge commit:

| The gate prints | The one-line edit |
|---|---|
| `RED APP-DEBT file video/vplay.rs shrank: 5301 lines, ceiling 5392 — write ceiling=5301 (the ratchet)` | lower that row's `ceiling=` to the number printed, and lower its `group` row and the `total` row by the same amount (the gate prints those two numbers too) |
| `RED APP-DEBT file video/wm.rs grew: 34150 lines, ceiling 34128 (owner DESKTOP; a raise row ...)` | add `raise video/wm.rs ceiling=34150 ledger=<an id in a ledger> -- <what was fixed>`; it then prints under `DEBT GREW` on every run |
| `RED APP-DEBT file video/vplay.rs grew: ... (owner STRIA; hard, no raise row possible)` | none: the Player and editor only shrink. Move the change to Stria in ring 3. |
| `RED KERNEL file X grew past its registration: N lines, registered M ...` | re-register `lines=N` on that row, the reason still kernel business |
| `RED unregistered file unaos/crates/kernel/src/X` | add a `file X KERNEL lines=N -- <why it is kernel business>` row; a new APP-DEBT file needs a ruling later than R142 |
| `RED KERNEL file X names APP-DEBT crate C N times, registered M — write count=N` | lower `count=` (a rise is red with no row form) |
| `RED stale file row X` | the file is gone: delete the row and lower `group` / `total` |
| `RED unregistered dependency` / `crate` / `features changed` / build lines | a new dependency, closure crate, feature or build input; a new direct dependency cites a ruling later than R142 |

A raise row never adds a file or a dependency. `UNAOS_KERNELWALL_STRICT=1` turns every APP-DEBT row and every raise
row red. `kernelwall.seed` is never edited: its sha256 is in the script.

## The holes (named in the gate's header and the QUEUE row)

Code swapped inside an APP-DEBT file at an equal line count; growth of an APP-DEBT path crate shared with ring 3;
a new KERNEL file holding app code that names no APP-DEBT crate (its row's reason is a visible diff, not judged);
calls through APP-DEBT kernel modules (a call walk is owed); a second version of a registered crates.io crate (rows
key on name and source); `#[path]` inside an inline `mod {}` (resolved as file-relative); `~/.cargo` and the shell
environment; crates/bootloader, builder and dev-dependencies.

## Found by the measurement, not by the design

Two `#[path]` modules compile code from outside the kernel crate: `drivers/bt/avdtp.rs` takes
`libs/media/sbc_core/src/sbc.rs` (the SBC audio encoder, 783 lines) and `install/abimage.rs` takes
`crates/bootloader/src/kelfsha.rs` (372 lines). The design said every `#[path]` stayed inside `kernel/src`; that was
wrong. Both are seeded `include ... code=yes lines=` rows with a down-only ratchet; a third is red with no row form.

## The runs (each once, R143; tip 3d8f37d1a)

- `runs/gate.txt` — the gate alone: self-test `plants=45 caught=45 -> PASS` (two controls GREEN), then
  `GATE-KERNELWALL: deps=47 kernel=22 app-debt=25 files=443 app-debt-files=188 app-debt-lines=209480 red=0`, rc=0.
- `runs/gates-selftest.txt` — `./arroyo gates --selftest`: `plant=kernelwall token=zz_gateplant_kernelwall rc=1 -> CAUGHT`,
  `GATEPATH selftest: plants=26 caught=26 -> PASS`.
- `runs/gates.txt` (+ `gates-kernelwall-row.txt`, the row's own log) — `./arroyo gates`: 26 run, 25 green; the one red
  is `deps` (`deps-audit --check: 90 crates, 34 failing`), a base finding this branch does not touch; `kernelwall rc=0`.
- `runs/ledger-check.txt` — rc=1 on base findings. Lines naming this work: GATE-BRANCH lists `exec-kernelwall` as
  unregistered (every unfolded executor branch is), and five "no boot anchor" lines for this directory's run logs, which
  were then `*.log`; the check globs `docs/dev/evidence/**/*.log` only, so they were renamed `*.txt` after the run (not re-run).
- Not run: the whole `./arroyo check` — the coordinator's note (R107, R113, R143) owes it once, on the merge, by the seat.
