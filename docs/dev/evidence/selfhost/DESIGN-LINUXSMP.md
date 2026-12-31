# Linux programs on several cores (design, not built)

For independent review before any code. File and line are of 83afb5a1f; without a directory they are in `unaos/crates/kernel/src/arch/x86_64/linuxabi/`. READ = from
the code alone. RECKONED = from figures of runs. Nothing here was run on several cores.

## 1. In short

* Today every Linux task runs on the core of the one that made it (`thread.rs:316`, `proc.rs:110`, `mod.rs:544`), so a build of any number of jobs has one core.
* **Proposal: first spread programs, not threads.** A program moves to another core once, at its `execve`; its threads and its `vfork` children stay with it. No address space is
  then on two cores, and `munmap` needs no word to another core. cargo's jobs are programs, so this is where most of the gain lies.
* Threads of one program on several cores come after that, only if the figures of the first part ask for it. That part needs the flush across cores (section 5).
* Six places are wrong, or go by one core, and can be cured now, on one core, with host tests (section 4).

**The munmap calls.** Rung 11, the kernel image built inside UnaOS, made **2,164,693** of them in 2,657 s: 815 a second, 23.4 us each, 50.6 s together. How it was counted:

    [linuxabi] cost what=kernel-image total_ms=2656976 faults=8519644:98366ms ... calls=4720984:800834ms waits=8505:12665846ms
    [linuxabi] cost   munmap(11) n=2164693 ms=50571

* `cost.rs:63` adds one at the end of each call, for all programs of the run together, by wall time. A call that waited for another program or thread is not in it; those were
  8,505 of all kinds. It counts calls: not pages, not calls that found nothing mapped, not calls made while the program had another thread. **So it is an upper bound for flushes.**
* One run: clean checkout of 2d1b4f15a, one cargo job, told one processor, all on one of the guest's six cores, QEMU with KVM, 6 GB (`RUNS2.txt:329` and `:528` on `exec-selfhost`). The two lines are
  from the serial log `rW-serial.log` in that builder's scratch; they are in no commit but this one.

**What can be gained (RECKONED).** Calls took 801 s and page faults 98 s; at most 1,758 s are left for the programs' own code. If calls and faults went on one after another and the
rest divided evenly, two jobs would take 1,780 s and four 1,340. It will be less: the last crate is one rustc, and one rustc held 3.2 GB, so memory may bound the jobs before cores do.

## 2. Which cores, and who moves

* **The core of the input pumps: never.** `usb-pump` and `hid-pump` are on the service core (`main.rs:1548`, `drivers/ehci/mod.rs:19166`). A task there that touches storage can stop the holder of the USB
  controller's lock and then spin on it for ever. `pick_cpu` leaves that core out for this reason already (`sched.rs:3544`), and `hid-pump` has only the priority that Linux tasks have.
* **The core of the render service: last.** The order for this design was to keep it free of build load. `LAWS.md:198` says "No reserving cores by policy (Peter 2026-08-19)", and that ruling was about this very
  core. **The two do not agree, and it is not mine to settle.** The proposal keeps to the ruling: the core is not shut, but a program is put there only when each other allowed core has one. With fewer
  jobs than cores it stays free. To shut it altogether needs Peter's word; the figures of step 2 would be the ground for asking.
* Drawing is not on that core alone: a frame is put together on the core of the task that presents it (`docs/dev/OS/02_KERNEL_CORE/scheduler.md:2047`). So what protects drawing is that no Linux call keeps a
  core for long. It does today: 57 ms with interrupts masked were seen (`RUNS2.txt`, `[spans]`, `mod.rs:675`). That is so wherever the build runs, and no worse by this design.
* **Moving.** At `execve`, when the other threads have left, any loan is back and the old memory is gone: the least loaded allowed core, by `pick_cpu`'s own measure. Rung 11 had 120 of them.
  A plain fork that never calls `execve` stays with its maker. Linux tasks stay `steal_ok = false`: nobody else moves them.
* The scheduler needs one new thing, `move_current(core)`: the running task sets its home and yields, and the scheduler queues it there, as `try_steal` does. FS base, floating point and
  kernel stack are set at each switch-in (`mod.rs:146`, `sched.rs:6426`), and the registers are saved before the task is queued (`sched.rs:6517`), so they follow (READ).
