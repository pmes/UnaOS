# Linux programs on several cores (design, version 4, not built)

Version 1 was read by two reviewers apart from each other: `REVIEW-design-linuxsmp-e00551d01.md` ("A": rows 1 to 34, H, M, L) and the other seat's `advmem2/REPORT-8.md` ("B": F1 to F8, N1 to N8). Both say yes to
steps 0 to 2 with changes, and not yet to steps 3 and 4. `advmem2/REPORT-9.md` lays the two lists side by side: 41 assumptions, 23 in both, 11 only in A, 7 only in B. Section 4 has all 41. What neither read is in section 11, with what I read of it since.
B read version 2 as well (`advmem2/REPORT-10.md`): 33 of the 41 cures sound, 5 not sound as worded (rows 1, 4, B-E, 8, 34), 3 rightly left alone. Step 0: with changes. Step 1: with changes, after the owner's answer to section 3. Step 2: as written.
Step 3: with changes. Step 4: not yet. **New in version 3:** sections 5, 7 and 8 rewritten, the words of section 6, who answers the open sentences (12), and memory for each job (13). A has not read version 2 or 3.
B read version 3 (`advmem2/REPORT-11.md`): step 0 build, with one addition; step 1 NOT YET; step 2 after it; step 3 one line missing; step 4 waits. **New in version 4:** how a waiter knows that a holder's task is gone (8), G set to 0 (6), which pairs of jobs and memory count (10), what
section 13 cannot promise, and the sentences B found open (12). Nobody has read version 4. **Step 1 is not to be built from this text:** the rows for the volume come in a text of their own, after the storage round, and the order of section 3 is the owner's.
File and line are of b3c916ac5; without a directory they are in `unaos/crates/kernel/src/arch/x86_64/linuxabi/`. READ = from the code alone. RECKONED = from figures of runs. MODEL = B's program that runs every order
of the steps. Nothing here was run on several cores.

## 1. In short

* Today every Linux task runs on the core of the one that made it (`thread.rs:315`, `proc.rs:111`, `mod.rs:551`), so a build of any number of jobs has one core.
* **First spread programs, not threads.** A program moves once, at its `execve`; its threads and `vfork` children stay with it. No memory is then on two cores, and `munmap` needs no word to another core.
  cargo's jobs are programs, so most of the gain lies here. Both readers tried to break this and could not.
* Threads of one program on several cores come later, only if the figures ask for it. That needs the flush of section 6, and first a program's own lock that is not held across the disk (section 5). **What bounds the wait of a key is a question of priority, not of cores, and is the owner's** (section 3).

