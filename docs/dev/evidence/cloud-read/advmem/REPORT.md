# advmem: breaking the rule by which Linux programs are given memory

Tree e565e58a3. Nothing was booted. Paths are under `unaos/crates/kernel/src/`; `L/` is `arch/x86_64/linuxabi/`.

**How sure.** RUN = the kernel's own code did it in a host program of mine. `probe/` has the sources, and `probe/OUTPUT.txt` what they
printed. The host program compiles `frames.rs`, `usermem.rs`, `vm.rs`, `oom.rs`, `cow.rs` (one privileged instruction taken out) and the
text of `AddrSpace`, the process table and `gc`, copied by `probe/gen.sh`. Scheduler, disk, threads, descriptors and the kept file pages
are stand-ins, so what happens around them is READ. READ = by reading alone.

**Words.** *Frames* is the pool programs' pages come from. The *kernel heap* is a separate 256 MiB (`allocator.rs:40`). A failed
allocation on it that the code did not ask for with `try_` has no handler, so it is a kernel panic and the machine stops. A comment in
`allocator.rs` (MEMLINE2) gives 139,000 KB as in use on a real desktop, so about 117 MB is left; the sums below use that. All Linux
programs of a run share one core. "One core" below means no second core is needed.

## Findings, worst first

### 1. A program that prints without a newline stops the machine
RUN for the growth and the failure; READ for the path to it. One core.
- `linux /apps/BUSYBOX.LNX cat /dev/zero` should do it.
- `write` to the terminal goes to a buffer that is bounded (`L/fd.rs:143`). The run's loop empties it into a kernel `String`, `pend`
  (`L/mod.rs:1017`, `:1022`), and `drain_out` (`:840-854`) takes text out only at a newline. There is no other limit.
- With 139 MiB of the heap in use, the `String` could not grow after 16 MB of output, and after 8 MB of bytes that are not UTF-8 (each
  becomes three). The append cannot refuse, so it panics.
- `write` is not among the calls that look at the heap first (`L/sys.rs:1252`).
- Not checked: how long 16 MB takes on a machine with a slow serial line. The run has ten minutes (`L/mod.rs:1140`).
- Cost: any program, by accident, stops the machine. Missing: a longest line.

### 2. The kernel takes a new program for a dead one
RUN for the reuse and the wrong answer; READ for what follows. One core.
- The kernel finds "the running program" by the address of its top page table: the first entry of the process table that has it
  (`L/proc.rs:124-130`).
- When a child exits, `gc` gives that table back to the pool about 50 ms later (`L/proc.rs:286-303`, `L/mod.rs:436-443`), but the entry
  stays until a parent waits for it (`proc.rs:309`), with the old address in it.
- The pool hands out its highest free page, so the next fork got the very same frame in my run. The kernel then answered pid 2 (dead,
  freed) while pid 3 ran, and pid 3's first touch of new memory ended it with SIGSEGV.
- Recipe: fork, let the child exit, do not wait, sleep 100 ms, fork again. An orphan nobody waits for does the same to an innocent
  program later in the run.
- What follows, by reading: the new program has the dead one's pid and its empty descriptor list. Its end is recorded on the dead entry
  (`proc.rs:340`, `L/mod.rs:639`), so its own entry stays live for ever: a parent that waits hangs, one of the 16 places is gone, and
  the memory rule may pick it, wait 5 s and get nothing. When the run ends it never counts as gone (`L/mod.rs:1050-1061`), so every
  process of that run not yet freed is kept, and `proc.rs:189-196` says for ever that a killed program is still in a call.
- Missing: skip freed entries in the lookup.

### 3. Every program that ends leaves its record on the kernel heap for good, and every thread more than that
RUN for the sizes; READ for the leak. One core.
- A task that ends drops its kernel stack without running destructors (`arch/x86_64/sched.rs:3711`, comment there; `reap_killed`,
  `:6606`). On that stack lies a counted reference to the process record: `info` in `dispatch` (`L/mod.rs:647`), for a normal exit
  (`:656`) and for a kill noticed in a call (`:680`, `:726`). The record is never freed, not even when the run ends.
