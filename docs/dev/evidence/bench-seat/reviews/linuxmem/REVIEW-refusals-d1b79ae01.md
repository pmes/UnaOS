# Review: 2b549b9dc..d1b79ae01 (refusals, the sweep's lock, promised park slots, try-spawn.patch)

Code and patch only; the design texts were not reviewed. Paths are under `unaos/crates/kernel/src/`; `L/` = `arch/x86_64/linuxabi/`.
READ = read in the source at d1b79ae01. RAN = run on the host, in a copy (`d1b79/` beside this file). No kernel boot, no QEMU.

## Verdict

* This tip into the self-hosting branch for boots: **yes with cures** (H1, M1).
* `try-spawn.patch`: **yes with changes** (M2, M3; L1 at least in its text).

| | Finding | Where | How known |
|---|---|---|---|
| H1 | A program on the "left" list is freed without its changed file-mapped pages being written, and nothing says so | `L/table.rs:603-624`, reached from `:886-891` | RAN (z01, z03), READ |
| M1 | A program on the "left" list is dropped from it while still in the table; after `reset_session` nobody frees it | `L/table.rs:612-622`, `L/mod.rs:610-612` | RAN (z02), READ |
| M2 | patch: `never_ran` says "gone" before it gives back, outside the sweep's lock: a second give-back is possible with several cores | patch, `ProcInfo::never_ran` | READ |
| M3 | patch: the spawn of NATIVE programs changes behaviour | patch, `spawn_user_inner` | READ |
| M4 | (older) `execve`'s argument lists: a Linux program can use up the kernel heap, and then the whole kernel stops | `L/proc.rs:159-178`, `L/replace.rs:107-108` | READ |
| L1 | patch: the sleepers' queue is not reserved, though the text says no wake or turn asks the heap | `arch/x86_64/sched.rs:6839` | READ |
| L2 | h02 leaves out one of vfork's places; h03 hangs instead of going red when its cure is out | `linuxmem-host/src/refusetests.rs` | RAN |

## 1. The refusals

**The 14 places.** RAN: the host tests print 14 for fork and 14 for vfork. I made them print the size refused at each, and matched those with the source.
vfork really has 15 places (see L2).

| Place | fork | vfork | Taken before it | Mark |
|---|---|---|---|---|
| kill switch (`L/proc.rs:59`) | 0 | 0 | nothing | sound |
| file list | 1 | 1 | locals, dropped | sound |
| cwd, exe, principal | 2, 3, 4 | 2, 3, 4 | locals, dropped | sound |
| room among those who wait (`L/loan.rs:108`) | - | 5 | locals; spare capacity stays, by intent | sound |
| list of mapped areas (`vm.copy`) | 5 | - | locals | sound |
| the space's owner name | 6 | 6 | locals | sound |
| the space's books (`L/space.rs:190`) | 7 | **not tried by h02** | an address-space number, given back at `:192` | sound (RAN by z04) |
| record, outer (`L/table.rs:744`) | 8 | 7 | whole address space, FP slot | sound: `proc.rs:103-107` gives both back |
| record, own part | 9 | 8 | same | sound |
| record, owner name | 10 | 9 | same | sound |
| record, task list | 11 | 10 | same | sound |
| the loan (`L/loan.rs:97`) | - | 11 | the record; nothing is lent yet | sound: `proc.rs:117-119` |
| new process list, its space (`L/table.rs:312`) | 12 | 12 | the record, loan, FS, registers, signals | sound |
| new process list, its Arc (`L/table.rs:315`) | 13 | 13 | same | sound |

None leaks, none frees twice. RAN: h01, h02 and z04 compare frames, programs and FP slots after each refusal, and that no loan is left.

READ, for all of them:
* The child is not in the table until `register` succeeds, so nobody else sees a half-made one.
* The vfork maker is marked as waiting only after the child's task exists (`proc.rs:124`), and the place for that was made before. No refusal leaves it stopped.
* When the loan is refused, `give_back` skips `leads_nowhere`. That is safe: `share_with` strips the MINE mark, and `free_frames` follows only marked entries.
* A fork refused half-way through the page tables frees the child's (`L/cow.rs:192-196`). The parent's pages stay copy-on-write and it takes them back at its next writes.
* What remains: a used-up process number.

