# REVIEW — exec-join at 884f9699a

Read by sha only. Nothing was built, booted or run; every statement below is an argument from the source.
Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/`.

## Verdict: PASS WITH CONDITIONS

- **C1 (F1, CARDACCOUNTS):** decide and fix before a login image goes to anyone but the bench.
- **C2 (F2, fsync over mapped pages):** fix, or write it down as a stated limit next to SR10431's claim.
- **C3 (F3, the shared shell history):** fix before two people share a machine. Already queued.

No merge resolution read here dropped a safety check, and no lock was found taken twice. That is a limited sweep; see
"Merge resolutions" and "Not read".

## Findings

### F1 — HIGH — a disk with accounts is ignored, and the next person becomes administrator (hunt 6)
`unaos/libs/fs/wholefile_core/src/seat.rs:863-874` with `:733-746`; the same shape on a native root at `:771-801`.
The role is given at `fs/users.rs:3192` (`mark_admin`). The rung comes from `fs/bootdisk.rs:3360` (`rung_of`) and `:3041`
(`pick_root`).

When a root was found, only the root's own rung is asked. If that rung has no accounts file and can be written, the answer is
`FirstUser`. The other rungs have been read by then, but a rung holding users changes nothing and no doubt is raised. The
fold that does prefer the one holder of users, and answers `TwoStores` for two (`:879-909`), runs only with no root, or with a
root on no rung.

Scenario: a machine's accounts are on its card or internal disk. It is started so that the root is found on another medium
that carries this kernel and has no USERS.DAT. The screen offers the first-user form. Whoever fills it in is an
administrator of that boot. **So yes: this lets a new person become administrator.**

It reaches further than the empty store. Since 5e05e54f2 (S6), `/HOME` on another FIXED FAT disk is an administrator's to
read (`fs/vfs.rs`, `foreign_home_read` / `disk_admin`; `pathauth_core::foreign_fat_read`). The new administrator may
therefore read the homes the ignored accounts protect. `USERS.DAT` itself stays closed to them.

Limits: it needs a hand on the machine, and the disks are not encrypted by this path. The old accounts are not changed.
The bench case in QUEUE.md:254 is a card, which is removable: there the homes were readable by the session's person anyway.

Suggested: with a root found, its own rung empty, and another rung reading `Users(n > 0)`, answer a doubt that names the
disk (as `TwoStores` does), not `FirstUser`. At the least, say it on the screen and the wire.

### F2 — MEDIUM — `fsync` answers 0 while changed mapped pages are not in the file (hunt 1)
`arch/x86_64/linuxabi/sys.rs:1138`: `74 | 75 => 0, // … writes are already write-through`.

That holds for `write`. It does not hold for a file changed through a `MAP_SHARED` mapping: those pages go home only on
`msync`, `munmap`, `execve` or exit (`vm.rs:597`). On Linux `fsync` covers them.

Scenario: a program changes a record through its mapping, calls `fsync(fd)`, gets 0, and reports the record saved. The
power goes, or the disk refuses the later write-back. The bytes are absent after a success. `msync` itself is right: it
answers -EIO when a page did not get home (`vm.rs:1062`).

Suggested: on 74/75 write back the process's dirty shared pages of that object and answer as `msync` does.

### F3 — MEDIUM — the last person's typed commands are the next person's (hunt 4; known, SHELLHISTORYSHARED, QUEUE.md:133)
`shell.rs:2504` (`CMD_HISTORY`), `:5185` (every line recorded first), `:8977`; the Up key at `shellux.rs:129`.
`ENV_VARS` (`shell.rs:2517`) is shared the same way and is not named in the queue row.

No logout or login step clears either. The queue row says nothing in it runs by itself, which is right, but it leaves out
what it can hold: `adduser <name> <password>` and `passwd <name> <password>` are refused, yet the line is already recorded.
The comment at `fs/users.rs:2183` says so.

Scenario: an administrator types `passwd bob secret`, is refused, sets the password at the prompt, and logs out. The next
person presses Up and reads `secret`.

### F4 — LOW/MEDIUM — one network wait ending cancels another's claim on the receive ring (hunt 3; bb0454480)
`smolnet.rs:707-717`. `WAIT_UNTIL_MS` is a single maximum. `wait_over(d)` stores 0 when the maximum equals its own
deadline, although a wait with an earlier deadline may still be open.

