# Review of DESIGN-LINUXSMP.md (e00551d01), read against the code at b3c916ac5

Everything here is from READING. Nothing was built, run or tested. "D l.N" = line N of the design. Without a directory a file is in
`unaos/crates/kernel/src/arch/x86_64/linuxabi/`; `sched.rs`, `stackguard.rs`, `memory.rs`, `smp.rs`, `interrupts.rs` are one directory up.

## Verdict

**Build from it: YES WITH NAMED CHANGES, for steps 0 to 2. Steps 3 and 4: not from this text yet.**

The main idea is sound: programs first, one move at `execve`, no memory on two cores, so no flush for `munmap`. One-thread programs (cc1, tcc, ld) pay nothing.

Before step 1 is switched on, the design has to take in:
1. The sweep looks at `freed` again under the lock, and tells "another sweeper has it" from "its holder died" (H1, M1). D l.84 calls this place right; it is not.
2. A number for how long a key and a frame may wait on a core with Linux tasks, and what enforces it (H2).
3. The render core's rung: drop it, or have Peter's word for it (section 3).
4. The change to the scheduler's requeue arm that `move_current` needs (M2).
5. What each new task's stack guard flush costs when other cores are masked (M3).

Before step 4: H3, H4, M4, M5, M6, and a stated bound for the flush wait (M7).

## 1. One-core assumptions

34 found: the design names 15, does not name 19. Three of the 19 are in places that the design calls right (16, 17, 20).
"Step" = the first step of the design at which it can hurt.

| # | assumption | file:line | touches | named by the design | step |
|---|---|---|---|---|---|
| 1 | the choice of who ends is one masked step, the books stand still | `oom.rs:229-296` | chooser | yes, D l.55, section 6 | 1 |
| 2 | a forked child has not run when its number is stored in its memory | `sys2.rs:89-92` after `proc.rs:111` | fork | yes, D l.56 | 1 |
| 3 | one word for the signal of a fault | `vm.rs:1015-1025` | signals | yes, D l.57 | 1 |
| 4 | a waiter for a lock may be ended after 30 s, holding others | `fd.rs:237-252` | locks | yes, D l.58, section 7 | 1 |
| 5 | a shared frame may go back before the entry leads elsewhere | `cow.rs:219`, `:228` | mm | yes, D l.64 | 4 |
| 6 | a new thread is not switched in before its key is known | `thread.rs:313-320` | thread table | yes, D l.65 | 4 |
| 7 | an entry can be read, changed, written | `cow.rs:173`, `vm.rs:597-740`, `space.rs:524` | page tables | yes, D l.66 | 4 |
| 8 | this core's flush reaches every thread | list in D l.67; `vm.rs:1027` | page tables | yes, D l.67, section 5 | 4 |
| 9 | who holds `lp` at a fault is on this core, so a yield lets it run | `vm.rs:958`, `:961` | faults | yes, D l.68 | 4 |
| 10 | user memory does not change during a call | `space.rs:534`, `:552` | copy-in | yes, D l.69 (the list is still to be made) | 4 |
| 11 | a core's page table is still right when its address is the same | `sched.rs:6440-6449`, `memory.rs:957` | address space | yes, D l.40-42 | 1 |
| 12 | one processor is told | `sys2.rs:118-125`, `remap.rs:338` | affinity | yes, D l.46 | 2 |
| 13 | count and books move together; one books lock | `cow.rs:39`, `holders.rs:77-83` | accounting | yes, D l.77-78 | 1 |
| 14 | a freed page-table frame is walked by nobody | `space.rs` free paths | page tables | yes, D l.99 | 4 |
| 15 | FS base, FXSAVE area, kernel stack follow a moving task | `mod.rs:147`, `fpu.rs:78-115`, `sched.rs:6428`, `:6469`, `:6517` | registers | yes, D l.38; it holds on reading, as each is set at every switch-in | 1 |
| 16 | nobody else sweeps between the look at `freed` and the lock | `table.rs:754-766` | exit, process table | **NO; D l.84 "right"** | 1 (see H1) |
| 17 | a lock that cannot be had belongs to a dead task | `table.rs:767-775` | exit, oom, loan | **NO; D l.84 "right"** | 1 |
| 18 | no other thread leaves between "are there others" and "I have left" | `thread.rs:399-418` | exit | **NO** | 4 |
| 19 | a key is free only after its last switch-out | `thread.rs:411-415`, `:260`, `fpu.rs:104-111`; for a process `sched.rs:3758` before `:6517` | FPU save | **NO** | 4; very narrow from 1 |
| 20 | the pending signal looked at is still there when it is taken | `signal.rs:322-341` | signals | **NO; D l.80 "right"** | 4 |
| 21 | a thread marked `exited` runs nowhere | `thread.rs:65-67`, `:411`, `:545-557` | execve, end | **NO; D l.109 "no other thread is left"** | 4 |
| 22 | a page that is brought in was not remembered | `vm.rs:985-995` | page tables | **NO; D l.106 "nothing was there"** | 4 |
| 23 | no rest between "does the heap have it" and taking it | `vm.rs:299-305` | kernel heap floor | **NO** | 1 |
| 24 | a blocked call may poll: its yield lets the one it waits for run | `callloop.rs:94-99` | futex, wait4, pipes, vfork | **NO** | 1 |
| 25 | a task that yields is queued on the core it yielded on | `sched.rs:6547-6556`, `:3699` | run queue | **NO** (D l.38 has the wish, not the place) | 1 |
| 26 | a new stack's guard flush finds the other cores idle or open | `stackguard.rs:76-88`, `:416-451`; `sched.rs:2754` | fork, clone | **NO** (D l.89 names the function for another reason) | 1 |
| 27 | `ASKED` is reckoned and stored with no one storing between | `thread.rs:522` against `:550-551` | ending threads | **NO** | 1 |
| 28 | one blocked call for the session | `callloop.rs:89-91`, `:102` | stdin hint, timeout tag | **NO** | 1 |
| 29 | one last fault address and last call | `mod.rs:839-853` | fault report | **NO** | 1 |
| 30 | one path for the call under way | `calls.rs:23`, `:54`, `:65` | trace | **NO** | 1 |
| 31 | wall time summed over calls is time of the core | `cost.rs:63` | measurement | **NO** | 1 |
| 32 | a pipe or socket does not change between two looks of `poll` | `sys.rs:967-970`, `sys3.rs:121-124` | fd table | **NO** | 1 |
| 33 | a futex word read byte by byte is one value | `thread.rs:662`, `space.rs:544` | futex | **NO** | 4 |
| 34 | a flush after the signal page is mapped is local | `signal.rs:315` | signals | **NO**, missing from the list in D l.67 (harmless: nothing was there) | 4 |