**Not tried on the host** (the stand-ins always succeed; `linuxmem-host/src/arch/linuxabi.rs`): `fpu::fork_into`, `ldso::fork_copy`, `fs_tab_set`,
`push_fork_regs`, `remap::fork_copy`. READ: `fork_into` frees the space at `proc.rs:69`; the others all go through the same `give_back` at `:117`. Sound.

**execve** (`proc.rs:252-256`): both requests come before the point of no return, and the old program runs on. Sound (READ; RAN h05, h06).

**Address space**: number, books and frame come back. Sound (READ; RAN h03).

**First program** (`L/mod.rs:429-560`): sound (READ). The two early refusals (`:507-511`, `:531-535`) come after the session was reset and do not call
`openobj::reap()`; I see no harm. Several requests there still cannot refuse: the file list's pushes, `cwd_now`, `full.clone()`, `principal.clone()`.

## 2. The sweep

**Lock held for ever: I found no reachable case (READ).**
* Ctrl-C: `alone` marks its task kept (`L/table.rs:211-218`), and the scheduler does not end a kept task (`sched.rs:6544`, `:6834`).
* Asleep for the disk: the park slot is kept for the whole sweep, and the lock is dropped before the slot.
* Death by stack overflow or fault: `sync::release_task` takes the lock back. What was half given back is lost, as the comment says.
* A sweep of many seconds will show as `[lock] held-too-long` lines.

**Two sweeps freeing one program: not found.** `gc`, `last_sweep` and `left_settle` all go through `alone` and look at `freed` again inside. RAN: s01 goes
red with the lock taken out. The patch adds a way round this (M2).

**H1: changed pages lost without a word.** `left_settle` calls `give_back` with no `writeback` and no `tell`. Sequences:

a. *New in this range.*
   1. The person logs out. `write_home` is inside `alone` for program P, and rests.
   2. The run's end reaches P. `alone` answers None, so P goes on the left list (`:886-888`). `reset_session` empties the table.
   3. The disk is busy. `write_home` lets go of P and yields, to try again within its 2 s.
   4. The flight recorder's worker calls `removable::service` -> `settle_left` (`fs/removable.rs:196`). P is not in the table, so it is freed.
   5. `write_home` finds `freed` and stops, with the comment "its run wrote them, and said what was lost" (`:907-909`). Nobody did either.

   RAN (z01): of 5120 changed pages, 0 went home, and the serial log was empty (the host does not record notices to the person; READ: no `tell` is called for them). The same run without step 4 brought all 5120 home.
   Reach: it needs a Log Out during a run's end AND a busy disk within the same 2 s. Narrow, but this machine's disks do answer busy.
   Before the range that memory was leaked rather than freed, so `write_home` could still try again: for data this is a step back.

b. *Older, and more reachable.*
   1. Ctrl-C or a time limit, while a task of P is still in a call that waits for the disk.
   2. The wait ends, P is not gone, and `last_sweep` puts it on the list (`:889-891`).
   3. The call returns, and the next settle frees P.

   RAN (z03): 0 of 5120 pages went home, no loss was handed to the caller, nothing was said.

c. A program on the list from an earlier run is not in `snapshot()`, so Log Out neither writes nor names it (`:904`) (READ).

d. If `lp` belongs to a dead task, only a serial line is written, about memory and not about lost pages (`:882-885`) (READ).

*The author's named case.* I did not find it in the range's commits, LEDGER rows or code comments, so I cannot say which one they mean. (a) is the one that
goes through `alone`. By my reading the others are (b), (c) and (d).

*Not silent:* the 2 s bound with P still leaving prints "not written yet". Its comment, "its run writes them when it ends, and tells", is not true when P then
goes by way of the list.

*Cure:* in `left_settle`, write back before `give_back`; while the disk is busy keep P listed, up to a bound; then `tell` its owner. s02 performs step 2 of
(a) with 20 MB changed, but asserts only that P was freed: let it also ask where the pages went.

**M1: forgotten.**
1. `last_sweep` lists P while P is still in the table.
2. Before `reset_session` (`mod.rs:612`), another task calls `settle_left`. The rest of the loop may wait up to 30 s for the disk for each program, so there is time.
3. `left_settle` sees P in the table, frees nothing, answers `true`, and P leaves the list (`:612-622`).
4. `reset_session` empties the table. `AddrSpace` has no `Drop`.

