# Memory for a build: the rule to change (design, not built)

Read at exec-selfhost, 2026-12-30. `T` is the frame pool, `f` its free bytes, `H` what ring 3 holds, `HL` the Linux part of `H`,
`P` grants not yet settled, `K` the kernel's registered draw.

## 1. The rule today
An ask of `n` bytes passes when `n <= (f - K - H - P - x) / 2` (`usermem.rs:245` `global_room`, called at `:276`; the header states it at line 14).
Linux asks one page at a time without a slot (`linuxabi/vm.rs:201`). Since `f = T - H`, ring 3 stops at `H = T/2`.
Stated reason: ring 3 never holds more than the pool keeps free after the kernel's known need (MEMROOM, SR10268).
**It does not protect the desktop from a build.** When Linux holds `T/2`, the same formula answers 0 to every native ask as well: a window
surface (`video/wm.rs:34689`), a program image (`elf.rs:459`), a program's heap (`memory.rs:4437`). Half the RAM is free and nobody may take it. This is by reading; no test shows it yet.

## 2. The proposal
`R = max(512 MiB, T/8)`, the reserve. The books get one more counter, `HL`.
* **Linux:** `n <= f - K - P - x - R`.
* **Native:** the half rule, reckoned as if Linux held nothing: `n <= (f + HL - K - (H - HL) - P - x) / 2`. While `HL > 0` also `n <= f - K - P - x - R/2`.
  With `HL = 0` this is today's formula, unchanged. The seat's wording "native asks keep the half rule" taken literally would refuse them all during a build.
* **Whole granules:** window surfaces and the login's key memory need whole 2 MiB granules (`frames::alloc_run`). A reserve counted in bytes may be crumbs.
  So Linux may split a fresh granule only while more than `R` stays free in whole granules. `frames.rs` needs one counter for that.
* The heap pool keeps today's rule for everyone.

| machine | pool | R | Linux today | Linux then |
|---|---|---|---|---|
| 6 GB guest | 5,874 MiB | 734 MiB | 2,937 MiB | 5,140 MiB |
| 8 GB | about 7.8 GiB | 1.0 GiB | 3.9 GiB | 6.8 GiB |
| 16 GB | about 15.8 GiB | 2.0 GiB | 7.9 GiB | 13.8 GiB |

Pools of 8 and 16 GB are estimates. Native programs' own holdings come off the Linux figure.

## 3. What a person sees while a build holds all but the reserve
* **Pointer, bar, redraw:** need no new frames; they live in the heap and in surfaces already held.
* **Open a window:** at least `R/2` is theirs alone: 367 MiB in 6 GB. A 2880x1800 window is 20 MiB, twice more with its two pacing copies. Past that: today's card, "X could not open. Not enough memory".
* **Sign out:** `linuxabi::end_for` asks every Linux process of the person to end and waits at most 2 s. The login's key memory is at most 64 MiB, taken as a run, inside `R/2`; the kernel takes it without asking the budget.
* **A "memory is low" line: there is none.** MEMLINE is a test of the desktop's heap on the wire (`desktopbuild.rs:539`); it shows a person nothing. For a refused Linux page `usermem::refuse` can post a card, but it names the task "linuxabi" and says "It asked for 1 MB; apps have 0 MB free".
  Proposed: one card when Linux first meets its limit, "<program> is using almost all memory", with the held figure, and one line in the terminal it runs in. The wording is the owner's to see.
* **Stop the build:** Ctrl-C in its terminal, or sign out. Both only set kill flags. Not measured under pressure.

**Who goes first (as built, `linuxabi/oom.rs`).** (1) kept file pages; (2) the LARGEST Linux program, whoever asks (a tie: the newest); the one that asked waits for its pages; (3) a native ask past `R/2` is refused with its card. No native program is ever ended for a Linux one.
What holds this up: Linux's term subtracts `R`, native's subtracts `R/2`, both under the one `BUDGET` lock, so no order of asks lets Linux into the reserve.
**Refused how.** Linux programs get memory at first touch, so there is often no call to answer. Today the program then ends with SIGSEGV and no reason in its terminal (`vm.rs:877`).
Proposed: `mmap`, `brk` and `mremap` of private writable memory larger than the room plus the kept pages answer ENOMEM; a touch past the limit ends the program with SIGKILL and the sentence "out of memory: it held N MiB".
Decided by the review: the largest is ended, not the one that asks, which may be a small program (cargo) beside the large one (rustc). Which is the largest, a program, its copies, a branch or a part of it, is VICTIM-RULE.md, built in `choice.rs` (SR11028).