* **The old core must leave the page table.** An idle core stays on the last one it had, and `switch_cr3_if_needed` skips the load when the address is the same. A task that moves away and back,
  or a new program whose top table got the same frame, would find old translations: `AS_GEN` (`memory.rs:914`) is not told of what `linuxabi` changes. So the scheduler loads the kernel's table
  when a Linux task moves away, and when a core goes idle after one.

## 3. What a program is told

The number of cores Linux tasks may run on, not the machine's: those that dispatch, less the service core. It is told by `sched_getaffinity` (`sys2.rs:118`), and `getcpu` (`remap.rs:341`) names the caller's place
among them. It stays one until step 2, for it is true until then. `sched_setaffinity` goes on answering 0 and doing nothing.

## 4. What goes by one core today

**Wrong as soon as two programs run at once (cure in step 0):**

| place | what it counts on | cure |
|---|---|---|
| `oom.rs:12`, `:229` | the choice is one masked step, and the books stand still meanwhile | section 6 |
| `sys2.rs:91`, after `proc.rs:110` | a forked child has not run when its thread number is stored in its memory | store it before the task is made |
| `vm.rs:1015` | one word for the signal of a fault: two faults at once lose one, and a SIGBUS is called SIGSEGV | a word in each process |
| `fd.rs:237` | a task may be ended after 30 s of waiting for a lock: what it holds stays | section 7 |

**Wrong as soon as two threads of one program run at once (the first two in step 0, the rest in step 3):**

| place | what it counts on | cure |
|---|---|---|
| `cow.rs:219`, `:228` | a shared frame is given back BEFORE the entry leads elsewhere; another thread could still read what is by then someone else's page | entry, flush, then the frame |
| `thread.rs:314` | a new thread is not switched in before its key is known; else it runs with the first thread's FS base and registers | make the key first, by a number taken before the spawn |
| `cow.rs:173`, `vm.rs:597` `:605` `:629` `:693` `:740`, `space.rs:524` | an entry is read, changed and written; the processor may set its dirty bit between, and a change to a mapped file is lost | exchange, or `fetch_and` and `fetch_or` |
| `vm.rs:617`, `:696`, `:1027`, `:1143`; `cow.rs:22`, `:184`, `:191`, `:229`; `space.rs:180`, `:229`, `:298`, `:646`; `remap.rs:165`, `:174` | this core's flush reaches every thread | section 5 |
| `vm.rs:958`, `:961` | a fault that finds the process's lock taken yields and faults again; the holder is another core now, and this one goes round | wait with a rest of 1 ms after some turns; count them |
| `space.rs:534`, `:552` | what a call has read from the program's memory does not change while it runs | each call reads a value once: a list to be made in step 3 |

**The locks.** All hold on several cores as locks do; what changes is who waits, with interrupts masked:

| lock | today | on several cores (READ) |
|---|---|---|
| process `lp` | held for a whole call, given up by yielding (`fd.rs:237`) | right. Order: a borrower's before its lender's (`loan.rs:139`), a maker's before its plain fork's (`table.rs:146`). The two never meet, for a `vfork` child's number is stored without its lock (`proc.rs:129`) |
| process table (`table.rs:252`) | short; a list is read without it | right; `mark_all` and `starts` go through all under it, some 10 us at 1,000 programs (RECKONED) |
| books (`holders.rs:77`) | one hold for each page that comes or goes: 8.5 million faults in rung 11, and as many again when they go | **the one that all cores will meet at.** Step 1 measures the wait. If it shows: moves of pages that one space alone holds need only that space's count |
| counts and books together (`cow.rs:39`, `holders.rs:77`) | two steps, seen as one | a reader between them is wrong by the pages under way, one for each core. No frame is freed by the books. The share told in `Books::less` can drift; `measure` sets it right |
| `futex` (`thread.rs:599`) | check the word, then queue | right: both, and the wake, are under the lock of the memory's owner |
| signals (`signal.rs:96`), threads (`thread.rs:73`) | short | right. A thread that only reckons sees a signal at its next call, as now |
| `ROOM` (`choice.rs:73`), `REST` (`oom.rs:90`) | held for the whole choice | section 6 |
| kept file pages (`pages.rs:61`), loaders (`ldso.rs:53`), names, file locks | short; a loader is taken out for its call under the process's lock | right. My reclaim gives back only kept pages that nobody maps (`pages.rs:187`): it has no translation to take back |
| the volume | one call at a time | right, and the bound on what several jobs gain in files: 801 s of calls |
| the sweep (`table.rs:729`) | many cores may sweep at once | right: `finish` is set once, `try_lock` lets one in |