RAN (z02): afterwards P was on no list and not freed, and its pages were still in use after three more sweeps. Frames, address-space number and unsaved pages
are gone until the next boot. This was possible before for the "still in a call" branch; the new `swept.is_none()` branch widens it.
*Cure:* take P off the list only when it is `freed`; otherwise just close its files.

**Settled twice: no** (READ; RAN s01, "what is left, twice").

Also (LOW, READ): `left_add` asks the heap by `push` and `collect`, which cannot refuse, under the list's lock, at a run's end.

**A run refused for want of a park slot** (`mod.rs:372-382`): only `ACTIVE` was set, and it is set back. Sound (READ). Its words are "not enough memory".

## 3. The promise count

* **Promises:** only `parktab::promise`, from `place_for_one_more` (`L/table.rs:583-586`), called by `register` (`:648`) and `admit` (`:166`).
* **Takes:** `take_promised`, from `ParkScope::open` for Linux tasks (`drivers/block.rs:5680`). Native tasks use `take`.
* **Returns of a slot:** `Slot::give`, and `dead` when a task is reaped.

The promise is a high-water mark, not a balance: it is raised to the number of tasks counted now, and lowered only when its own request is refused. So no error
path can forget to return it or return it twice (READ). A mark raised for a task that is then not made stays; the cost is about 3 KB per 64 slots.

**Drift is possible in `OTHERS`, the native tasks' count (LOW, READ):**
* A native task ended between the count and `other.store(true)` (`parktab.rs:112-125`), or between `swap` and `fetch_sub` (`:65-73`), leaves the count one too high. That errs on the safe side.
* With several cores, `take` may read the old promise while `promise` reads the old `OTHERS`: one slot too many given out per core. Not on one core.

**At the limit:** fork and clone answer -EAGAIN, the first program ends with a sentence (READ). RAN: t02 goes red with the promise taken out. A native task may
now find no slot although some stand idle, but only when the heap also refuses 3 KB: then its disk wait ends at once as busy (LOW).

**Sleeping with a lock:** nobody holds a *promise*. Holders of a *slot* do sleep with the program's lock; that is what the slot is for. `promise` itself asks
the heap and walks all programs under the table's lock with interrupts off, at every fork and thread start (READ; a cost, not a fault).

## 4. try-spawn.patch

RAN: it applies to this tip (one hunk one line off). The full host suite with it applied: 160 passed, 7 failed: the six known, and f31. h07 is green.
f31 measures time (its limit is about 2.5 ms). Run alone it failed 3 of 3 with the patch, then 1 of 4 without it, then passed 2 of 2 with it; other work was
running on the machine (load 11-12). I read that as the machine's load, not the patch. `sched.rs` itself does not run on the host.

**Is None returned with everything undone?** Yes (READ). The task's place, the stack and the queue room are asked for before the guard page is armed. If the last
push is refused, the task is dropped and its `Drop` (`sched.rs:7838`) maps the guard page back. A task number and a `prof` name remain, as the patch says.

**The callers do what the report says** (READ): thread -> `dismiss`, `refused`, -EAGAIN; fork -> `never_ran`, -EAGAIN; first program -> `never_ran`, session
reset, the sentence.

**M2: `never_ran`.** Its order is `reaped`, `dismiss`, `give_back`, `finish`. After `dismiss` the task list is empty, so `gone()` is true while the record is in
the table and not freed.
1. Core A: `never_ran` has done `dismiss`.
2. Core B: `gc`, from the verb's task, or `write_home`, sees it gone, enters `alone`, and has `lp` first.
3. Core B frees it. Its top-table address may now be another program's.
4. Core A gets `lp` and gives back again, without looking at `freed`: `forget_address` then hits the other program.

Not reachable while everything runs on one core, since interrupts are off there. *Cure:* go through `alone` and look at `freed`, or do `dismiss` last.

**M3: native tasks do change.** `spawn_user`, `spawn_user_in_space` and native `spawn_user_preemptible` all go through the new body (`sched.rs:2697-2737`):
* It wants room on **all four** levels, not only its own. With one other level exactly full and an empty heap, a native spawn that worked now panics.
* It takes the run queue's lock once more, and may grow queues the task never uses, under that lock.
* The order of requests differs, and an empty heap now ends in `.expect("no memory for a task")` instead of the allocator's panic. The kernel stops either way.

