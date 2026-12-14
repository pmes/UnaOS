# GATE-KERNELWALL — evidence (SR10264, R142)

Branch `exec-kernelwall`, cut from `origin/exec-keeper-trunk` at 99a98dab6. The kernel and libs are byte-identical to
99a98dab6 on this branch (`git diff --stat 99a98dab6 HEAD -- unaos/crates unaos/libs` printed nothing), so the seed is
the base's.

- `DESIGN.md` — the design, its four measured rounds, and Round 5: the seat's decisions on the independent review.
- `APP-DEBT.md` — the debt by owner, in plain words.
- `seedtool/` — the seat's classification (`classes.py`, `kreasons.py`: one reason per KERNEL file), the mention-rule
  re-judge (`rejudge.py`, `mentions.py`), the first-use cites, and `seedgen.py`, which wrote
  `unaos/scripts/kernelwall.registry` and `kernelwall.seed` through the gate's own `measure` and `generate`.
- `runs/` — each run once (R107, R113): the gate on the tree with its self-test, the review's bypass cases,
  `./arroyo gates --selftest`, `./arroyo gates`. Each log's first line is the command and the tip it ran at.

## The unit

Every size is BYTES of code: the file's text with comments removed and all whitespace removed (string contents
kept). A newline count is passed by folding code onto an existing line, which the tree does by habit (1,381
LINE-NEUTRAL / FOLDED markers); this unit is not.

## What the gate reads

Only `unaos/scripts/kernelwall.registry`, `unaos/scripts/kernelwall.seed`, `docs/dev/RULINGS.md` (ruling rows and
their text), `docs/dev/QUEUE.md` (the `KWOUT-<owner>` rows), `docs/dev/LEDGER.md` and `docs/dev/OS/*-ledger.md` (ledger
rows and their text), the kernel tree, the manifests, the cargo configs, the target specs, arroyo, the builder and
`unaos/scripts/*.sh`. It reads no registry of another seat and no network.

Features come from `cargo tree -p unaos-kernel --all-features --target all -e normal,build --offline`: the resolution
rooted at the kernel package alone, not the workspace-unified set (syn, for one, resolves without `full` for the
kernel). It runs offline in about 0.1 s; when it cannot run, the gate prints NO VERDICT (rc 2), never green.

## How to merge a branch through the wall

A branch cut before this gate merges, then `./arroyo gates` (or the gate alone:
`python3 unaos/scripts/kernelwall-check.py`) prints one `RED [tag] …` line per change and the edit that answers it.
Each answer is a line of `unaos/scripts/kernelwall.registry`, made in the merge commit:

| The gate prints | The edit |
|---|---|
| `RED [appfile.shrank] APP-DEBT file video/vplay.rs shrank: size N, ceiling M — write ceiling=N` | lower that row's `ceiling=` to N, and lower its `group` row and the `total` row by M−N (the gate prints both sums if they disagree) |
| `RED [appfile.grew] APP-DEBT file video/wm.rs grew: … (owner DESKTOP; a raise row …)` | add `raise video/wm.rs ceiling=N ledger=<id> -- <what was fixed>`, where the ledger row `<id>` names `video/wm.rs`; it then prints under `DEBT GREW` on every run |
| `RED [appfile.grew] … (owner STRIA; hard, no raise row possible)` | none: the Player and editor only shrink. Move the change to Stria in ring 3. |
| `RED [kfile.trip] KERNEL file X grew past its registration: size N, registered M …` | write `size=N` on that row with `ledger=<id>`, where the ledger row `<id>` names the file X. Re-registering without such a ledger row is `RED [kfile.reg]`. |
| `RED [kfile.mods] KERNEL file X declares N modules …` | the same: `mods=N` with `ledger=<id>` naming X |
| `RED [handoff.grew] KERNEL file X calls into MIXED files N times …` | the same: `handoffs=N` with `ledger=<id>` naming X (a call into the kernel half of a mixed file, e.g. `crate::sync::Mutex`) |
| `RED [mention.grew] KERNEL file X names app code …` | none: a KERNEL file may not name more app code. Move the use to ring 3. |
| `RED [mention.shrank] … write mentions=N` / `RED [crate.shrank] … write size=N` | lower the number (the ratchet) |
| `RED [file.new] unregistered file …` | `file X KERNEL size=N mods=N mentions=0 handoffs=N ledger=<id naming X> -- <why it is kernel business>`; or an APP-DEBT row citing a ruling (not R142) whose text names X |
| `RED [file.stale] stale file row X` | the file is gone: delete the row and lower `group` / `total` |
| `RED [crate.grew] APP-DEBT path crate C the kernel links grew …` | `raise crate:C ceiling=N ledger=<id naming C>`; none for the eight Stria crates (their crates grow freely; the kernel's features of them and the items it names are held hard) |
| `RED [dep.new]` / `[via.new]` / `[features]` / `[flag.new]` / `[buildenv]` … | a new dependency, crate, feature or build word: its row; a new dependency or a new APP-DEBT crate cites a ruling whose text names it |

A raise row never adds a file or a dependency. Headroom freed by shrinking is not spendable: the `group` and `total`
rows are the sums of the current ceilings, never above the seed, and a new APP-DEBT file needs a ruling naming it.
`UNAOS_KERNELWALL_STRICT=1` turns every APP-DEBT row and every raise row red. `kernelwall.seed` is never edited: its
sha256 is in the script.

**Silent headroom.** A KERNEL file may grow without a registration up to max(1024, min(size/4, 8192)) bytes past its
`size=`, so a driver stays writable. Over the 157 KERNEL files this sums to 507,605 bytes (the gate prints it as
`kernel-headroom=` on its controls line). KERNEL path crates carry the same headroom on `size=`.

**False red this design accepts.** The mention rule made the kernel lock (`sync.rs`), the block layer and
`video/mod.rs` MIXED; a new call into them from a KERNEL file is `handoff.grew` until it is registered with a ledger
row naming the file. A KERNEL file cannot newly name a pure-app module or an APP-DEBT crate at all.

## The holes (named in the gate's header)

Code swapped inside an APP-DEBT file at an equal size; growth inside a function the kernel already calls in a Stria
crate, or inside any item it names (the item set is held, not the bodies); items reached through an imported submodule
of a Stria crate; a new KERNEL file whose ledger row names it but which holds app code naming no APP-DEBT code; a
ledger-registered hand-off may reach the app half of a mixed file; the values of the seeded `$VAR`s (KERNEL_FEATURES and
the rest) are built elsewhere in arroyo; a second version of a registered crates.io crate; `~/.cargo` and the shell
environment; crates/bootloader, builder and dev-dependencies.

## Found by the measurement, not by the design

Two `#[path]` modules compile code from outside the kernel crate: `drivers/bt/avdtp.rs` takes
`libs/media/sbc_core/src/sbc.rs` (the SBC audio encoder) and `install/abimage.rs` takes
`crates/bootloader/src/kelfsha.rs`. The design said every `#[path]` stayed inside `kernel/src`; that was wrong. Both
are seeded `include … code=yes size=` rows (class APP-DEBT, owners COMSCAN and INSTALLER) with a ratchet; a third is
red with no row form.

## The runs (each once, R107, R113)

All on tip 648fadaa9, each once.

- `runs/gate.txt` — the gate alone: self-test `plants=90 caught=90 tags=62 -> PASS` (seven controls GREEN), then
  `GATE-KERNELWALL: deps=47 kernel=22 app-debt=25 files=443 app-debt-files=286 app-debt-bytes=8790465 red=0`, rc=0.
  Controls line: `edges=60 kernel-crate-edges-checked=31 kernel-crate-files-scanned=148 dirs=24 manifest-tables=6
  build-sites=9 kernel-files-naming-app-code=0 kernel-files-handing-off=91 kernel-size=3052502 kernel-headroom=507605`.
- `runs/bypass.txt` — the review's cases through `seedtool/bypass_r5.py` (an adapted copy: same plants, row syntax in
  bytes). A, B, C, D, E, F, G, G2, H, I, J, N, O print RED; L prints RED (the ratchet); M on the non-Stria prefs_core
  prints RED; M on the Stria crate timeline_core prints GREEN, as decided (a Stria crate grows freely for ring-3 Stria;
  the kernel's features of it and the items it names are what is held). The control prints GREEN.
- `runs/gates-selftest.txt` — `./arroyo gates --selftest`: `plant=kernelwall token=RED [mention.grew] KERNEL file
  allocator.rs rc=1 -> CAUGHT`, `GATEPATH selftest: plants=26 caught=26 -> PASS`.
- `runs/gates.txt` (+ `gates-kernelwall-row.txt`) — `./arroyo gates`: 26 run, 25 green; `kernelwall rc=0`. The one red
  is `deps` (`deps-audit --check: 90 crates, 34 failing`), a base finding this branch does not touch.
- Not run: the whole `./arroyo check` (owed once, on the merge, by the seat) and ledger-check.
