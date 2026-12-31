# Linux programs on several cores (design, version 2, not built)

Version 1 was read by two reviewers apart from each other: `REVIEW-design-linuxsmp-e00551d01.md` ("A": rows 1 to 34, H, M, L) and the other seat's `advmem2/REPORT-8.md` ("B": F1 to F8, N1 to N8). Both say yes to
steps 0 to 2 with changes, and not yet to steps 3 and 4. `advmem2/REPORT-9.md` lays the two lists side by side: 41 assumptions, 23 in both, 11 only in A, 7 only in B. Section 4 has all 41. What neither read is in section 11, with what I read of it since.
File and line are of b3c916ac5; without a directory they are in `unaos/crates/kernel/src/arch/x86_64/linuxabi/`. READ = from the code alone. RECKONED = from figures of runs. MODEL = B's program that runs every order
of the steps. Nothing here was run on several cores.

## 1. In short

* Today every Linux task runs on the core of the one that made it (`thread.rs:315`, `proc.rs:111`, `mod.rs:551`), so a build of any number of jobs has one core.
* **First spread programs, not threads.** A program moves once, at its `execve`; its threads and `vfork` children stay with it. No memory is then on two cores, and `munmap` needs no word to another core.
  cargo's jobs are programs, so most of the gain lies here. Both readers tried to break this and could not.
* Threads of one program on several cores come later, only if the figures ask for it. That needs the flush of section 6, and first a program's own lock that is not held across the disk (section 5). **What bounds the wait of a key is a question of priority, not of cores, and is the owner's** (section 3).

**What can be gained (RECKONED).** Rung 11 (kernel image built inside UnaOS, one job, one core, QEMU with KVM, 6 GB, tree 2d1b4f15a): 2,657 s, of these 801 s in calls and 98 s in page faults. If calls and faults went on one
after another and the rest divided evenly, two jobs would take 1,780 s and four 1,340. It will be less: the last crate is one rustc, and one rustc held 3.2 GB.
**`munmap`:** 2,164,693 calls in that run, 50.6 s together (`[linuxabi] cost   munmap(11) n=2164693 ms=50571`; `cost.rs:63` counts each call once, for all programs). An upper bound for the flushes of `munmap` only: breaks of
shared pages, `mprotect` and `madvise` come on top.

## 2. Which core

* **`pick_cpu`, unchanged** (`sched.rs:3547`), as decided. It leaves out the service core while another is there, and nothing else. Version 1's "render core last" is out: the ruling of 2026-08-19 removed just such a rung.
* The service core: `sched.rs:3503-3510` says its rule is one of latency since WEDGE-8; `scheduler.md:2041` and `sched.rs:6115` still say deadlock. The texts are to be made to agree by whoever has the scheduler; this design rests on neither reason.
* **When:** once, at the end of a successful `execve`: other threads gone (`kill.is_gone()`), loan back, old memory gone, `lp` let go, before the return to ring 3. **The first program too:** `run_inner` pins it to the
  verb's core (`mod.rs:551`), on the desktop a worker core (`shelltask.rs:185-195`), and it never calls `execve`, so it would never move. It is placed at its start by the same measure. The FS base that the comment there gives as the reason is set at each switch-in.
* A plain fork that never calls `execve` stays with its maker. `steal_ok` stays false: nobody else moves a Linux task.
* **What this measure does not see:** it counts the queue, not the task that runs. A core with one computing rustc reads as empty until the busy percent (250 ms) tells it apart, and one with five waiting programs as full
  (section 4, row 24). And the one placement is for life: two stay on one core beside an idle one. Step 1 measures how long that is so (computing programs on each core, once in 100 ms). Above 10 % of the run, a program with a
  core-mate moves again at the end of a call, by the same measure. Not built before the figure.