**What can be gained (RECKONED).** Rung 11 (kernel image built inside UnaOS, one job, one core, QEMU with KVM, 6 GB, tree 2d1b4f15a): 2,657 s, of these 801 s in calls and 98 s in page faults. (The run's line, which has all three: `[linuxabi] cost what=kernel-image total_ms=2656976 faults=8519644:98366ms … calls=4720984:800834ms`. The same
run also says `ms=2647733` and `wall_s=2647`: that is the program from its start to its exit, ten seconds less than the span of the cost line. Both are right; section 1 reckons with the span its parts belong to.) If calls and faults went on one
after another and the rest divided evenly, two jobs would take 1,780 s and four 1,340. It will be less: the last crate is one rustc.
**In a guest of 6 GB the gain is ZERO.** One rustc held 3.2 GB and there is room for 5.0 GB, so section 9 tells cargo one job, and steps 1 and 2 measure one job against one. Two such jobs need about 8 GB: 6.4 GB for them, of 6.9 GB of room (B, on paper), so 0.5 GB is left for cargo and the kept pages, and on a machine whose
firmware keeps some for itself it is one job. **To be measured, not promised.** Four need about 15 GB; on 16 GB they have some 1.6 GB over (B, on paper). That holds for step 1's jobs by
hand too: on less, somebody is ended and the stop rule ends the work. **So what first buys a build anything on a small machine is less memory for each job, not a second core: section 13.** Its questions can be measured now, on one core.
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
  pushes it to that core's queue after `switch_out` and pokes it. **That push must be able to refuse:** nobody has asked for room in the other core's queue, or among its sleepers. It asks there first, and on a no the task stays where it is. The requeue arm pushes to `RUN_QUEUES[cpu]`, the core it ran on (`sched.rs:6547-6556`), and `yield_now` asserts the two are the same (`:3699`): both change.
  `try_steal` is no model: it never moves a running task. (c) `try_spawn_user_preemptible`, which can refuse (`sched.rs:2753`, `:2757`, `:1951`): written, `try-spawn.patch` version 2, not applied. It leaves the start of native tasks as it is; the room it asks for in the queues is best effort, for native tasks use the same.
  (d) **a task's number before the task starts** (rows 6, B-C, B-D): either the number is taken first and handed to the spawn, or the spawn makes the task and a second call queues it. Today it is the spawn's answer, and on another core the task
  may have run by then. The second form is better: all that is keyed by the number is stored between the two, and a refusal comes before anything is stored.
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
| 16, F1 | the sweep, `table.rs:754`; the end of a run, `mod.rs:609` | `freed` was asked before the lock and not after: memory given back twice. **Live today** | **done** (SR11137, SR11151): one sweep has a program at a time and looks again; the mark is a lock with an owner; the end of a run and the Log Out take it too | done |
| B-F | the verb's sweep, `mod.rs:558` | Ctrl-C may end it half way, when the heap had no place to keep the task by (`Whole`, `mod.rs:371`): that program's memory is lost. **Live today** | **done** (SR11151): a run does not start without a place to be kept by; the masked sweep is gone | done |
| 17 | the sweep, `table.rs:767` | a lock that is taken was called a dead holder's; it may be another sweep's | **done**, the same mark | done |
| 1 | `oom.rs:229` | the choice is one masked step and the books stand still | section 7: a copy of all it reads, a note with an owner, and a look again that asks for what the choice itself reckoned | 0 |
| B-A, F5 | `oom.rs:181`, `:199`, `:214` | "nobody: you end" is answered under `REST`, the mark comes after it: two end for one page | the asker's mark in the same hold | 0 |
| 2 | `sys2.rs:89` | a forked child has not run when its number is stored in its memory | store it before the task is made | 0 |
| 3 | `vm.rs:1015` | one word for the signal of a fault | a word in each process | 0 |
| 4, B-E, N4 | `fd.rs:237` | a waiter may be ended with `lp` held: after 30 s, **and at once when it got no park slot** (every slot in use, 64 at the least, **and** the heap gives no block) | the second half is **done** (SR11152): each Linux task has a slot promised. The first: section 8 | 0 |
| 5 | `cow.rs:219`, `:228` | a shared frame goes back before the entry leads elsewhere | entry, flush, then the frame | 0 |
| 6 | `thread.rs:313` | a thread is not switched in before its key is known | the key made first, by a number known before the start: section 2 (d) | 0 |
| B-C | `thread.rs:316` | `t.task` is stored after the start: with 0 there the thread's first `exit` ends the whole process (`:402`) | stored before the start: section 2 (d) | 0 |
| B-D | `slots.rs:62-79` | a place's key is seen before its value | the task starts after both: section 2 (d). ("Value first" cannot be built: taking the key is what claims the place) | 0 |
| 18, H3, F2 | `thread.rs:399` | two last threads each see the other: nobody ends the process, a good rustc is told as killed | look and mark in one hold of the thread table | 0 |
| 20, M4, F3 | `signal.rs:322` | one signal runs two handlers | look again in the hold that takes it | 0 |
| 27 | `thread.rs:522`, `:550` | `ASKED` is reckoned, then stored: a mark is lost and places stay taken | `swap` before the look | 0 |
| 24, M8 | `callloop.rs:94` | a blocked call polls: its yield lets the other run. On another core it keeps its own 100 % busy | a rest of 1 ms after 8 turns without an answer | 0 |
| 23, M12 | `vm.rs:299` | the heap is asked, then taken: several pass the 32 MiB floor together | the floor counts what is asked for and not yet taken, one atomic; an ask is taken off again in the call that made it, by a guard's drop, whether it got the memory or not | 0 |
| 28, 29, 30 | `callloop.rs:89`; `mod.rs:839`; `calls.rs:23` | one blocked call, last fault, path under way for the session | fields of the process | 0 |
| - | `mod.rs:196` fork registers | locked without masking; its callers are masked | mask it | 0 |
| B-B | the first program, `mod.rs:549` | pinned to the verb's core | section 2 | 1 |
| 25, M2 | `sched.rs:6547`, `:3699` | who yields is queued where it yielded | section 2 | 1 |
| 11 | `sched.rs:6440` | same address, same table | section 2 | 1 |
| 15 | `mod.rs:147`, `fpu.rs:78`, `sched.rs:6517` | FS base, floating point, kernel stack follow | none: set at each switch-in, saved before the task is queued (READ, both) | - |
| 19, H4 | `thread.rs:411`, `fpu.rs:104`; process `sched.rs:3758` | a key is free before its last registers are saved: the next owner gets them | the leaving task drops `LIVE_KEY` before its key goes, a process before `left` is set; **and the registers are scrubbed at that moment**, for `switch_out` returns early without a `LIVE_KEY` (`fpu.rs:105`). By threads from step 4, by a process from step 1, very narrow | 1 |
| 26, M3, F8 | `stackguard.rs:87` from `sched.rs:2754` | **each new task interrupts every core** and waits 2 ms, then an NMI | stacks kept with their guard and used again; counted in step 1. Needs the scheduler's owner | 1 |
| 13 | `cow.rs:39`, `holders.rs:77` | count and books in two steps; one lock for all cores | none first: off by the pages under way, `measure` sets it right. Step 1 measures the wait | - |
| 31, L3 | `cost.rs:63` | wall time of calls is time of the core | the line names the cores in use; sums are compared only at one core | 1 |
| 32, L4 | `sys.rs:967`, `sys3.rs:121` | a pipe changes between two looks of `poll`: "hung up" without "readable", and who closes on that never reads the rest | ask for writers first, then for bytes | 1 |
| 12 | `sys2.rs:118`, `remap.rs:338` | one processor is told | section 9 | 2 |
| 7 | `cow.rs:173`, `vm.rs:597-740`, `space.rs:524` | an entry is read, changed, written; the dirty bit set between is lost | exchange, `fetch_and`, `fetch_or` | 3 |
| 8, 34 | `vm.rs:617`, `:696`, `:1027`, `:1143`; `cow.rs:22`, `:184`, `:191`, `:229`; `space.rs:180`, `:229`, `:298`, `:646`; `remap.rs:165`, `:174`; `signal.rs:315`; the loader's | this core's flush reaches every thread | section 6, with U by an exchange and G set at each load of a table | 3 |
| 14, F4 | `space.rs` free paths | nobody walks a table that is given back | the list of section 6 | 3 |
| 22, M6 | `vm.rs:985` | a page brought in replaces the kernel's identity entry, which may be remembered | flush across cores when the entry was present | 3 |
| 9 | `vm.rs:958` | who holds `lp` at a fault is on this core | section 5, and a rest of 1 ms after 8 turns | 3 |
| 10 | `space.rs:534` | what a call read does not change under it | each value read once. The list of double reads does not exist yet; making it is step 3's first work | 3 |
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

