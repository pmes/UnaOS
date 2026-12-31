**The two reads disagree in one place that matters: I wrote that `try-spawn.patch` takes nothing from the render and input tasks and stopped there; they are right that it changes the start of every native PROGRAM, and I did not say so.**

Set beside `REVIEW-refusals-d1b79ae01.md`; REPORT-11 stays as written. All READ or PAPER at d1b79ae01, nothing run. RAN is theirs.
Files without a folder: `unaos/crates/kernel/src/arch/x86_64/linuxabi/`. `sched.rs`, `syscall.rs`: one folder up.

## (c) The patch, against my own sentence

**Correction.** "Touches nothing the render and input tasks rely on" was too broad, and it left out what they found. What holds, by task:

| task | how it is started | changed by the patch |
|---|---|---|
| `render`, `input`, `usb-pump` (`main.rs:1589-1613`) | `spawn`, `spawn_stack`, which end in `spawn_inner_with` (`sched.rs:2439`) | **no.** Neither their start nor the pump's restart goes through the new body |
| the status window at boot (`video/desktop_uefi.rs:947`), a window opened by a launch (`syscall.rs:17153`), `run <path>` (`syscall.rs:17030`), the fixtures | `spawn_user_preemptible`, `spawn_user_in_space`, `spawn_user` | **yes** |

* **When a native start panics where it worked before:** another of the four levels on that core is exactly full, which takes at least 64 ready tasks on
  that one level (`sched.rs:202`), **and** the heap, which has just given a stack of about 40 KB, will not give a block of about 1 KB. The task's own level full,
  or no stack to be had, stopped the kernel before too. So: possible when a window is
  opened during a very large build; not at boot, where no such queue exists. Log In: I did not trace what it starts; a program it starts comes by the same road, with the same two conditions. Remote.
* **Can the glass lose its tasks?** Not one by one: `.expect` stops the **whole kernel**. The picture stands still with everything else.
* **Native tasks using up Linux's room: they are right.** It is plain queue capacity. PAPER: each Linux start asks for the promise anew beyond what
  stands in the queue, so it needs more than 64 ready on one level and at least 9 more native ones since the last Linux start there, and an empty heap. The wake that then asks may be `render`'s: that
  risk is there without the patch, and the patch makes it smaller.
* **Cure, theirs, and I agree:** native callers ask for room on their own level only, or keep the old body.
* **`never_ran`:** their M2 is the same as mine (MODEL 4), same cure. Of my promise races, the first (`take` against `promise`) is in their section 3; the second (two promises
  at once) is only mine and not reachable today. A third thing, neither race: `move_current` pushing to a core where nobody asked for room, only mine.

## (a) The third road

**REAL, but it is not a third.** Their (b) is my second road, the same line (`table.rs:889`): Ctrl-C is what starts it, "a task still in a call" is what it meets.
Their (a) is my first (`:886`).

| what a person does | how it comes to the loss |
|---|---|
| **Ctrl-C, or the verb's 10 minutes (`mod.rs:646`)** | everyone is asked to end, and 500 ms later (`mod.rs:590`) a task is still in its call. "The likeliest" is **right** |
| **nothing: the first program ends well** | the same line. `root` is over, a thread or child of it is still in a call after 500 ms. The person reads exit 0. Their text does not name this one, and it is the worse, for nobody expects a loss |
| Log Out during a run's end, with a busy disk | their (a); narrow, as they say |

One correction to the wording: a wait for a **busy** disk sees the kill at its next tick (`drivers/block.rs:5794`), so it seldom lasts 500 ms. What does last is one disk command, or a sweep, which
finishes whatever is asked of it (`diskwait.rs:136`): 635 ms is on record for one, 2,939 ms for a hold of the volume. And there must be changed `MAP_SHARED` pages.

**One cure for all?** For every road that frees through `left_settle`, yes. `give_back` has three sweeps for callers, and the other two write home; its two remaining callers free programs that never ran.
Two ends stay open:
* **`lp` held by a dead task** (their (d); `table.rs:824-831`, `:881-883`): never freed, so never lost by freeing, but its pages never go home and only a line about *memory* is written. Needs its own `tell`.
* **Log Out with a program on the list** (their (c)): `write_home` walks the table only (`:904`). With the cure the loss is told; to save the pages it must walk the list too, while the disks stand.

## (b) The leak, their M1

**REAL.** `table.rs:611-617`: a program still in the table is not freed, yet the closure answers `true`, and `:620` takes it off the list; `reset_session` then empties the table (`:531`). It is
then on neither. I read that function for REPORT-11 and missed it. It needs a settle between `last_sweep`'s listing and `mod.rs:612`, so mostly a run of several programs, where the sweep of the others takes time. Lost
till restart: its frames, its number and its unsaved pages. **My cure of (b) in REPORT-11 does not close it.** One rule closes both: an entry leaves the list only when `freed` is set.

## (d) `execve`'s arguments

**A stop, not a refusal, when the heap is empty; an ordinary program does not get there.**

| question | answer |
|---|---|
| the bound | 384 KiB for arguments and environment together, each string counted as length + 9 (`proc.rs:156`, `:174`). Over it: `-E2BIG`, a clean refusal |
| the worst for one program | some 39,000 strings of one byte: a list of 1.5 MiB in one piece (2.25 while it doubles) and a small block each, **2 to 3 MB** of a 256 MiB heap |
| a linker line of 3,000 paths of 100 bytes | about 0.4 MB. Harmless |
| to reach the stop | the heap already near its 32 MiB floor, and by my reckoning some 15 such lists **held at once** (they say several dozen). Lists are held only while `execve` waits for other threads. That is a program written for it, not cargo |

So their MEDIUM is right as a hole a person's own program can use, not as a danger to a build. What a build can meet is the **refusal**: Linux allows far more (from memory, 2 MB as a rule), so a very long linker line gets
`-E2BIG` here. And **one string of 32 KiB or more answers `-EFAULT`** (`proc.rs:173`, `space.rs:596`), where Linux, from memory, takes up to 128 KiB: `sh -c` with a long line would fail with a misleading error. New, neither report had it.

## (e) What I judge wrong in theirs, and mine that they contradict

| point | judged |
|---|---|
| "one slot too many ... Not on one core" (their section 3) | **not quite.** A native task takes with interrupts open; a tick between its look at the promise and its count (`parktab.rs:113`), and a Linux fork in that gap, does it on one core. Only with the heap refusing |
| "`sync::release_task` takes the lock back" (their section 2) | true with the condition I gave: the registry has recorded the hold. It is armed at boot (`stackguard.rs:158`); a full partition records nothing (`sync.rs`, `acquire`). Rare |
| `clone_thread`'s number already in the program's memory | not in theirs. Their "everything undone? Yes" is about the scheduler's part. No contradiction |
| G to 0 before the new name goes into T | not in theirs; they did not review the design |
| "14 places sound", the vfork maker, the lent tables | agrees with my unwinds. They also ran each refusal |
