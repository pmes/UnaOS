# REVIEW dba23113a: exec-join, delta 3109f1d25..dba23113a

Commits: a421a208c (F80 to F83), fbef7b593 and 9cf417215 (batteries off the pump, SESSION_LOCAL), and four docs commits.
Read by sha only. Nothing was built, booted or run by me. Everything below is by reading. Paths are under `unaos/crates/kernel/src`.

## Verdict

**dba23113a may go to the remote.** F80, F81, F82 and F83 are closed by reading. I found no blocker.
Six new findings, F84 to F89, all low. F85 is older than this delta, and so is most of F87. F88 and F89 touch test images only.
No boot has run the cases these fixes are for: two passes at once, a stick pulled during its check, a stick plugged in during a
Log Out. The ledger rows say so too.

| Finding | State | Where at dba23113a |
|---|---|---|
| F80 | closed | `enter` binds before it lists, in one hold (`fs/removable.rs:262`, then the push). The end of a check does the same (:945). The binding table knows itself who is signed in (`fs/volbind.rs:102-116`, :142, :149). |
| F81 | closed, both cases as filed | An outrun pass may not detach (`fs/removable.rs:305`), list (:238) or go on (:338). `enter` asks here, ejected and refused (:238). Eject marks the disk in the hold that unlists it (:509 on). One list was left out: F84. |
| F82 | closed | A binding carries the `DiskId`, attach number included (`fs/volbind.rs:107`, :121). A stick gone at the end of its check is not published (`fs/removable.rs:944-950`). |
| F83 | closed | `fs/removable.rs:48` makes every list there a `MaskedMutex` except `FIRST_MOUNT` (tests only). `sync::Tracked` (`sync.rs:2020`) covers MOUNTED. `SESSION_LOCAL`: `fs/users.rs:1073`. |

## 1. The masked locks

- **Holds:** I read every hold of the lists in `fs/removable.rs` and all of SESSION_LOCAL. None sleeps, prints or reads a disk.
  `flush`, `settle` and the disk half of `eject` run after the hold. `card_file_key` lets MOUNTED go before it reads.
- **Length:** the longest are `enter` and the detach: a few small allocations and one registry question per disk. The heap lock is
  itself taken masked (`allocator.rs:63`). I found no masked wait of seconds that these locks create.
- **Order:** FAT volume lock, RESOLVING, MOUNTED, then one of EJECTED, REFUSED, DEPARTED or volbind's INST; the USB registry and
  sysdisk STATE are innermost. The only pair among the small ones is REFUSED then EJECTED (the `refused` line in `reconcile`).
  `enter` asks EJECTED first, but lets it go before REFUSED (second operand of `||`), so there is no reverse pair.
- INST is no longer held over a serial line, and binding no longer asks SESSION_LOCAL. Both edges of the last review are gone.
- `NVME_ROOT_GRANT` is masked through `Tracked` as well. I saw its three lines, not the whole body around `drivers/block.rs:3947`.

## 2. The batteries

- **Product build:** `off_pump`, `run_held` and `root_release` exist only under `tests-at-boot`. Without it `register` only stores the
  fixture for the `tests` verb. With neither `tests-at-boot` nor `loginst` I found no fixture that this delta runs.
- **Non-witness build:** the gate is `tests-at-boot`, not `witness`. An image with `tests-at-boot` and no `witness` still runs them: F89.
- **Log (serial-r37-green.log):** both batteries `on=task` (3573, 3586), one after the other (5755, 7971), highest stack 21,072 of
  98,304 B. No `RESTART: usb-pump` line. PATHAUTH (6614), GLASSAUTH (7274) and HELDHOME (7970) read PASS.
  `:: UNPLUG` read SKIP (1590), so nothing in that boot pulled a stick.

## 3. Log Out, sign-in, two passes, a swapped stick

- **Wrong person:** a stick listed after `on_logout` is unbound, one listed after `on_login` is the new person's. In between, `login`
  runs `remount_held` before `on_login` (`fs/users.rs:906-907`): the stick is unbound for a moment and then bound. Exception: F86.
- **Two passes:** the newer one read the registry later and lists what the older one drops. Exceptions: F84 and F85.
- **Swap during a check:** A's end removes only A's binding; B keeps its own. If B is the same stick put back, it is called `NAME 1`
  until it is plugged in again, because A still holds the name. That is cosmetic.