Looked at and right on reading: futex check, queue and wake (all under the owner's `lp`); pipe end-of-file in `read`; a `vfork` child that is faster than its lender's wait
(`loan.rs:102-106`); fork registers (locked, taken by key); file locks, names, kept pages (`pages.rs` re-checks the file's change under its lock); `store` after the child has ended
(`table.rs:144-149`). Copy-in and copy-out walk the tables in software, so there is no fault recovery to break. AVX is off, so FXSAVE is the whole state.
aarch64: no Linux programs exist there, so TPIDR_EL0, broadcast TLBI and ASIDs do not arise (D l.184 agrees). x86: CR4.PCIDE is off and the kernel maps nothing global (`memory.rs:863`, `:908`), so a
load of CR3 is a whole flush. The design should say that it depends on this.

## 2. Findings

### HIGH

**H1. Two sweepers can give one program's memory back twice.** `table.rs:754` reads `freed`, `:755` takes the lock, `:766` gives back, with no second look. Core A sees `false`; core B finishes and unlocks; A gets
the lock and does it again. The second `forget_address(self.pml4)` (`table.rs:205`, `mod.rs:183-188`) has no owner check. That frame may be the next program's top table by then: its FS base, FP area,
loader and waiting fork registers are wiped. `left_settle` (`table.rs:570`) and the end of a run do look again; this place does not. The window is small, but every waiting call sweeps (`callloop.rs:95`).
It looks reachable today too: the verb's loop sweeps in a kernel task (`mod.rs:558`) that the timer can preempt between the two lines. *Cure: read `freed` again under the lock. Host test with a hook between.*

**H2. Nothing bounds the wait of a key or a frame on a core that has Linux tasks.** `render`, `input`, `usb-pump` and `hid-pump` are all `PRIO_NORMAL` (`main.rs:1594-1612`, `ehci/mod.rs:19166`), as Linux tasks
are (`sched.rs:2766`). `poke_for` preempts only for a HIGHER priority (`sched.rs:3324`), so a woken `render` queues behind every ready Linux task, 4 ticks each (`sched.rs:182`); aging helps after 16 ticks. In steps 1
and 2 all threads of a rustc sit on one core, so one rustc on the render core puts its whole set of threads in front of the panel. Add the longest masked stretch (57 ms, D l.35). Programs that present are
`PRIO_NORMAL` too and share every other core with the build.
D l.35 says "no worse by this design". That was so with ONE core busy; with five busy there is no free core for a presenting task to be stolen to. *Cure: write the bound (ready tasks x 4 ms + longest masked
stretch), choose what enforces it, and set a number that fails step 1. A lower priority for Linux tasks (`PRIO_LOW` exists) is the obvious candidate and reserves nothing; it needs a look at priority inversion on
`lp`, the volume and the heap.*

**H3. The two last threads can both decide that they are not the last (step 4).** `thread.rs:400-402` asks for others, `:411` says "I have left", under no common lock. On two cores each sees the other, both return
`false`, nobody ends the process; the sweep then finishes it with status 9 (`table.rs:750-752`). A good program is reported as killed, and cargo fails. *Cure: ask and mark in one hold of `THREADS`.*

**H4. A leaving thread can write its FP registers over a new thread's (step 4).** `on_exit` frees the key (`thread.rs:413-415`); the registers are saved only later, in `switch_out` (`sched.rs:6517`), into the place
found at dispatch, if that place still has the same key number (`fpu.rs:110`). `clone_thread` on another core takes the FIRST free key (`thread.rs:260`), which is just that one, and fills the place
(`:270`). The new thread then starts with foreign XMM and MXCSR: wrong bytes, no message. The comment at `fpu.rs:39` states the one-core rule this rests on. The same order exists for a process: `left` is
set at `sched.rs:3758`, before the save; there the whole memory would have to go back and the frame come round in that time. *Cure: a leaving task drops `LIVE_KEY` before its key is free, or the key is freed by who sees `is_gone`, with
`left` set after the switch-out.*

### MEDIUM

**M1. The sweep takes a second sweeper for a dead holder.** `table.rs:767-775`: when `try_lock` fails, the loan is given back and `oom` is cleared. With several cores the holder may just be another sweeper inside
`give_back`. Its later test `oom != 0` (`table.rs:209`) then fails, and `came_back` / `gave_back` are left out: the chooser's 60 s memory is wrong. This is W1's new line. *Cure: a "being swept" mark.*

**M2. `move_current` as described would queue on the old core.** The requeue arm pushes to `RUN_QUEUES[cpu]`, the core it runs on, not `task.cpu` (`sched.rs:6554-6556`), and `yield_now` asserts `task.cpu == cpu` in
debug builds (`:3699`). `try_steal` moves queued tasks, never the running one, so it is no model for this. The push must be made by the scheduler after `switch_out`, with `poke_for(target)`. Say so in the design.

**M3. Every fork and clone already interrupts every core and waits for it.** `spawn_user_inner` arms the stack guard (`sched.rs:2754`) and that calls `shootdown` (`stackguard.rs:87`): all online cores, up to 2 ms, then
NMI. The caller is a masked Linux call that holds the maker's `lp`. With other cores in masked calls the 2 ms and the NMI become common, on the pump core as well. D l.10 and the "refused" row (D l.119) read
as if no such traffic were there, and step 3's "interrupts sent must be 0" needs a counter of its own. *Cure: reuse guarded stacks, or batch; count it in step 1.*

**M4. A signal to the process can be taken twice** (`signal.rs:322`, then `:324`, pending not asked again). Two threads on two cores both deliver it. With SA_RESETHAND the second finds handler 0 and ends the program
(`:343-350`). *Cure: look and take in one hold.*

**M5. "No other thread is left" at `execve` and the end (D l.109) is not so.** `exited` counts as gone while the thread is still on its core, on the old page table (`thread.rs:65-67`). Only the deferred list
covers that; the design must make the list the rule there, and exec should wait for `kill.is_gone()`.

**M6. A fault that brings a page can need a flush (against D l.106).** In low addresses the kernel's identity entry was present and is replaced (`vm.rs:985-995`, "may be cached"). Other cores may remember it. A stale
one there is a supervisor or huge entry, so the likely result is one more fault that heals itself (`vm.rs:978-982`), but the row "none: nothing was there" is wrong for it.

**M7. The flush wait has no stated bound and no way out.** The idea is good: only cores in ring 3 are asked, and those are open to interrupts, so neither the 72 ms choice nor a masked call is waited for. Missing: what
happens when an answer does not come (a long interrupt handler, a descheduled virtual CPU), while the sender is masked and holds `lp`; and the list of ALL ways in and out of ring 3 that must keep the word: call stub, #PF, the
other ring-3 faults (`interrupts.rs:466-494`), first entry (`sched.rs:2543-2600`), timer preemption (`sched.rs:5514-5545`). One forgotten entry is silent memory corruption.

**M8. Polling does not scale as the design counts it.** Waiting programs stay runnable (`callloop.rs:94-99`). `pick_cpu`'s first key is queue depth (`sched.rs:3583-3593`), so sleepers weigh as much as workers, and each core
with a waiter is 100 % busy. cargo > rustc > cc > collect2 > ld is five programs at ONE job. They also keep taking `lp`, `TABLE`, `FUTEX` across cores. Only the fault side gets a rest (D l.68). *Cure: the same 1 ms
rest for the call loop, before step 1; and measure cores by programs that compute.*

**M9. The count told in step 2 is more than step 2 delivers.** It includes the render core, so cargo fills that core at its default and "it stays free" (D l.33) ends there. And rustc's codegen threads take job slots and memory while
sharing one core. Tell one fewer, or measure memory against jobs first (one rustc held 3.2 GB of 6 GB, D l.25).

**M10. No single lock order is written.** The design gives pairs. From the code: `lp` of a borrower, `lp` of its lender; `lp`, then `TABLE`; `REST`, `TABLE`, `tasks`; `REST`, `ROOM`, books; `TABLE`, books; frame-pool, heap and run-queue locks innermost. I
found no path in the other order, in what I read. The note at `proc.rs:6` is out of date (`loan.rs:139`, `table.rs:145` lock another's `lp`). Write the order into section 4 before the chooser is cut in three.

**M11. The stop rule is loose.** 1.3 at four jobs is 2,040 s, against 1,340 reckoned (a factor of 2.0). Nothing is said for two jobs, for ONE job getting slower in steps 1 and 3, for a differing `sha256`, or for a program ended.
"No worse than today" for keys has no number.

**M12. The heap floor.** `heap_has` (`vm.rs:299-305`) is asked, then taken; several cores pass the 32 MiB floor together. Some takers still cannot refuse (section 5).

### LOW

- L1. `ASKED` lost update: one ended thread's leftovers stay until the next sweep that asks (`thread.rs:522`).
- L2. `BLOCKED*`, `FAULT_RIP`, `LAST_SYS`, `RING.path`: wrong names in reports when two programs run.
- L3. `cost.rs` sums wall time over all cores, so step 1's own figures cannot be set beside rung 11's. Say how they will be read.
- L4. `poll` may answer "hung up" without "readable" when a writer writes and closes between two looks; one call, the data is not lost.
- L5. The futex word should be one atomic load.
- L6. D l.29-30 says a task on the service core may "spin for ever". `sched.rs:3503-3510` says that has been cured and calls the rule one of latency today; `scheduler.md:2041` and `sched.rs:6115` still say deadlock. The reason for "never" has to be settled.
- L7. The third retry of the choice refuses new programs with -EAGAIN: a parallel `make` stops on that. Better than ending somebody, but say so.
- L8. The counter in D l.142 should also move when a loan is taken or given back; `on` leaves out lenders by it (`oom.rs:244`).

## 3. Placement, and the law

*Who chooses:* fork, vfork and clone stay on the maker's core (`proc.rs:110`, `thread.rs:312`); `execve` chooses once; a wake never does; nothing is moved after that (`steal_ok = false`). A bad choice is therefore kept for
the life of the program, and an idle core cannot take from a full one. For a rustc of ten minutes that matters more than for cc1.

*Six jobs on six cores:* five cores are allowed, so the render core has a program and one core has two. A key is then read by the pump on its own core (good), and waits for H2 on the core of whoever draws.

**"Last, not never": is it a reservation by another name?** In effect it is a preference. No second program waits behind a first while the render core is empty, so by the count of programs no capacity is held back. But it is
not the unmarked case the design makes it. The ruling of 2026-08-19 ended exactly a rung that DEPRIORITISED the render core and gave way when nothing else was there (`sched.rs:3511-3516`, `scheduler.md:2047-2058`: "an
ordinary member of the dispatch pool", "same key chain as any other core"). "Last" puts a rung for that core back. It also holds capacity in one case: threads of one rustc queue on their core while the render core is empty. So
"The proposal keeps to the ruling" (D l.32) is too strong. It also contradicts D l.36 ("by `pick_cpu`'s own measure"), which has no such rung. **Recommendation: use `pick_cpu` unchanged and guard the panel by priority (H2); if "last" is
wanted, ask Peter in those words.** The service core's "never" is the harder exclusion; `scheduler.md:2060` keeps it, but as a deadlock rule only (L6).

*Inversion:* a Linux task that holds `lp`, the volume or the books can be off its core only by a yield, for calls are masked. Waiters on other cores spin masked for the short locks. Section 6 of the design takes away the worst one.

## 4. Steps, and what programs are told

| step | working by itself | remarks |
|---|---|---|
| 0 | yes | add H1, M1, M4, M8 (rest). Good on one core too |
| 1 | not as safe as today without H1, M2, M3 and a number for H2 | the switch back to one core is the right net; it should be the default on a card until the figures are in |
| 2 | yes | M9 |
| 3 | yes, if every entry to ring 3 is covered | measuring at one job is right; test an entry that is left out |
| 4 | no: H3, H4, M4, M5, M6 are missing from the text | |

| question | now, step 1 | from step 2 |
|---|---|---|
| `sched_getaffinity` (so `nproc`, Rust's `available_parallelism`) | 1 (`sys2.rs:119-125`) | dispatching cores less the service core |
| `getcpu` | 0 always (`remap.rs:338`); untrue from step 1 | place among them |
| `/proc/cpuinfo`, `/proc/stat`, `/sys/devices/system/cpu/online`, cgroup files | no answer found in the layer: only `/proc/self/exe` is known (`sys2.rs:24`) | the design does not say |
| `sysconf(_SC_NPROCESSORS_ONLN)` | made in libc: musl asks the affinity; glibc reads those files first, then falls back (from general knowledge, not from this tree) | could disagree with the affinity: test it |

## 5. The code of b3c916ac5

- **Tables:** none left half grown on any path I read. Room is reserved before the change (`table.rs:604`), `refused()` undoes key, registers, FS, FP and signals (`thread.rs:327-334`), fork undoes through `give_back` (`proc.rs:106-109`).
- **Still unable to refuse,** beyond the two the commit names: `Arc::new(KillSwitch)`, the clone of the descriptors and paths (`proc.rs:76-81`), `ProcInfo` (`table.rs:698`, `:716`), `becomes_first` (`thread.rs:564`), the loan list (`loan.rs:105`).
- `PARENT_SETTID` is written before a refusal (`thread.rs:284-289`): the caller sees a thread number and -EAGAIN. LOW.
- When `keytab_set` fails, the thread is killed but its number is returned as success (`thread.rs:317-323`): a join on it waits for ever. Older than this commit. LOW.
- W1 is right on one core; on several see M1.
- **Guarded files: none touched.** The commit has `linuxabi/{ldso,mod,proc,remap,signal,tab,table,thread}.rs`, the kernel's `lib.rs`, `crates/linuxmem-host`, `scripts/kernelwall.registry`, `LEDGER.md` and the selfhost documents.

## 6. What the design leaves out

| subject | code now | on several cores |
|---|---|---|
| signals to a program with threads | taken at the end of a call | M4; a thread that only computes sees none |
| `exit_group`, siblings elsewhere | switches thrown, no interrupt sent (`table.rs:182-192`) | a sibling in ring 3 runs on to the end of its time slice, some 4 ms; acceptable, but say it |
| `execve` with threads | asks, waits (`thread.rs:545`) | M5 |
| robust futexes | list taken and ignored (`sys.rs:1505`) | a lock of a killed thread stays; as today |
| requeue / PI | requeue answered, PI -ENOSYS (`thread.rs:735`, `:748`) | requeue is under the same lock; fine |
| CLONE_VM without THREAD or VFORK | -38 (`proc.rs:126`) | fine |
| membarrier | no handler found | must stay refused, or be made real, in step 4 |
| rseq | -ENOSYS on purpose (`sys2.rs:117`) | keep it so |
| madvise(DONTNEED) against a fault elsewhere | both under `lp` | right with section 5's order: entry, flush, frame |
| mprotect of code another core runs | under `lp` | right with the flush before the call returns |

None of these but `execve` is discussed. One line each would do.

## 7. Only read, and open

- Not read or only in part: `diskwait` (whether every rest with `lp` held keeps its task, the "third way" of D l.158), `usermem` and the frame pool under load (D l.183), the heap allocator's lock as a meeting point, the input
  service and presenting path beyond priorities.
- A candidate for the third way: a kernel stack overflow in a guard page halts that task alone (`interrupts.rs:522`) and drops no lock. It falls under "a fault inside the kernel", but the machine goes on.
- Which core the `linux` verb's loop runs on, and so where the first program starts, was not followed.
- `feature(allocator_ext)` in `lib.rs:21` for `Arc::try_new`: could not be judged without a build.
- How wide the windows of H1, H3 and H4 are in practice: not known; none was reproduced.
- The log figures the design quotes (57 ms, 74 us, 120 `execve`) were not looked up. Its arithmetic is consistent. It says 2,657 s where the task given to me said 2,647 s.