## 4. Kept file pages
They count in `HL`. A Linux ask takes them back before it is refused (`vm.rs:347`), 256 at a time, oldest file first.
**A native ask does not take them back today.** It must: on a refusal for room, `ask`'s callers retry after `pages::give_back`, outside `BUDGET`. The reader should look at the lock order here: some callers hold the WINDOWS or sbrk lock, and `give_back` takes the cache's lock, then `frames`, then `BUDGET`.
The cache stops growing when free memory is under `T/4` (`pages.rs`); that becomes `max(T/4, 2R)`, so it never holds the last of the Linux share. Pages still mapped by a program cannot be taken back; they go when it ends.

## 5. The Pi and other machines without the personality
`HL` is always 0 there, so both formulas give today's numbers. `R` is never read. On a 4 GB x86 machine `R` is 512 MiB and Linux gets about 3.2 GiB, too little headroom for the kernel crate to promise it.
Under 1 GiB of pool the reserve would be half or more of it: there `R = T/2`, today's limit.

## 6. Tests, each red on the rule it replaces
1. Arithmetic on the host: with `HL = 0`, a table of (f, H, K, P, x) gives today's answers to the byte.
2. Native ask while Linux is at its limit, in the guest: open a full-screen window and start STAT.ELF. Today: refused. Then: both succeed.
3. A Linux program that touches memory without end: ended within its bound, reason in its terminal, exit status 9; the pointer's pass and a window's redraw keep their times meanwhile; all frames back afterwards (`[mem] leak` absent).
4. The same by one `mmap` of twice the pool: ENOMEM, and the program goes on.
5. Whole granules: after test 3 with holes made by freeing every second page, `frames::alloc_run(64 MiB)` succeeds while Linux is at its limit.
6. Kept pages filled to their cap, then a native ask of more than the free room above `R/2`: succeeds, `evicted` rises.
7. Sign out during test 3: over within the 2 s bound, next login opens its key.
8. Then the real one: the kernel crate's rustc in the 6 GB guest, with the peak said.

## As built
Measured in the 6 GB guest at 68382f36c: Linux held 5,024 MiB (2,879 before). See RUNS2.txt, group B.

