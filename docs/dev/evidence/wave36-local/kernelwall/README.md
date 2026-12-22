# GATE-KERNELWALL — evidence (SR10264, R142)

Branch `exec-kernelwall`, cut from `origin/exec-keeper-trunk` at 99a98dab6. The kernel and libs are byte-identical to
99a98dab6 on this branch (`git diff --stat 99a98dab6 HEAD -- unaos/crates unaos/libs` printed nothing), so the seed is
the base's.

- `DESIGN.md` — the design, its four measured rounds, and Rounds 5, 6 and 7: the seat's decisions on the three
  independent reviews.
- `APP-DEBT.md` — the debt by owner, in plain words.
- `seedtool/` — the seat's classification (`classes.py`, `kreasons.py`: one reason per KERNEL file; `kitems.py`: the
  255 items of MIXED files that KERNEL files name, 241 kernel and 14 app), the mention-rule re-judge (`rejudge.py`,
  `mentions.py`), the first-use cites, and `seedgen.py`, which wrote
  `unaos/scripts/kernelwall.registry` and `kernelwall.seed` through the gate's own `measure` and `generate`.
- `runs/` — each run once (R107, R113): the gate on the tree with its self-test (`gate.txt`), the third review's
  30-commit replay on a copy pointed at this gate (`replay30.txt`, script `seedtool/replay.py`), and `./arroyo gates`
  (`gates.txt`). `bypass2.txt` is Round 6's run of the second review's cases, kept as it ran at aa0d8dc11.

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
kernel). That call takes about 0.1 s offline; when it cannot run, the gate prints NO VERDICT (rc 2), never green. The
whole gate on the tree, with its self-test, took 2 min 28 s in Round 6 and 2 min 39 s in Round 7. It has no mode that
skips the self-test: `python3 unaos/scripts/kernelwall-check.py --selftest` runs the self-test alone, and the plain call
runs the self-test and then the tree.

## How to merge a branch through the wall

A branch cut before this gate merges, then `./arroyo gates` (or the gate alone:
`python3 unaos/scripts/kernelwall-check.py`) prints one `RED [tag] …` line per change and the edit that answers it.
Each answer is a line of `unaos/scripts/kernelwall.registry`, made in the merge commit:

| The gate prints | The edit |
|---|---|
| `RED [appfile.shrank] APP-DEBT file video/vplay.rs shrank: size N, ceiling M — write ceiling=N` | lower that row's `ceiling=` to N, and lower its `group` row and the `total` row by M−N (the gate prints both sums if they disagree) |
| `RED [appfile.grew] APP-DEBT file video/wm.rs grew: … (owner DESKTOP; a raise row …)` | add `raise video/wm.rs ceiling=N ledger=<id> -- <what was fixed>`, where the ledger row `<id>` names `video/wm.rs`; it then prints under `DEBT GREW` on every run |
| `RED [appfile.grew] … (owner STRIA; hard, no raise row possible)` | none: the Player and editor only shrink. Move the change to Stria in ring 3. |
| `RED [kfile.trip] KERNEL file X grew past its silent ceiling …` | write `size=N` on that row with `ledger=<id>`: a ledger row written for this change (not one that existed at the seed, and cited by no other registry row) that names X as a whole path. It prints under MERGE REVIEW in the merge that adds it. |
| `RED [kfile.shrank] KERNEL file X shrank … write size=N` | write `size=N`, no row needed. The lowered size= is the exact limit: refilling the deleted bytes is `kfile.trip`, and raising size= back above min(seed, the merge-base size=) needs a ledger row |
| `RED [ledger.reused] ledger=X is cited by N registry rows` / `… already cited by a row of the merge-base registry` | one fresh ledger id per growth row, across merges too: write a ledger row for this change and cite it |
| `RED [kfile.mods] KERNEL file X declares N modules …` | the same: `mods=N` with `ledger=<id>` naming X |
| `RED [ledger.frozen]` / `RED [ledger.subject]` | the cited ledger id existed at the seed, or its row does not name the file as a whole path (`main.rs` inside `builder/src/main.rs` does not count): cite a row written for the change that names it |
| `RED [mention.grew]` / `RED [token.grew] KERNEL or MIXED file X …` | none: a KERNEL file or a MIXED file may not name more app code (pure-app modules, APP-DEBT crates, re-exported aliases), nor hold more tokens that are the leaf name of a pure-app module (`vplay`, `dock`, …) in path position (`vplay::`, `::vplay`, `r#vplay`), in a `use` tree, or as an argument of any invocation, in any file, of a crate macro whose body puts a fragment (any type, `tt` included) in path position (a local variable or format argument named `status` does not count). A raise row does not pay for it. A fix to app code a MIXED file already holds: a `repair` row (below). Otherwise move the use to ring 3. |
| `RED [mention.new]` / `RED [repair.new] … names app code it did not name at the seed` | none: a KERNEL or MIXED file never names a new app module, crate or leaf, even at an equal count, and a repair row does not admit one |
| (a repair of app code already in a MIXED file) | `repair M mentions=+N tokens=+N ledger=<id> -- <what was repaired>`: the ledger id is fresh (not frozen, cited by no other row, its row names M); prints under MERGE REVIEW. On a KERNEL file it is `RED [repair.kernel]` |
| `RED [wide] … use glob/alias …` | none: a `use` glob or alias (`{self as v}` included) of an APP-DEBT module or a module holding one, an alias, glob or `pub use` (brace entries too) of an APP-DEBT crate, or `extern crate X as Y` of one, beyond the 57 seeded, has no row form. Name the kernel item by its path. |
| `RED [pathmod] F compiles APP-DEBT file T under another module path` | none: a `#[path]` or `cfg_attr(.., path)` onto an APP-DEBT file, beyond the 40 seeded, has no row form |
| `RED [repair.unused] … seed plus repair rows allow …` | lower the repair rows so seed + repairs equals the registered mentions= / tokens= (a repair grants exactly the growth it ships) |
| `RED [item.unclassified] … names M::I, an item of MIXED file M with no mitem row` | classify it: `mitem M::I kernel -- <why it is kernel business>` (prints under MERGE REVIEW), or it is app code and the call moves to ring 3 |
| `RED [item.app] … names M::I, an app item …` | none: an app item of a MIXED file is named only from the files that named it at the seed |
| `RED [stria.mention] X names a Stria crate N times` | none: a non-Stria file never names more of the eight Stria crates |
| `RED [mention.shrank]` / `[token.shrank]` / `[crate.shrank]` … `write …=N` | lower the number (the ratchet) |
| `RED [file.new] unregistered file …` | `file X KERNEL size=N mods=N mentions=0 tokens=0 ledger=<id naming X> -- <why it is kernel business>` (no headroom: size= is its limit); or an APP-DEBT row citing a ruling (not R142) whose text names X |
| `RED [file.stale] stale file row X` | the file is gone: delete the row and lower `group` / `total` |
| `RED [crate.grew] APP-DEBT path crate C the kernel links grew …` | `raise crate:C ceiling=N ledger=<id naming C>`; none for the eight Stria crates (their crates grow freely; the kernel's features of them and the items it names are held hard) |
| `RED [dep.new]` / `[via.new]` / `[features]` / `[flag.new]` / `[buildenv]` … | a new dependency, crate, feature or build word: its row; a new dependency or a new APP-DEBT crate cites a ruling whose text names it, or carries `seat:SR<n>`: a fresh ledger row that says `<crate>: KERNEL because <reason>` or `<crate>: APP-DEBT ceiling=<N> cure: <text>` (SR10309; not for a Stria crate) |

A raise row never adds a file or a dependency, and never pays for a new mention, token, glob, alias or item: those are
held on MIXED files too, raise row or not. The `group` and `total` rows are the sums of the current ceilings and never
above the seed, so bytes paid out of one APP-DEBT file cannot be spent by a new APP-DEBT file without a ruling naming
it. `UNAOS_KERNELWALL_STRICT=1` turns every APP-DEBT row and every raise row red. `kernelwall.seed` is never edited: its
sha256 is in the script. It also holds the 3,553 ledger ids that existed at base 99a98dab6 (plus SR10264) and their
sha256; a growth cites none of them.

**MERGE REVIEW.** Every run prints a `MERGE REVIEW` block listing each raise row, each repair row, each KERNEL
registration above the seed (file, size, ledger id) and each new `kernel` item row that differs from the registry at the
merge base, green or red. The base is `git merge-base HEAD <ref>` with `<ref>` = `$UNAOS_KERNELWALL_BASE`, else `main`.
A missing ref or no merge base is NO VERDICT (rc 2). The base is the seed only when the merge base predates the gate
(no registry there) or the tree is not a git work tree's top (a fixture or a harness copy); the block's header names
the base. For the merge-review run `UNAOS_KERNELWALL_BASE` must not be set to anything but the trunk being merged
onto, and that trunk ref must be current: in this clone the local `main` is far behind the trunk (10,434 commits at
the review of 81b8cf243), so the seat merging sets `UNAOS_KERNELWALL_BASE` to the trunk it merges onto, fetched. The gate admits these on a ledger row; it
cannot judge what the bytes are. The independent merge review reads each.

**Silent headroom.** A KERNEL file whose `size=` is still its seed size may grow without a row up to seed +
max(1024, min(seed/4, 8192)) bytes, so a driver stays writable. That is the whole silent allowance over the file's life:
a shrink is red until `size=` is lowered (no row needed), a lowered or raised `size=` is the exact limit, and a file
not in the seed has none. Deleted bytes are not refilled without a ledger row. Over the 157 KERNEL files the allowance
sums to 507,605 bytes (`kernel-headroom=` on the controls line). KERNEL path crates follow the same rule. A MIXED file
(not STRIA) takes the same rule on `ceiling=`: it grows with no row up to headroom(seed ceiling) while the ceiling is
the seed ceiling; its call wall is unchanged.

**What the gate cannot see.** Self-contained app logic in a KERNEL file that names no app code: inside the silent
headroom it is seen by nothing; under a ledger row it is printed in MERGE REVIEW and nothing else judges it.

**False red this design accepts.** The mention rule made the kernel lock (`sync.rs`), the block layer and
`video/mod.rs` MIXED. A KERNEL file naming one of their items that has no `mitem` row is red until the row classifies
it; the 240 kernel items seeded (`Mutex`, `BlockError`, `XhciController`, …) are open to every file. A KERNEL file
cannot newly name a pure-app module, an APP-DEBT crate or a pure-app leaf in path position at all.

## The holes (named in the gate's header)

Open after Round 8, the last round (the gate merges with these):

- An app function behind a `kernel` mitem: a MIXED file's item classified kernel whose body is (or becomes) app code;
  the item row is judged once, in MERGE REVIEW.
- App logic inside an existing kernel item's body (a MIXED file's growth within its headroom or under a raise row).
- App code in a macro body or a string script inside a KERNEL file's headroom.
- An app function installed into an existing runtime hook (a pure-app file passes a fn pointer to a kernel hook the
  kernel already calls).
