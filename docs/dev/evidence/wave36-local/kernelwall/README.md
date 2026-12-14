# GATE-KERNELWALL — evidence (SR10264, R142)

Branch `exec-kernelwall`, cut from `origin/exec-keeper-trunk` at 99a98dab6. The kernel and libs are byte-identical to
99a98dab6 on this branch (`git diff --stat 99a98dab6 HEAD -- unaos/crates unaos/libs` printed nothing), so the seed is
the base's.

- `DESIGN.md` — the design, its four measured rounds, and Rounds 5 and 6: the seat's decisions on the two independent
  reviews.
- `APP-DEBT.md` — the debt by owner, in plain words.
- `seedtool/` — the seat's classification (`classes.py`, `kreasons.py`: one reason per KERNEL file; `kitems.py`: the
  254 items of MIXED files that KERNEL files name, 242 kernel and 12 app), the mention-rule re-judge (`rejudge.py`,
  `mentions.py`), the first-use cites, and `seedgen.py`, which wrote
  `unaos/scripts/kernelwall.registry` and `kernelwall.seed` through the gate's own `measure` and `generate`.
- `runs/` — each run once (R107, R113): the gate on the tree with its self-test, and the second review's bypass cases
  (`bypass2.txt`). The Round 5 logs of `./arroyo gates` stay as they ran at 648fadaa9.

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
| `RED [kfile.trip] KERNEL file X grew past its silent ceiling …` | write `size=N` on that row with `ledger=<id>`: a ledger row written for this change (not one that existed at the seed) that names X as a whole path. It prints under MERGE REVIEW on every run. |
| `RED [kfile.shrank] KERNEL file X shrank … write size=N` | the same: `size=N` with such a `ledger=<id>` (a size= off the seed is always on a ledger row) |
| `RED [kfile.mods] KERNEL file X declares N modules …` | the same: `mods=N` with `ledger=<id>` naming X |
| `RED [ledger.frozen]` / `RED [ledger.subject]` | the cited ledger id existed at the seed, or its row does not name the file as a whole path (`main.rs` inside `builder/src/main.rs` does not count): cite a row written for the change that names it |
| `RED [mention.grew]` / `RED [token.grew] KERNEL or MIXED file X …` | none: a KERNEL file or a MIXED file may not name more app code (pure-app modules, APP-DEBT crates, re-exported aliases), nor hold more tokens that are the leaf name of a pure-app module (`vplay`, `dock`, … — a local variable named `status` or `text` counts too; rename it). A raise row does not pay for it. Move the use to ring 3. |
| `RED [wide] … use glob/alias …` | none: a `use` glob or alias of an APP-DEBT module or a module holding one, beyond the 50 seeded, has no row form. Name the kernel item by its path. |
| `RED [item.unclassified] … names M::I, an item of MIXED file M with no mitem row` | classify it: `mitem M::I kernel -- <why it is kernel business>` (prints under MERGE REVIEW), or it is app code and the call moves to ring 3 |
| `RED [item.app] … names M::I, an app item …` | none: an app item of a MIXED file is named only from the files that named it at the seed |
| `RED [stria.mention] X names a Stria crate N times` | none: a non-Stria file never names more of the eight Stria crates |
| `RED [mention.shrank]` / `[token.shrank]` / `[crate.shrank]` … `write …=N` | lower the number (the ratchet) |
| `RED [file.new] unregistered file …` | `file X KERNEL size=N mods=N mentions=0 tokens=0 ledger=<id naming X> -- <why it is kernel business>` (no headroom: size= is its limit); or an APP-DEBT row citing a ruling (not R142) whose text names X |
| `RED [file.stale] stale file row X` | the file is gone: delete the row and lower `group` / `total` |
| `RED [crate.grew] APP-DEBT path crate C the kernel links grew …` | `raise crate:C ceiling=N ledger=<id naming C>`; none for the eight Stria crates (their crates grow freely; the kernel's features of them and the items it names are held hard) |
| `RED [dep.new]` / `[via.new]` / `[features]` / `[flag.new]` / `[buildenv]` … | a new dependency, crate, feature or build word: its row; a new dependency or a new APP-DEBT crate cites a ruling whose text names it |

A raise row never adds a file or a dependency, and never pays for a new mention, token, glob, alias or item: those are
held on MIXED files too, raise row or not. The `group` and `total` rows are the sums of the current ceilings and never
above the seed, so bytes paid out of one APP-DEBT file cannot be spent by a new APP-DEBT file without a ruling naming
it. `UNAOS_KERNELWALL_STRICT=1` turns every APP-DEBT row and every raise row red. `kernelwall.seed` is never edited: its
sha256 is in the script. It also holds the 3,553 ledger ids that existed at base 99a98dab6 (plus SR10264) and their
sha256; a growth cites none of them.

**MERGE REVIEW.** Every run prints a `MERGE REVIEW` block listing each raise row, each KERNEL registration off the seed
(file, size, ledger id) and each new `kernel` item row, green or red. The gate admits these on a ledger row; it cannot
judge what the bytes are. The independent merge review reads each.

**Silent headroom.** A KERNEL file whose `size=` is still its seed size may grow without a row up to seed +
max(1024, min(seed/4, 8192)) bytes, so a driver stays writable. That is the whole silent allowance over the file's life:
a shrink is red until `size=` is lowered (on a ledger row), a lowered or raised `size=` is the exact limit, and a file
not in the seed has none. Deleted bytes are not refilled without a row. Over the 157 KERNEL files the allowance sums to
507,605 bytes (`kernel-headroom=` on the controls line). KERNEL path crates follow the same rule.

**What the gate cannot see.** Self-contained app logic in a KERNEL file that names no app code: inside the silent
headroom it is seen by nothing; under a ledger row it is printed in MERGE REVIEW and nothing else judges it.

**False red this design accepts.** The mention rule made the kernel lock (`sync.rs`), the block layer and
`video/mod.rs` MIXED. A KERNEL file naming one of their items that has no `mitem` row is red until the row classifies
it; the 242 kernel items seeded (`Mutex`, `BlockError`, `XhciController`, …) are open to every file. A KERNEL file
cannot newly name a pure-app module, an APP-DEBT crate or a pure-app leaf token at all.

## The holes (named in the gate's header)

- Self-contained app logic in a KERNEL file that names no app code (above).
- Code swapped inside a pure-app file at an equal size.
- Method calls on an already-named Stria type, and growth inside any Stria item the kernel already names (the item
  set is held, not the bodies).
- The values of the seeded `$VAR`s (KERNEL_FEATURES and the rest), built elsewhere in arroyo.
- A second crates.io version of a registered crate (rows key on name and source).
- crates/bootloader, the builder and dev-dependencies (ring 0 is the kernel crate); `~/.cargo` and the shell
  environment.
- Items of crate roots (lib.rs, main.rs) are not item rows; items named only from MIXED files are held by their seeded
  (file, item) pairs (1,290 of them), not classified.

## Found by the measurement, not by the design

Two `#[path]` modules compile code from outside the kernel crate: `drivers/bt/avdtp.rs` takes
`libs/media/sbc_core/src/sbc.rs` (the SBC audio encoder) and `install/abimage.rs` takes
`crates/bootloader/src/kelfsha.rs`. The design said every `#[path]` stayed inside `kernel/src`; that was wrong. Both
are seeded `include … code=yes size=` rows (class APP-DEBT, owners COMSCAN and INSTALLER) with a ratchet; a third is
red with no row form.

## Mixed for one mention (reported, not fixed)

These MIXED files name app code once (fs/fat.rs twice); a separate job removes the mention so each returns to KERNEL:
arch/aarch64/ga10b_fw.rs:326, arch/aarch64/ga10b_ignite.rs:469, fs/attrsys.rs:142, fs/bootlog.rs:125,
fs/unafstime.rs:115, fs/vfs.rs:3947 (each `crate::shell::vfs_mount_table()`); arch/x86_64/clockcore.rs:288
(`crate::clock::locale::wire()`); arch/x86_64/interrupts.rs:484 (`crate::lumen::note_ring3_fault`);
drivers/ehci/btbond.rs:27 (`use crate::fs::holocron`); drivers/gpu/gen7_r11.rs:655 (`crate::video::wallpaper::back()`);
drivers/hda_amp.rs:73 (`crate::prefs::peek_int`); drivers/uvc.rs:2145 (`use probe_core::StreamKind`);
drivers/xhci/ftdi.rs:1058 (`crate::splash::over_label`); drivers/xhci/isoch.rs:1063 (`crate::sonde::tap_service()`);
drivers/xhci/usbnet.rs:392 (`crate::video::desktopbuild::starter_holds`); lib.rs:282 (`crate::prefs::PrefValue` in the
prefs_client stub); netring3.rs:45 (`crate::fs::apptrust::net_name_note`); prof.rs:1044 (`crate::video::lag::app_note`);
sync.rs:622 (`crate::video::lag::pump_step_now()`); video/wcg.rs:334 (`use super::rowstore::SegVec`); fs/fat.rs:4775
(`crate::shell::pi_usb_ls_witness()`) and fs/fat.rs:6033 (`crate::video::prtscr::mac_name`).

## The runs (each once, R107, R113)

Round 6, each once, on the gate and seed of aa0d8dc11 (the docs commit after it changes no file the gate reads but
LEDGER.md's SR10264 row, a frozen id, and QUEUE.md's KERNELWALL row, whose KWOUT ids are unchanged).

- `runs/gate.txt` — the gate alone: self-test `plants=106 caught=106 tags=72 -> PASS` (seven controls GREEN), then
  `GATE-KERNELWALL: deps=47 kernel=22 app-debt=25 files=443 app-debt-files=286 app-debt-bytes=8790465 red=0`, rc=0,
  2 min 28 s. Controls line: `edges=60 kernel-crate-edges-checked=31 kernel-crate-files-scanned=148 dirs=24
  manifest-tables=6 build-sites=9 kernel-files-naming-app-code=0 mixed-items-named=1544 kernel-size=3052502
  kernel-headroom=507605`. MERGE REVIEW printed 0 rows.
- `runs/bypass2.txt` — the second review's `bypass2.py`, copied with one change (`handoffs=0` written `tokens=0` in its
  three new-file rows; `handoffs=` is gone) beside a copy of the gate whose only difference is the SEED_SHA256 line
  (the harness passes its own seed hash). RED: A, B, C2, C3, C4, D, D2, D3, D4 (both), E, F, G2, H, I, M2, N, O, O2, R,
  S1, S3, T, T2, T3, T4, U, U2, V, and J in the first block (its row puts `ledger=` after the reason). GREEN: control,
  S2 (with its raise in MERGE REVIEW), M (a Stria crate grows freely), A2 (a doc comment is not code), and the named
  holes: B2 and J in the fixes block (both in MERGE REVIEW), C, P, Q (inside the silent headroom), I2 (a seeded
  `$VAR`'s value).
- Not run this round: `./arroyo gates`, `./arroyo gates --selftest` (their Round 5 logs remain; the kernelwall plant's
  token, `RED [mention.grew] KERNEL file allocator.rs`, is the message this gate still prints), the whole
  `./arroyo check` (owed once, on the merge, by the seat) and ledger-check.