- `gc` empties the record but keeps the storage of its range list (`vmas.clear()`, `L/mod.rs:430`). A swept child with "0 ranges" still
  held 76 MB in my run. The record itself is 416 bytes and a range 40. The 3,859 ranges the code reports for one `rustc`
  (`L/vm.rs:102`) make about 160 KB left by each such `rustc`: some 500 of them use up what the heap has over its floor.
- On purpose: 65,000 ranges, then a loop of fork and exit. Each child leaves 2.5 MB; about 35 bring the heap to its 32 MB floor. From
  then on every Linux `mmap` and `fork` is refused until reboot.
- Threads: at a thread's exit `others` (`L/thread.rs:373-376`) is left on the dying stack too. Its storage is that of a list of all
  threads the process ever had, because ended threads stay in `THREADS` until the process ends (`:491` is the only removal). Same
  expression, run: 1,000 threads one after another leave 5 MB, 2,000 leave 20 MB, 4,000 leave 82 MB.
- A child nobody waits for keeps its whole entry in the table as well; only live processes are counted against 16 (`proc.rs:358`).
- Missing: let go of what is held before the call that never returns; give the list's storage back.

### 4. Page tables are not counted against a program, and nothing but its end gives them back
RUN. One core.
- `held`, which decides who is largest, counts pages only (`L/vm.rs:435`). Tables are counted apart (`L/mod.rs:157`) and nobody asks.
  `munmap` and `madvise` drop pages, never an empty table (`L/vm.rs:1082-1103`).
- Recipe: map 447 GiB with MAP_NORESERVE, write one byte in every 2 MiB, give each page back with `madvise`. Result: held 0 MB, 895 MB of
  page tables, still 895 MB after `munmap` of everything.
- With a second such program the memory was full. A third program wrote one page, and the kernel ended a 300 MB `cargo`, telling the
  person it was the reason. The two that held 1.2 GB went on.
- They are chosen last, after every program that holds more pages, and the card and Activity show them as 0 MB.
- Also: a killed program that holds 0 pages is not waited for (`L/oom.rs:37`), so another is ended at the next look.
- Missing: tables in `held`; empty tables given back.

### 5. `munmap` makes ranges past the limit and past the heap's floor; a fork can then stop the machine
RUN for the ranges; the panic is arithmetic. One core.
- The limit of 65,530 ranges is asked by `mmap` and `mprotect` (`L/vm.rs:981`, `:1146`), not by `munmap`, which cuts one range in two
  (`:1118-1128`). The heap floor is not asked there either (`L/sys.rs:1252` lacks 11). `mremap` does not ask for the count.
- Recipe: one large NORESERVE mapping, then unmap every second page. 1,000,001 ranges took 0.2 s and 40 MB of kernel heap, with one frame
  used; 2,000,001 took 80 MB. The program holds nothing, so the memory rule never picks it.
- `fork` copies the list with a plain `clone()` (`L/cow.rs:123`), which cannot refuse. It runs whenever 32 MB are free. With a
  million ranges the copy needs 38 MB, so a fork made while between 32 and 38 MB are free is a panic. One fork from 120 MB free leaves
  about 42; a few filled pipes (6) bring that into the gap.
- Missing: the count and the floor in `munmap`; a copy that can refuse.

### 6. Buffers that fill after the only heap check
READ. One core.
- *Pipes and sockets.* The heap is looked at when they are made (`L/sys.rs:1252`), and an empty one costs nothing. `write` fills them with
  an append that cannot refuse (`L/sys.rs:697`, `L/sys3.rs:117`), 64 KiB each way. With 256 descriptors a process has about 126 pairs,
  15.7 MB when full. 16 processes make 252 MB; eight are enough for a panic.