* **Needed from the scheduler (outside this branch's files):** (a) `place()`, `pick_cpu`'s answer for a task that is not to be stolen; (b) `move_current(core)`: the running task leaves its new home in its record and yields, and **the scheduler**
  pushes it to that core's queue after `switch_out` and pokes it. The requeue arm pushes to `RUN_QUEUES[cpu]`, the core it ran on (`sched.rs:6547-6556`), and `yield_now` asserts the two are the same (`:3699`): both change.
  `try_steal` is no model: it never moves a running task. (c) `try_spawn_user_preemptible`, which can refuse (`sched.rs:2753`, `:2757`, `:1951`).
* **The old core must leave the page table:** `switch_cr3_if_needed` skips the load when the address is the same, and `AS_GEN` (`memory.rs:914`) is not told of what `linuxabi` changes. The scheduler loads the kernel's table when a
  Linux task moves away and when a core goes idle after one. All of this rests on `CR4.PCIDE` being off and on nothing being mapped global (`memory.rs:863`, `:908`): a load of CR3 is a whole flush.

## 3. The need that is not settled here: how long a key or a frame may wait

`render`, `input`, `usb-pump` and `hid-pump` have the priority that Linux tasks have (`main.rs:1594-1612`, `sched.rs:2766`), and a woken task does not go before its equals (`sched.rs:3324`). Aging does not help it: those ahead age as
well (`sched.rs:1961-1974`). B's MODEL of the queue, the longest wait in ms on a core with n computing Linux tasks:

| n | all alike, as now | panel a level up | build a level down | as now, some calls masked 57 ms | panel up, the same calls |
|---|---|---|---|---|---|
| 1 / 5 / 16 | 3 / 19 / 79 | 0 / 1 / 15 | 0 / 1 / 31 | 56 / 88 / 132 | 56 / 57 / 71 |

With one busy core others could take the work; with five busy they cannot. Sound is filled by whoever plays it, at each of its writes (`audio/mixer.rs`, "who pumps"), so a player on a build's core waits as a key does. **Two things for the owner:** (a) the
order: `render`, `input` and the pumps before the build (`PRIO_HIGH`), or the build after all (`PRIO_LOW`; then a low task may hold `lp`, the volume or the heap while others wait), or neither; other programs that draw need the same order for their
frames. (b) A limit in ms for how long a Linux call may be masked: with either order that is what is left. **Built by neither this design nor this branch.** Step 1 stays off by default before that is decided.

## 4. What is right today only because there is one core

Step = where the cure belongs; it is always before the step at which the place goes wrong. A's number, B's name.

| # | place | goes wrong because | cure | step |
|---|---|---|---|---|
| 16, F1 | the sweep, `table.rs:754`; the end of a run, `mod.rs:609` | `freed` was asked before the lock and not after: memory given back twice. **Live today** | **done** (SR11137): one sweep has a program at a time and looks again | done |
| B-F | the verb's sweep, `mod.rs:558` | Ctrl-C may end it half way, when the heap had no place to keep the task by (`Whole`, `mod.rs:371`): that program's memory is lost. **Live today** | **done**: a task that cannot be kept sweeps masked, and does not rest | done |
| 17 | the sweep, `table.rs:767` | a lock that is taken was called a dead holder's; it may be another sweep's | **done**, the same mark | done |
| 1 | `oom.rs:229` | the choice is one masked step and the books stand still | section 7 | 0 |
| B-A, F5 | `oom.rs:181`, `:199`, `:214` | "nobody: you end" is answered under `REST`, the mark comes after it: two end for one page | the asker's mark in the same hold | 0 |
| 2 | `sys2.rs:89` | a forked child has not run when its number is stored in its memory | store it before the task is made | 0 |
| 3 | `vm.rs:1015` | one word for the signal of a fault | a word in each process | 0 |
| 4, B-E, N4 | `fd.rs:237` | a waiter may be ended with `lp` held: after 30 s, **and at once when it got no park slot** (kernel heap empty) | section 8 | 0 |
| 5 | `cow.rs:219`, `:228` | a shared frame goes back before the entry leads elsewhere | entry, flush, then the frame | 0 |
| 6 | `thread.rs:313` | a thread is not switched in before its key is known | the key made first, by a number taken before the spawn | 0 |
| B-C | `thread.rs:316` | `t.task` is stored after the start: with 0 there the thread's first `exit` ends the whole process (`:402`) | stored before the start | 0 |
| B-D | `slots.rs:62-79` | a place's key is seen before its value | value first, then the key; or the task starts after both | 0 |
| 18, H3, F2 | `thread.rs:399` | two last threads each see the other: nobody ends the process, a good rustc is told as killed | look and mark in one hold of the thread table | 0 |
| 20, M4, F3 | `signal.rs:322` | one signal runs two handlers | look again in the hold that takes it | 0 |
| 27 | `thread.rs:522`, `:550` | `ASKED` is reckoned, then stored: a mark is lost and places stay taken | `swap` before the look | 0 |
| 24, M8 | `callloop.rs:94` | a blocked call polls: its yield lets the other run. On another core it keeps its own 100 % busy | a rest of 1 ms after 8 turns without an answer | 0 |
| 23, M12 | `vm.rs:299` | the heap is asked, then taken: several pass the 32 MiB floor together | the floor counts what is asked for and not yet taken, one atomic | 0 |
| 28, 29, 30 | `callloop.rs:89`; `mod.rs:839`; `calls.rs:23` | one blocked call, last fault, path under way for the session | fields of the process | 0 |
| - | `mod.rs:196` fork registers | locked without masking; its callers are masked | mask it | 0 |
| B-B | the first program, `mod.rs:549` | pinned to the verb's core | section 2 | 1 |
| 25, M2 | `sched.rs:6547`, `:3699` | who yields is queued where it yielded | section 2 | 1 |
| 11 | `sched.rs:6440` | same address, same table | section 2 | 1 |
| 15 | `mod.rs:147`, `fpu.rs:78`, `sched.rs:6517` | FS base, floating point, kernel stack follow | none: set at each switch-in, saved before the task is queued (READ, both) | - |
| 19, H4 | `thread.rs:411`, `fpu.rs:104`; process `sched.rs:3758` | a key is free before its last registers are saved: the next owner gets them | the leaving task drops `LIVE_KEY` before its key goes, a process before `left` is set. By threads from step 4, by a process from step 1, very narrow | 1 |
| 26, M3, F8 | `stackguard.rs:87` from `sched.rs:2754` | **each new task interrupts every core** and waits 2 ms, then an NMI | stacks kept with their guard and used again; counted in step 1. Needs the scheduler's owner | 1 |
| 13 | `cow.rs:39`, `holders.rs:77` | count and books in two steps; one lock for all cores | none first: off by the pages under way, `measure` sets it right. Step 1 measures the wait | - |
| 31, L3 | `cost.rs:63` | wall time of calls is time of the core | the line names the cores in use; sums are compared only at one core | 1 |
| 32, L4 | `sys.rs:967`, `sys3.rs:121` | a pipe changes between two looks of `poll`: "hung up" without "readable", and who closes on that never reads the rest | ask for writers first, then for bytes | 1 |
| 12 | `sys2.rs:118`, `remap.rs:338` | one processor is told | section 9 | 2 |
| 7 | `cow.rs:173`, `vm.rs:597-740`, `space.rs:524` | an entry is read, changed, written; the dirty bit set between is lost | exchange, `fetch_and`, `fetch_or` | 3 |
| 8, 34 | `vm.rs:617`, `:696`, `:1027`, `:1143`; `cow.rs:22`, `:184`, `:191`, `:229`; `space.rs:180`, `:229`, `:298`, `:646`; `remap.rs:165`, `:174`; `signal.rs:315`; the loader's | this core's flush reaches every thread | section 6 | 3 |
| 14, F4 | `space.rs` free paths | nobody walks a table that is given back | the list of section 6 | 3 |
| 22, M6 | `vm.rs:985` | a page brought in replaces the kernel's identity entry, which may be remembered | flush across cores when the entry was present | 3 |
| 9 | `vm.rs:958` | who holds `lp` at a fault is on this core | section 5, and a rest of 1 ms after 8 turns | 3 |
| 10 | `space.rs:534` | what a call read does not change under it | each value read once; the list of double reads is step 3's first work | 3 |
| 33, L5 | `thread.rs:662` | a futex word read byte by byte | one atomic load | 3 |
| 21, M5 | `thread.rs:65`, `:411`, `:545` | `exited` counts as gone while it still runs in the kernel on the old table | `execve` waits for `kill.is_gone()`; tables by the list | 3 |

| B-G | `vm.rs:617` | a page leaves the books before the flush | none: it is in no pool for that moment, so nobody has it | - |

**Stays as it is, looked at by one or both:** futex check, queue and wake (under the owner's `lp`); `clear_tid_wake`; two threads in `wait4`; a `vfork` child faster than its lender's wait (`loan.rs:102`);
`leads_nowhere` (the borrower's tasks are gone); kept file pages, loaders, file locks, names.

**The order of the locks** (READ; no path against it was found): borrower's `lp`, lender's `lp`; maker's `lp`, its plain fork's; `lp`, process table; `REST`, process table, `tasks`; `REST`, `ROOM`, books; process table,
books; frame pool, kernel heap and run queues last. The note at `proc.rs:6` is out of date. Asking for memory holds `lp` and in a loan the lender's too (`cow_wait`, `populate_or`): so whoever holds `REST` never asks for an `lp` (F7).

## 5. What a program's own lock may be held across

Seen in boots, `lp` held: 1,201 ms (a `writev` of 64 MiB), 1,136 ms (in the leg of the refused forks), 635 and 340 ms (a sweep giving back an ended program), 115 ms (a fault, waiting for the frame pool). These are not the process table's:
the log names a lock by where it is made. In steps 1 and 2 who waits is on the holder's own core and the holder gives it up. **In step 4 they stop the program's other threads for up to 1.2 s, and all its calls and
faults go one after another:** for one rustc only its time in ring 3 would gain. So before threads spread, `lp` is held for a look or a change, never across a disk or a rest:
* **read and write:** the open file is taken out by reference under `lp`; each piece is copied under `lp`; the disk is asked without it.
* **a fault with a file read:** note the page as coming, let go, read, take `lp`, look again that the same mapping is there, enter it. A second fault on that page waits for the note.
* **fork, `munmap`, `mprotect`:** in pieces of 256 pages as now; `lp` stays held, for the space is half changed. This is the wait that is left, and step 3 measures it.
* **the sweep:** nobody waits for a dead program. Memory and files are taken out under the lock and given back without it, so that the sweeper's own call is not 635 ms late: at most 4,096 pages for each turn.

## 6. The flush, for threads on several cores

**The trap.** Linux calls run masked, and a core that spins for a lock answers no interrupt; a flush that waits for every core would wait for the longest masked stretch. **The way out:** only a core in ring 3 can use a
program's translations, as the kernel reads user memory by its own walk (`space.rs:534`). A core in the kernel only has to flush before it goes back. MODEL: holds in all 862 states; with two steps swapped a freed page is read.

* Each memory has a generation; a loan's is its lender's. **Each core has three words:** U, the memory it is in ring 3 of, or none; T, the memory whose page table is loaded (a borrower's counts as its lender's), written at each
  load, the scheduler's and idle's too; G, the generation of its last flush. U and T name the memory, not the address of its top table.
* **Into ring 3, masked:** write U; then read the generation; if newer than G, load the table and store in G **the value read before the load**. Into the kernel by a call or a fault, and at a switch: clear U.
  A timer's or a device's interrupt leaves U: the answer comes when the handler is done, or by the interrupt sent.
* **The sender,** with `lp` and no spinning lock: change the entries, raise the generation, read every U, interrupt those cores alone, wait until each has flushed or cleared U. Its own U is clear, so two senders never wait
  for each other. Only then are the frames anyone's.
* **All ways in and out of ring 3 must keep U; one forgotten is silent corruption.** READ, by every `iretq`, `sysretq` and handler in `arch/x86_64`: the two first entries (`sched.rs:2593`, `:2674`); the call stub in and out (`syscall.rs:2172`, `:2230`;
  a signal's handler is entered by it too); page fault and the other faults (`interrupts.rs:366-375`); the timer, when it switches (`sched.rs:5514-5545`). Device interrupts, the IPI and the NMI leave U. One function in, one out; a debug build stops when a call or fault comes in with U clear. Step 3's test leaves one out on purpose and must be red.
* **No answer** (a long handler, a virtual CPU not running): after 2 ms an NMI, whose handler flushes and answers. After 1 s without an answer the program is ended and its frames are kept out of use: never given on. Longest wait and NMIs are counted.
* **Page tables wait longer,** for a core in the kernel with T set may walk one unasked. A table's frame goes on a list until each core whose T names that memory has flushed or left. It stays counted in the program's books (`books.tables`);
  it is not called free, and **the chooser does not wait for it** as for memory that is coming. `execve` and the end use the same list: a thread that has `exited` may still have the table loaded.

| who | flush across cores |
|---|---|
| `munmap`, `mprotect`, `madvise`, `mremap` | once for each 256 pages as now; none when no entry was there. `madvise(DONTNEED)`: entry, flush, frame |
| a fault that brings a page | none, but one where the kernel's identity entry was present (row 22) |
| copy-on-write, broken | one for each page copied |
| `fork` of a program with threads | one at each rest and one at the end, before the child runs |
| write-back of a mapped file | one, after the dirty bits are cleared and before the bytes are read |

**Cost (B, RECKONED):** if every `munmap` finds all other threads in ring 3, 74 us a flush (one was seen in a guest): 160, 173, 186 s for the sender at 2, 4, 6 cores of one program, and 22, 65, 108 s for those interrupted. That is 6 to 7 % of the
one-job time and 12 to 14 % of four jobs'. On metal 11 to 15 s, supposed. Putting the flush off beyond the call's end is not proposed: the address could be mapped anew while another core remembers the old page.

**Also in step 4:** `exit_group` and a kill reach a sibling in ring 3 at its next tick, 4 ms at most. membarrier stays refused; rseq stays -ENOSYS; robust futex lists stay ignored, as today.

## 7. The choice of who ends, not masked for its whole length

Today `choose` holds `REST` masked for all of it: 0.18 ms at 12 programs, 4.3 at 100, 72 at 1,000 in the worst shape. Marking adds 7 ms at 1,000.
1. **Under `REST`:** is memory coming, or a choice under way: wait. Else note "under way, by this task", take the list, what is remembered, and a copy of the books (540 KB, room made once; 50 to 100 us, RECKONED).
   **The books alone are not enough:** `choice.rs` also reads each program's `unit`, `above`, `pgid`, table count and loan as it goes, some of them again for each question (`gives`). Two answers to one question would then differ. They are copied too, once for each program.
2. **Interrupts open, nothing spinning held** (the asker's `lp` is): the choice, from the copy alone. The task is kept; without a park slot it chooses masked as today, for else it could be ended with "under way" set.
   **At equal priority 72 ms become 0.4 s beside 5 others and 3.7 s beside 50** (B). So the chooser runs one level above the Linux tasks until it is done; needs the scheduler's `current_level`. Who waits goes on waiting while a choice is under way, beyond its 30 s.
3. **Under `REST` again:** is memory coming now, or the page to be had: then nobody. Else each chosen one is looked at: same process (`born`), alive, not ending; **one that ended, or began or left a group, node or loan, is left out, and the rest stands
   if it still gives 128 MB by the books of now.** (Version 1 said this in one place and "again" in another; this is the rule.) The table's counter only says whether anybody came since the list was taken: if so, children of the chosen are looked for and marked too.
   Marks, memory of the choice and the asker's own end ("nobody: you") are set in this hold; "under way" is cleared.
4. If the rest does not give enough: once more from 1, counted for the choice, not for each asker. After the third, new programs get -EAGAIN until one stands. A parallel `make` stops on that; better than ending somebody.
`forget()` at a run's end waits for a choice under way, at most as long as one takes, and clears it. **The promise anew:** at most one choice at a time; who asks meanwhile waits and chooses nobody; marks are set in one step after a look. Given up: the
sizes compared are as old as the choice took. Tests red first, with a hook between 2 and 3: a chosen one ends; it forks; memory comes back; a second asker; a new program each time. The nine tables of `VICTIM-RULE.md` again, no cell moved.

## 8. A task that dies with a lock

Three ways are known: ended after 30 s of waiting (SR11127); **ended while waiting without a park slot** (N4: `fd::lk` yields whether `kept()` got one or not, and it gets none when the kernel heap is empty, just when programs are ended);
a fault or a stack overflow inside the kernel. Cure for the first two: a slot for each Linux task is taken when it is made, where a refusal is only a failed fork; `lk` keeps the task as long as it waits and names the holder every 10 s
(a build's longest hold seen is 1.2 s, so 10 s is no noise). For the third SR11125's cure stays.

## 9. What a program is told

* `sched_getaffinity` is the one source. The layer has no `/proc/cpuinfo`, `/proc/stat` or `/sys`; they stay absent, or agree. That glibc then falls back to the affinity is from general knowledge: tested in step 2.
* **The number is sized from memory first:** the lesser of the cores `pick_cpu` may use and the room for Linux programs at the run's start divided by 3.2 GB, what the largest rustc held; at least one. A guest of 6 GB has room for 5.0 GB: **one**.
  Told five there, cargo would start five and the choice of who ends would do the rest. More jobs by hand with `cargo -j`.
* `getcpu` gives the place among the cores used, modulo the number told, so that it is always in the mask. `sched_setaffinity` goes on answering 0 and doing nothing. Until step 2 all say one.

## 10. Steps, each a working system

| step | what | boot, and what to measure |
|---|---|---|
| 0 | the rows marked 0; host tests red first, a hook between the two steps of each | rungs 8 and 11 at one job: same bytes, not slower than by 3 %; a choice masked for under 0.5 ms in the four shapes, on the host |
| 1 | placing and moving; one processor still told; an option, off by default until section 3 is decided | jobs by hand 1, 2, 4. **First figure: the wait for `lp`**, then for the books and the volume |
| 2 | the number of section 9 told | the same, by cargo's own number |
| 3 | section 5, then words, generations, lists; threads still together | flushes sent by section 6: **0** (stack guards have a counter of their own); cost of the way itself at one job |
| 4 | threads spread, an option | a test that maps, writes and unmaps on four threads and looks for another's bytes; then 1, 2, 4 jobs |

**Measured each time:** wall time and `sha256` of the image; calls, faults, `munmap` and how many of them had another thread in ring 3 (the figure that decides on step 4); pages copied; interrupts sent, by cause; the most
memory held at once and who was ended; the longest gap of the input pump and of the frames.

**Stop, and no next step:** a differing `sha256`; anybody ended; one job slower by more than 3 % than before the step; two jobs under 1.25 times or four under 1.6 times as fast as one (1.5 and 2.0 are the most by section 1: then the
disk or a lock bounds it, and that comes first); a key's gap above the number of section 3. Until there is one: above the longest gap at one job on the same tree.

## 11. What neither reader read, and what is not known

**Read by me since (READ, not reviewed by anyone):**
* `diskwait`: `breathe` and `Wait::again` do not give up the core without a park slot; `fd::lk` does (section 8). A nested `kept` changes nothing: the outer one stays.
* `usermem`: each grant is reckoned and noted in one hold of `BUDGET`, so its bound holds for several askers. What is drawn of a grant is noted outside it (`draw`): a room asked for just then is wrong by the pages under way.
* `frames.rs`: one masked lock for all cores, no call out under it. A page is found by a map of the granules with room, 1,024 words at most. Native programs meet there already.
* `allocator.rs`: one masked lock, first fit over the free list: its hold grows with how broken the heap is. Step 1 measures it beside the books.
* `holders.rs`, `choice.rs`, line by line: one hold for each question, and a `sweep` over all sets inside one, once in 1,024 refusals. Nothing in them counts on one core but what sections 4 and 7 say.
* **The volume:** `MOUNT` is waited for by a spin, masked for a Linux call (`fs/unafs.rs:926`); only the render task's wait has a bound. So two jobs on two cores that read files spend each other's disk time masked. That adds to the masked stretch of section 3
  and may be what bounds step 1. Step 1 measures it first after `lp`.

**Still unread:** the disk drivers with two askers (`drivers/block.rs` claims, `ahci`, `nvme`); from key to pixel, the locks a presenter takes (`video/wm.rs`); the serial line's longest masked wait; the `ldso_core` crate; what cargo, rustc and glibc do with the
number told. The first two before step 1 is built, for they bear on its figures; the others before step 2.

**Not known:** how often a `munmap` of rustc finds another of its threads in ring 3; what a flush costs on bare metal; how much of the 801 s was the disk; why one fault waited 115 ms inside the frame pool, probably the host finding a guest's page. aarch64 has no Linux programs; nothing here touches it.
