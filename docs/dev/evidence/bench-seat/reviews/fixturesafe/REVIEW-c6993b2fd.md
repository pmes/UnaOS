# REVIEW: PASS WITH CONDITIONS — FIXTURESAFE rounds 2 and 3, `75f252f5a..c6993b2fd`

Read by sha. No repo file edited, nothing built, no lane and no gate run. "Closed" means closed by reading, plus the builder's
transcripts where named. Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`.

The earlier findings are closed or queued. The battery folder is the right design. Two things stand before landing: one scoping
leak on aarch64, and the x86 half of round 3 has not been run.

## Blockers

**B1. aarch64: a person's program can be marked as the battery's.**
- `fs/battery.rs` `slot_claimed` marks a new slot when `slot_marked()` is true for the caller. `battery_row`
  (`arch/aarch64/syscall.rs:4571`) reads the live `TTBR0_EL1`.
- The scheduler does not change TTBR0 when it dispatches a kernel task (`arch/aarch64/sched.rs:5508-5516`: "a kernel task
  carries 0 (no switch)"). A kernel task that runs after a battery program was preempted or blocked on that core still shows
  that program's ASID.
- If that kernel task is the shell or a launcher starting a person's program while the folder is open, the program is marked.
  Its bare names then open in `/BOOTTEST`, and `close()` deletes what it wrote there.
- The window is the length of the battery on a `witness` Pi boot. I did not trace whether the desktop or shell can start a
  program in that window. The scoping should not rest on that.
- x86 does not have this. Its dispatcher installs the kernel CR3 for kernel tasks (`arch/x86_64/sched.rs:6366-6397`).
- Fix: `battery_row` answers from the current task's own `user_ttbr0`, and 0 for a kernel task. No other rule changes.

**B2. The x86 half of round 3 was never run.** The change alters x86 `syscall.rs`, the storage service every ring-3 file call
uses (`drivers/xhci/irqstorage.rs`), and the root functions in `fs/fat.rs`. The three lanes were flown at b8d9cd7d8, before it.
`pi-battery.txt` says x86 `tests ladder` was not flown.
- Fly x86-login: it runs the ladder and REQUIREs DIRNS (`unaos/scripts/specs/x86-login.spec:461`).
- Fly x86-default twice on one image: FAT-LFN's take-back is new.
- Fly one Pi boot with a leftover marked folder and one with an unmarked folder. Take-back and SKIP are the parts that delete
  or refuse, and neither has been seen.

## Conditions

1. **`NO_VOLUME` falls back to the root.** `battery.rs` `top()` answers 0 in that state, and `ready()` lets the legs run. If a
   volume appears after `open()` (a stick, a late card), later legs mount it and use their fixed names in its root. Make the
   launcher and the slots it claims get `NoDisk` in this state. Before landing; it is one match arm and the mark rule.
2. **`at_root` sets the state to IDLE.** For that time a battery program still alive also gets the real root. This is only under
   `k2_leave` with `tests-at-boot`. Queue.
3. **Re-open after close.** `open()` answers true when the state is CLOSED, and `top()` then answers 0 for the launcher. Both
   callers are one-shot today (`arch/x86_64/syscall.rs:21758`, `:30653`; one spawn at `main.rs:776`). Make CLOSED answer false.
4. **Reclaim an empty unmarked folder.** My decision is below. Queue.
5. **AUTOLOCK's census row is not labelled.** It deletes the lock settings and restores them from RAM, the same gap as the prefs
   rows. Label it HAZARD and add it to QUEUE PREFSFIXTURESTORE. Docs only; before landing.
6. **FATDIRS: put the `..` = 0 check back somewhere** (below). Queue.
7. **x86 close deletes files a program may still have open.** `battery_forget` always answers true on x86
   (`arch/x86_64/syscall.rs:14867`). By reading, a late write by name is refused (`NO_TOP`) and the two kept chain heads are
   cleared, so I found no path to a stale write. Say so in the comment. Queue.
8. **"name-exists" for "no such volume".** `fixture::taken` counts `NoSuchVolume` as taken, so some SKIPs name the wrong cause.
   vfsroute.refuse was corrected (`shell.rs:3854`); the others were not. Queue.

## The earlier blockers and conditions, as built

| item | state |
|---|---|
| B1 UNDOMOVE | closed: snapshot of names, `base/` boundary, delete only after its own mkdir (`tests.rs:2176-2220`); PASS on the UnaFS lane |
| B2 gate parser | closed: bracket depth, control `array_leg`, `size_leg` rows |
| B3 lanes | part closed: Pi, a UnaFS root and x86-default were flown. Not flown: login lanes, holocron, the x86-fat lane. FATREPLACE did PASS on x86-default. UNAFSX86-T has no line (QUEUE ZENLANETYPIST) |
| 1 delete only after own create | closed (`tests.rs`, UNDOMOVE and UNDOKEYS) |
| 2 FAT-LFN line | closed; the text now matches the marker rule |
| 3 "witness-only" wording | closed in the allow-list and census |
| 4 player / nle | closed by `tests::call` (`tests.rs:86`), on the verb, `register` and `root_release` roads |
| 5 raw FAT checks | closed: `taken_fat`, comments corrected |
| 6 SKIP not FAIL | closed for all five |
| 7 leftover text | closed |
| 8 planted leg | closed: plant laid before the first TRASH leg; shown red (`plant-red.txt`, `trash_item=LOST -> FAIL`); an unlaid plant is a SKIP |
| 9 gate reach | closed: both register verbs, rename, truncate, `write_whole`, count controls |
| 10 to 13 | queued as INSTALLDEMOARM, PREFSFIXTURESTORE, XWCTRASHLINE, UNINSTALLPINS; the prefs fixtures also SKIP now on a taken or unreadable name |

## The battery folder

**How it is scoped.** By identity, not by rewriting the path. `rooted_in` makes a `FatFs` whose directory 0 is the folder.
Only `battery::mount` and `mount_for` hand one out, and only to the launcher task (by task id) or a marked slot. `fat::mount()`
is unchanged for everyone. On x86 the submitter's folder travels in the request (`irqstorage.rs:140`, `:182`), is set again on
every use of the shared cached mount, and is 0 for an absolute name.

**Can anyone else get it?**
- aarch64: yes, through B1. I found no other way.
- x86: none found.
- After the battery ends: a marked program still running gets `NoDisk`, not the root. The mark is set afresh at every slot claim,
  so the next program in that slot is clean.
- `is_open()` is a machine-wide flag, but only VFS2, LFNMV and x86 DIRNS ask it, and all three are battery legs.

**Can a battery program escape with an absolute name?** The road exists: `mount_for` sends `/X` to the real root. I found no
battery program in either `syscall.rs` that passes an absolute file name. The absolute names I found are in kernel code: x86
DIRNS uses `/BOOTTEST/...`, opens `/README.TXT` to read, and stats `/DEEP.TXT` and `/NEW.TXT`; it deletes only under
`/BOOTTEST/DIRNSD`. aarch64 DIRNS writes `/DIRNS.TXT`, but on a mount already rooted in the folder. I did not read the whole
of `user-blob` for names built at run time. The gate does not see this road; its header says so.

**The marker.** The text is `UnaOS test folder, emptied and removed by the kernel: ring-3 boot battery` and a newline. Size and
every byte must match, in a file named OWNER.TAG, in a folder of that name (`fs/fixture.rs`, `marked`). A person's own folder
cannot match by chance. It matches only if they copy ours, or put files into a leftover one. Those files would be deleted, and
the text warns of that. Specific enough.

**Empty unmarked folder after a power cut: decision.** Reclaim it. A folder with no entries, or only a zero-length OWNER.TAG,
holds nothing of the person's, and `remove_dir` refuses a folder that is not empty. The cost is that a person's own empty
`/BOOTTEST` disappears. The other choice is a card whose battery never runs again until someone deletes a folder by hand. The
cut can fall when the folder is made and again when it is removed. As built it is safe and says what to do, so it does not hold
the landing. Do the same for `/LFNTEST`.

**FATDIRS.** The `..` of a folder whose parent is the root must store 0. The leg now compares with `fs.top()`
(`arch/aarch64/syscall.rs:19583`), so it checks the parent link, but not the special value. What is lost: a kernel that wrote
the root's real cluster number there would pass, and other systems' disk checkers would complain. `/BOOTTEST` itself is a root
child, so `battery::open` can read its `..` and print `dotdot=0`. That restores the check without touching a root name.

**K2-metal and `tests-at-boot`.**
- `unaos/arroyo:77` sets the knob for the `test` and `kernel8-test` lanes. None of the four image-line files sets it, and none
  sets K2_LEAVE.
- The builder reports that banner-cert stops a `kernel8` build that has it. So a normal image does not reach a person with this leg.
- A hand-built card with both knobs would. Even there, `/K2PRIV.BIN` is touched only when absent, or when its owner row names
  the test's own program (`:20262-20268`). Acceptable.

## The name table and the gate

- Renamed name: caught. `names-red.txt` shows both findings.
- New upper-case file name in a string with a listed extension: caught. New `NLE...` or `PLAYERFX...` stem: caught.
- Not caught: a listed stem with a new extension built by `format!`, a name built from pieces, a lower-case name, or an extension
  outside the list. The header names the first two.
- Cheap close, for the queue: `call` lists `/home` and `/` before and after, and prints FAIL for any new name not in the table.
- A power cut in NLE leaves its files, so it SKIPs until they are removed. The line says so. Acceptable.
- The battery check sees legs in the same file only. VFS2, FATGROW and LFNMV are outside it; I read those three and they use the
  folder.

## Plain `tests`

I found no lane, spec or typist script that types the bare word, and PLAYBOOK and LAWS do not rely on it. Help, `tests_watch.rs`
and the blueprint row were updated. Two old evidence notes still describe the former meaning; leave them, they are history.

## FAILs on the UnaFS lane: can this branch cause them?

| line | by reading |
|---|---|
| QUARRYIO | No link found. Every printed word is ok except the hold times: 10789 and 10665 us against a bound of 5000 us (`video/quarry/columns.rs:1317`). It is a timing bound, on an emulated machine. The branch adds one `stat` before any of it |
| WINDOW2 | No link found. The loader refused a fixed address range because that RAM was not free. The branch changed only the taken-name check, and the run got past it |
| PLAYWAV | Unlikely. The file was made and opened, and the sink took nothing (`played=0`). The folder changed, not the sound path |
| PLAYER seek=bad | Unlikely. The name checks end before the fixture starts, and removal begins after it returns; it removed nothing |
| NLE | Unlikely. `env=skip(no-sink)` and `frames=0` fit the same sound fault as PLAYWAV. The wrapper removed its files only after the verdict |

None of this is a measurement. One run of the same five verbs on the base image would settle it. Owed; it does not hold the landing.

## The eight census rows left

| row | true? | named? |
|---|---|---|
| PREFS-FIXTURE, PREFS-UNSET, PREFS-UNSET-BUS, machine and road legs (4) | yes | HAZARD |
| AUTOLOCK preference legs | yes, needs the fixture's own login | not labelled (condition 5) |
| home-acl, epoch, ident | yes, `loginst` only | safe by its reason; add the word |
| login chain | yes by its reason; I did not read its 12 fixtures | safe by its reason; add the word |
| install engine fixture | yes (`install/mod.rs:413`) | HAZARD |

## Guarded files

None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, audio_core is in this diff.
`drivers/xhci/irqstorage.rs` is, and it is not on that list. One spec changed, `x86-witness.spec:1646`, in a comment only.

## Not checked

- I ran nothing. The Pi result, the red runs and the lane table are the builder's.
- I did not trace whether a person's program can start on a Pi while the battery runs (B1).
- I did not read all of `user-blob`, nor every changed allow-list row against its code.
- I did not trace every leg before `battery::open()` for writes at the root.
- I did not judge the K2 boot rebuild itself.
