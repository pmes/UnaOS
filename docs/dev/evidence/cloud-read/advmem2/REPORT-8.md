# Eighth read: DESIGN-LINUXSMP.md at b3c916ac5, before any code

READ = in the code of `b3c916ac5` (lines are of that commit; the design's own are of `83afb5a1f`). PAPER = follows from the design's text.
MODEL = the rule written out and every interleaving run (`model8.py.txt`, `model8-output.txt`). Nothing was booted. Files without a folder are in `linuxabi/`.

## Verdict

* **Steps 0 to 2 (programs spread, a program's threads together): build with the named changes N1 to N8.** The main idea is right: one memory on one core needs no flush, and I could not break it.
* **Steps 3 and 4 (threads spread): not yet.** The flush protocol holds as written (MODEL), but three places the table in section 4 calls "right" are wrong there (F1, F2, F3), and one variable is missing (F4).
* **"Last" for the render core is the rung the ruling took away** (section 3 below). It is the owner's to decide, and there is a way that needs no exception.

## The measured holds (1,201 / 1,136 / 635 / 340 / 115 ms) are not the process table's

READ. The table's lock is taken on ONE line, `table.rs:259`; no other place can be the "taken at" of a hold of it. The lock register prints `name=` = the line where a lock is MADE and `at=` = where it is
taken (`sync.rs`, `Mutex::new`, `held-too-long`). `table.rs:723` (at `83afb5a1f`; `:727` here) makes **`lp`, one program's own lock**, and `:751` (`:755` here) is the sweep's `try_lock` of a DEAD program's `lp`.
`vm.rs:958` is `try_lock` of `lp` too. `fd.rs:250` is no lock at this commit; `fd::lk`'s `try_lock` is at `:240`, so I take it to be that line, moved by their merge: one look at the tip settles it.

| taken at | work under it | who waits for it |
|---|---|---|
| `fd.rs:240` `lk`, by `thread::begin` | **the whole system call**: disk reads and writes with waits of up to 30 s (`diskwait::BOUND_MS`), a fork's copy, an unmap, an `execve`'s load; and the turns it gives to others | threads of that program; its `vfork` child; a parent storing the child's number |
| `table.rs:755` sweep | close of all its files; **write-back of its changed mapped pages to the disk**; giving back all its pages. It lets the core go (`breathe`) after each stretch of a mapping and each 4,096 pages, with the lock held: one such rest is a full round of the crowd. The verb's task sweeps with interrupts OPEN (`mod.rs:558`), so a tick can take the core from it there too | nobody: the program is dead. The SWEEPER pays: its own call goes on 635 ms late |
| `vm.rs:958` fault | one page, with its read from the file | that program's threads |

**So these are not stalls of every core.** In steps 1 and 2 the waiters are on the holder's own core. In step 4 they are 1.2 s stalls of the program's other threads, and all its calls and faults go one after another through this
lock: for one rustc, step 4 gains only in ring 3. The design says "right" and does not say this. Cure for `:755`: take the memory and files out of the record under the lock, do the work without it. The real table lock: longest hold by
reading is the marking, the 7 ms I measured at 1,000 programs. The drawing side does take it: `video/activity.rs:173` through `quarry/live.rs:3187`, in the once-a-second census, while the Activity window is open.

## 1. What is correct today only because all Linux tasks share one core

"Step" = the design's step from which it is wrong. Bold = the design does not name it, or calls it right.

| place | protects | by what today | design | verdict |
|---|---|---|---|---|
| process table `table.rs:259` | list, numbers, nodes | masked spin lock | "right" | right; a hold of 7 ms stalls each core that forks, ends, waits, faults (`cur_info`) or counts for Activity |
| `lp`, `table.rs:727` | a program's memory, files | held for the whole call, given up by yielding | "right" | correct; see above for its cost in step 4 |
| **sweep `table.rs:754-766`** | memory given back once | "freed?" is asked before `try_lock` and not after | "right: try_lock lets one in" | **F1. wrong, step 1**; a narrow hole today |
| **last thread out `thread.rs:394-419`** | the process ends with its last thread | look at the others, then mark oneself, in two holds; masked, one core | threads "right" | **F2. wrong, step 4** |
| **a signal taken `signal.rs:269` then `:324`** | one signal, one handler | found in one hold, taken in a second that does not look again | signals "right" | **F3. wrong, step 4** |
| **asker ends itself `oom.rs:181`, `:199`, `:214`** | one ends, not two | choice and mark follow each other masked, outside `REST` | silent | **F5. wrong, step 1** |
| **`ASKED` `thread.rs:508-523`, `:550`** | places of threads that `execve` ended | look and store, two steps | silent | step 1: a set flag is lost; the places stay taken until the program ends |
| **`FAULT_RIP`, `FAULT_CR2`, `LAST_SYS` `mod.rs:839-850`** | the line that explains a crash | two faults never overlap | names only `FAULT_SIG` | step 1: a crash is told with another's address |
| **`BLOCKED*` `callloop.rs:14-16`** | "waits for a line on stdin", the tag of a timeout | the last who blocks | silent | step 1: the hint is missed or false; words only |
| **first program `mod.rs:549-551`** | FS base, by its own comment | "pinned to THIS core" | cites the line, no rule | **N3**: never calls `execve`, so never moves |
| choice `oom.rs:229`, books still | who ends | masked, one core | section 6 | N5, N6 |
| `sys2.rs:89`, `FAULT_SIG`, `fd.rs:237` | | | named, step 0 | cures right; N4 for the last |
| `thread.rs:313` key before start | FS base, registers | masked after the start | named, step 0 | right cure; `t.task` (`:316`) must be stored before the start too, or `release_key` clears nothing |
| `cow.rs:213-229` | a shared page | break and free in one masked step | named, step 0 | right cure |
| read-change-write of entries; the flush sites | dirty bit; old translations | one core | named, step 3 | list complete as far as I found; add `signal.rs:315` and the loader's flushes |
| `vm.rs:617-625` `cut_page` | books | page leaves the books before the flush | silent | harmless: it is on no books and in no pool for that moment, so it is counted by nobody |
| `space.rs:180` `leads_nowhere` | the lender's tables | flush of this core only, run by any sweeper | flush site | right: the borrower's tasks are gone, and `is_gone` is set only after that core loaded the kernel's table (`sched.rs:3753-3758`, `reap_killed`) |
| `loan.rs:113` `waits_for` after the start | the maker is held | child cannot have run | silent | right even so: a loan already back answers at once |
| two threads in `wait4` `proc.rs:269-280` | a child reaped once | two table holds | silent | right: both under the program's `lp` |
| futex `thread.rs:618-716` | no lost wake | word and queue under `lp` | "right" | right, also for `clear_tid_wake`, which stores under `lp` and wakes after it |
| `execve` waits for the others `thread.rs:545` | the new program is alone | "exited or gone" | "right" | step 4: `exited` is set (`:411`) while that task still gives back its key on another core; wait for `kill.is_gone()` |
| `slots.rs:62`, `:67` | place for a key | claimed first, value written after | silent | right if the key's task starts after the value; the design's "key first" must say "key AND value" |
| `fpu.rs` live registers | x87/XMM | per core, saved at every switch before the task is queued (`sched.rs`, `switch_out`) | named | right |
| `FORK_REGS` `mod.rs:196` | new task's registers | locked without masking, but its caller is masked | silent | right; mask it all the same |
| `holders.rs:77` books | who holds what | one lock | "all cores will meet" | right; not judged in time |
| `COUNTS`, `KEPT`, `IDLE` `cow.rs:39-130` | holders of a frame | atomic steps | named | right; `IDLE` may be off by one for a moment |
| kept pages `pages.rs:99-131` | a page nobody maps | cache lock; a new hold only under it | "right" | right |
| loaders `ldso.rs:53`, `:305` | a program's loader | taken out under `lp` | "right" | right |
| `HELD` `reclock.rs:32`, `FLOCKS` `sys3.rs:420`, `ALTS` `remap.rs:196`, `NAMES`, `CACHE`, `RING`, `OUT`, `STDIN`, `LEFT`, `TOLD`, `Turn` `folder.rs:14` | their lists | own masked lock or one atomic | "file locks, names" or silent | right |
| `cost.rs`, `*_PEAK`, counters | figures | relaxed atomics | silent | right; "calls" becomes a sum over cores, so 801 s may pass wall time |
| not read | `holders.rs` and `choice.rs` line by line this round; the volume's own locks; `usermem`'s bound under several cores | | "not known" too | would need a read of its own |

## 2. Findings, ranked

**F1 (READ + MODEL D). The sweep can give one program back twice.** Core B sees "not freed", core A holds the lock, gives everything back and lets go, B's `try_lock` succeeds. Nothing looks again. `free_frames` has its own guard, but `forget_address(pml4)`
does not: the address may be another program's by then, which loses its FS base, floating point and loader. It is possible today when a tick stops the verb's sweep between the two lines. Cure: ask `freed` again under the lock; same in `left_settle` (`table.rs:567`).

**F2 (READ + MODEL B, step 4). Two last threads that leave at once end nobody.** Each sees the other still there. The process has no task and no status; the sweep later calls it killed by signal 9, and no SIGCHLD is sent. A good rustc is reported as killed. Cure: look and mark in one hold.

**F3 (READ + MODEL C, step 4). One signal runs two handlers.** Cure: look at `pending` again in the hold that takes it.

**F4 (PAPER, step 3). The list of page tables needs a word the design does not have.** "Until each core with that table loaded has flushed or left": the one word says "in ring 3 of", and is clear for just these cores. A second word per core is needed: which
top table is loaded, a borrower's counted as its lender's, written at each load, the scheduler's and idle's included. Also unsaid: whether listed tables stay in `books.tables`. They must not hold `coming` open, and must not be called free either.

**F5 (READ, step 1). Two askers may each end themselves.** `Did::Nobody` is answered under `REST`, but `end_me` marks after it. A second core asks in between, hears the same, and both end for one page. Section 6 is silent. Cure: the asker's mark belongs in the same hold.

**F6 (PAPER + MODEL F). The unmasked choice can take longer than its waiters wait.** 72 ms "at each time slice, like any task": with k others running on that core it is 72 × (k+1) ms: 0.4 s at 5, 3.7 s at 50. It fails when anybody forks, ends or calls `execve` meanwhile. At 10 such
changes a second one try in two fails on an idle core, 99 in 100 with 5 others. The third time only forks are refused; ends and `execve`s go on. Askers give up after 30 s and end themselves (`oom.rs:213`). Cure: (a) the chooser runs above the build's priority until it is done; (b) see N5.

**F7 (READ). "With nothing held" is not so.** `cow_wait` and `populate_or` ask for memory with the program's `lp` held, and in a loan the lender's too. It does no harm that I could find, but step 2 must be written for it.

**F8 (READ). Every new task already interrupts every core.** `spawn_user_inner` arms a guard page, and that calls `stackguard::shootdown()` (`:87`): all online cores, wait up to 2 ms, then an NMI. This is today's only flush across cores. A masked target makes the sender wait 2 ms, never for
the full stretch; the NMI gets through. So steps 1 and 2 are not "0 words to other cores": each fork and each thread sends one, the pumps and the drawing included. At 111 programs it is nothing; for a program that starts threads all the time, measure it.

### Changes asked for steps 0 to 2

N1 F1. N2 F5. **N3** the first program and `cargo` itself: `run_inner` starts it on the core of the verb, which is the shell, which is the render task (`main.rs:1542`). So the program that lives longest sits on the very core that was to be last. Place it as an `execve` is placed.
**N4 the third way to die with a lock** (section 7 asks): `fd::lk` yields even when `kept()` got NO park slot (`block.rs:5679-5685`, `drivers/parktab.rs:83`: refused when the kernel heap is full, so in just the shortage that ends programs; `diskwait::breathe` checks this, `lk` does not), and the scheduler then ends the task where it stands with `lp` held. And the verb's task sweeps unmasked and not kept
until the first rest: if that task can be asked to end, as `mod.rs:560` supposes, a tick there leaves the lock taken. **N5** lines 142 and 146 contradict each other: "no program has begun a node, else again" and "one that begins a node is left out, the rest stands". Two builders will build two things; I would take 146.
**N6** "under way" must be cleared by `forget()` at a run's end, and the design must say who waits for it. **N7** "each other allowed core has one" cannot be had from `pick_cpu`: it counts the queue, not the running task, so a core with one busy rustc reads 0, as an idle one does; the busy percent lags 250 ms.
Count the Linux programs at home on each core. **N8** a program is placed once, so one put on the render core stays there after the others have ended, and two on one core stay together beside idle ones. Say it, or move again at a later call.

## 3. The render core, a key's wait, the sound

**"Last" is a reservation by another name.** LAWS.md:198: "No reserving cores by policy (Peter 2026-08-19)"; `:79`: "Six cores online means six cores hosting (R35)." The reason is at `sched.rs:3511-3516`: a rung that used to **deprioritise** the render core, not shut it, was removed, because it left that core at 0 to 5 % while
the others ran at 64 to 82 %, "for a latency budget that is never spent there". "Last" is that rung. **"Never" for the service core is the harder reservation, and its reason is out of date:** the design says a task there can spin for ever; `sched.rs:3503-3510` says WEDGE-8 made that "structurally impossible" and that it is now a rule about
latency, relaxed when no other core is left. `scheduler.md` still has the old reason; the two should be made to agree. With two dispatching cores the design's rule leaves one.

**A key's wait is not bounded by where the build runs.** READ: the pumps and `input` are on the service core, `render` on its own, **all `PRIO_NORMAL`** (`main.rs:1594-1612`), as Linux tasks are; a woken task of equal priority does not preempt (`poke_for`). So the wait is 4 ms for each build task ready on that core, plus the longest masked call.
MODEL E: one task 4 ms; five 20 ms; with one 57 ms call among five 77 ms; 16 threads of one rustc, which steps 1 and 2 keep on one core, 64 ms. Six jobs on six cores: four cores take one each, the fifth job goes to the render core, the sixth doubles up; the key waits 4 to 8 ms, or 61 to 80 with a long call. A frame at 60 a second is late from four ready tasks on.
Sound: the ring must be refilled within 203 ms, the slowest pass seen took 176 (`hda_play.rs:25-31`), so 27 ms are spare: one 57 ms call can break it if that pass shares a core with the build (which task refills I did not trace).

**What would bound it without a reserved core:** give `render`, `input` and the pumps one level above the build; the levels are there (`PRIO_HIGH`), aging lets the build through after 16 ms, and every core hosts. Then only the masked stretch is left, and that is what must get a number: no Linux call masked for longer than X ms, X written down and measured.
Today nothing enforces what a build may not do to the rest; the design's "no worse than at one job today" is a measure after the fact.

## 4. The flush (section 5)

MODEL A: as written it holds in all 862 states; with the two steps swapped (read the generation, then write the word) a freed page is read. So the order is the design. Also to be written down: record the generation that was read BEFORE the load, not the one after it. A target masked for long matters only while its word is set, that is in a timer's or a
device's handler that came in ring 3: a print there makes the sender wait, masked, with `lp`. No deadlock, for the sender holds no spinning lock; but the bound is the handler's, so count the longest wait. The chooser and other masked calls cost nothing: their word is clear.
Not batching beyond the call is right by the memory rule: a page is free only after the answer. `vfork` holds if the word names the memory and not the top table's address, which differs.

Reckoned (PAPER; every munmap finds every other thread in ring 3, 74 us for a flush, 3 us for each further target, 10 us lost by each target; on metal 5, 0.5 and 2, supposed):

| cores of one program | sender, guest | targets | of 2,657 s | sender, metal |
|---|---|---|---|---|
| 2 | 160 s | 22 s | 6.0 % | 11 s |
| 4 | 173 s | 65 s | 6.5 % | 13 s |
| 6 | 186 s | 108 s | 7.0 % | 15 s |

The design's 6 % is against the one-job time; against the 1,340 s it hopes for with four jobs the sum is 12 to 14 %, though jobs then pay side by side. "Upper bound" is true of munmap only: breaks of shared pages, `mprotect` and `madvise` come on top and are not counted. 74 us rests on one flush.

## 5. What programs are told

The layer has no `/proc/cpuinfo`, `/proc/stat` or `/sys` of its own, so `sched_getaffinity` is the one source and nothing disagrees. The design should say so, and that they stay absent or agree. The mask must have the bits that `getcpu` names. From step 2 `cargo` starts as many jobs as told: 5 on six cores. That is far from the 1,000 programs, and 40 threads are under 2 MiB of kernel heap.
**Memory is the limit, not cores:** one rustc held 3.2 GB in a guest of 6 GB (the design's own figures). Five jobs told by default invite the choice of who ends, which the design wants to be "nobody". The number told should be tried by hand in step 1 on that memory first.

## 6. Unclear sentences, numbers without a reason, order, tests

* "Move": before or after the answer of `execve` is written, and with `lp` held or not? It must be after `lp` is let go. "The scheduler loads the kernel's table when a core goes idle after one": also when a KERNEL task follows? It does already.
* "Kept" (section 6): for the chooser, only if it got a slot (N4). "Third time refuse": counted per asker or per choice? "The jobs given by hand": the `linux` verb runs one session at a time, so by `cargo -j`.
* Without a reason: 1.3 times; 1 ms "after some turns"; 0.5 ms; three tries; 10 s for the log.
* Order: right. F1, F5 and N4 belong in step 0; F2 and F3 cost little and could go there too. Step 1's first measure should be the wait for `lp`, not only for the books: that is where the holds are.
* On a host before a boot: F1, F2, F3, F5 (a hook between the two steps, as for section 6), the protocol of section 5 with threads, the marks with one program coming in between. Only by a boot: `move_current`, the page table left behind, key and frame gaps.

## 7. What I tried to break and could not

One memory on one core (steps 1, 2); the flush as written; two senders at once; the kernel's own walk racing a flush; floating point and FS base across a move; a frame freed while a dead task's core still has its table; two programs breaking one shared page at once; the page cache handing out a page that is being taken back; a futex wake lost between word and queue; two waits for one child; a `vfork` child that is faster than its maker's note.