Scenario (x86 with an e1000): A waits until t+2 s. B begins later with deadline t+5 s and is answered at once. B stores 0.
A is still waiting, but `waiting()` is false, so `e1000::service_net` polls the ring and drops A's reply. A times out: a
failed lookup or connect, not a hang and not another program's data.

Suggested: a small per-waiter table of deadlines, or never clear before the latest one has passed.

### F5 — LOW/MEDIUM — undo reads "busy" as "gone" and throws the entry away (hunt 2)
`video/quarry/undo.rs:290, 303, 336-394` test `t.stat(..).is_err()`; `step` (from `:438`) has already popped the entry
and puts it back only on success.

Scenario: the disk stays busy past the wait. ⌘Z answers "the item is no longer where the change left it". The item is
there, and the undo is lost for good. The tests written `is_ok()` for "occupied" have the opposite fault: a busy name reads
as free. The rename or restore below must then refuse it; I did not follow every one.

Suggested: three answers (there / not there / not known); on "not known" push the entry back and say the disk is busy.

### F6 — LOW — an unreadable object is still "no such file" on six native lines (hunt 2)
`fs/vfs.rs:1977, 1979, 1997, 1999` (write, truncate), `:2376` (`rename_over`), `:5948-5949` (`names_in`).
Everything around them uses `native_miss`, which keeps absent and unreadable apart. Busy is safe here: `TXN_BUSY` restarts
the closure and ends as `MountError::Busy`. A real read fault is not, and is reported as absence. In `names_in` it makes a
search skip the folder without counting it as missed.

These are not a side lost in a merge: the readside parent 6cb45fa64 had 15 such lines, and the joined tree has 6.

### F7 — LOW — `resolve` closes its socket by slot number only (hunt 3)
`smolnet.rs:2104-2133`. Every other road checks slot, owner and generation. I found no way for a live kernel-owned slot to
be freed and reused under `resolve`, so this is hardening, not a reachable fault.

### F8 — LOW — a shell job aborted inside a poll leaves a half-changed socket stack in use (hunt 3)
`smolnet.rs:492-528` with `shelltask.rs:481` and `sync.rs:748-775`. A killed `shell-job` that held `STACK` has the lock
force-released and marked poisoned. `StackLock::try_lock` never asks `take_poison`, so the next caller works on whatever
the interrupted poll left. Scenario: Ctrl-C during `ping`, at the moment a poll was preempted. The window is small.
Suggested: on poison, rebuild the stack or close its sockets.

## What was hunted and not found

**1. Success with the bytes absent (WRITEPAUSED, SR10431).** On the native road I could not break the claim by reading.
`with_unafs_write` (`fs/unafs.rs:4544`) returns the closure's `Ok` only after the flip answered Landed, a whole commit
returned `Ok`, or nothing was staged. `commit_flip` (`unaos/libs/fs/unafs/src/fs.rs:2533`) answers `Ok` only after the root
write and the flush after it. A refused flush goes to `txn_unwind`, which settles it by reading the disk back or leaves an
error. One task holds the ticket for the whole operation, so one operation's failure does not undo another's answered `Ok`.
Past its bounds the driver answers Busy, never a short `Ok`. `write_desc` returns the count that landed.

What the WRITEPAUSED test does not show, from its source: mapped pages, `fsync`, append, truncate, two writers, the FAT
road, or a power cut. It remounts instead of resetting, so a flush the device accepted and lost would not show. Its compiler
leg never met a refused write, as SR10431 itself says. On SD, card and USB the flush is a no-op by a contract stated in
`fs/unafs.rs`.

**3. A spinning waiter over a preempted holder.** `StackLock::lock` sleeps between tries; the slot, owner and generation are
asked again after each sleep; `net_dns` waits the same way. `rest()` (`:534`) is a pure spin in a preempt-off span: a caller
there would never end if the holder is on its core. I saw no such caller, and did not sweep all of them.

**4. Work crossing Log Out.** Closed as read: queued shell lines, a half-typed line, Dock launches, export and screenshot
(bounded at 2 s, the notice kept for that person), settings decisions (kept per person), the undo journal, the clipboard
(session epoch), the "File not saved" notice, and search answers (asked as the person before the cut). The logout table has
8 places and I counted 5 distinct hooks; a full table prints a refusal and drops the hook. F3 is what remains.