**A wait for the disk is never made with `lp`.** (Version 2 said "`munmap` keeps `lp`" and "never across a disk", and both cannot be: `munmap` writes changed pages of a mapped file home first.) Every place that waits for a disk with `lp` today, READ:

| place | from step 3 on |
|---|---|
| `read`, `write` and their kin (`sys.rs`) | the open file is taken out by reference; the disk is asked without `lp`; each piece is copied under it. **The place in the file is kept by the turn, as now** (`sys.rs:615`): who reads without an offset has the turn from the look at the place until it is stored, so two threads get different pieces |
| a fault or a kernel's touch that reads a file's page (`populate`, `fault_in`), `MAP_POPULATE`, fork's filling of shared pages (`cow.rs:148`) | note the page as coming, let go, read, take `lp`, look again that the same mapping is there, enter it. A second fault on that page waits for the note |
| `munmap` (`vm.rs:763`), `mremap`, a `MAP_FIXED` over a mapping, `madvise(DONTNEED)` (`:1254`) | two parts. **First, without the change:** as `msync`, below. **Then under `lp`, no disk:** in pieces of 256 pages the entries are taken out. A page written to again in between is written by this call once more; the second time its entry is made read-only first, so there is no third |
| `msync` (`:1276`), `fsync` (the pages of that file) | under `lp`: up to 256 changed pages are listed, their dirty bits cleared, each frame held, the file by reference; flush. Without `lp`: written. Under `lp`: what did not reach the disk is marked dirty again |
| `open`, `stat` and the other calls with a path | the path is walked without `lp`; only the entry into the table of open files is under it |
| `execve` and the loader | the file is read before the point of no return, when other threads may still run: without `lp`. After it there is no other thread, and `lp` is nobody's hindrance. `dlopen` is `mmap` and faults: above |