- *Open directories.* `open` never looks at the heap and keeps the whole listing in each descriptor (`L/sys.rs:372`, `:382`). A folder of
  10,000 names is about half a megabyte (my estimate) and a process can open it 253 times.
- *Every `write`* first makes a kernel copy of up to 1 MiB that cannot refuse (`:619`).
- None of it is charged to the program, so the memory rule neither sees it nor ends the culprit. It does come back when the program ends.
- Missing: a bound per program, or an append that can refuse.

### 7. Shared pages count in full for each holder: many programs are ended for almost nothing
RUN. One core.
- `held` counts a page once per program that maps it. A 650 MB parent had ten forked children that had written nothing; another program
  had 640 MB of its own.
- When memory was full, a small program went on writing. The kernel ended the ten children, one after another, each giving back 1.3 MB,
  then the parent, which gave 668 MB. Eleven ended; ending the 640 MB program alone would have done.
- Each time the terminal said "It held 650 MB". The code calls the rule "the one that holds the most" (`L/oom.rs:7-9`).
- The same page mapped several times by one program also counts each time. Kept pages of files do not pass the limit check
  (`L/vm.rs:469-482`), so a program that reads four or more mappings of one large file can pass `limit_pages`. At its next own page it is
  ended as "memory is full" on an idle machine (`L/vm.rs:411`, `L/oom.rs:30-33`). This last part is READ.
- Missing: choose by what ending would give back.

### 8. A program that starts another, or gets its first signal, while memory is full is ended itself, and nobody is told why
RUN for the refusal; READ for the rest. One core.
- Page faults and copies wait and end the largest. `map_new` (`L/mod.rs:315`) does neither. It is used for the 128 stack pages of a new
  program (`L/elf.rs`, `build_stack`), for image pages (`L/exec.rs:211`) and for the signal page (`L/signal.rs:302`).
- `execve` has already thrown the old program away (`L/proc.rs:525`) when the stack is refused (`:550-553`). It returns -ENOMEM into
  memory that is gone, and the program dies of SIGSEGV. In my run a 0 MB shell got 0 of 128 pages beside a 1,529 MB program, and nobody
  was ended to make room.
- The terminal shows no sentence for memory. A refused stack page says nothing anywhere; a refused image page says so on serial only.
- Signals: the first caught signal needs one page; refused, the program is killed with status 11 (`L/signal.rs:368-374`).
- This is `cargo` starting `rustc` on a full machine. Missing: the same wait as everywhere else, or the pages before the old image goes.

### 9. "Memory is almost full" may never be shown, just when compiling
READ. One core.
- The card counts "the pages the cache can give back" as free (`L/memcard.rs:102`, `:120`), but `kept_bytes` is "all kept pages, mapped or
  not" (`L/pages.rs:182`). A page some program maps cannot be given back (`:127`).
- On the 6 GB machine of the code's own example the card appears below 183 MB. Kept pages may be up to a quarter of the pool, 1,468 MB. The
  301 MB library the code names, while a compiler maps most of it, is above 183 MB alone: programs are ended and the card never came.
- `mmap` and `brk` use the same sum (`L/vm.rs:271`), so they say yes to memory that is not there.
- Missing: count only kept pages nobody maps.

### 10. A second program is ended because the first is slow to go
READ. One core and a slow disk.
- A program asked to end has 5 s (`L/oom.rs:18`, `:38`). Its pages come back only after its call returns and `gc` has written its changed
  shared file pages. `gc` allows a busy disk 30 s for that (`L/proc.rs:293-294`), and `fs/diskwait.rs:17` says one commit has held the
  volume 10 s.
- After 5 s the next largest is ended, then the next. Missing: the same bound on both sides.