## 5. The flush, for threads on several cores (step 3)

**The trap.** Linux calls run with interrupts masked, and a core that spins for a lock (`sync.rs:82`) answers no interrupt. A flush that waits for every core, as `stackguard::shootdown` does,
would wait for the longest masked stretch, or for a core that waits for the sender. In the boot of rung 11 three of its flushes passed their bound of 2 ms and went on to an NMI.

**The way out.** Only a core in ring 3 can use a program's translations: the kernel reads user memory by its own walk (`space.rs:534`). So a core that is in the kernel need not answer, it only has to flush before
it goes back.

* Each memory has a generation; a loan's is its lender's. Each core has a word: which memory it is in ring 3 of, or none; and the generation it last flushed at.
* Into ring 3, masked: write the word, then read the generation; if it is newer, load the page table. Into a call or a fault, and at a switch to another task: clear
  the word. A timer's interrupt leaves it: the answer comes when that handler is done.
* The sender, with the process's lock and no spinning lock: change the entries, raise the generation, read the words. It interrupts those cores alone that are in ring 3 of this memory, and waits until each
  has flushed or cleared its word. Both sides write before they read (sequentially consistent), so one of them sees the other. A sender's own word is clear: two senders never wait for each other.
* Only then are frames anyone's. **Page tables wait longer:** a core that is in the kernel but still has that table loaded may walk it unasked, and write its marks into a frame that is by then
  someone's. So a table's frame goes on a list until each such core has flushed or left. Nobody waits for that.
* The switch-in compares the memory's generation too, in place of `AS_GEN` for these tasks.

| who | flush across cores |
|---|---|
| `munmap`, `mprotect`, `madvise`, `mremap` | once for each 256 pages as now, and none when no entry was there |
| a page fault that brings a page | none: nothing was there to be remembered |
| copy-on-write, broken | one for each page copied, for others may still read the old one |
| `fork` of a program with threads | one at each rest and one at the end, before the child runs |
| `execve`, the end | none: no other thread is left; the tables by the list |
| a `vfork` loan | the lender's generation; the child counts as one more core of that memory |
| write-back of a mapped file | one, after the dirty bits are cleared and before the bytes are read |

**What it costs (RECKONED, for all 2,164,693 calls, as if each found another thread in ring 3):**

| way | in this guest, 74 us each (one flush in that log, one core answering) | at 5 us each, supposed for bare metal, not measured |
|---|---|---|
| programs spread, threads together (steps 1 and 2) | 0 | 0 |
| only cores in ring 3 of the memory | at most 160 s, 6 % of the build | at most 11 s, 0.4 % |
| every core at each call (five others) | the same wait or longer, and 10.8 million interruptions of others, the pumps and the drawing among them | refused |

Putting the flush off beyond the call's end is not proposed: the address could be mapped anew while another core still remembers the old page.

## 6. The choice of who ends, without masking for its whole length

Today `choose` holds `REST` and masks interrupts for all of it. The other seat's reader ran it on the host, in ms:

| programs | 12 | 100 | 1,000 |
|---|---|---|---|
| all in one process group | 0.18 | 1.3 | 12.7 |
| each in a group of its own | 0.18 | 2.0 | 28 |
| a script that calls itself | 0.18 | 1.5 | 33 |
| **groups of their own, and all sets of shared pages in use: what this is designed for** | 0.18 | 4.3 | **72** |

Marking adds about 7 ms at 1,000, masked too, and under the process table's lock. That lock is otherwise held only while the list is read. Others who want a page wait at `REST`, masked; and each of
some thousand questions holds the books, where every page that moves on another core waits.

1. **Under `REST`, short:** is memory coming; is a choice under way: then wait as for memory that is coming. Else note "under way, by this task"; take the list of programs, what is remembered of the last choice, and
   a copy of the books: the holders and the count of each set, 540 KB, made once with the room. In the last row every set is in use, so all of it is copied: 50 to 100 us (RECKONED).
2. **With nothing held and interrupts open:** the choice, from the copy alone. The task is kept meanwhile (`diskwait::kept`): it cannot be ended with "under way" set.
   At 72 ms it gives the core up at each time slice, like any task, and the copy does not change under it.