## After the outside read (REPORT.md of exec-rmbp-advmem; SR10930 to SR10939)
Host tests are in `unaos/crates/linuxmem-host`; none of this section has been booted.
* **Who somebody is.** The address of a top page table names a process only until its frames go back. `ProcInfo::give_back` clears every table that has the address for a key, then frees (SR10932).
* **What an ended program leaves.** A thread's record goes with the thread. A process that has given its memory back leaves 16 bytes (its number, its parent's, its group, its status) until its parent waits; at most 4,096 for each parent, then its own `fork` answers EAGAIN. Children of a parent that ended, in whatever way, are under the first program, which does not find them among its own; ended, they leave nothing (SR10933, SR10972).
* **The size a person is shown** is every page the program has, shared or not, its page tables, and what the kernel heap keeps for it, as it is now. Programs that share a page each show it, so the rows are no sum: the total is the frames in use (SR10973). For the choice of who ends, a page is divided by the number of its holders and every program is measured first (`Books::share`, SR10934); two readers have shown where that goes wrong, and `VICTIM-RULE.md` is to replace it.
* **Empty page tables go back** with the pages of `munmap`, `mremap`, `madvise` and a shrinking `brk`, but for the topmost two levels (SR10934).
* **Ranges:** a program has at most 65,530 (Linux's `max_map_count`), whatever call would make one more, and none is made while the kernel heap is low: ENOMEM. A call that leaves no more ranges than before is not refused for the limit. The copy of the list for a fork may be refused (SR10935).
* **What the kernel heap keeps for a program** (pipes and sockets at their full 64 KiB each way, the listing of an open folder) is on the books of the program that made it, 32 MiB at most, and in its size; past that, or while the heap is low, ENOMEM. A write into a pipe takes what there is room for and may be refused. The check of the heap ahead of all calls (`sys::handle`) is only the last guard for small things, and no call that gives memory back meets it (SR10936).
* **Who asks does not matter:** the stack of a program that starts, its image's pages and the page for a signal are asked for like a page that is touched: kept pages first, then the largest ends, and the asker waits (`map_new`, SR10937). Only a hint ends nobody: MAP_POPULATE stops, and a fork that would fill a shared mapping first answers ENOMEM. A program that is already ending ends nobody else, and is not said to have ended for memory.
* **Whole pieces of 2 MiB:** when the budget has room for a window's surface or the login's key memory and no run of whole pieces is found, kept pages of files go back, some thousand at a time, and it looks again (`usermem::run`, `make_whole`, SR10938). Pages that a living program holds are not moved.
* **What counts as free** for the card, for `mmap`'s and `brk`'s ENOMEM and for `sysinfo`: the room Linux programs have left, and the kept pages of files that nobody maps. A kept page that a program maps is not counted: it cannot be given back while the program has it. An unmapped one is counted although a program that wants it again must read it again (SR10939).
* **One program ends at a time:** the next largest is asked only when the first has given its pages back or has had 31 s, one more than a busy disk may take for its changed file pages (it was 5 s). Those that ask wait as long (SR10939).
* **Ending a program asks the kernel heap for nothing:** the list of programs, its name (16 characters, made where it starts) and the terminal's sentence are of a fixed size (SR10940).
* **A program that waits for a descriptor's lock is not ended while it waits,** for it holds its own process's lock, and its memory would be lost with it. No disk is asked under a descriptor's lock (SR10940).
* **No walk keeps the core:** a fork, `munmap`, `mremap`, the giving back of an ended program's memory, the reckoning of a size and the search for a kept page that can go rest every some thousand pages, and the other tasks run. A kill ends a fork or `munmap` at a rest; what was made is given back. `mprotect` does not rest: 5 ms for 5 GiB on the host (SR10956).
* **Who waits for the disk has a slot** in a table that grows, and does not sleep without one (SR10957).
* **A program's image** is laid out from its segments; no list of its pages is made (SR10958).
* **A row for surfaces:** no Linux page lies in the bottom of the longest range of memory, half of the reserve R, so that surfaces find their pieces side by side. It costs programs nothing: a whole piece is broken for them only while more than R is free in whole ones (SR10959). When programs of UnaOS themselves have taken that row, a surface can still be refused.
* **Ending is a state** of a process and of the run. It is set before anybody is asked to end. A new thread or child looks at it in the one step that puts it on the list the ender goes through: it is on that list, or it is not made. An address space is given back when every task that was on it has left, which the scheduler says for each (`KillSwitch::is_gone`): by the sweep, or by the run's end, never by the one that ends it. A killed task runs no more, so it cannot do that itself (SR10970).
* **The terminal:** the shell's loop shows 512 lines or a few more in a turn, and never more than was there when the turn began, so that Ctrl-C, the time limit and the card have theirs (SR10971).
* **The kernel heap** gives all Linux programs together at most 64 MiB for pipes, sockets and folder lists, and one of them 32. Anything of size is checked against the floor of 32 MiB in the step that takes it. A pipe takes its 64 KiB at the first byte. One folder is listed at a time (SR10974; it holds since SR11022). A folder over 64 KiB, or of unknown length, is read in windows (`folder.rs`). FAT and UnaFS stream them. A volume without its own `list_window` (exFAT, PTP) still builds the whole list for each window, and every window reads from the start: the file system needs a place to go on from. That is its builder's.
* **Counted once:** frames that a native program took from a grant it has not settled yet are not pending as well, for a Linux ask. A page that one program maps several times is one frame, and there is no limit for one program but the room of all (SR10975). The frames must be taken by the task that asked (SR11021): what the kernel takes in another task is no part of a promise. In the same task the two cannot be told apart, until a grant comes along when its frames are taken.
* **Memory on its way back** is waited for, by everybody who lacks a page (SR11025). What counts is whether a page comes back when all that are ending have ended, 31 s for each and longer while it writes its files home. Two choices that came to nothing are the disk's fault, and whoever asks then ends alone. The wait for one page has a limit.
* **Who is of whose kind** is kept apart from the parent a program sees (SR11028): the node a process is in, the node that was started from, and who forked it. A fork takes all three over, `execve` begins a node, and so does the fork it came from. When the last of a node has ended, what hangs under it hangs one higher.
* **Not done:** a program that gives most of its memory back and keeps a page here and there keeps whole pieces of 2 MiB from windows and native programs. A walk that moves the few together was written and did not cure the reader's case yet; it is not in the kernel.
* **What comes back if a program ends** is known without a look at a page (`holders.rs`, SR10976). The frames are in sets: a set is which
  address spaces hold a frame, and how many times each. A page taken, dropped, forked or copied after a fork moves its frame to another set, and
  each set counts its frames. If some programs end, the frames of all sets that lie within them come back: one sum, exact for one program, a
  program with its forks, or a whole branch. `execve` and a new parent change nothing in it.
  - The cache of file pages is nobody: a page that only the ending programs map counts. Kept pages that nobody maps are in no set.
  - It costs 2 bytes a frame beside the 2 of the holder count (`cow.rs`; `frames.rs` has a bit a frame and no owner), and 0.4 MB for 4,096 sets.
    All of it is made with the first program; nothing is allocated later. A page moved costs about 60 ns on the host.
  - The sets can run out: by file pages that each of many programs maps by its own choice, and by a program with a dozen copies in which each
    page is held by another choice of them. So what one program holds alone and once has a set of its own, made with the books and never
    refused: that is always known. Only shared pages can find no set. Each program counts how many of those it holds, and the sum has a second
    number: how much more may come back at most (SR11020). Too much may be said then, and it is marked; never nothing. A quarter of the
    sets is left for programs' own pages.
  - No frame is freed by what the sets say, and the rule of who ends does not use them yet.
  - Every host test ends with a walk over all pages that must give the same, and so does `tests linuxmem`.
* **Memory on its way back is waited for** by a clock of its own, whatever the call has waited before, as long as a program that ended still
  has its time to give it (SR10977).
* **Every walk over pages rests** after some thousand of them, `mprotect`, `msync`, the write-back of an ended program and the forgetting of a
  changed file too (SR10978). The host's times are for 1 GiB and 1.5 ms at most between two rests; no machine has been timed.
* **`execve` is in two parts** (SR11045). The first does all that can be refused, once: the name, the arguments, the file, the changed pages of mapped files. What
  it found is kept with the process. The second asks the other threads to end, and from there on nothing goes back to the old program, whose threads may
  have held its locks: the passes that wait do nothing else, and a failure ends the process by SIGSEGV. The wait has no bound of its own, for there is no
  caller left to tell: each thread leaves within its time slice, the next turn of its call, or the 30 s of a busy disk; a line in the log names those still there
  every 10 s; a `kill`, Ctrl+C or the want of memory ends the process and the wait with it. When all have left, their waits for a word are
  forgotten (SR11046), or they would take the wakes of the new program. A caught signal that comes meanwhile stays pending: the new program has no handler for
  it, so it ends by it, or, when the caller had it blocked, finds it pending (SR11047).
* **`vfork`** (SR11048, `loan.rs`): a child of `CLONE_VM|CLONE_VFORK` runs in its maker's memory until it calls `execve` or ends, and the one thread
  that made it waits as long; a `kill` or the end of the process ends that wait, a caught signal does not. The child has a number, files and a top page
  table of its own, and that table leads to the maker's tables: no page is copied and none is counted twice. The kernel does what it does with that
  memory in the maker's record and on its books. The memory stays until the last child has let go: when the maker is ended first, and when another
  thread of the maker calls `execve`, which waits. A pipe or a folder that the child opens before its `execve` is on the maker's books too.
* **A loan and its end:** when the maker has ended and its child runs on, the memory comes back with the child. So an ending child is counted by the books it answers to, and the 31 s
  in which an ended program's memory counts as coming begin for the maker when its last loan is back (SR11124). A dead child's loan is given back also when its lock was never
  given back: that happens to one that is ended after 30 s of waiting for its maker's lock (SR11125).
* **What fails after the old program is gone** (SR11126): a library that is missing, no page for the image or the stack. The maker of a `vfork` child has been told by then that the start went
  well. So the reason goes to the program's descriptor 2, in one line and in the words of Linux's loader: `<program>: error while loading shared libraries: <library>: cannot open shared
  object file`. When the loader failed the program ends with 127, as on Linux; else by SIGSEGV. When the program has no descriptor 2, or it is a full pipe or
  a file that another writes just then, the log alone has it, and whoever started it sees 127 with no word why. Before the old program goes
  are looked at: the script's interpreter, the image's headers, its segments against the room they want and, for a dynamic program, the length of its file. Its own interpreter is
  this kernel's loader: a missing file of that name does not matter, and is not asked for. Which libraries it needs is not looked at before; Linux does not either.
* **After `execve` by a second thread** that thread is the program: `gettid` is the pid, and its mask and pending signals go with it (SR11122). While `execve` waits for the others the log
  names every 10 s one thread and the call it is in, or the child of `vfork` that still runs in the memory, for which there is no bound (SR11123).
* **Who is ended while a call waits** holds nothing: its stack is not unwound, and the record of its process stayed on the kernel heap for good (SR11127). It still does when the task
  is ended after 30 s of waiting for a lock (read, not run).
* **An ending task does nothing more** (SR10970): one that `execve` ended while it waited for the process's lock leaves before its call is
  carried out, and its place goes back when it runs no more. A process of the last run touches nobody of the next.
* **Pipes and folders:** of the 64 MB for all, 16 are kept for programs that hold less than 1 MB, whatever the others hold (SR10974). That was 1 MB for each of 16; now that a
  thousand can live (SR11121) it is for whoever of the small ones asks first.
* **What a native program was promised** is kept from Linux programs until it is drawn, and only its own drawing counts. The kernel's own
  taking while such a grant is open is still taken for a part of it, by at most the grant. What is loose in the row that Linux programs keep
  out of is not told them as room (SR10975).
* **The terminal** says that a program was stopped, and when its memory is back how much came back, measured.
* **Typed in one shell:** programs that a person started one by one are nobody's swarm; the largest ends alone, the shell stays. In a shell inside a shell as well, for each typed job has a process group of its own (SR11028).
* **Whole 2 MiB pieces are not made again** once a program has left single pages in them. It would take: on the run's own core, with no Linux
  task in ring 3, move lone private pages out of mostly empty pieces (copy, change the entry, flush), and a way for a native ask on another
  core to request that and wait. About 120 lines and a wait protocol; not done.
  A cure was tried on the host and taken out again. Why it failed, as far as is known:
  1. Seen: a program that keeps 3 pages in every 511 left 4,067 MB free, and the largest run was 520 MB: the reserve of 512, which it never had, and the 8 the test leaves. Nothing was gained.
  2. Read: a piece is whole only when all of it has moved, its page table too, and there is about one table for each piece. One page that stays spoils 2 MB.
  3. Read: the walk began only when 256 MB more were free in broken pieces than after the last one, so up to 128 pieces would stay in any case. That does not explain 520.
  4. Supposed, not measured: the tables did not move, or the walk stopped early. The program held 27 MB, which is its 20 of pages and 7 of tables, so none was lost.
  5. Not done: counting what moved in each piece. That comes first when it is tried again, and the test of its contents was never run.
* **As it stands:** a program that lives keeps its pages where they are; the holder counts and sets take 4 bytes for every page of the pool; Activity lists 12 programs at most; a surface waiting to be freed is counted twice against the room, which errs to refusing.