### 11. One page costs more the fuller the memory, with interrupts off
RUN on this host. Any arrangement: one lock for all cores.
- `take_pages` (`frames.rs:184-196`) looks from the top at each split 2 MiB piece, full ones too, and reads each one's own first page.
- On 8 GiB: 0.6 microseconds a page at 1 % taken, 21 at 25 %, 51 at 50 %, 89 at 90 %. Filling took 79 s in the allocator alone. A native
  program asking for a page waits behind it.
- Missing: remember where the last piece with room was.

### 12. A name read at the wrong moment hangs the core
READ, a window of about a microsecond. One core.
- `memcard::name` takes the plain spin lock `i.name` with interrupts on and allocates under it (`L/memcard.rs:41-44`). The run's own loop
  calls it when it posts the card, and Activity for every Linux program each time it lists. Kernel tasks can be preempted there.
- If a Linux program on the same core then faults with memory full and that program is chosen, `end` takes the same lock with interrupts
  off (`L/oom.rs:66`, `memcard.rs:24`). The holder can never run again.
- Not checked: whether Activity ever runs on the run's core. Missing: interrupts off while it is held.

### 13. A program killed while it waits for a shared descriptor never gives its memory back
READ. One core, two programs sharing a file, a busy disk.
- Two calls hold a descriptor's lock while they ask the disk for the file's size: `ioctl(FIONREAD)` (`L/sys3.rs:172-176`) and `fcntl`
  locks counted from the end (`L/reclock.rs:67-78`), though `L/fd.rs:56` says that never happens.
- The other program's `read` holds its own process lock and yields in `fd::lk` (`fd.rs:160`). Killed there, by the memory rule too, it is
  dropped where it stands, lock held. `gc` only tries that lock (`proc.rs:287`): its pages are lost until reboot, as the run's end admits
  (`L/mod.rs:1094`).

### 14. After a large build, window surfaces may be refused with most of the memory free
RUN for the layout, which I chose; how kept pages really fall is not measured.
- A surface needs whole 2 MiB pieces. Kept file pages stay after a run, and one page is enough to spoil a piece. With one in 511 kept (3 MB
  of 1,533), 2,042 MB were free but only 512 MB could be had in whole pieces, which is just the reserve.
- Room is made only when the budget refuses, not when no piece is found (`usermem.rs:311`).

### 15. A hint or a fork can end another program
READ. One core.
- MAP_POPULATE is called "best effort, within the budget" (`L/vm.rs:1035`) but uses the path that ends the largest program for each page
  (`:1037`, `:549`), and a read-only mapping of any size skips the size check (`:990`).
- `fork` does the same for shared mappings it fills first (`L/cow.rs:110-119`), where a fork is meant to answer -ENOMEM.

### 16. Ending a program needs the kernel heap
READ. One core. Listing the programs (`L/proc.rs:121`) and making the sentence (`L/memcard.rs:24`, `:43`) allocate and cannot refuse, inside
a page fault. Frames and heap are separate, so full frames alone are harmless; after 3, 5 or 6 the ending itself is what panics.

### 17. Smaller things
- READ. Activity has 12 rows for native and Linux programs together (`video/activity.rs:40`, `:175`), and 16 Linux programs can live; the
  rest are left out in silence. Its MB, like the card's, leave out tables (4) and count shared pages in full (7).
- READ. `sysinfo` says "free" is the whole pool less the caller's own pages (`L/vm.rs:1278`), so a program that sizes itself by it sees GBs
  on a full machine.
- READ. A program ended by the memory rule while a signal is delivered to it is reported as 11, not 9 (`L/signal.rs:372` over `oom.rs:64`),
  with a log line that blames the stack.
- READ. A window surface waiting to be freed is charged twice against everyone's room: it has left "free" and is also added to the
  kernel's draw (`video/wm.rs:34910`, `usermem.rs:259`). It errs to the safe side.
- READ. On large machines the index of kept pages alone (pages up to a quarter of the pool, on the heap) can bring the heap to its floor.
  Then every Linux `mmap` and `fork` is refused, and nothing evicts for the heap's sake. The holder counts take 2 bytes a page in one
  block (`L/cow.rs:56-58`): 64 MB for 128 GB of memory; refused, no Linux program starts.