**5. Merge resolutions.** For all nine merges I listed, for each conflicted `.rs` file, the lines a side added that the
result lacks (at most 14 a file and side), and followed the ones that looked like checks: the closed-volume gate on key
changes, the FAT volume lock around whole-file saves, the owner-row saves on aarch64, the task-death hooks on both arches,
the write door's busy answers. Each is present in another form. On aarch64 no function has a second `ns_lock` that a reading
shows to be nested; `adbe5b1eb`'s sibling was not found.

## Not read

- The aarch64 network path, and the `NET_DEVICE` holds in `drivers/e1000.rs` beyond the bb0454480 diff.
- guardpage: only the diffs of a713c64cc, 86862948d and 0f23a3c59. `stopscreen.rs`, the print ring and the rest of
  `aarch64/kstack.rs` were not read.
- heldhome: the 05187d78e diff in part, and the FAT folder move and its recovery. The native apply, the account-making
  road and `heldwit.rs` were not read in full.
- pathreadcost: only the 5fa864032 diff, which is a test leg. `mountcache.rs` itself was not read.
- quarryprincipal: S1, S6 and S7 were followed in the joined tree; S2-S5 only in part. readside: READSIDE13's socket part;
  the settings pass and the Trash turn only in outline.
- Lines past the first 14 in the dropped-line lists, and semantic conflicts git merged without a conflict.
- The serial logs, beyond the `[seat]` lines used for F1.
- Out of scope as told: wcverify, striacut, platform.

---

# Second pass, same sha (884f9699a)

Read by sha only; nothing built, booted or run. Every scenario below is a reading of the code, not an observed failure.
`K` = `unaos/crates/kernel/src`.

**Verdict: PASS WITH CONDITIONS**, as before. C1-C3 stand. New: **C4 = F9 and F10**, before anybody is told to use
`homes new` in the shell.

## Findings

**F9. HIGH. `homes new` types the new account's password into the shell in clear.**
`K/fs/users.rs:4959-4968` (`homes_password_begin`), against `:2283-2286` (`prompt_key`).
quarryprincipal S1 (026fab964) gave the password prompt a login stamp, `born`, and `prompt_key` drops a prompt whose stamp is
not the login generation of now. `passwd_begin` sets it (`:2256`). heldhome's own opener (be9c9ca26) does not: it writes
`PROMPT_IDLE` (`born: 0`) and `live = true`. The generation is at least 1 once anybody has logged in, and `homes` needs an
administrator's session. Git had no conflict to show: the two sides touched different functions.
Scenario: an administrator types `homes new 1 bob`, then `yes`. The shell says "new password for bob (not shown; ...)". The
first key finds the stamp wrong, idles the prompt and answers 0, so that key and all after it go to the ordinary line editor
(`K/main.rs:2783`): the password is on the glass, `secret_input()` is false so the key witnesses no longer hide it, and Enter
submits it as a command line. With F3 the line may also be in the history the next person recalls (I did not follow that
part for this line). The account is never made. No test calls this opener. Settings > Users > Kept Folders takes another
road and is not affected.
Fix: set `born` there; better, one constructor that both openers use.

**F10. MEDIUM. An open `homes` question, and the folder it chose, outlive Log Out and take the next person's input.**
`K/fs/heldhome.rs:1171-1173` (`ASKED`, `NEW_LEAF`), `:1251-1276`, `:1338-1346`; `K/fs/users.rs:1022` clears only `PROMPT`, and
heldhome registers no Log Out step.
(a) After F9 `NEW_LEAF` stays set, because only the end of a prompt takes it. The next `passwd` that ends, by anybody, goes to
`heldhome::new_password` first (`users.rs:2353`), which takes it for `homes new`. A standard user who changes their password
is answered "Only an administrator can do this." and the password is NOT changed; an administrator is told the name is taken.
With F9 fixed the same is left by a Log Out in the middle of the password prompt: `PROMPT` is cleared, `NEW_LEAF` is not.
(b) An administrator logs out with "Type yes to go on:" open. The next person's keys go to that question, unseen, until Enter;
the answer is "Nothing was changed." and their command did not run. The question itself cannot be answered by them: `yes` asks
for the same administrator's name.
Fix: clear both at Log Out, and let `NEW_LEAF` live inside the prompt.

**F11. LOW/MEDIUM. The first-user form cannot be sent again after a half-made account.**
`K/fs/users.rs:3186-3196`; `K/video/login.rs:1146-1168` (`apply_create`).
`adduser_commit` writes the row, then `set_first_password` writes the password. When the second write fails, the form stays and
says "Could not save the password". But `user_count()` is now 1, so every further press is refused at `:3187` with "not the
create-user stage". The same follows "Could not open the session".
Scenario: a first boot on a slow stick, the second write is refused as busy; the person presses Create again and again and
only a restart helps. After the restart `migrate_r100` makes that account the administrator, and it has no password yet:
whoever is at the login screen first chooses it.
Fix: accept the retry when the only row is the same name with its password unset; or write row, role and password in one flush.