*Cure:* leave `spawn_user_inner` as it is, or ask for room only on the task's own level when the caller is native.

**The reservation** (READ, computed): room for `promised()` more on each of four levels, 8 bytes each, doubling. At about 1009 promised: 8 KB for an idle level,
16 KB for a used one, so some 32-64 KB on that one core, and it never shrinks.

**Can native tasks use it up? Yes.** It is ordinary queue capacity. The patch's own text says "unless other tasks have used the room up meanwhile". Then a wake
asks the heap under the lock, and with an empty heap the kernel stops. It makes that unlikely; it does not promise it.

**L1.** `SLEEPERS[cpu]` (64 places; push at `sched.rs:6839`) is not reserved. More than 64 Linux tasks asleep for a busy disk ask the heap there, under a lock. The
patch says that "no wake and no turn of one asks the heap". Reserve it too, or correct the sentence.

**Untouched files.** RAN (`git diff --name-only`): none of `drivers/xhci/mod.rs`, `player.rs`, `keymap.rs`, `una-abi`, `quartzite`, `bandy`, `video/text.rs` is in
the range, nor the kernel's `sched.rs`. The one `sched.rs` in it is the host stand-in.

## 5. Places that still cannot refuse

What happens (READ): there is no allocation-error handler, so a refused request ends in the panic handler (`main.rs:7138`). **The whole kernel stops, not one
program.** The heap is 256 MiB. The 32 MiB floor (`L/vm.rs:47`) is asked for in fork and some other calls, but not in execve.

| Place | Size | Reach |
|---|---|---|
| execve, first part: `read_strv`, `read_cstr` (`L/proc.rs:159-178`, `L/space.rs:582-597`) | up to 384 KiB counted as length + 9, so some 43,000 one-byte strings: about 1 MB of list (2 MB while it doubles, in one piece) plus a small block each | **MEDIUM (M4).** The lists are kept while execve waits for other threads. By my estimate, several dozen programs doing this at once get through the 32 MiB floor. A person's own program can do it. |
| `replace`'s argument lists (`L/replace.rs:107-108`), and `elf::build_stack` | 16 bytes a string, about 0.7 MB in one piece | Same load, but AFTER the point of no return, so an errno is no answer: ask before it, or end the program |
| `thread::of` (`L/thread.rs:95-100`) | 8 bytes a thread | LOW: only with a heap that is truly empty; asked under the threads' lock |

## 6. The host tests

RAN, full suite at the tip: 160 passed, 6 failed: a03, a04, a05, a07, a11, b04. These are the six known ones; no others in that run. f31, a timing
test, went red once in four later runs of the unchanged tip under load (section 4).

RAN, `ldso_core`: 23 passed in three test programs. `the_real_rustc_and_cargo_work_under_the_loader` failed: its fixture script does not link on this host
(`ld.lld: duplicate symbol: __modf_sse41`). cargo stopped there, so whatever would have come after it did not run. I did not run it at the base commit; the
error is in the host's static libraries, not in a file of this range.

RAN: each cure taken out alone, with h, s and t tests run:

| Taken out | Went red |
|---|---|
| fork's freeing of the FP slot; of the frames | h01, h02 |
| vfork's room asked beforehand | h02 |
| the number given back in `AddrSpace::new` | h03 **did not go red: it ran for ever**; I ended it after 10 minutes |
| the record's place refusable | h01, h02, h04 |
| execve's box refusable | h05 |
| the first thread's record made beforehand | h06 |
| the sweep's lock | s01, s02, s03 |
| the left list when another sweeps | s02, s03 |
| `write_home` through `alone` | s03 |
| the lock back to a plain mark | s04 |
| "who is not kept does not sweep" | s05 |
| the promise | t01, t02 |

**Those that cannot fail, or not as they should:**
* **t03** stayed green with the promise taken out. It guards against another design (a standing slot), not against the loss of this cure.
* **h03** hangs instead of failing: with the numbers used up, its `for n in 0..` never ends. It needs a bound.
* **h02** never tries vfork's books: the room reserved at place 5 stays, so from then on every place moves up by one. RAN (z04): refusing twice at place 6 gives 1 byte, then 72 bytes. That refusal does give everything back.
* **s02** cannot see H1.
* **t01** uses a host copy of `kept()` that always calls `take_promised`; the kernel's choice in `ParkScope::open` is not covered.
* `ldso_core`'s copy test: READ only; it can fail (abort, or a differing result).

