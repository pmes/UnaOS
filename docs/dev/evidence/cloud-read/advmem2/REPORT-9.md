**The union is 41 one-core assumptions: 23 in both reviews, 11 only theirs, 7 only mine. Of the 8 highs, 5 now rest on two reads and 3 on one.**

Two reviews of DESIGN-LINUXSMP.md side by side: theirs (`REVIEW-design-linuxsmp-e00551d01.md` at 28245d10d2, "T") and mine (REPORT-8, "M"). Code at `b3c916ac5`; files without a folder are in `linuxabi/`. MODEL = `model9.py.txt`, `model9-output.txt`; nothing was booted.
I count as an assumption what needs a rule or a cure, or is only harmless by luck. Rows of my table that I found right because a real lock covers them (table lock, futex, `wait4`, loaders, file locks) are not counted; T looked at most of these too and agrees.

**Highs on two reads:** the sweep's second give-back (T H1, M F1); no bound for a key's or a frame's wait (T H2, M section 3); two last threads (T H3, M F2); one signal, two handlers (T M4, M F3); the FP save (T H4, read again below).
**On one read, mine:** page tables' missing word (F4), two askers each end themselves (F5), the unmasked chooser's time (F6).

## Three things in REPORT-8 that are wrong or not exact

1. **"fpu.rs: right" is wrong.** T's H4 is real; section 2.
2. **N3, "the first program sits on the render core", is wrong for the desktop build.** `linux` is on the list of verbs that run in a task of their own (`shelltask.rs:36`), on a worker core that is neither the render nor the service nor the boot core (`shelltask.rs:185-195`). I went by a comment in `main.rs`. It is so only in a build without `wc`. What stays: the first program never calls `execve`, so it never moves.
3. **"4 ms for each ready build task" holds up to five such tasks.** Beyond that it is worse; section 4. Also the sound: the HDA ring is filled on the device-service tick (`audio/mixer.rs:22`), so by that text on the service core, where no Linux task goes; my 27 ms worry stands only if one ever does.

## 1. The two tables, row by row (T# = their row)