**F12. LOW/MEDIUM. A setting answered as saved can be lost at Log Out.**
`K/prefs.rs:790-792` (`KernelPersist::save`: the `e == SAVING` arm returns `Ok(())`) and `:499-503` (`session_ending`).
When another save holds the turn past its bound (20 ms masked, 1 s otherwise), the change is kept in RAM, the caller gets `Ok`,
and the next pass writes it. Log Out writes only the owed decisions, not the kept changes; `kept_flush` runs for the open
session's owner only (`:3168`).
Scenario: a slow card, a toggle in Settings during another save, Log Out at once, then Shut Down. The person saw the new value;
at the next boot it is the old one. This arm also sets no "kept" notice (`keep`, the `!not_read` branch).
Fix: call `kept_flush` in the Log Out `Save` step, inside its bound.

**F13. LOW. A refused read of the app registry reads as "no app opens this".**
`K/fs/appres.rs:729` (`get_str(..).unwrap_or_default()`), used by S5 at `K/fs/assoc.rs:848-851`.
Scenario: during a busy moment `assoc --all text/plain <app>` answers "that app does not open this type" for an app that does,
and a double-click falls past the machine's chosen app to a built-in one and logs the choice as refused. Nothing is written.

**F14. LOW. A kept folder on a busy disk is "no longer in the list".**
`K/fs/heldhome.rs:471` (every `resolve_path` error is `Gone`) and `:817` (every `locate_in_dir` error is `Gone`).
Scenario: a read error during `homes back` tells the administrator the folder is gone, not "The disk is busy. Try again."
Nothing is moved.

**F15. LOW. While a replaced root disk is judged, paths answer "no such volume", not "busy".**
`K/fs/mountcache.rs:370-373, 380-383, 392` (`root_here` answers false when the UnaFS mount is contended or the disk is not judged
yet), `K/fs/bootdisk.rs:1472` (then no root is bound).
Scenario: the boot stick is pulled and put back while a program saves. For up to about 2 s (`SWAP_SETTLE_MS`), or while the
mount is held, its next open fails with NoSuchVolume. The table is not held, so the next ask looks again. It errs on the safe
side; only the word is wrong. I did not follow which callers treat that word as final.

## Hunted and not found

1. **aarch64 network.** `net_phy::StackLock` tries and sleeps between tries; every wait frees `STACK` between polls. The virtio
   lock is masked; the Orin's NIC lock is only tried on the socket path. F4's fault has no twin: aarch64 keeps no "waiting until"
   mark. `GENET_DEVICE` (`arch/aarch64/genet.rs:1249`) is still a plain lock taken by the Pi's `net9` task at normal
   priority and by `ifconfig` (`shell.rs:5884`) and `hw.rs:423`. If `net9` is switched out while holding it on the render core,
   the higher-priority render task spins; the scheduler's aging should let `net9` run again, so I read a stall and not a hang.
   I saw no masked caller, and did not follow every caller of `hw.rs:423`.
2. **mountcache.** For USB disks each publish gives a new attach number, and a hit needs the same generation, publish count and
   disk hash. I found no road to a stale table after a pull and a replug. "An older table over a newer one" (`:205`) compares
   the first number only; that costs a rebuild, not a wrong answer. The internal SD slots are registered once a boot and
   never retracted, so a card changed there is not seen by any layer; that is older than this branch.
3. **guardpage, aarch64.** The stop screen takes no lock and no heap; the console lock is only tried; printing in panic mode
   does not touch the serial lock; the print ring is tried a bounded number of times with interrupts masked. One lock is taken
   on the fault path (`kstack.rs:452`), on purpose, after the screen is painted.
4. **heldhome.** The administrator's session and the receiver's account are asked again right before the last write; a job that
   outlives Log Out ends as "not administrator" and an account it made is taken away again. I found no second road to the
   first-user form: it needs a store that was read and has no user.
5. **quarryprincipal S2-S5, READSIDE13's settings pass and Trash turn.** No fault found beyond F12 and F13. The Trash turn is
   given back by task id on every death hook on both arches.

## Still not read