- A #[path] chain is resolved one level: a module declared by #[path] inside a file itself declared by #[path] takes
  the declaring file's own path, not its alias.
- `UNAOS_KERNELWALL_BASE` set to a ref other than the trunk (or a stale trunk) changes what MERGE REVIEW prints; the
  README's run rule above is the only guard.

Named since earlier rounds:

- Self-contained app logic in a KERNEL file that names no app code (above).
- Code swapped inside a pure-app file at an equal size.
- Method calls on an already-named Stria type, and growth inside any Stria item the kernel already names (the item
  set is held, not the bodies).
- The values of the seeded `$VAR`s (KERNEL_FEATURES and the rest), built elsewhere in arroyo.
- A second crates.io version of a registered crate (rows key on name and source).
- crates/bootloader, the builder and dev-dependencies (ring 0 is the kernel crate); `~/.cargo` and the shell
  environment.
- A tree that is not a git work tree's top (a tarball, `git archive`, a CI export without `.git`) is judged against the
  seed as its base, so a KERNEL size= lowered on trunk can be raised back to its seed size there without a ledger row,
  and MERGE REVIEW prints against the seed. A real checkout never takes this branch.
- A row equal to the merge base's prints no more in MERGE REVIEW, so the reviewer of the earlier merge is trusted for it.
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

Round 8, each once: the gate and the replay on tip 9bbe06cb8; `./arroyo gates` on tip ce59cbcea, which changes only
DESIGN.md and README.md after it.

- `runs/gate.txt` — the gate alone, rc=0, 2 min 29 s: `KERNELWALL selftest: plants=131 caught=131 tags=79 -> PASS`
  (twelve controls GREEN). The review's cases L1, L2, L3, R2, R3, R8, G4, G1, L8, L8b, L8c and L12b are plants and
  print RED, as do T, T2, T4, T5, T6, V and D. Then
  `GATE-KERNELWALL: deps=47 kernel=22 app-debt=25 files=443 app-debt-files=286 app-debt-bytes=8790465 red=0`; controls
  `edges=60 kernel-crate-edges-checked=31 kernel-crate-files-scanned=148 dirs=24 manifest-tables=6 build-sites=9
  kernel-files-naming-app-code=0 mixed-items-named=1555 kernel-size=3052502 kernel-headroom=507605`; MERGE REVIEW 0
  rows against the seed (the merge base 131d89584 of HEAD and main predates the gate).
- `runs/replay30.txt` — the 30-commit replay (copy: `seedtool/replay.py`), 11 min. Per reason, commits of 30: 6 need
  an `mitem` row; 6 need a `repair` row; 2 are RED on a new app name in a mixed file, both in path position (2289a5496
  `type_core`, 96a372673 `unaos_kernel::aether::ensure()`); 5 would count a bare word under Round 6's rule (with this
  round's leaves) and are not counted now. 0 commits go red on a local binding.
- `runs/gates.txt` — `./arroyo gates`: `GATES: 26 run 25 green -> FAIL`; `gate=kernelwall rc=0`; the one red is
  `gate=deps rc=1 deps-audit --check (policy any): 90 crates, 34 failing`, a base finding this branch does not touch.
- `runs/bypass2.txt` — Round 6's run of the second review's cases (aa0d8dc11), kept as it ran.
- Not run: `./arroyo gates --selftest`, the reviewer's kw3/kw4 harnesses (their cases are plants of the self-test
  above), the whole `./arroyo check` (owed once, on the merge) and ledger-check.
