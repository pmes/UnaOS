# READSIDE4 (LEDGER SR10256, round 4) — what the checker could not see, enumerated first

Branch exec-readside @ ea83db775, worktree /home/pmes/src/github.com/pmes/exec/readside. Review:
scratch/readside-review4.md (FAIL: D1 save to another rung's volume; D2 the Desktop guard is constant-true and
Failed-then-NotFat reaches the desktop; D3 key doubt does not hold; D4 aarch64 has no root-pass wait; D5 the read-only
after-writes screen never opens; D6 a second `sysleaf::active()` read, `may_write` decorative, a SEAT_DONE assert that
does not exist). S = unaos/libs/fs/wholefile_core/src, U = unaos/crates/kernel/src/fs/users.rs. Line numbers at ea83db775.

## ALIGN

**Order.** (1) This note, measured. (2) COMMIT A, the checker made able to see D1–D4, run on the UNFIXED machine:
each of D1, D2, D3 and D4 reproduced as a violation with its shortest sequence, the red output committed as evidence
(`readside4-red.txt`). Commit A changes no decision: every core edit in it is a type, a data field or a pure extraction
of a rule the kernel already applies, with the kernel calling it and behaving as before. (3) COMMIT B, the fixes (D1–D6),
the screen's two controls, the wording, BP-storage-13 in the same commit. (4) The full enumeration on the final tip, alone,
its log carrying the sha. (5) QEMU, host set, one whole `./arroyo check`, the evidence commit.

**The core API after B** (S/seat.rs; the trace format keeps every old field, but the old traces do NOT replay on B — ADDENDUM 1 item 4):

```
Rung { mount, file, writable, kind, vol: u64 }        // vol = the FAT volume's identity (U `store_fp`: serial<<32 | clusters), read only on Read
Store { .., root_pass: RootPass, .. }                 // RootPass::{Waiting, Settled, NoRootPass}  (was bool)
Out { screen, adopt, migrate, pin: Pin, asks }        // may_write REMOVED; pin on the publishing pass only
Pin::{None, Fat { rung: u8, vol: u64 }, Native}
pub fn save_target(pin: Pin, native_seat: bool, now: [Option<u64>; 4]) -> SaveTo   // SaveTo::{Fat(rung, vol), Native, Refused}
Seat::retry(&mut self)                                // the person's Retry: every paced ask due now
```

`save_target` is THE write gate for the store's volume: a FAT save goes only to `pin`'s rung and only when that rung's
volume NOW is `pin.vol`; `Pin::None` refuses (nothing pinned = nothing written); a native seat writes the native leaf.
In commit A it exists with TODAY's kernel semantics (`store_pin_holds`: no pin -> any volume, U:2675; `store_via`:
no pin -> the ladder Global, Sdhc, Ahci, Nvme, U:2686/2690; the pin from a SECOND mount at U:4495 that may answer Busy)
and the kernel calls it — so the checker's feeder model runs the code the kernel runs.

**Properties after A** (seat_check.rs):
- SAFETY compares the TRIPLE (screen, adopted copy, write target): on the publishing pass, `(screen, adopt)` equals
  `expected()`'s `(screen, copy)`, and after it every save the feeder model attempts lands where `expected()` says
  (the adopted FAT volume, or the native leaf; Desktop: none). S3 "never a FAT copy when a native leaf exists" is the
  `copy` column. `expected()` is rewritten as a TABLE (below), not the machine's fold.
- TRUTH: `StoreGone` is true only when a rung that answered something other than NoDevice/NoVolume EARLIER ON THIS PATH
  (the checker's own record, `Prog.answered`, never the machine's flags) answers NoDevice/NoVolume now. `SystemDisk(a)`
  is also true when a key candidate answered `Undecided(a)` on the last key ask. TRUTH takes `(why, store, key)`.