- x86: `panicscreen::draw_panic`, the interrupt handlers around it and `x86_64/stackguard.rs`; their stack use was not counted.
- The emergency entry's assembly and `overrun`'s own body; no stack depth was measured on either arch.
- `genet.rs` beyond its locks and its poll task; `rtl8168_tegra.rs` beyond the socket seam; `net_sntp_client::sync_now`;
  `net_phy.rs` after the socket calls.
- mountcache's fixtures; `heldwit.rs`; how the late answer of a kept-folder job reaches the shell window (`shelltask::out`).
- Whether aging frees `net9` in the case above was read from the scheduler's comments, not from its code.
- Out of scope as told: wcverify, striacut, platform.

# Third pass, same sha (884f9699a)

Read by sha only; nothing built, booted or run. Every scenario is a reading of the code, not an observed failure.
`K` = `unaos/crates/kernel/src`. Stack figures quoted from the tree are its own paper readings
(`docs/dev/evidence/wave36-local/maskedbind/frames.txt`), which that file calls lower bounds.

**Verdict: PASS WITH CONDITIONS**, as before. C1-C4 stand. New: **C5 = F16**, before anybody gives a kept folder back
through Settings or the shell.

## Findings

**F16. HIGH (by comparison, depth not counted). The kept-folder worker has a 16 KiB stack for work that others get 32-48 KiB for.**
`K/fs/heldhome.rs:1330` (x86) and `:1332` (aarch64): `spawn("kept-homes", ..)`. The name is not in `DEEP_TASKS`
(`K/arch/x86_64/sched.rs:10663-10690`), so it gets `TASK_STACK_SIZE`, 16 KiB, on both arches.
Two arcs met here: heldhome (SR10305) added the task, the stack arc (SR10335) sized tasks from a list. The task runs a boxed
closure, and that reading does not follow calls through a pointer, so the list could not see it.
The job walks folders, runs UnaFS transactions, writes the accounts file and the record. In the same table a task that only
reads UnaFS (`unafslock-read`) is 24152 B on x86, `jobs-scan` 25528 B on x86 and 20896 B on aarch64.
Scenario: an administrator picks Give or New Account in Settings > Users > Kept Folders. On x86 the task reaches its guard
page and is halted mid-job; its `Turn` never drops (`:263-275`), so every later try answers "running" until a restart, and
`BUSY` in `K/video/settings.rs:6756` stays set, so that pane does nothing more. On aarch64 the guard stops the whole machine.
Opening the Users pane posts a count on the same task, so the listing alone may be enough.
`tests heldhome` cannot show it: it calls `kept_apply` on its own task, never `post`.
Fix: `spawn_stack` with 48 KiB on both arches, and one leg that goes through `post`.

**F17. MEDIUM. On x86, writing the panic log can use up the panicking task's stack; the restart then never comes.**
`K/video/panicscreen.rs:289-341` (`write_log`) runs on the stack of the task that panicked. It binds a mount table and calls
`put_file`. `flightrec`, which also writes a log file, is 30120 B on paper.
Scenario: a `panic!` in an unmasked 16 KiB task, native root, heap free. `write_log` runs into the guard page.
`on_kernel_fault` (`K/arch/x86_64/stackguard.rs:188-217`) does not ask whether a panic is under way: it halts the task and
calls `sched::exit()`. `finish` never reaches the countdown. The glass says it will restart in 10 s, and it does not; the other
tasks run on behind a sealed screen, and the log is missing or cut.
Fix: in panic mode a guard hit goes to the countdown and the reset, on a stack of its own; or `finish` moves to such a stack
before `write_log`.

**F18. LOW/MEDIUM. The answer of a `homes` job can appear in the next person's shell.**
`K/shelltask.rs:263-284` stamps each line with the session of the running command (`line_session`). `kept-homes` holds no
`LineMark`, so the stamp is `None`, and `line_live(None, ..)` is true for everybody
(`unaos/libs/sys/pathauth_core/src/lib.rs:1632`).
Scenario: an administrator starts `homes give`, logs out, another person logs in. "Done. ann has the files in Files from bob."
is placed in that person's shell. Names only, no file content. `K/fs/jobs.rs:640` uses the same call from a worker; I did not
follow that one.
Fix: take the session generation when the job is posted and enter the mark with it in the worker.