| T# | assumption | where | in | my word on it |
|---|---|---|---|---|
| 1 | choice is one masked step | `oom.rs:229` | BOTH | |
| 2 | forked child has not run | `sys2.rs:89` | BOTH | |
| 3 | one word for a fault's signal | `vm.rs:1015` | BOTH | |
| 4 | a waiter may be ended after 30 s | `fd.rs:237` | BOTH | |
| 5 | shared frame freed before the entry | `cow.rs:219` | BOTH | |
| 6 | key known before the first switch-in | `thread.rs:313` | BOTH | |
| 7 | read, change, write of an entry | `cow.rs:173`, `vm.rs:597-740` | BOTH | |
| 8 | this core's flush reaches all threads | list in the design | BOTH | |
| 9 | who holds `lp` at a fault is on this core | `vm.rs:958`, `:961` | THEIRS | REAL. The design names it |
| 10 | user memory stands still during a call | `space.rs:534` | THEIRS | REAL. The design names it |
| 11 | page table right when the address is the same | `sched.rs:6440` | BOTH | mine only as a test to boot |
| 12 | one processor is told | `sys2.rs:119` | BOTH | |
| 13 | counts and books together | `cow.rs:39`, `holders.rs:77` | BOTH | |
| 14 | a freed table is walked by nobody | `space.rs` | BOTH | my F4: the design's list lacks a word |
| 15 | registers follow a moving task | `mod.rs:147`, `fpu.rs`, `sched.rs:6517` | BOTH | |
| 16 | nobody sweeps between look and lock | `table.rs:754` | BOTH | |
| 17 | a lock not to be had is a dead task's | `table.rs:767-775` | THEIRS | REAL, for one that ran in another's memory: `oom` is cleared while the other sweeper is at work, and `came_back` / `gave_back` are left out |
| 18 | nobody leaves between look and mark | `thread.rs:399` | BOTH | |
| 19 | a key is free only after its last switch-out | `thread.rs:413`, `fpu.rs:110`, `sched.rs:3758` | THEIRS | REAL; section 2 |
| 20 | the signal looked at is still there | `signal.rs:322` | BOTH | |
| 21 | `exited` means it runs nowhere | `thread.rs:65`, `:545` | BOTH | |
| 22 | a page brought in was not remembered | `vm.rs:985-995` | THEIRS | REAL, harmless: one more fault, healed at `vm.rs:975-981` |
| 23 | no rest between "has the heap" and taking | `vm.rs:299` | THEIRS | REAL: its comment says so; the floor can be passed by one ask for each core |
| 24 | a yield lets the one waited for run | `callloop.rs:94` | THEIRS | REAL BUT NOT ONE-CORE: still correct on several, it only costs time |
| 25 | who yields is queued where it yielded | `sched.rs:6547-6556`, `:3699` | THEIRS | REAL: it is the scheduler change that `move_current` needs |
| 26 | a guard flush finds the cores open | `stackguard.rs:87`, `sched.rs:2754` | BOTH | my F8 |
| 27 | `ASKED` | `thread.rs:522` | BOTH | |
| 28 | one blocked call | `callloop.rs:89` | BOTH | |
| 29 | one last fault, one last call | `mod.rs:839` | BOTH | |
| 30 | one path for the call under way | `calls.rs:23` | THEIRS | REAL, only words, only while the trace is on |
| 31 | wall time is core time | `cost.rs:63` | BOTH | |
| 32 | a pipe stands still between two looks | `sys.rs:967`, `sys3.rs:121` | THEIRS | REAL: "hung up" without "readable". The bytes stay, but a program that closes on it never reads them. Ask `writers` first |
| 33 | a futex word read is one value | `space.rs:544` | THEIRS | REAL by the text (a copy of 4 bytes promises nothing); whether it tears depends on the copy the compiler makes |
| 34 | the signal page's local flush | `signal.rs:315` | BOTH | |
| - | A: the asker's own mark comes after the lock | `oom.rs:181`, `:199`, `:214` | MINE | they reviewed the choice, not its callers |
| - | B: the first program stays on the verb's core | `mod.rs:549-551` | MINE | they say it was not followed; see correction 2 |
| - | C: a new thread's `task` number, stored after the start | `thread.rs:316` | MINE | hides behind row 6. With 0 there `cur()` finds nobody, and that thread's first `exit` ends the whole process (`:402`) |
| - | D: a place's key is visible before its value | `slots.rs:62-79` | MINE | a file of its own, "lock-free" by its heading |
| - | E: `fd::lk` yields though it got no slot | `fd.rs:246-251` | MINE | the reason is in `drivers/parktab.rs`; they did not read `diskwait` whole |
| - | F: the verb's sweep can be ended half way | `mod.rs:558`, `shelltask.rs:204` | MINE | needs the shell's code: that task has a kill switch (Ctrl-C). Its locks are taken back (`shelltask.rs:481`), but the program it swept is marked `freed` and never finished: that memory is lost |
| - | G: a page leaves the books before the flush | `vm.rs:617` | MINE | harmless |

## 2. Their FP finding: REAL

READ and MODEL. T leaves on core A, U makes a thread V on core B, in the same program:
1. T, in `exit`: `on_exit` frees its FP place and takes its key out of the table (`thread.rs:413-415`). A's `LIVE_KEY` still says K, `LIVE_AT` the place S. No `lp` is held here.
2. U: the first free key is K (`:260`); `fork_into(K)` takes a free place in K's list, S as a rule, and writes U's registers into it (`:270`, `fpu.rs:119`).
3. T reaches the scheduler: `switch_out` asks "is S still K's?" (`fpu.rs:110`). It is, again. T's registers go over V's.
4. V is switched in from S.

* **From step 4 of the design.** In steps 1 to 3 T and U share a core, and T is masked from 1 to 3 with no yield between: **not possible today** (MODEL: no such order in one-core form). For a whole process (`left` set at `sched.rs:3758`, before the save) it needs a frame to go back and come round as a new top table inside that short stretch: from step 1, very narrow. The two of us agree.
* **What it does.** A thread's start may not count on XMM by the calling convention, so there only MXCSR and the x87 control word matter. The worse case is not in T's text: if V has run and been switched out before step 3, it goes on with a dead thread's registers in mid-reckoning (the model finds both). That needs A held up for longer than V's first turn, as a guest's descheduled processor can be.
* **Cure:** theirs is right (MODEL: 16 states, none bad). Drop `LIVE_KEY` before the key is freed, and in `sched::exit` before `left` is set.

## 3. My findings they lack