- `FatFs` carries no disk identity. If B arrives inside A's check, the later reads go to B. The retire compares the slot before it
  writes (I read `write_dir_entry_copy_if`, not the retire's own writer), so I do not list this as a fault.

## New findings, all low

**F84. An outrun pass can still refuse a good stick** (`fs/removable.rs:413`, asked at :238).
`REFUSED.push` asks neither `newest(pass)` nor `here()`. Scenario: the old pump's pass is in a read of stick S when a second pass
starts. The old read fails with an I/O error; the second pass reads S well. If the old pass writes REFUSED first, `enter` answers
`None` to the second, with no line of its own, and S stays away until it is replugged. If it writes second, S is mounted and refused
at once; if it came in dirty, the next `remount_held` takes it off and it stays away. Cure: push under MOUNTED, only when `newest`, `here()` and not listed.

**F85. A pass that is abandoned is not made again** (`fs/removable.rs:203`; older).
`SEEN_GEN` is moved before `reconcile` runs. If the pump's core is given up in the middle and the pump restarts at its loop head, the
new pump sees an unchanged number and does nothing. A stick the lost pass had not reached is not listed until some disk comes or
goes. I read the restart from its comments and log text, not its code. Cure: store the number after the pass, or call `look_again`
where the pump is restarted.

**F86. A Log Out inside a sign-in leaves the old person in the binding table** (`fs/users.rs:1040`, :907, :915; `fs/volbind.rs:142`).
`on_login` runs before `login_home`, which does disk work; the session record is written only after it. A Log Out in that time gets
`None` from `session_principal` (`fs/pathauth.rs:614`), so `on_logout` is not called. The table then still names person A with nobody
signed in: a stick plugged in now is bound to A, and the next person is refused on it. Before this delta such a stick was unbound.
Sticks already bound had the fault before. I did not find a button that does this; the window is the length of `login_home`.
Cure: `logout` always clears the table's person, and unbinds whatever that person had.

**F87. "No binding" still means "everyone may"** (`fs/removable.rs:1144`, :800; `fs/exfat.rs:237`, `fs/vfs.rs:5605`; mostly older).
`remount_held` removes the binding at sign-in, and the stick has none until its check ends, which can take long. New mount tables do
not hold the stick, and open files are refused by instance. But a call that took its table earlier (the last person's program still in
a disk call) asks `check`, gets `None`, and is not refused by the binding; on exFAT that is a plain yes. Now the binding goes just
before the table's number moves, so the window is slightly wider. Cure: for a removable source, no instance answers Denied.

**F88. `loginst` without `tests-at-boot` still runs the login battery on the pump** (`fs/users.rs:6089`, :6097; test images only).
`scripts/boot-leg.sh` names such a feature line. The pump is silent past its bound there and can be replaced, as in SR10540. The held
fixtures are not in that build, so no second battery runs beside it. No default image sets `loginst`; it needs `UNAOS_LOGINST`.
Cure: gate `off_pump` on either feature.

**F89. In a `tests-at-boot` image a battery can run beside a person, and a dead battery task stops the rest** (`tests.rs:9126`, :9142-9172).
- The held fixtures run after the login battery (35 s in this boot), when the login screen can be up, and the pump now serves the
  keyboard meanwhile. A person who signs in then can be logged out by `pathauth` or `heldhome`. Without `witness`, `FixtureMark`
  marks nothing (`fs/pathauth.rs:1526`), so the fixtures act as whoever is signed in. Such an image should not be given to a person.
- If a fixture kills the task, the running flag stays set (only :9150 clears it). Every later battery is queued and never runs, and
  no line says so. `task_dead` gives back the disk turn but not this flag. Cure: clear it there and say it.

The two test reds that came with the new order (BATTERYUPTIME, LOGINCLOSELEG) are already in the QUEUE. I did not judge their causes.

## Not read

- The aarch64 side, beyond what is shared. The type-check sets named in the ledger: I did not see their output.
- The bodies of the fixtures, the scheduler's restart code, the GATESTEAL code, and the block layer's behaviour on a pulled disk.
- The rest of `resolve_duplicates` after the grouping, and `fat_bind`'s callers.
- Every caller that keeps a mount table for long (F87), and every road to a Log Out during a sign-in (F86).
- The whole serial log: I read chosen lines by awk. Many `-> FAIL` lines are in it; I did not compare them with earlier boots.
- The merges now being made on top of dba23113a.