- LIVENESS unchanged in kind (screens only, so a wrong copy or a wrong write target is SAFETY's alone).

**Worlds and noise after A** (the brief's list, each a generator, not one example):
- transients per pass (still at most ONE): `RungBusy(i)`, `RungFailed(i)` (a read error that clears), `RungNotFat(i)`
  (the mount answers NoVolume: a zero sector from a flaky disk), `RungGone(i)` (NoDevice: the store vanished),
  `PinBusy` (the re-mount at the pin answers Busy; meaningful only in A's feeder model), `KeyFailed` (the key candidate
  answers Undecided(Failed) while the root probe answers its own value), `RootFlip` (the root probe answers NoVolume for
  a root that is native: the key and root probes disagree), plus the existing walk/stale/reader/leaf/key-busy ones.
  Failed then NotFat is two passes of two transients, so it is reached.
- a store that read and then vanishes: `RungGone` after a pass that read it.
- two stores on two volumes with different rows: Global U1 vol=1 and Sdhc U2 vol=2 (`File::Users(2)` vs `(1)`), with the
  root on either rung or none, and the late-stick variant.
- the aarch64 root pass: `World.arch = A64`, fed `RootPass` as the aarch64 kernel feeds it: in commit A `Settled` from
  t=0 (bootdisk.rs:3286, today), in commit B `NoRootPass`.
- the x86 root-pass verdict at ANY pass with now >= 30 s (a `Choice.verdict`), not at exactly 30 s: late disks arrive
  any time before the verdict (x86) or before the machine's wall (aarch64, after B).
- `Choice.retry` while the accounts screen is up (the person's Retry).

**The expected table** (`expected(world, unlocked, answered)`; first matching row wins; written from SECURITY.md,
R77/R86/R99/R100 and this note, not from `decide`):

| # | condition (final answers, every disk arrived) | screen | copy |
|---|---|---|---|
| 1 | a keyed native root not yet unlocked | Unlock(cand) | — |
| 2 | a key candidate before the root stays Undecided(a) | Unreadable(SystemDisk(a)) | — |
| 3 | native bound, leaf Users(n>0) | Login | Native |
| 4 | native bound, leaf Bad/Other | Unreadable(Store(a)/StoreOther) | — |
| 5 | native bound, leaf absent/empty, root rung reads Users(n>0) | Login | Rung(root) (migrate iff native writable) |
| 6 | native bound, leaf absent/empty, root rung Bad/Other/doubtful | Unreadable(that cause) | — |
| 7 | native bound, otherwise | FirstUser if native writable else Unreadable(NativeReadOnly) | Native |
| 8 | native-capable and the root/readers in doubt (unaskable, Rides, Refused, Policy, doubtful probe or reader) | Unreadable(the first such cause, in that order) | — |
| 9 | a root found on rung r | rung r's file: Login / FirstUser (writable) / Unreadable(StoreReadOnly or NoSystemVolume) / Unreadable(file cause) | Rung(r) |
| 10 | no root: the first rung (in order) that is doubtful, or answered on this path and is now absent (StoreGone) | Unreadable(Store(a) / StoreGone) | — |
| 11 | no root: a rung that reads a Bad/Other file | Unreadable(its cause) | — |
| 12 | no root: rungs that read, pick Users(n>0), then Users(0), then writable, then any | as row 9 | Rung(pick) |
| 13 | otherwise (every rung absent and none answered on this path) | Desktop | None |

Write target: copy Native, or migrate -> the native leaf; copy Rung(r) -> rung r's volume as read on the publishing
pass; Desktop -> none.

## The defects, and how each is reproduced first (commit A, the unfixed machine)

**D1** — world "root and store on the card (vol 2), a stick in Global with its own USERS.DAT (vol 1)", noise `PinBusy` on
the publishing pass. A's feeder: pin = `None` (the re-mount refused), first save -> `save_target(None, ..)` -> the
ladder's first present rung = Global vol 1. SAFETY red: write target Global/vol1, expected Sdhc/vol2.
FIX (B): `Out.pin` is the publishing pass's own volume (the image and `vol` came from ONE mount in `rung_probe`), the
kernel stores it (`store_pin_at` takes `(rung, vol)` from Out, no mount); `save_target(Pin::None, ..)` = Refused;
`store_pin_holds` refuses when nothing is pinned (U:2675 `want == 0 -> true` goes); `store_via` has no ladder fallback
for a write (U:2690): with no pin it answers `None` and `store_mount` refuses with
`[users] save refused: no store pinned (nothing written)`. A FAT pin always exists for a FAT adopt (it is data from the
pass), so "a pin that cannot be taken" can only be a later mount that finds another volume: refused by name (the
existing STOREMOVE line). `t.loaded` + `acct_known` stay the RAM gate (every writer, U:649 :744 :1510 :1552 :1936
:3321 :3396); the pin is the volume gate.

**D2** — world "the card holds accounts; flaky: Failed then NotFat", noise `RungFailed(1)` then `RungNotFat(1)`, nothing
else readable. Unfixed: Failed -> doubt (not `seen`), NotFat -> Absent -> the fold reads nothing -> Desktop (the guard
at S:498-503 computes `accounts` after `self.acct = FRESH`, so it is always Unasked: constant true). SAFETY red: Desktop,
expected Login.
FIX (B): two flags, each the only owner of its rule: `seen[i]` (the rung READ a FAT volume this boot: a later absence is
`View::Gone`, the vanished-store check) and `doubted[i]` (the rung answered a doubtful mount — Busy, Failed, NotStarted,
Damaged, Foreign, Keyed — this boot and never read). THE no-store guard (replacing the constant-true call at S:501-503):
before the fold publishes anything, a rung with `doubted[i]` that now answers NoDevice/NoVolume is
`Doubt { busy: true, why: StoreGone }`; the Desktop additionally needs every rung absent THIS pass. The pace term
("fresh = nothing waiting") is dropped, not repaired: a refusal that returns before the pace resets can never publish
again (a stuck splash), and the doubt it would express is already `doubted[]`'s. `may_publish_no_store` is no longer
called by the machine (it stays a presence helper with its own tests). Consequence, stated: a disk that answered a doubt
and then reads no FAT volume holds the accounts screen (Retry, Shut Down) for the rest of the boot; `StoreGone` becomes
lasting (its action: "Shut Down, reconnect the disk that holds / the accounts, and start again.").

**D3** — world "keyed native root on the card, accounts native", noises `KeyFailed` then `RootFlip`. Unfixed: Undecided
(Failed) is past the pace at once (S:259-268), the pass falls through (S:463-474); a later pass with the key NotAsked and
`KeyState::Undecided` falls through again (S:449-453); `RootFlip` settles not-native and the FAT copy publishes; `done`
returns early forever (S:430). SAFETY red: Login/FirstUser on Rung, expected Unlock then Login on Native.
FIX (B): `KeyState::Undecided` never falls through — within the budget `Splash(SystemDisk)`, past it
`Unreadable(SystemDisk(a))`, asked again every second, whether or not the key was asked this pass. A key fold `Passed`
latches only when a candidate answered `Unkeyed`; an all-Absent fold is not latched and the key is asked again with
every store ask (a root that appears later, keyed, still gets its unlock form). So nothing publishes while the key is
undecided, and the early return at S:430 is reached only by a publish made with the key decided — it cannot freeze a
publish made under key doubt. Residual, stated: the key probe answering all-Absent AND the root probe answering
NoVolume on the SAME pass (two transients at once) is outside the one-transient model.

**D4** — world `A64` "late USB stick with accounts, root never found, empty writable card". A feeds `Settled` from t=0
(today's aarch64): the fold publishes FirstUser on the card at the first store ask. SAFETY red: FirstUser/Rung(1),
expected Login/Rung(0).
FIX (B): `RootPass::NoRootPass` from the aarch64 feeder (bootdisk.rs:3286 returns it instead of `pass = true`); the
machine then settles "no root found" by its OWN wall, `ROOT_WALL_MS` from the first pass with a disk (`disk_age`) —
used ONLY for `NoRootPass`, never on x86 (where the kernel pass is the one verdict, bbffe8c0e). aarch64 is compile-only:
marked so in LEDGER, QUEUE (SEAT3-PI gains the late-disk shape) and SECURITY.

**D5** — FIX (B): `after_writes` turning Login into `Unreadable(StoreReadOnly)` keeps `done = true` (the seat cannot be
written; nothing changes it this boot); the kernel's `seat_stage_now` opens the accounts screen through the SAME
function `seat_act` uses for an Unreadable screen (cause, wire line, `stage_publish(Unreadable, "store-unreadable")`), so
the stage is coherent and the screen is up with its two controls.

**D6** — FIX (B): `seat_adopt` takes the native seat from the pass's probe (`SEAT_NATIVE`, stored by `store_probe` with
the images), not a second `sysleaf::active()` read (U:4473). `may_write` is removed from Out (its only use was a
`debug_assert!`); the write gates are `t.loaded`/`acct_known` (RAM) and `save_target` (volume). The sentence claiming a
SEAT_DONE assert (readside3-design.md:265) is struck in place with a pointer here, and "M1 proves" (readside3-design.md:236)
becomes "M1 is caught".

## Mutations (each run on the named worlds; each must be caught, and by the property named)

| id | mutation | must be caught by | world |
|---|---|---|---|
| M1–M7 | as round 3 | (as found) | |
| M8 | the no-store guard removed (doubted-then-absent read as absent) | SAFETY | D2 shape |
| M9 | the vanished-store check removed (`seen` then absent read as Absent) | SAFETY | a store that read, then vanished, an empty writable card beside it |
| M10 | adoption from the fold's pick instead of the root's rung | SAFETY only (LIVENESS passes: same screen) | two stores, different rows, root on Sdhc |
| M11 | the pin from a re-mount and an unpinned save to the ladder (today's feeder) | SAFETY only | D1 shape |
| M12 | a busy rung's cause said as StoreGone | TRUTH only (no final answer is Busy) | any rung with RungBusy |
| M13 | key doubt passes after the budget (today's S:463-474) | SAFETY | D3 shape |
| M14 | aarch64 `NoRootPass` read as Settled (today's feed) | SAFETY | D4 shape |

"Only" is measured: the test asserts which property fired first AND, for M10/M11/M12, re-runs with that property off and
asserts nothing else fires.

## The screen (seat default; Peter may change it)

"Accounts cannot be read" / "Accounts cannot be saved" keeps its title, cause and action lines and gains exactly two
controls, **Retry** and **Shut Down**, on one row under the text (`craft_box(.., Craft::Button, focused)`, the power
row's kit). Keyboard: the screen opens with Retry focused; Tab / Shift-Tab (and Left/Right) move between the two;
Return or Space presses the focused one. Pointer: each control's rect (one accessor for paint and press) takes a press in
`press_swallow`; every other press and key is still swallowed. Retry -> `users::seat_retry()` -> `Seat::retry()` (the
accounts and key paces due now) and the next `service` pass asks; wire `[login] accounts screen retry via=<key|click>`.
Shut Down -> wire `[login] accounts screen shutdown via=<key|click>` then `crate::power::shutdown()` (the ordinary clean
power-off; the login power row's 60 s confirm is NOT used: this screen has no session to lose). Nothing creates, skips or
bypasses accounts. Every action line that said "start again" now says "Shut Down, ..., and start again" (a control does
the first half); "UnaOS asks again every second" stays for the causes that do.

QEMU leg: the zenbook lane with `UNAOS_ACCTBUSY=seat:<long>` and a typist phase (`UNAOS_ZENBOOK_ACCT=1`): wait for
`[login] accounts screen open`, Return (Retry) -> `[login] accounts screen retry via=key` and a following `[seat]` pass,
then Tab + Return -> `[login] accounts screen shutdown via=key`, and QEMU exits by S5. Pointer: a headless fixture
presses both rects (said, not done), `:: ACCTCTL: retry_rect=1 shutdown_rect=1 keys=1 -> PASS ::`.

## Evidence owed

The full enumeration on the FINAL tip in release, alone, its log carrying `git rev-parse HEAD` and `git status
--short | wc -l`; the commit-A red runs (D1–D4, each sequence); every mutation with the property that caught it. QEMU, each
on a CLEAN tracked tree, compared with d63dae472 where a base exists: L1 (login lane), L2 (ACCTBUSY), the screen leg,
Z1/Z2, D. DIMIDLE and DHCPRENEW: at least two complete tip and two complete base L1 runs, FAIL sets compared. STARFIELD:
its gen_ms against the 400 limit and the load average of each run. LOGINWINDOW: a lane with a user (the login lane on a
stick image whose USERS.DAT holds una, or the twoboot boot-2 spec, whichever runs LOGINWINDOW with users>0), its line
quoted. Host set, then one whole `./arroyo check` on the final tip. Dependency stated: exec-pathauth (the path-syscall
wall) is untouched.

## ADDENDUM 1 — measure 1 (FAIL, findings 1-9) answered

1. **Where history is recorded, and which absences the model may produce.** `seen[i]` (the rung READ a FAT volume) and
   `doubted[i]` (the rung answered `Failed` or `Damaged`: a read that returned an error or wrong data) are recorded at
   the TOP of every store ask, from the raw rung answers, before `settle` and before any reader early return — so an
   answer given while the machine waits for the root pass (trace L2's `Ss` passes) is recorded. The checker's absence
   transients `RungNotFat(i)` and `RungGone(i)` are generated ONLY on a rung that has already answered Read, Failed or
   Damaged on this path (the checker's own `Prog.answered`). A disk whose FIRST answer is no volume is indistinguishable
   from a disk that holds none: that is a late disk (the root pass's residual), modelled by `late`, not by noise. Stated.
   The D2 red is therefore the Failed-then-NotFat sequence, and the fixed machine has no one-step absence path.
2. **Busy, NotStarted, Foreign, Keyed do not count.** `doubted[]` is Failed and Damaged only (AclStore's rule,
   presence.rs:147-148: a busy or a mount error alone is no evidence of a store). A non-FAT stick that answered Busy once
   and then NoVolume is absent, and R77's desktop follows. `StoreGone`'s words become true for both of its uses: "A disk
   that was read no longer reads" / "as a volume." It stays NOT lasting (UnaOS asks every second; the disk read again
   ends it), so the screen says it keeps trying. The design line making StoreGone lasting is withdrawn.
3. **A native volume the key probe saw.** The machine remembers `native_seen` (a key candidate answered Unkeyed or Keyed
   this boot). In the store decision, with the native seat NOT bound and `native_seen`, the answer is
   `Doubt { busy: true, why: Binding }` — never the FAT fold. `RootFlip` in the checker models the kernel truly: the root
   probe answers NoVolume AND the native seat is unbound that pass unless a reader holds it. TRUTH's `Binding` is also
   true when the last key ask held an Unkeyed or Keyed candidate and the seat is unbound. This closes the unkeyed root and
   the keyed root after its unlock.
4. **Traces.** The five committed traces are NOT claimed to replay on B. The decoder reads `vol` as 0 and `pin` from the
   old may_write digit when absent, but B changes decisions (the unlatched all-Absent key fold asks the key again; D3; D5),
   so the old files are REMOVED in commit B and replaced by fresh captures from the final tip (L1, L2, D, Z1, Z2, the screen
   leg); the replay test requires at least one file and replays every one.
5. **Row 5.** A native leaf that exists — `Users(0)` included — is the seat (R99: the native copy is the newer one; a
   migrated leaf carries the migrated rows): row 5 is "leaf ABSENT", and `Users(0)` falls to row 7 (FirstUser on Native,
   or NativeReadOnly). Worlds gain a `U0` leaf beside a FAT copy with users.
6. **Row 2, a new cause.** A key candidate that stays undecided is not "the system disk": new `Why::Candidate(a)`, words
   "A disk that may hold the system could" / "not be read." (Busy: "is busy."), action "UnaOS asks again every second.
   If" / "it stays, Shut Down and check the disk."; TRUTH: the last key ask held `Undecided(a)`. Row 2 reads: the key fold
   is Undecided(a) (no Keyed after it) — with or without a root — -> Unreadable(Candidate(a)). `settle_word`, the trace's
   why code and `screen_text` gain the variant.
7. **Retry on a published screen.** After D5 the machine is done: Retry runs a pass, which answers the same screen; the
   wire says `[login] accounts screen retry via=<..> -> unchanged (published)`. Stated as accepted.
8. **The no-pin refusal is for writes only.** A new `store_mount_write()` (pin required, `save_target`, no ladder) is used
   by `flush`; `store_mount()` for the read-only probes (`boot80_store_probe` U:3250, the home witness U:1751, the
   `users_reason` lines U:848/U:2344) is unchanged.
9. **Shut Down without a confirm, accepted.** The screen opens with Retry focused, so a stray Return retries (harmless);
   Shut Down needs Tab then Return, or a click on its own rect. No session exists on this screen. Stated as accepted.

## ADDENDUM 2 — measures 2a and 2b (both FAIL) answered. Where this addendum and an earlier text differ, this wins.

1. **D1, every FAT write.** `store_mount_write()` (the pin required, `save_target`, no ladder) is used by `flush` AND by
   `ensure_home`'s FAT branch (U:877; callers U:847, :1273, :2341, :3660). The no-pin refusal lives in
   `store_mount_write` only; `store_pin_holds`'s `want == 0 -> true` stays for the read-only `store_mount` callers
   (boot80_store_probe U:3250, the home witness U:1751, `users_reason` U:848/U:2344). The body's sentence moving the
   refusal into `store_pin_holds` is replaced by this.
2. **`native_seen` is withdrawn.** The D3-class flip is closed from the ROOT's own probe, not the key probe:
   `root_native_seen` = the found root's native probe answered Read or Keyed earlier this boot (recorded at the top of
   every store ask). Placement: it replaces ONLY `Settle::Settled { native: false }` (S:616) and the found-root FAT path
   (S:635-642), AFTER every settle doubt: with the root Bound, its probe now NoVolume, the native seat unbound and
   `root_native_seen`, the answer is `Doubt { busy: true, why: SystemGone }` (new `Why::SystemGone`, words "The system
   volume that answered earlier no" / "longer answers.", NOT lasting, keeps trying). A non-root UnaFS stick never set it
   (its probe is not the root's); a TwoVolumes rider removed leaves the root's own probe as it was. TRUTH: the checker's
   own record says the root probe answered Read/Keyed earlier on this path, it answers NoVolume now, and the seat is
   unbound. `RootFlip` is generated only after the root probe answered Read/Keyed on the path (the same scoping as item 4).
   Worlds gain a non-root unkeyed UnaFS candidate (a key candidate Unkeyed that no bind takes, root on the card's FAT).
3. **Candidate holds only for transient answers.** `key_of` treats a candidate `Undecided(a)` with a not Busy/Failed
   (Foreign, Damaged, NotStarted, ...) as not a key holder (skipped like Absent; the root rules decide that disk through
   the store's probe). The hold (`Why::Candidate(a)`) is for Busy and Failed only. Words: Busy "A disk that may hold the
   system" / "is busy." (not lasting, keeps trying); Failed "A disk that may hold the system" / "could not be read."
   (lasting, action "UnaOS asks again every second. If" / "it stays, Shut Down and check the disk."). `lasting()` gains the
   arm. Stated: a native-capable build whose `key_probe` compiles to all-Absent (U `key_probe` cfg) has no key hold.
4. **The answered set is Read/Failed/Damaged everywhere.** `Prog.answered`, `doubted[]` and the expected table's rows 10
   and 13 use the same set; Busy, NotStarted, Foreign, Keyed never count. Absence transients (`RungNotFat`, `RungGone`)
   are generated only after a Read/Failed/Damaged on that rung. RESIDUALS, written in SECURITY and LEDGER as well as here:
   (a) a disk that is present and whose FIRST answers read no volume, then reads (zeros, then the store) — unmodelled; the
   R77 desktop or a first-user form can follow; (b) Busy on every ask, then one zero sector — read as absent (a busy
   answer carries no evidence of a volume). The AclStore citation is withdrawn (AclStore counts only a located volume and
   also Keyed/Foreign); the rule is the coordinator's. StoreGone's words: "A disk that answered earlier no" / "longer
   reads as a volume." (true after Read and after Failed/Damaged).
5. **Row 6** reads "leaf ABSENT"; a Users(0) leaf is row 7.
6. **Two stores, no root: doubt, not a pick.** With no root found and MORE THAN ONE rung reading `Users(n>0)`, the answer
   is `Unreadable(TwoStores)` (new `Why::TwoStores`, words "Two disks hold accounts." / "", lasting, action "Shut Down,
   remove the disk you did not" / "start from, and start again."). Row 12 becomes: exactly one rung with users -> it;
   else the first rung (in order) reading Users(0) or Absent that is writable -> FirstUser on it; else the first read
   rung's read-only cause. In `expected()` this is written as filters over the read rungs (count of users-holders; then
   writable), not as the machine's `find` chain; the machine's fold changes to match the rule.
7. **D4 on an aarch64 shape.** aarch64 has rung 0 only. A64 worlds use Global alone, with `root_late`: the found root (its
   native probe Read, leaf U1) appears only after the first store ask. Unfixed: `Settled` from t=0 -> the root NoneCurrent
   settles not-native -> FirstUser on Global's FAT. Expected: Login on Native. Fixed: `NoRootPass` -> the machine's wall.
8. **Each red shows its own defect.** The red runs use a per-defect noise subset (`SEATCHECK_NOISE`), and the test asserts
   the violation's sequence contains that defect's transients (D1: PinBusy; D2: RungFailed then RungNotFat; D3: KeyFailed
   then RootFlip; D4: the A64 world with no noise). The full-noise result for the same world is printed too.
9. **Retry on a published screen** is answered by `seat_retry` itself (SERVICED set): `[login] accounts screen retry
   via=<..> -> unchanged (published)`; the machine is not stepped.

## ADDENDUM 3 — measure 3 (FAIL) answered. This wins over earlier text.

1. **Write target with a native seat bound: never a FAT volume (R99).** Whenever the native seat is bound at the publish
   (rows 3, 5, 7), `Out.pin = Pin::Native`, whatever the adopted copy: row 5 adopts the FAT copy's ROWS (copy Rung(root))
   and every save goes to the native leaf; with the native volume read-only (`migrate = false`), `save_target` answers
   Refused (no write anywhere; the wire says `[users] save refused: the native seat is read-only (nothing written)`).
   `Pin::Fat` exists only when no native seat is bound (rows 9 and 12). The table's write-target line reads: native bound
   -> the native leaf, or Refused when it is read-only; else copy Rung(r) -> rung r's volume as read on the publishing
   pass; Desktop -> none. This is today's `flush` (U:581 `SEAT_UNAFS` -> `flush_unafs`).
2. **The first-ask flip is a stated residual, not closed.** ADDENDUM 1 item 3's claim and ADDENDUM 2 item 2's "closed"
   are narrowed: the flip is closed once the root's own probe has answered Read/Keyed on an earlier store ask
   (`root_native_seen`). OPEN, stated in SECURITY and LEDGER: the key probe sees the root's native volume Unkeyed and the
   VERY FIRST store ask's root probe answers NoVolume (one transient) -> settled not-native -> the FAT copy publishes over
   the native leaf. Closing it needs the key candidate tied to the root's own handle (a kernel mapping not built here);
   queued as QUEUE SEAT-KEYROOT. The checker generates RootFlip only after a Read/Keyed root answer, so it does not
   exercise this shape; that is said in the enumeration evidence too.
3. **TRUTH's Binding is NOT widened.** ADDENDUM 1 item 3's sentence widening `Binding` is struck; `Binding` keeps today's
   truth (seat_check.rs:316).
4. **StoreGone on a disk that never reads again.** A disk that answered Failed and then reads no FAT volume for the rest of
   the boot (a flaky exFAT stick) holds the accounts screen for the whole boot; the screen's "keeps trying" sentence is
   true (it asks every second) and is not a promise that it ends. Stated in the residuals with SECURITY and LEDGER.

## ADDENDUM 4 — measure 4 (FAIL) answered. This wins over earlier text.

1. **The keyed root after its unlock.** On Held -> Passed (`p.unlocked`), the machine sets `root_native_seen = true`
   (the person opened a native root: it exists). So the first store ask after the unlock, if the root probe answers
   NoVolume with the seat unbound, is `Doubt { busy: true, why: SystemGone }`, never the FAT copy. The checker generates
   `RootFlip` after a Read/Keyed root answer OR after the unlock, so this path is exercised; TRUTH for SystemGone counts
   the unlock as the earlier answer. The only open first-ask flip is ADDENDUM 3 item 2's (an UNKEYED root, key probe
   Unkeyed, first store ask NoVolume), stated with SECURITY/LEDGER/QUEUE SEAT-KEYROOT.
2. **M10 renamed and placed.** M10 = "the found-root branch adopts the OLD fold pick (the first rung reading Users(n>0))
   instead of the root's rung"; world: root found on Sdhc (Users(2), vol 2), Global Users(1) vol 1. Correct: Login,
   copy Rung(1). Mutant: Login, copy Rung(0) -> SAFETY only (same screen; LIVENESS compares screens).
3. **Doubted-then-absent is `View::Gone` on every path** (`view()` returns Gone for `seen[i] || doubted[i]` when the rung
   now answers NoDevice/NoVolume): the no-root fold, the found-root rung and the native migrate rung (S:572-583) alike.
   The Desktop additionally needs every rung absent this pass. M8 = the `doubted` arm of `view()` removed (D2 shape);
   M9 = the `seen` arm removed (a store read, then vanished, an empty writable card beside it). Each arm is the only
   owner of its rule, so each mutation is caught by SAFETY.
4. **The found root's rung that answers absent** (S:640): TRUTH for StoreGone also holds when the root is Bound on rung
   r (the root walk read that volume: it answered) and rung r answers NoDevice/NoVolume now. The words "A disk that
   answered earlier no longer reads as a volume." are true there. S:640 is kept.
5. **TRUTH's SystemDisk(a) is NOT widened** to key candidates (the body's sentence at "TRUTH takes (why, store, key)" is
   struck for SystemDisk; key candidates are judged only by `Why::Candidate(a)`).
6. Noted, unchanged: a FAT-root boot writes USERS.DAT on its Removable boot FAT, as today (BOOTFATSEAM, U:581).

## ADDENDUM 5 — measure 5 (FAIL) answered. This wins over earlier text.

1. **The D3 red shows D3.** The D3 red run uses the noise subset {KeyFailed, RootFlip} with the unlock choice OFF
   (`SEATCHECK_NOUNLOCK=1`), so its shortest violation is the KeyFailed route (S:463-474, then S:449-453). The
   post-unlock flip on today's machine (unlock, then RootFlip, then S:616 -> S:635-638 FirstUser on the card) is a
   SECOND red, recorded as D3b with its own sequence; ADDENDUM 4 item 1 closes it.
2. **M13 on a row-2 world.** M13 (today's S:463-474: key doubt passes after the budget) is run on the world "a key
   candidate that stays Failed before an unkeyed root, the store on the FAT root holds users": expected
   Unreadable(Candidate(Failed)); the mutant publishes Login on the FAT copy -> SAFETY.
3. **Which candidate answers hold.** The hold (`Why::Candidate(a)`) is for Busy, NotStarted and Failed: Busy and
   NotStarted are not lasting (asking again may end them; presence.rs:84), Failed is lasting (asked every second, words
   with an action). Damaged and Foreign candidates do not hold (skipped like Absent by `key_of`): a damaged or foreign
   volume cannot be unlocked this boot, so no native root "could still unlock" there, and the root rules decide that disk
   through the store's probe. Stated as a decision in SECURITY with the residual that a Damaged/Foreign key answer for a
   disk the root walk then calls absent lets the FAT fold decide.
4. **Shut Down on the Pi.** `power::shutdown` on aarch64 parks (power.rs:170-176): on the Pi, Shut Down halts and does not
   remove power. Stated on the screen spec (aarch64 compile-only).
5. **Dropped:** ADDENDUM 4 item 3's clause "the Desktop additionally needs every rung absent this pass" (already implied
   by the fold); the guard's mutation coverage is M8 (the `doubted` arm), as stated.
6. Wording: Failed is not called transient anywhere; row 2 of the table reads "the key fold is Undecided(a), a in
   {Busy, NotStarted, Failed}".

## ADDENDUM 6 — measure 6 (PASS) non-blocking findings taken

1. The D1 body sentence "with no pin it answers `None` and `store_mount` refuses" is replaced by ADDENDUM 2 item 1: the
   refusal is `store_mount_write`'s; `store_mount` (read-only probes) keeps the ladder.
2. Residual added to SECURITY/LEDGER: on x86 with no root found, a FAT stick read as holding no accounts and then pulled
   out is Gone: StoreGone for the rest of the boot, even where another rung alone holds users (Shut Down exists).
3. StoreGone's words: "A disk that answered earlier now" / "shows no volume." (true for both arms).
4. Candidate words: Busy "A disk that may hold the system" / "is busy."; NotStarted "... / did not start." (not lasting,
   keeps trying); Failed "... / could not be read." (lasting, action as ADDENDUM 2 item 3). Store/SystemDisk(NotStarted)
   keep today's lasting rule.
5. Stated with aarch64 compile-only: `NoRootPass` adds up to 30 s from the first disk to an aarch64 boot that finds no
   root (R77 desktops, QEMU arm lanes); unmeasured.
6. Shut Down halts without cutting power on the Pi (ADDENDUM 5 item 4).
7. The SystemDisk(Keyed) action becomes "Shut Down and start again if the" / "unlock form does not open." The stale
   KEYHELD comment at bootdisk.rs:3180-3182 is corrected in commit B.
8. Damaged/Foreign key candidates are skipped, not held (ADDENDUM 5 item 3): a decision for the coordinator to see.

## ADDENDUM 7 — Peter's ruling (2026-12-14), after commit B. This wins over the screen text above.

Peter, relayed by the coordinator, verbatim: "keep retry and shut down, add restart." The accounts screen has exactly
THREE controls, in this order: **Retry**, **Restart**, **Shut Down**. No continue, no new-account path.
- The machine owns them: `seat::Control::{Retry, Restart, ShutDown}`, `seat::CONTROLS`, `Seat::controls()` (the three on
  an Unreadable screen, none elsewhere) and `Seat::press(c) -> Act::{Ask(asks), Unchanged, Restart, ShutDown}`; Restart
  and Shut Down change nothing in the machine (the boot ends on the kernel's road).
- The kernel acts in `users::seat_press`: Retry as before; Restart -> `crate::power::reboot()`, the road the desktop's
  Restart takes (`video/crystal.rs` POWERMENU, `[pwrreboot] reboot verb invoked`), not a second one; Shut Down ->
  `crate::power::shutdown()`. Both arches compile it; aarch64 is compile-only (unshown).
- The screen (login.rs tail): three rects from one accessor; Retry focused at open; Tab/Right move on, Left back,
  wrapping; Return/Space press; a once-per-opening paint line `[login] accounts screen controls painted n=3 ...`; wire
  `[login] accounts screen <retry|restart|shutdown> via=<key|click>`; the headless fixture becomes
  `:: ACCTCTL: controls=3 retry_rect=1 restart_rect=1 shutdown_rect=1 keys=1 -> PASS ::`.
- The checker: on every state that shows the accounts screen, the controls are exactly the three and Restart / Shut
  Down leave the machine unchanged (counted as `controls_checked`); Retry stays a branching choice.
- The QEMU screen leg becomes two runs: `UNAOS_ZENBOOK_ACCT=1` (Return = Retry, then Tab + Return = Restart, to
  `[pwrreboot] reboot verb invoked` and the next boot's banner) and `UNAOS_ZENBOOK_ACCT=shutdown` (Tab Tab Return =
  Shut Down, QEMU ends by S5).

## MEASURE record (independent read-only Opus agents, foreground, against ea83db775)
- measure 1: FAIL (9 findings) -> ADDENDUM 1
- measure 2a/2b: FAIL -> ADDENDUM 2
- measure 3: FAIL -> ADDENDUM 3
- measure 4: FAIL -> ADDENDUM 4
- measure 5: FAIL -> ADDENDUM 5
- measure 6: MEASURE: PASS — "None of the findings below blocks. Each one is a stated-but-imprecise point or a residual
  worth writing down." (non-blocking findings taken in ADDENDUM 6)

## ROUND 5 — review5 (REVIEW: FAIL, scratch/readside-review5.md) answered with THE SEAT'S DECISIONS (final; no fresh design measure, the same reviewer re-reads)

1. TWOBOOT, fix (a): boots 1-2 boot the installed machine — the GPT system disk `esp_x86_unafs_card` lays (p1 ESP + p2 UnaFS),
   attached whole at ide.0 bootindex=0 (builder knob `UNAOS_BOOT_DISK`, a file under target/ only, in place so boot 2 reads
   boot 1's writes) after `./arroyo twoboot --stage` (esp-x86 under the line). The first-user form opens on a real system
   volume (R99). The twoboot header says so. Not option (b).
2. First-ask root flip: when the key fold saw a decided candidate (`KeyState::Passed`) and a native-capable build's FIRST
   settle says not-native, the seat waits ONE paced re-ask (`flip_asked`; `Wait(SystemDisk)`) and publishes the FAT copy only
   if that re-ask agrees. Checker: RootFlip is generated before any Read/Keyed root answer (once per path while no root answer
   has been seen); world F2 (unkeyed native root, a stale FAT copy beside it); mutation M15 (no re-ask); red-first test
   `first_ask_root_flip_red_first`. Two consecutive transients still flip (QUEUE SEAT-KEYROOT keeps the handle mapping).
3. Named-world claim: `enumerate_named_worlds` once, release, at the final tip, log committed; if it cannot finish in memory
   the b67f428a1 claim is struck and said NOT SHOWN.
4. `root_pass_fixture` (and its `usb_pump` call) gated on `witness` AND `tests-at-boot` (R80, R86): every flight image line
   (image-line.env, -zenbook, -pi, -orin: WITNESS=1, no TESTS_AT_BOOT) loses the 1.2 s spin; the QEMU `test*` lanes keep it.
5. LOGINWINDOW: under tests-at-boot the fixture is registered from `users::seat_published`, after the publish.
6. Pointer: the accounts screen's painted line carries each control's PANEL centre (`acct_panel_center`, local_of's inverse);
   the ACCT lane's typist clicks each of the three once through QMP's absolute pointer (scripts/typist.sh `click:N`).
7. Restart lane: the Restart phase is done only on `[pwrreboot] FADT RESET_REG` AND a second `accounts screen open`; the
   third click (Shut Down) is on the boot after the reset.
8. Pin::Native: `seat_adopt` sets SEAT from `out.pin` (Native -> UnaFS, else FAT); SEAT_NATIVE is gone.
9. Doubt latch: Retry clears `doubted` and the pace and re-asks from the start; without a press the screen still fails
   closed. Oracle updated; mutation M16 (the old Retry); red-first test `retry_recovers_from_one_bad_read_red_first`; QUEUE
   SEAT3-PI's expected trace says so.
10. Wording: "three controls" in seat.rs and video/login.rs (847, 959, the fixture tail); LEDGER SR10256 says round 3's
    928-world enumeration ran on 70437e585, a model that no longer exists.
11. QUEUE SEAT-STOREFP-CLONE (cloned-volume fingerprint). SEAT_ASKS: `seat_service` writes it under the SEAT_M lock it
    stepped under, and `seat_press` writes it under the same lock, so a Retry's asks cannot be overwritten by a stale pass.

## ROUND 6 — review6 (REVIEW: FAIL on finding 1, scratch/readside-review6.md) answered with THE SEAT'S DECISIONS (binding)

1. Retry resets the store's PACE only; `doubted` stays (round 5's forgetting is M16). 9a82921f7 is reverted and the
   oracle keeps every read error after a Retry (`readok` gone), so the checker generates NotFat/Gone straight after a
   press again; the machine must be green on that full world. SECURITY residual (d) stands as written. No "forgive one
   bad read" rule. Go-red: D2 at 323792e94 (checker reverted, machine not yet fixed).
2. Unreadable -> Splash (a Retry, or a busy answer inside the budget) keeps the accounts screen up; its action line says
   "Asking again…"; it closes only on Login, FirstUser, Desktop or Unlock, and the close line names why.
3. The first-ask flip's agreeing re-ask is one paced interval later (`flip_hold` = 1 s; `acct.until` alone holds nothing
   because `Pace::due` reads it only once unreadable). SECURITY residual (c) updated.
4. The Damaged action: "Start from the UnaOS stick to" / "reinstall.".
5. SECURITY residual (i): the full cause and action quoted; boot 2 meets the unlock form before the login screen.
6. The test password has one spelling (typist.sh TYPIST_TEST_PW). Presses queued in the event ring before each open of
   the accounts screen become Event::None in place (`pal::neuter_queued_presses`); the serial inbox is QUEUE
   SERIALPRESSESSEAT, unchanged.