| finding | in their review? |
|---|---|
| one signal, two handlers | There: M4 and row 20, and better than mine: with SA_RESETHAND the second finds no handler and the program ends (`signal.rs:333`, `:343-350`: right) |
| two askers each end themselves | absent |
| the unmasked chooser: 0.4 s, 3.7 s, fails if others come and go | absent; they have only the -EAGAIN of the third try (L7). Lines 142 and 146 of the design contradicting each other: absent |
| `fd::lk` without a slot | absent; listed as not read. They offer another third way, a kernel stack overflow: right too |
| where the first program starts | listed as not followed; mine was wrong, see above |
| the lock's name is where it is MADE | absent. The measured holds came to me after both reviews were ordered |

## 4. Where we differ on a fact

| fact | T | M | by the code |
|---|---|---|---|
| `left_settle` looks at `freed` again | yes | "same cure there" | **T**: `table.rs:570` is after the lock |
| the end of a run looks again | yes | not said | **not so**: `mod.rs:609` looks, `:612` locks, `:614` gives back. Put the cure there too |
| aging helps a waiting `render` after 16 ticks | yes | not said | **neither.** Those ahead of it age as well, and one that has run goes back only one level (`sched.rs:1961-1974`), so it can pass in front. MODEL below |
| `fpu.rs` | broken in step 4 | right | **T** |
| "last" | "in effect a preference", but not by the ruling | a reservation by another name | same facts, same advice; settled since |
| for the panel: lower the build, or raise the panel | lower | raise | both work, see below |

Wait of a woken `render` on a core with n computing build tasks, worst case in ms (MODEL: the queue's own rules, 60 s of each):

| n | all alike, as now | panel raised one level | build lowered one level | as now, some calls masked 57 ms | raised, the same calls |
|---|---|---|---|---|---|
| 1 | 3 | 0 | 0 | 56 | 56 |
| 2 | 7 | 0 | 0 | 60 | 56 |
| 5 | 19 | 1 | 1 | 88 | 57 |
| 8 | 47 | 4 | 4 | 100 | 60 |
| 16 | 79 | 15 | 31 | 132 | 71 |

Waiting programs, which T counts (M8), stay ready but hardly compute: 20 of them beside two that compute, at 50 us a try, add 2 ms. They matter for `pick_cpu`, which counts them as load.

## 5. With `pick_cpu` unchanged and no "last"

* **N1, N2, N4, N5, N6: unchanged.** N1 also at `mod.rs:612`; N4's second half is row F.
* **N3 falls away** as I wrote it. Left of it: the first program never moves; say so.
* **N7 changes.** Nobody has to know any more "whether each other core has one". But `pick_cpu` still sees a core with one computing rustc as empty and one with five waiting programs as full. Its short memory of what it placed last helps only in a burst. So count computing Linux programs at home, or accept two on one core beside an idle one and measure it in step 1.
* **N8 weighs more.** A program is placed once, by that measure, for its whole life.
* **The bound is still the right answer**, with "4 ms a task" read as "4 to 6 ms". For the owner, in two sentences:

> **Today a key press can wait behind every build task on the drawing core: about 20 ms with five of them, 80 ms with sixteen, and up to 60 ms more when one is inside a long system call.**
> **If the tasks for keys, pointer and drawing go ahead of the build, on every core and with no core kept free, the wait falls to a few milliseconds plus the longest system call; so that call needs a written limit too, and the build loses only the moments in which you type or something is drawn.**

He would decide two things: the order (yes or no), and the limit in milliseconds for a system call; 57 ms were seen.
Programs of his own that draw (not the build) run at the build's level too, and need the same order for their frames.

## 6. What neither of us read

| subject | path it needs |
|---|---|
| the volume's locks when several cores ask, and how long a commit is masked | `fs/unafs.rs` and its crate, `fs/vfs.rs` |
| the bounds of `usermem` and the frame pool with several askers | `usermem.rs:153` on, `frames.rs:72` on |
| the heap's lock as a meeting point | `allocator.rs` |
| disk drivers with two askers | `drivers/block.rs` (claims), `drivers/ahci/`, `drivers/nvme` |
| from key to pixel: the channel and the locks a presenter takes | `main.rs` (`input_service`, `x86_render_service`), `video/wm.rs` |
| which tasks fill the sound ring for each device | `audio/mixer.rs:613`, `drivers/hda_play.rs`, the USB sound driver |
| every way in and out of ring 3, for the flush's word (T lists them, neither followed them) | `arch/x86_64/interrupts.rs`, `syscall.rs`, the entry code |
| the serial line's longest masked wait | the serial driver, `clockcore`, `deadman.rs` |
| the loader's core and its flushes | the `ldso_core` crate |
| what cargo, rustc and glibc do when told five | their sources, or a run |