3. **Under `REST` again:** does it still stand? No memory is coming now, and the page is still lacking. Each chosen one is the same process (`born`), lives and is not ending. No program has come, gone, begun a node
   or changed its group since: one counter in the table. The chosen still give 128 MB by the books of now: one question. If so: the marks, and what is remembered.
   **The marks** must not take 7 ms there. What costs is looking for whom a marked one has forked since: each program against each. The counter says whether anybody has come since the list was taken;
   if not, there is nobody to look for, and it is one store for each chosen one. If so, this is step 4.
4. If not: once more from 1. The third time new programs are refused with -EAGAIN until it is made (`register` looks at "under way"), so that programs that come and go all the time cannot put it off for ever. It
   is never made masked: that would be the 72 ms again, in just the shape that brings it about. One that ends or begins a node meanwhile is left out of the marks; the rest stands if it still gives 128 MB.

**The promise, said anew.** It was: asking, choosing and marking are one step, so nobody can ask between them. It becomes: at most one choice is under way; who asks meanwhile waits and chooses nobody; the marks
and what is remembered are set in one step, after a look that the choice still stands, and forks made meanwhile are marked with their makers. What is given up: the sizes compared are as old as the choice took. Who has
outgrown the chosen one in those 72 ms is not seen until the next choice.

Tests first, red, with a hook between 2 and 3: a chosen one ends by itself; it forks; memory comes back; a second asker; a new program each time. The nine tables of `VICTIM-RULE.md` again, no cell moved.

## 7. What a task leaves that is ended after 30 s of waiting for a lock (SR11127)

**Cure, in step 0:** `fd::lk` keeps the waiting task for as long as it waits, and the log names the holder every 10 s. The 30 s were there for a holder that had died with the lock; but the ones that died so were
tasks ended in this very wait. When nobody is ended there any more, each holder comes to its end and gives the lock back. The one other way to die with a lock is a fault inside the kernel; then the run hangs, with a line that names it, where it
now loses memory without a word. SR11125's cure stays, for that case. The review should look for a third way.

## 8. Steps, each a working system

| step | what | working because | boot, and what to measure |
|---|---|---|---|
| 0 | sections 6 and 7 and the other places marked for step 0 | all on one core as now; host tests red first | rungs 8 and 11 at one job: the same bytes, not slower; longest masked stretch of a choice, on the host in the four shapes above: under 0.5 ms |
| 1 | `move_current`; programs spread at `execve`; told one processor still | one memory is on one core; a kernel option sets it back to one core | the jobs given by hand: 1, 2, 4. A sum over pages of two programs that share them; a hog beside a build |
| 2 | the true count told | cargo and rustc act on it; threads still share their program's core | the same, not by hand; cargo's own number |
| 3 | generations, words, lists and exchanged entries; threads still together | the flush finds nobody: **interrupts sent must be 0** | the cost of the way itself: rung 11 at one job |
| 4 | threads spread, by an option | section 5 | a test that maps, writes and unmaps on four threads and looks for another's bytes; then 1, 2, 4 jobs |

**Measured in steps 1, 2 and 4, at 1, 2 and 4 jobs of the self-build, on one tree and one machine:**
* wall time, and the bytes of the image: the same `sha256` each time;
* calls, faults and `munmap` with their time, as now, and how many `munmap` calls had another thread of the program in ring 3: the figure that decides on step 4;
* the longest and the summed wait for the books' lock and for the volume; faults that found the process's lock taken;
* pages copied on write (counted already, printed by no rung), flushes sent, cores asked, the longest wait for an answer;
* the most memory that all programs held at once, and who was ended: nobody;
* beside the build, the longest gap of the input pump and of the frames, and `INPUTSTALL`'s figure: no worse than at one job today.

**Stop rule.** If four jobs in step 2 are not 1.3 times as fast as one, the disk or the books bound it, and step 4 waits for that. If the input or frame gap grows, the count told goes down before anything else is tried.

## 9. Not known

* How often a `munmap` of rustc finds another of its threads running; what one flush costs on bare metal; how much of the 801 s of calls was the disk and how much the core.
* Whether the frame pool and the room of `usermem` hold their bounds when several cores ask at once: native programs do so already, but their path was not read for this.
* aarch64 has no Linux programs; nothing here touches it.