- READ, needs two cores and a very narrow moment. `cow_break` ignores `unshare` saying "you were the last" (`L/cow.rs:164`). If the only
  other holder, a program left from an earlier run and swept from another core, lets go during the copy, the frame is never freed.
- READ. If the table of 16 sleepers is full, a program waiting for memory in a call sleeps without the mark that protects its process lock
  (`fs/diskwait.rs:61`). A kill from another core in that instant leaves the lock held, as in 13.
- READ. `mremap` reserves room for 3 new ranges once (`L/remap.rs:83`) and with MREMAP_FIXED may need more; the rest cannot refuse.
- READ. The cache of file names is up to 4,096 paths of up to 4 KB (`L/names.rs:20`): 16 MB of heap, charged to nobody, but bounded.
- RUN here, slower on a real machine. fork, sweep and munmap have no pause: 14, 5 and 18 ms per GiB, with the core's interrupts off.

## Every allocation made for a Linux program

| What | Charged to it | Bounded | Back at its end |
|---|---|---|---|
| data pages | yes, but shared ones to each holder (7) | yes, all Linux together | yes |
| page tables, all levels | no (4); the common budget has them | 1 GiB a process | yes, only then |
| kept file pages | to each mapper | a quarter of the pool | cache, by design |
| range list | no | not through munmap (5) | no (3) |
| process record | no | 16 live; dead ones unlimited | no (3) |
| kernel stack, 32 KiB | no | 64 threads + 16 | yes |
| thread record | no | 64 live; ended ones unlimited | no (3) |
| pipes, sockets | no | 64 KiB each way, no total (6) | yes |
| open directories | no | by descriptors only (6) | yes |
| terminal output | no | no (1) | yes |
| signal, futex, epoll, file-lock tables | no | yes, small | yes |

## Tried and held
- **Charged once, given back once.** RUN: 40 rounds of 4,000 random calls (map, unmap, protect, advise, brk, fork, exit, kernel reads and
  writes, private and shared). `held` equalled the leaves at each of the random checks; pages, budget and free bytes came back to the
  start each round; no drift. It did not cover `mremap`, `execve`, file mappings or threads.
- **Freed while still mapped, or while a translation is cached.** `munmap`, `madvise`, `brk` and a program's end clear the entry, then the
  translation, then free, and all threads of a program are on one core. `mremap` frees nothing. A fork that runs out half way gave
  everything back by reading.
- **Two programs both passing one check.** The budget is checked and booked under one lock, and booked before the frame is taken.
- **A native program ended for a Linux one.** The chooser sees only the Linux table. Pages freed for a native asker cannot be taken by Linux
  programs first: their rule still says 0 while less than the reserve is free.
- **Avoiding the end.** SIGKILL cannot be caught, blocked or ignored; a sleeper is woken; a wait for memory stops at a kill and gives the
  lock back. A zombie is never chosen. Apart from 2, 10 and 13 I found no way to stay.
- **Picking for ever.** Each program is picked once, and the asker ends itself after 30 s at most.
- **Pages against bytes, wrapping counters.** None found in the budget; the sums saturate. The holder count refuses at 65,535 and the page
  is then copied, not shared.
- **Kept pages.** A page is dropped only when the cache is its one holder, asked under the cache's lock.
- **A result half written.** `read` backs its whole buffer before it takes bytes from a pipe; `wait4` keeps the child when its status could
  not be written.

## Not read
- The file systems under `openobj`, `vfs` and `unafs`: what a read or a commit allocates for a Linux program there is not in the table.
- `ldso_core`, the shared loader: whether many `dlopen` calls are bounded.
- `history.rs`, the `selfbuild*` tests, `writepause.rs`; the frontend half of `wm.rs`; everything for aarch64.
- Whether the shell's task, whose core the run is pinned to, is itself ever moved to another core during a run.