**F19. LOW. On aarch64 one lost reply leaves the clock unset for the whole boot, and replies are not matched to the request.**
`K/net_sntp_client.rs:308-309` sets the latch before `sync_now`, and nothing clears it. At most three servers are asked, once
each. The request is all zeros after its first byte (`K/net_sntp.rs:111-114`), so the reply's originate field cannot be checked,
and the source port is fixed: any reply carrying the server's address and port 123 sets the clock.
`sync_now` waits up to 2 s for each reply, plus the lookup; from `net6::init` (`K/net_phy.rs:1202`) that wait is inside bring-up.
Fix: retry a few times at long intervals after a failure; send a random transmit timestamp and compare it.

**F20. LOW. `tests heldhome` deletes real accounts that have its names.**
`K/fs/heldwit.rs:123-125, 158-164`: `heldwt`, `heldad`, `heldol`, `heldnw` and their homes go, whoever made them. Images with
the tests only. Fix: skip when one of the names exists at the start.

## The question on `GENET_DEVICE`

Yes, it is a plain spinning lock (`K/arch/aarch64/genet.rs`, `raw_rx` 1453, `raw_tx` 1460, `link_up` 1499, `mac` 1528), and its
`net9` holder runs unmasked at NORMAL, so it can be preempted while holding it.
- **Unmasked waiter on the same core** (Settings > Hardware on the render task, `ifconfig`): a stall, not a hang. The aging sweep
  is in the dispatch code (`K/arch/aarch64/sched.rs:5410-5418`), so `net9` is lifted after about 16 passes and lets go.
  `hw::census(false)` promises not to wait, and here it does.
- **Masked waiter on the same core**: would hang. I found no such road that I can show. One is open: a press on the strip calls
  `quarry::service` (`K/arch/aarch64/syscall.rs:14444`), which reaches the same census when a refresh is pending. I did not
  settle whether every caller of `wc_click_route` is unmasked.
- `NET4_DEVICE` (rtl8168): its runtime roads use `try_lock`; `.lock()` is in bring-up only. No spin found.
Fix: `try_lock` in `link_up` and `mac`, with "busy" as an answer.

## Stack use on the fault paths

The "need" column is **my guess** from locals and call shape. No frame was measured for these paths.

| Path | Stack it runs on | Need (guess) | Remark |
|---|---|---|---|
| x86 kernel #PF, #GP, #UD | what is left of the task's own | 3-5 KiB | no separate stack; no log write (masked) |
| x86 `panic!`, unmasked, log written | what is left of the task's own | 24-30 KiB, by comparison with `flightrec` | F17 |
| x86 #DF, task guard hit | #DF stack 32 KiB, then the dead task's slab | under 1 KiB, then 2-3 KiB | `gdt.rs:79` says about 200 bytes for the first part |
| x86 #DF, fatal | #DF stack, 32 KiB | 4-6 KiB | re-entry prints one line and halts |
| x86 #MC | 8 KiB | 3-5 KiB | the least room; `{:#?}` of the frame and `finish()` run here. Worth measuring |
| aarch64 kernel sync fault | emergency stack, 16 KiB | 816 B entry + 3-5 KiB | each nested fault adds 816 B and its handler; at most 4 open |
| aarch64 `overrun` | the same | 3-4 KiB | no large local, no recursion |

What the source does show: the stop screen holds two 192-byte paragraphs, `write_log` holds 48 + 48 + 256 bytes, the large
buffers are statics, and I met no recursion on these paths beyond the bounded re-entries.

## Hunted and not found

- aarch64 emergency entry (`K/arch/aarch64/exceptions.rs:357-480`): nothing is stored before SP moves; a fault in the two windows
  is known by address and stops the core; a spent stack is reset to its top before the last line. No hole found.
- `scratch` register TPIDRRO_EL0 is 0 again on every way out I followed, so a program cannot read a kernel value from it.
- `sync_now`: bounded, closes its socket on every path, and the slice cannot run past its buffer.
- x86 `stackguard`: re-entry of #DF is counted per core and ends in one line; static stacks are named before the panic.
- `shelltask::out` from the shell's own task: a line of an ended session is dropped both when queued and when shown.

## Still not read

- The rest of `net_phy.rs`, mountcache's fixtures, and `heldwit.rs`'s callees in `users.rs`.
- Whether every caller of `wc_click_route` on aarch64 runs unmasked (above).
- No frame was measured; F16 and F17 rest on sibling figures. One `llvm-objdump` pass over `kept-homes`, `write_log` and the #MC
  handler would settle them.
- Out of scope as told: wcverify, striacut, platform.