**What keeps `lp`, and no disk with it:** the change itself in `fork`, `munmap`, `mprotect`, in pieces of 256 pages as now, for the space is half changed. This is the wait that is left, and step 3 measures it.
**In a loan both locks are held** as today, and by a chooser too (section 7): that is allowed, because what is done under them has a bound and asks no disk.
**The sweep:** nobody waits for a dead program. Memory and files are taken out under the lock and given back without it, so that the sweeper's own call is not 635 ms late: at most 4,096 pages for each turn.

## 6. The flush, for threads on several cores

**The trap.** Linux calls run masked, and a core that spins for a lock answers no interrupt; a flush that waits for every core would wait for the longest masked stretch. **The way out:** only a core in ring 3 can use a
program's translations, as the kernel reads user memory by its own walk (`space.rs:534`). A core in the kernel only has to flush before it goes back. MODEL: with the words below no bad state is found; with two steps swapped, U by a plain store, or G kept over a change of memory, a freed page is read.

* Each memory has a generation that only grows, and a number that is never used again; a loan's are its lender's. **Each core has three words:** U, the memory it is in ring 3 of, or none; T, the memories whose page tables it may walk (a borrower's counts as its
  lender's); G, the generation up to which it has flushed **the memory in T**. U and T name the memory, not the address of its top table.
* **At each load of a table,** the scheduler's and idle's too, and also when it is the same memory's: read that memory's generation; **set G to 0**; put the new name into T **beside the old one**; load; store the value read before into G; only then take the old name out of T. So G is
  never one memory's number used for another (from memory A at 900 back to B at 7, "7 is not newer than 900" would skip a flush that is due). And while T has two names G is 0, "has flushed nothing": else another core that has unhooked a table of B, now at 7, asks this one, reads A's 900 as "at least 7" and gives the frame away while it is walked (B's MODEL finds this
  without the line and nothing with it).
* **Into ring 3, masked:** write U **with an exchange (`xchg`), not a plain store**: a plain store may still be in the core's buffer when the next line reads, the sender then sees no U and gives the page away. Then read the generation; if newer than G, load the table as above. Into the kernel by a call or a fault, and at a switch: clear U.
  A timer's or a device's interrupt leaves U: the answer comes when the handler is done, or by the interrupt sent.
* **The sender,** with `lp` and no spinning lock: change the entries, raise the generation (a locked add, so it is seen before what follows is read), read every U, interrupt those cores alone, wait until each has flushed or cleared U. Its own U is clear, so two senders never wait
  for each other. Only then are the frames anyone's.
* **All ways in and out of ring 3 must keep U; one forgotten is silent corruption.** READ, by every `iretq`, `sysretq` and handler in `arch/x86_64`: the two first entries (`sched.rs:2593`, `:2674`); the call stub in and out (`syscall.rs:2172`, `:2230`;
  a signal's handler is entered by it too); page fault and the other faults (`interrupts.rs:366-375`); the timer, when it switches (`sched.rs:5514-5545`). Device interrupts, the IPI and the NMI leave U. One function in, one out; a debug build stops when a call or a fault **from ring 3** (the saved CS says so) comes in with U clear; an NMI and a fault inside the kernel find it clear rightly. Step 3's test leaves one out on purpose and must be red.
* **No answer** (a long handler, a virtual CPU not running): after 2 ms an NMI, whose handler flushes and answers. After 1 s without an answer the program is ended and its frames are kept out of use: never given on. Longest wait and NMIs are counted.
* **Page tables wait longer,** for a core in the kernel with T set may walk one unasked. A table's frame goes on a list, with the generation raised when it was unhooked, until each core either has not that memory in T or has a G **of at least that number**: a flush from before the unhooking does not count. It stays counted in the program's books (`books.tables`);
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
**The note "a choice is under way" is a lock with an owner,** taken only by trying, as the mark of a sweep is since SR11151 (`table.rs`, `swept`): when its task dies in the kernel, the mark does not outlive it. It must not rest on the list of held locks (`sync`'s registry), which may be off or full: the mark is a `tab::Sole` as `swept` is since SR11159, which looks whether its owner still has a slot. No word is left standing that
nobody clears. **The room the choice works in belongs to who has the note.** Today `pick` runs wholly inside the masked lock of `ROOM`; so opened interrupts alone would have opened nothing.
1. **Under `REST`:** is memory coming, or the note taken: wait. Else take it, and copy all that the choice reads: the books (540 KB, room made once; 50 to 100 us, RECKONED), what is remembered, and once for each program `is_live`, `is_ending`, `born`, `maker`, `stands_behind`
   (`oom.rs`), `unit` (`choice.rs:114`), `above` (`:125`, `:131`), `pgid` (`:143`), the loan (`:237`) and the count of tables (`:238`). The last two are read again for each question today, and two answers to one question could differ.
2. **Interrupts open, nothing that is spun for held** (the asker's `lp` is, in a loan both): the choice, from the copy alone. The task is kept; it always gets a slot (SR11152), so the masked way of version 2 is out.
   **At equal priority 72 ms become 0.4 s beside 5 others and 3.7 s beside 50** (B). So the chooser runs one level above the Linux tasks until it is done; needs the scheduler's `current_level`. **Not above the panel:** if the panel stays equal to the Linux tasks (section 3), the two are equal for that time, and that is meant. If the panel is raised too, both take turns of 4 ms. Who waits goes on waiting while a choice is
   under way: the clock of its 30 s stands still meanwhile and goes on after it, it does not begin anew.
3. **Under `REST` again:** is memory coming now, or the page to be had: then nobody. Else each chosen one is looked at: same process (`born`), alive, not ending; one that ended, or began or left a group, node or loan, is left out. **The rest stands if by the books of now it still gives the lesser
   of 128 MB and what the choice reckoned for all of it.** (Version 2 asked for 128 MB always. The rule may rightly choose less: the largest copy of the first program "however small", the largest group, a branch below 128 MB. With 300 programs of 1 MB each try would have failed, and
   nobody would have ended.) Where nobody was left out and nobody gave memory back, it stands without that reckoning. The table's counter only says whether anybody came since the list was taken: if so, children of the chosen are looked for and marked too.
   Marks, memory of the choice and the asker's own end ("nobody: you") are set in this hold; then the note is given back.
4. If the rest does not stand: once more from 1, by the same task, three times in all. After that the fourth is made as today, masked and in one step, so that it always ends: 72 ms at 1,000 programs in the worst shape, and counted. (Version 2 refused new programs "until one stands" and did not
   say who tries again when no asker is left. Nobody has to: an asker tries only for itself.)
`forget()` at a run's end tries for the note and waits while another has it, at most as long as one choice takes, and clears what is remembered. **The promise anew:** at most one choice at a time; who asks meanwhile waits and chooses nobody; marks are set in one step after a look. Given up: the
sizes compared are as old as the choice took. Tests red first, with a hook between 2 and 3: a chosen one ends; it forks; memory comes back; a second asker; a new program each time (it ends in the fourth try); **300 programs of 1 MB; the chooser dies between 1 and 3**. The nine tables of
`VICTIM-RULE.md` again, no cell moved.

## 8. A task that dies with a lock

Three ways are known: ended after 30 s of waiting (SR11127); ended while waiting without a park slot (N4); a fault or a stack overflow inside the kernel.
* **The second is closed** (SR11152). Version 2 wanted a slot standing for each Linux task. Built so, **no Linux task could ever have been ended**: to have a slot means to be in a scope, an inner scope then gets nothing, nobody's end clears its mark "do not end me", and the scheduler ends nobody
  who has it (`block.rs:5676`, `:6083`, `sched.rs:6544`). What is built instead is a **count**: as many slots as there are Linux tasks are promised to them, other tasks cannot take the last ones, and a task whose slot cannot be promised is not made (-EAGAIN). No slot is anyone's while he does not
  wait; opening and closing a scope are as before.
* **The first, step 0:** `lk` keeps the task as long as it waits and names the holder every 10 s (a build's longest hold seen is 1.2 s, so 10 s is no noise). Only when the holder's task is no longer there may the waiter be ended, as now after 30 s.
  **How the waiter knows:** the lock's word holds the number of the task that has it, written by who takes it and cleared before it is let go. The record of who is alive is the scheduler's, and it is the same from every core: a task's `KillSwitch` says gone (`is_gone`) when it has left its last stack, by its own end or by the
  reap. So `lk` looks the number up among the tasks of the programs, the table's and the left list's: there and not gone = alive, wait; there and gone, or not there = dead. (To be built: the number beside each switch in `ProcInfo::tasks`, stored before the start, section 2 (d). Today only a thread's record has it.) A number is never used twice. A holder that is no Linux task (the `linux` verb, a sweep) is in neither list: it is asked for by its slot, which it has as long as it sweeps
  (SR11151). Whether a slot is taken is NOT the answer for a Linux task: one that computes has none. The look is made once in 10 s, with the line that names the holder, not at each turn. Two looks in a row must agree, for a holder may let go and end in between.
* For the third SR11125's cure stays. The mark of a sweep no longer needs it (SR11159). **A program's own lock still does:** with the registry off or full, the lock of a program whose task died in the kernel is never let go. Its memory then stays, and the person is told that what it had changed in mapped files is lost (SR11157).

## 9. What a program is told

* `sched_getaffinity` is the one source. The layer has no `/proc/cpuinfo`, `/proc/stat` or `/sys`; they stay absent, or agree. That glibc then falls back to the affinity is from general knowledge: tested in step 2.
* **The number is sized from memory first:** the lesser of the cores `pick_cpu` may use and the room for Linux programs at the run's start divided by 3,050 MiB, what the largest rustc held, all in bytes and rounded down once, at the end; at least one. A guest of 6 GB has room for 5.0 GB: **one**, and nothing is gained there.
  Told five there, cargo would start five and the choice of who ends would do the rest. More jobs by hand with `cargo -j`.
* **Reckoned once:** when the run starts, before its first program is loaded, and stored in the session's record; `reset_session` clears it. Whoever answers reads that word, so asking twice gives the same.
* **All places that answer:** `sched_getaffinity` (`sys2.rs:118`), `getcpu` (`remap.rs:338`), `sched_setaffinity`. There is no other.
* `getcpu` gives the place among the cores used, modulo the number told, so that it is always in the mask. `sched_setaffinity` goes on answering 0 and doing nothing. Until step 2 all say one.

## 10. Steps, each a working system

| step | what | boot, and what to measure |
|---|---|---|
| 0 | the rows marked 0; host tests red first, a hook between the two steps of each | rungs 8 and 11 at one job: same bytes, not slower than by 3 %; a choice masked for under 0.5 ms in the four shapes, on the host |
| 1 | placing and moving; one processor still told; an option, off by default until section 3 is decided | jobs by hand. **The pairs that count: 1 on 6 GB; 1 and 2 on 8 GB; 1, 2 and 4 on 16 GB.** Two or four on 6 GB, or four on 8, are not run: somebody is ended there by section 1's own figures. **First figure: the wait for `lp`**, then for the books and the volume |
| 2 | the number of section 9 told | the same, by cargo's own number. **On a guest of 8 GB for two jobs, if step 1 has shown that two fit there, and 16 GB for four; on 6 GB it is one job against one** |
| 3 | section 5, then words, generations, lists; threads still together | flushes sent by section 6: **0** (stack guards have a counter of their own); cost of the way itself at one job |
| 4 | threads spread, an option | a test that maps, writes and unmaps on four threads and looks for another's bytes; then 1, 2, 4 jobs |

**Measured each time:** wall time and `sha256` of the image; calls, faults, `munmap` and how many of them had another thread in ring 3 (the figure that decides on step 4); pages copied; interrupts sent, by cause; the most
memory held at once and who was ended; the longest gap of the input pump and of the frames.

**Stop, and no next step:** a differing `sha256`; anybody ended for want of memory in one of the pairs above (it means that the figure for one job is wrong, and that comes first); one job slower by more than 3 % than before the step; two jobs under 1.25 times or four under 1.6 times as fast as one (1.5 and 2.0 are the most by section 1: then the
disk or a lock bounds it, and that comes first); a key's gap above the number of section 3. Until there is one: above the longest gap at one job on the same tree.

## 11. What neither reader read, and what is not known

**Read by me since (READ, not reviewed by anyone):**
* `diskwait`: `breathe` and `Wait::again` do not give up the core without a park slot; `fd::lk` did, and always gets one since SR11152 (section 8). A nested `kept` changes nothing: the outer one stays.
* `usermem`: each grant is reckoned and noted in one hold of `BUDGET`, so its bound holds for several askers. What is drawn of a grant is noted outside it (`draw`): a room asked for just then is wrong by the pages under way.
* `frames.rs`: one masked lock for all cores, no call out under it. A page is found by a map of the granules with room, 1,024 words at most. Native programs meet there already.
* `allocator.rs`: one masked lock, first fit over the free list: its hold grows with how broken the heap is. Step 1 measures it beside the books.
* `holders.rs`, `choice.rs`, line by line: one hold for each question, and a `sweep` over all sets inside one, once in 1,024 refusals. Nothing in them counts on one core but what sections 4 and 7 say.
* **The volume:** `MOUNT` is waited for by a spin, masked for a Linux call. Read to its end since: `MOUNT-SPIN.md`. Two jobs that read files spend each other's disk time masked; writes do not. That adds to the masked stretch of section 3 and may be what bounds step 1, which measures it first after `lp`.
  The cheapest cure (B): the read of a pinned file plans under the lock, reads without it and checks again, as the split read does.

**Still unread:** the disk drivers with two askers (`drivers/block.rs` claims, `ahci`, `nvme`); from key to pixel, the locks a presenter takes (`video/wm.rs`); the serial line's longest masked wait; the `ldso_core` crate; what cargo, rustc and glibc do with the
number told. The first two before step 1 is built, for they bear on its figures; the others before step 2.

**Not known:** how often a `munmap` of rustc finds another of its threads in ring 3; what a flush costs on bare metal; how much of the 801 s was the disk; why one fault waited 115 ms inside the frame pool, probably the host finding a guest's page. aarch64 has no Linux programs; nothing here touches it.

## 12. Sentences that were open, and what is meant

B listed nine that two careful programmers could have built differently. Where the answer stands above it is only named.

| sentence | answer |
|---|---|
| U, then the generation; T at each load | section 6: an exchange; new name in, load, G, old name out |
| "has flushed" | since the unhooking: G of at least that number (section 6) |
| "still gives 128 MB" | the lesser of that and what the choice reckoned (section 7, 3) |
| "until one stands" | dropped: the fourth try is one masked step (section 7, 4) |
| "the asker's `lp` is held", in a loan both | both, for as long as the choice takes one level up (sections 5 and 7) |
| who keeps the file's position | the turn, over the disk too (section 5) |
| when a failed ask is taken off | in the same call, by a guard's drop (row 23) |
| "room at the run's start" | before the first program is loaded, stored for the session (section 9) |
| "computing programs on each core" | Linux tasks that run or stand in a run queue at that moment; one that sleeps or waits for a disk does not count, nor does a lender that waits for its `vfork` child |
| "the holder's task is no longer there" | section 8: the number in the lock, looked up among the programs' tasks; `is_gone`, or not there |
| "written by this call once more" | `lp` is let go for it, as for the first writing. When the disk stays busy for 30 s `munmap` answers -EIO, as today (`vm.rs:1209`); Linux has no EAGAIN there. In the first part nothing is unmapped then, as today; in the second what is home may be gone already, and every page that is not home stays mapped, so nothing is lost and the program may ask again |
| "beyond its 30 s" | the clock stands still during a choice (section 7, 2) |
| "one level above" | the Linux tasks, not the panel (section 7, 2) |
| "room divided by 3.2 GB" | bytes by bytes, rounded down once (section 9) |
| `move_current`, no room there | the task stays (section 2) |

**On the host before any boot:** rows 1, B-A, 18, 20, 27, 32; the two new tests of section 7; the job count for 6, 8 and 16 GB. Done there: `left_settle` and the run's end against another sweep (s-tests), a task that is ended while it waits for a lock (t-tests). **Only a boot can show:** the flush, the move, the
saved registers.

## 13. Memory for each job

**What is known.** One rustc of rung 11 held 3.2 GB (3,050 MiB; `PEAK_RESIDENT`, which counts each page a program has mapped, shared ones too). The same crate with real Linux under it: 3,019 MiB for the image line's features on the cloud's host, 2,537 MiB for another lane's features on ours
(`MAP.md`, "c. Memory"). Trees and features differ, so this is no exact comparison, but it says where to look: **nearly all of it is what rustc itself asks for. Our layer cannot be the cause of more than a small part.** So what is measured below is, first, how much of the 3,050 is
memory of its own and how much is pages of files, for only the second is ours to save.

**What our layer does with a page (READ):**
* A `MAP_PRIVATE` page of a file is the kept page itself, not a copy (`vm.rs`, `populate`; `pages.rs`): once in memory for all programs, so rustc's own library counts in each job's figure and exists once. A second job needs less than the first by that much; the 3.2 GB of section 9 counts it twice.
* **A `MAP_SHARED` page of a file goes round the kept pages, even when nobody can write it.** Each program reads its own copy, 4 KB for each fault, with a `stat` before it. The `memmap2` crate's `map()` is `MAP_SHARED` with `PROT_READ`. That rustc maps `.rmeta` and `.rlib` files so is from general
  knowledge, not looked up. If it does, each job holds its own copy of all it touches of them (the target's `lib` folder is 361 MB on our host), and the kept page may lie beside it.
* A page of a file that is mapped stays until the program lets go of it or ends: only pages nobody maps are taken back (`pages.rs`, `take`). Linux would drop clean ones and read them again. Those are the only pages that can go: there is no swap.
* A written page of a private mapping is a copy, and the kept page stays beside it until memory is short.
* Memory is not given out at the ask but at the first touch, and only a single ask larger than all that is left is refused (`vm.rs`, `no_room`). So there is overcommit already, and nothing to gain there. `madvise(DONTNEED)` and `FREE` give the page back at once.
* Page tables: 8 bytes a page, 6 MB for one rustc.

**To measure in the long build,** on one core and without anything of this design. One line at the peak of the largest program and one at the end:

| question | figure | what it would decide |
|---|---|---|
| 1. How much is the program's own? | its pages at the peak in four sorts: no file; private file page not written; private written; shared file page | if the first is over 2.7 GB, only 5 and 6 help |
| 2. Are pages of files held twice? | shared file pages of the same file and place in two programs, or also kept; bytes | serve a read-only `MAP_SHARED` mapping from the kept pages, frame and all. Small. It must stay right when somebody writes the file: a shared mapping has to see it, a private one need not. Only for files nobody has open for writing, or the page is changed in place |
| 3. How many mapped file pages lie unused? | the accessed bit, cleared and read again 10 s later, at the peak | drop clean ones when memory is short, before anybody is ended. Needs the flush, so before step 3 only on the one core |
| 4. How much does its allocator keep that it does not use? | own pages whose accessed bit stays clear for 30 s; the count of `madvise` calls and their bytes | the allocator's settings by environment in the build's script, nothing in the kernel |
| 5. What do the build's own settings cost? | peak and time of the last crate on the host with `codegen-units` 1, 4, 16 and the default, `debuginfo` off, `lto` off | a line in the profile: likely the largest gain for the least work: nothing in the kernel changes. The bytes of the image change with it, so the `sha256` to compare with is made anew. An engineering decision, the coordinator's: measured first in the long build, no change now |
| 6. Must it be one crate? | peak against lines, for the kernel crate and its two largest neighbours | splitting the kernel crate lowers the peak and gives cargo something to run side by side; without it the last crate is one rustc whatever the cores. A large work. The coordinator's to decide, after the figure |

**What it comes to (RECKONED), and it is no promise:** two jobs in a 6 GB guest may have 2.5 GB each, that is **2,384 MiB**: less than the lowest figure there is for this crate under real Linux, **2,537 MiB**. So no cure of our layer alone gets there; 2 and 3 save pages of files only, and at best
bring us near what Linux has. The rest would have to come from what rustc itself asks for: 5, whose gain nobody has measured, or 6. Four jobs need 1,192 MiB each, and that is only thinkable with 6. **Until question 5 has a figure, 6 GB means one job.** And only the last crate is known to be so large: **the peak of every other rustc of the build belongs in the same
measurement.** If they are small, the number of section 9 is too careful for all of the build but its end; cargo cannot be told so, but the kernel could hold a new rustc back while memory is short, instead of telling a small number for the whole build.