## What was not done

No boot and no several-core run: M2 and the races in section 3 are READ only. The z-tests are mine and exist only in the copy.

# SECOND LOOK: 4483fda51

Range `d1b79ae01..4483fda51`. READ and RAN as above; the copy is `4483f/` beside this file. Still no boot, and nothing of the kernel's `sched.rs` or
`sync.rs` was run. I read the diff before the other seat's REPORT-11 and REPORT-12.

## Verdict

* 4483fda51 into the self-hosting branch for boots: **yes**. No HIGH or MEDIUM left from this review.
* `try-spawn.patch` version 2: **yes, it may be placed**. It has not run in a kernel, so its first boot is its first real test.

## 1. The earlier findings

| | State | How known |
|---|---|---|
| H1 lost pages | **closed** | RAN: z03 (Ctrl-C while a call hangs) and z01 (Log Out, run's end, busy disk, settle): 20 MB of 20 MB home in both, freed, list empty. Before: 0 |
| H1 c, Log Out does not see the list | **closed** | READ `table.rs:968-1003`; RAN s09 |
| H1 d, a dead task's lock | **closed as far as it can be** | the memory stays, the person is told once after 30 s, and only if the program could change a file (RAN s12) |
| M1 dropped from the list | **closed** | RAN z02: still listed after the early settle, then freed, pages in use as before |
| M2 `never_ran` | **closed in the patch** | READ: under `alone`, looks at `freed`, dismisses last. RAN h12, h13 green with the patch |
| M3 native starts | **closed in the patch** | see 3 |
| M4 execve's lists | **closed for the arguments** | READ `elf.rs`, `proc.rs:163-207`: packed, refusable, floor asked at each growth, stack built without the heap. RAN h08-h10 |
| L1 sleepers | **closed** | room is asked for, and the text now says "best effort" |
| L2 tests | **closed** | see 5 |

**Shapes near them (RAN, mine):**
* A lender and its vfork child both left behind: one settle frees both, 20 MB home.
* 1 GiB changed and the disk busy: each pass of `settle_left` takes about 0.8 ms on the host, so waiting costs little.

**What the cures changed for the worse. All LOW:**
* **Told as lost, then saved** (RAN, z05). At Log Out's 2 s bound with a busy disk, `write_home` tells "changes lost". The program stays on the list, the disk answers, and all 20 MB go home. The notice was false. Programs still in the table had this before; it now also applies to those on the list. *Cure:* at the bound, say "not written yet" for one that stays listed, and leave the telling to `left_settle`.
* **A program whose lock a dead task holds stays listed until reboot.** Each later Log Out of its owner then waits the full 2 s for it, and the serial line says it is "still leaving" (READ `:978-1001`). *Cure:* skip entries whose bound has passed.
* `left_settle` now writes to the disk in the flight recorder's worker, at a run's start and at a sign-in. With much to write and a slow disk, that caller waits for the writing; before, it threw the pages away (READ).

I found no program that ended cleanly at d1b79ae01 and now leaks. One whose lock is only being looked at when the run ends is now freed; before, it was leaked.

## 2. The line in `sync.rs`

`release_task` now first calls `park_release_dead(tid, 0)`: it frees the dead task's park slots. What each caller gets (READ):

| Caller | New effect |
|---|---|
| stack overflow (`stackguard.rs:226`), fault or out of memory (`sched.rs:8907`) | a slot that nobody gave back before is free again: a gain |
| shell task's abort (`shelltask.rs:481`) | none: that task was reaped, which already did it |
| panic (`panicscreen.rs:346`) | nothing useful; harmless: atomics only, no lock, no heap, no print |
| a pump declared dead (`sched.rs:9247`) | its slot is freed; see below |
| aarch64 | an empty call |

*Cost:* one walk over the slot table, one load a slot: 64 slots normally, about 1,100 after a very large build. Only when a task dies. Nothing on any ordinary path.

*Order:* the slot goes before the locks. A task with no slot may be ended where it stands, but on these paths interrupts are off or the task no longer runs, so it is not ended between the two.

*One hazard (LOW):* `ParkScope::drop` gives back the slot of whoever is in it **now** (`block.rs:5726-5734` reads the number from the slot). If a core that was declared dead comes back after its slot was freed and taken by another task, it frees that other task's slot. The lock registry guards against such a return; the slot does not. *Cure:* keep the owner's number in `ParkScope`.

## 3. The patch, version 2

**Native starts: unchanged.** RAN: the patch removes no line of `sched.rs`. `spawn_user_inner`, `spawn_user`, `spawn_user_in_space` and `spawn_user_preemptible` are byte for byte as before; `RunQueue::room` is new and only the new function calls it. I compared the two bodies by a diff: they differ only in the refusable requests, the room, the fixed `preemptible: true`, and the refusal at the push.

**What native tasks do notice:** the queues of a core with Linux tasks are larger. That growth, a copy of some KB, happens under that core's queue lock with interrupts off. No native path takes a different branch.

**Memory:** the sleepers' room adds about 16 bytes a task, some 16-32 KB at 1,009 promised, to the 32-64 KB of the queues.

**None undoes everything:** yes (READ). RAN with it applied: 32 of 32 chosen host tests green (all h, s and t, g09, g12, f31).

To keep in mind: there are now two bodies to keep alike, and the room is on the starting core only. The patch's text says both.

## 4. The rest after 1,024 pages

It applies only to giving pages back (`space.rs:681`, `vm.rs:1181`, `pages.rs:169`), not to walks that only look.

RAN, f31, 1 GiB, two runs each:

| | rests, 4,096 | rests, 1,024 | longest piece, 4,096 | longest piece, 1,024 |
|---|---|---|---|---|
| sweep of a changed program | 1,152 | 1,344 | 1.6-2.3 ms | 0.4-0.6 ms |
| forgetting a changed file | 62 | 250 | 1.7-2.7 ms | 0.4-0.8 ms |

* **Alone on the core:** no difference that I can tell from noise (sweep 155-208 ms with it, 155-200 ms without).
* **With others ready on the core:** each rest may let each of them run a full turn of 4 ms (`sched.rs:182`). That is 192 more rests a GiB, so **at most about 0.8 s more per GiB and per busy neighbour** (computed, not measured). A 3 GiB rustc with three busy neighbours: up to about 7 s longer to give its memory back.
* This also holds when a program is ended because memory is full: the memory comes back later.

I would keep it: pieces under 1 ms are what the panel needs. But the cost is real, it was not ordered, and it should be watched in the first long build.

## 5. The tests

RAN, full suite: 173 passed, 6 failed, the six known ones. No others; f31 is green. `ldso_core` is not in the range and was not run again.

RAN, each cure taken out alone:

| Taken out | Went red |
|---|---|
| `left_settle`'s writing home | s02, s06, s07, s08, s10, s11 |
| "leaves the list only when freed" | s07, s08, s10, s12 |
| Log Out walks the list | s09 |
| telling what a dead lock costs | s12 |
| the sweep's mark | s01, s02, s04 |
| the mark ends with its dead owner | s04 |
| the thread's number written last | h07 |
| one string up to 128 KiB | h08 |
| refusable growth of the strings | h09 |
| **the heap floor at each growth** (`elf.rs`, `Strings::push`) | **none** |
| the script's words keep the other arguments | h10 |
| room in the left list; threads walked without a list | h11, for each |
| `take` counts first | t04 |
| the promise | t01, t02, t03 |
| vfork's room; the space's number given back | h02; h03 (now ends) |
| rest after 1,024; any rest at all | f31, for each |

* **One gap (LOW):** h09 sets the heap 1,000 bytes above the floor, and `execve`'s new check for 64 KiB at the start refuses there already. The check at each growth is never reached. A heap some 100 KB above the floor would reach it.
* f31 with the old 4,096 is red only some of the time: it went red in one run of the chosen tests, and in two later runs alone it was too slow once and then passed. Its count of rests cannot tell 1,024 from 4,096.

## Still open

* `lp` is given back only through the lock registry (the builder says so).
* `execve` through the loader still asks the heap after the point of no return; I did not trace how much.
* Everything about several cores is READ only.
