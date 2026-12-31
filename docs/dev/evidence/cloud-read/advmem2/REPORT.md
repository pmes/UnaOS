# advmem2: an adversarial read of the memory rule for Linux programs

Tree read: `abc9db563` (exec-linuxmem). Source paths are under `unaos/crates/kernel/src/`; a bare file name is in
`arch/x86_64/linuxabi/`. Nothing was booted.

**RUN** means a host test made it happen. The tests compile the kernel's own `space`, `table`, `vm`, `cow`, `oom`, `pages`, `thread`,
`fd`, `memcard`, `lines`, `usermem` and `frames`, by path, over the stand-ins of `crates/linuxmem-host`. The scheduler, the disk and the
calls in `proc.rs`, `sys.rs` and `mod.rs` are not in them. My tests are `adv-tests.rs.txt` (append to a copy of `memtests.rs`; one
stand-in, `diskwait::pause`, got a hook so that a test can act where the kernel gives the core away). Output: `run-output.txt`. Each test
states the right behaviour, so a FAILED line is a finding. The crate's own 24 tests pass here.
**READ** means by reading only; what I could not check is said.

Two facts used throughout. All Linux tasks of a run are on one core, and a system call or page fault runs with interrupts off, so other
Linux tasks run only where the kernel gives the core away: a wait, `diskwait::pause`, `fd::lk`, the retry loop. Native programs may be
on any core.

| # | Finding | Sure | Cost |
|---|---|---|---|
| 1 | A child or thread being made when the run ends is missed; its address space is freed under it | RUN in part | a live task on freed page tables |
| 2 | A thread being made while its process is ended for memory is never asked to end | RUN | a program that cannot be chosen again; others end for it |
| 3 | Each child that comes and goes takes half a program's size off its books; after two it reads 0 MB | RUN | wrong card, wrong Activity, wrong program ended |
| 4 | Memory a native program is just taking is counted twice | RUN | the largest Linux program is ended while there is room |
| 5 | Sharing or splitting makes a large holder small | RUN | a 40 MB program ends for a family of 300 MB |
| 6 | The kernel heap has a floor but no limit for all programs together; several checks are not where the taking is | RUN in part | native programs refused; perhaps a kernel panic |
| 7 | 4,096 orphans stop every fork until the run ends | RUN | nothing more can be started |
| 8 | The only mapper of a file is reckoned at half | RUN | the wrong program ends |
| 9 | The limits of 16 live and 64 recorded processes can be passed | READ | processes nobody sees |
| 10 | 27 MB held one page here, one there, spoil 3.5 GB for large pieces | RUN | native surfaces beyond the reserve refused |
| 11 | A small program can end though memory is just coming back | READ | the wrong program ends |
| 12 | Work as long as a program is large, with interrupts off | READ | a core that stands still |
| 13 | Smaller things | READ | |

## 1. A child being made when the run ends has its address space freed under it

State: the root process has ended (or Ctrl-C, the time limit, or the card's button), and another process P is in `fork` at that moment.

1. `fork` asks for room (`proc.rs:42`), then `fork_cow` goes through each readable shared mapping of at most 16,384 pages and gives the
   core away after every 1 MiB (`cow.rs:139-151`, `diskwait::pause`).
2. While P is off the core, the run's loop leaves, takes a snapshot of the table and asks everyone in it to end (`mod.rs:634-637`). The
   child is not in the table yet.
3. P comes back. `pause` answers "you are being ended", but that only breaks the inner loop (`cow.rs:149-151`). Nothing after it asks. The
   child is registered and its task spawned (`proc.rs:86-94`). Then P ends.
4. The run's loop sees everyone in its old snapshot gone. `safe_to_free` stays true (`mod.rs:639-653`).
5. It takes a NEW snapshot and gives back every process that is not freed (`mod.rs:671-677`). It does not ask whether the process is alive
   or was in the first snapshot. The child is in it, alive and ready to run; its page tables, top one included, go back to the pool.

The child is then dispatched on a freed top table. If the frame is not reused yet, it faults and dies. If it is (any native program's
page, or the next Linux run's top table, which tends to be the same frame) the core loads whatever the frame holds: a lost core, or the
old program running inside the new one. If the child holds its own lock then, its memory is never given back and the task lives on.

Recipe: a program maps 64 MiB shared and anonymous and forks in a loop; its parent, the root, exits. P is off the core inside `fork`
almost always, 64 times a fork.

`clone_thread` has the same hole: `thread::wait_all` copies the list of threads (`thread.rs:504`) and waits for those. A thread whose
maker waits in `put_u32` (`thread.rs:287-292`, a page not yet backed) is not in it (READ).

Kill has the milder form: `kill(-pgid)` and `kill(-1)` take a snapshot (`proc.rs:343-348`), so a child in the making escapes, and so does
the child of a program ended for memory.

RUN (`a12`): P is asked to end in the pause and `fork_cow` still makes the child's space. Steps 2, 4 and 5 are READ: `mod.rs` is not in the
host crate. One core is enough; the damage is worse with a second one taking frames. The Log Out walks again and again (`mod.rs:978-1004`)
and marks the person first, so it is not hit.
Missing: `fork` and `clone` ask whether the caller is being ended just before they register, and the last loop frees only what has ended.

## 2. A thread being made while its process is ended for memory lives on, and the process cannot be chosen again

1. Memory is full. The largest program calls `clone` with `CLONE_PARENT_SETTID`, the address in a page it has not touched.
2. `put_u32` must back the page, is refused, and asks `oom::again` (`thread.rs:287-289`). This program is the largest, so it is ended:
   `oom::end` marks it and asks each thread there is to end (`oom.rs:76-87`).
3. The store fails and the answer is thrown away (`let _ =`). `clone_thread` goes on: a new thread with a kill switch nobody has asked
   (`thread.rs:293-315`).
4. The caller ends. The new thread does not. The process never counts as gone (`proc_reaped` wants every task gone, `thread.rs:423-429`)
   and keeps all its memory.
5. It is never chosen again: only programs with `oom == 0` are looked at (`oom.rs:46`). After 31 s (`ENDING_MS`) it no longer counts as
   ending either (`oom.rs:38-40`), so the next largest is ended, then the next.

RUN (`a04`): the new thread is not asked to end; 72 s later the process is alive and gave back 0 pages; a small program touches a page
and `cargo`, innocent, is ended. RUN (`a13`): when memory comes free, the surviving thread takes 90 MB more.
It dies only if it touches a new page while memory is full, or by a kill from outside. The same happens without step 1's trick when any
thread is waiting in `clone` (for the disk, say) while the process is ended or killed. One core is enough.
Missing: after `clone_thread`'s waits, is the process being ended?

## 3. Each child that comes and goes takes half a program's size off its books

`fork_cow` counts, for each page the parent shares, the part that is now the child's to answer for (`shared_once_more`,
`space.rs:163-166`, called at `cow.rs:169`): with two holders, half a page. When the child runs another program or exits, nothing gives
that half back to the parent. The next fork takes another half. The books are put right only by `measure`, which runs only when memory is
already full (`oom.rs:44,48`) or a fork failed half way (`cow.rs:180`).

RUN (`a01`): a program holding 200 MB of its own reads 200, then 100 after one child, then 0 MB after two, and stays there. Every shell,
`make` and `cargo` does this.

What follows:
- **Activity** shows "0 MB" for it (`video/activity.rs:178`).
- **The card** names another program. RUN (`a02`): hog holds 200 MB, small holds 60; the card says "small is using 60 MB of 319 MB".
- **The wrong program ends.** The choice measures again, but only a program whose lock is free (`oom.rs:47-48`); for others "its last
  reckoning stands", which can be 0. RUN (`a03`): hog holds 300 MB and one of its threads is in a call that waits with the lock held;
  `cargo` with 60 MB is ended. So a program that has forked twice is passed over while
  one of its threads is in a slow disk read (a read that waits on a pipe gives the lock back between tries).
- The terminal's "It held N MB" uses the same number.

The other way too: the size of a holder that is not the forker is not lowered when a third holder comes. Between two measures the sizes do
not add up to the truth in either direction. The crate's `f07` tests call `measure` before they add up, so they do not see it.
Missing: nobody reads `size()` as true unless it was measured since the last change of holders.

## 4. Memory a native program is just taking is counted twice against Linux programs

A native `sbrk` asks once for all its bytes, which are then "pending", and takes the frames one by one (`arch/x86_64/memory.rs:4450-4479`).
Until it settles, each frame taken has left the free count AND is still in pending. The Linux rule subtracts both (`usermem.rs:259-265`).
Loading a native program (`arch/x86_64/elf.rs:459-504`) and a window's surface (`video/wm.rs:34694-34701`, then `commit`) do the same.

So a native ask of n bytes looks like up to 2n just before it settles. If the Linux room is between n and 2n, it reads 0. A Linux program
that touches a page at that moment gives all kept file pages back, is still refused, and the largest is ended.

RUN (`a08`): Linux room 99 MB; a native program takes 60 MB; just before it settles the room reads 0 with 551 MB free (the reserve is
512). A small program touches one page and the 700 MB program is ended. About 39 MB were there to have.
A native window is 64 MiB, so this needs a Linux room under about 128 MB, exactly the state of a big build. The window is as long as
the taking: up to 16,384 zeroed pages (milliseconds, not measured). `sbrk` runs with interrupts off, so it needs the native program on
another core; the loader may also be interrupted on the same core (not checked). The card can also come falsely.
Missing: is a grant being spent before a program is ended for it? One wait before the choice would do as a check.

## 5. "The largest" is not who holds the memory

- **A family.** Shared pages count 1/n for each holder. RUN (`a05`): a parent with 300 MB and 12 children that share it are 23 MB each;
  `cargo` with 40 MB is ended. That gives 40 MB; the family's 300 MB stays. Any program can do it: fork up to the process limit and let
  the children sleep. Then its members go one by one, youngest first, and each but the last gives back little more than its page tables.
- **Many small ones.** RUN (`a06`): twelve programs of 34 MB (408 MB) beside a `cargo` of 40 MB: `cargo` is ended. A bomb of small
  programs stays under the rule and the honest larger ones go first.
- A shared page written by a child is charged to the writer. That is right.

The design states the 1/n rule on purpose; this is what it lets through.
Missing: nothing looks at what a family (a parent and its children) holds together.

## 6. The kernel heap: a floor, no limit in all, and checks that are not where the taking is

The heap is 256 MiB (`allocator.rs:40`). What a Linux program makes the kernel keep is checked against "at least 32 MiB left"
(`vm.rs:286-290`) and at most 32 MiB each (`space.rs:65`). None of it is in the heap pool's books, so the native rule does not know of it.

a. **All together it is not limited.** 256 descriptors are 126 socket pairs or so, 15.75 MiB by the books. Sixteen programs can bring the
   heap down to the floor. Then native programs are refused: their room in the heap is half of what is free (`usermem.rs:261`), at most
   16 MB, less what they hold; the copy of a program's file (`usermem.rs:944`) and folder lists come from it. READ.
b. **A pipe can hold twice its charge.** RUN (`a09`): write 65,535 bytes, then 1. The buffer doubles: 131,070 bytes for 65,536 charged
   (`fd.rs:42-44`). So eight programs with full socket pairs, not sixteen, reach the floor.
c. **The check and the taking are apart.** `fork` is checked at the call's start (`sys.rs:1261`). `fork_cow` then may give the core away
   (finding 1) and only then copies the list of ranges (`cow.rs:155`), without asking again. A full list is 65,530 entries of 40 bytes,
   2.5 MB. Fifteen such programs in `fork` at once, all let in at 33 MB free, ask for 37 MB. The copies are refusable, so the forks fail,
   but the heap is then at a few hundred KB, and most of the kernel's allocations are not refusable: the next that fails is a panic.
   READ; the arithmetic is mine, no boot.
d. **Opening a folder.** `heap_low` is asked once, the whole list is built with allocations that cannot be refused (`sys.rs:372-379`,
   `list_dir`, `show`; the backend's own list beside it), and only then is it charged. `show` asks the disk per name and can wait, so
   several programs can build lists at once. A folder of some hundred thousand names, or many programs opening one of some ten
   thousand near the floor, empties the heap. READ; I did not read the volume's `read_dir`.
e. **Not counted:** each range of a file keeps the open file alive (`Pin`: a path and a name, a few hundred bytes). Open, map, close,
   65,000 times, and one program holds as many open files with no descriptor. Its "list" counts 40 bytes each. Only the floor stops it.
f. When the maker of a pipe has ended and its child still has it, no live program answers for it: the charge is on the dead one's books.

## 7. 4,096 orphans stop every fork until the run ends

An ended child nobody waited for keeps a small record. A child whose parent ends goes to process 1 (`table.rs:235-242`). Process 1 is the
run's own program (`cargo`, `make`), not an `init`; it waits for the children it knows. The records of the others stay. At 4,096
`room_for_one` answers EAGAIN to everybody (`table.rs:184`), whoever caused it.

RUN (`a10`): 4,096 times a child makes a grandchild and exits, and the grandchild exits. One process is alive, and fork answers EAGAIN.
It stays so until the run ends. A program can do it on purpose in seconds; a long build with daemon-like helpers does it slowly. Also a
single living program that never waits stops the others' forks in the same way.
Missing: an orphan of process 1 needs no record (nobody made it who could ask), and the limit is per table, not per parent.

## 8. The only mapper of a file is reckoned at half

The cache of file pages counts as a holder, so a page only one program maps is "half" that program's (`space.rs:80-82,107`). But when the
program ends, the page is idle and can be given at once (`cow.rs:91`): its end gives all of it.
RUN (`a11`): a program maps and reads 300 MB of a file; `cargo` holds 200 MB. Reckoned 150 to 200, so `cargo` is ended and gives 200;
the mapper would have given 300. Kept pages are at most a quarter of the pool, which bounds the error at an eighth of it.
The comment at `space.rs:80` ("what its end gives back") is not true here.

## 9. The limits on processes can be passed

`room_for_one` is asked first and `register` comes last (`proc.rs:42,87`); between them the core may be given away (finding 1). Up to 15
programs can all pass at 15 alive, so 30 can be alive. The table takes any number (`table.rs:356`), but `snapshot` returns the first 64
(`table.rs:152,172`). With enough that ended in the last 50 ms (they keep their record until swept), the 65th and later records are
seen by no kill, no sweep, no choice of the largest, no Log Out and no end of a run until earlier ones go.
READ. Reaching 30 alive is easy (1 MiB of shared memory each, fork together); passing 64 needs 35 or more exits within 50 ms.

## 10. A few megabytes spoil gigabytes for large pieces

RUN (`a07`): in a pool of 4 GB a program touches all it can, then unmaps all but about one page in each 2 MiB piece. It holds 27 MB. The
pool says 4,061 MB free, the budget grants a native program 2,044 MB, but the largest whole piece is 520 MB: the reserve and what was
never touched. `make_whole` helps only against kept file pages.
A native surface or key run is at most 64 MB and single native pages come from the split pieces, so the reserve covers these: it bites
when native programs together want more than the reserve (512 MB or an eighth) in whole pieces. The program is small in every list.

## 11. A small program can be ended though memory is just coming back

In a system call the 30 s of waiting are one clock for the whole call, started at the first time the disk was busy (`diskwait.rs:45-50`,
`mod.rs:228-235`), not the time spent waiting. A call that met a busy disk early and is still running 30 s later has none left. If it
then needs a page while a large program that exited BY ITSELF has not been swept yet (it counts as "ending", so nobody is chosen,
`oom.rs:37-42`), then `w.again()` is false at once; the second chance is given only when someone was ended for memory (`oom.rs:63`: a
normal exit has `oom == 0`); and the caller ends itself (`oom.rs:69-71`), though the pages come back in some 50 ms. READ. One core.

## 12. Long work with interrupts off

READ, sizes estimated and not timed. All in a system call or page fault, so interrupts are off and nothing else runs on that core:
- `munmap`, `mprotect`, `madvise` and the sweep of a dead program walk page by page with no pause (`vm.rs:1099-1176`,
  `space.rs:527-556`); each freed page takes two global locks. 5 GB is 1.3 million pages.
- Choosing the largest measures every program (`oom.rs:46-50`), at each choice; sixteen that share 5 GB are 21 million entries.
- `proc::gc` writes a dead program's changed file pages home in one go, without a pause (`table.rs:409`, `vm.rs:629`: only a program's
  own call pauses). It runs in whichever Linux call happens to wait. Many changed files mean a long stop for all.
- `take_pages` for more than one page scans every split piece (`frames.rs:162-205`); finding 10's program makes that all of them.

## 13. Smaller things (READ)

- **The card can come too late.** It looks every 100 ms (`memcard.rs:156`) and speaks below a quarter of the reserve, 128 MB. A program
  that touches as fast as it can may take that in less. "The person is told before a program has to end" is then not true.
- "X was stopped from the memory card" names the largest; the button ends the whole run, every program of it (`memcard.rs:150-154`).
- `oom.rs`'s head says the toucher waits "holding nothing". In a system call it holds its process's lock (`cow.rs:219-227`,
  `vm.rs:557-569`), which is why finding 3's lock case is common when memory is full.
- `sys2.rs:77-78` says the forking call does not yield before the child's thread id is stored. It can: `clone_settid` may need a frame for
  either page, and waits. The child can run first and read the old id.
- `clone_settid` can wait on the child's space (`sys2.rs:91`); then the child's books are measured, not the caller's, whose lock is
  taken: the caller's last reckoning stands (finding 3).
- Fixed tables shared by all programs of the run, which one can fill to refuse the others: 64 threads, 16 processes, 1,024 record locks
  (`reclock.rs:20`).
- A `mremap` to a fixed place that finds no frame for tables answers -ENOMEM after what lay there is gone (`remap.rs:133-153`). It says
  "before anything has moved", which is true of the old place only.

## Question 1, thing by thing

| What the kernel gives | On the program's books | Bound | Comes back |
|---|---|---|---|
| Data pages, page tables of all levels | yes | pool less the reserve | yes |
| File pages kept | half of a mapped one (8) | a quarter of the pool | when idle, on demand |
| List of ranges | from the last measure only | 65,530 entries, 2.5 MB; double while it grows | at exec and end |
| Open files held by ranges | no (6e) | the floor | with the range |
| Pipes, socket pairs | yes, up to half the truth (6b) | 32 MiB each | with the last end |
| Folder lists | yes, after they are built (6d) | 32 MiB each | at close |
| Read and write buffers | no | 1 MB per process at once (its lock is held) | at the call's end |
| Thread and task stacks | no | 64 threads and the processes, 32 KiB each | yes |
| Descriptors, epoll lists, eventfds | no | 256 per process | yes |
| Signal, futex, thread, alternate stack records | no | per task | yes |
| Record locks | no | 1,024 in all | yes |
| Records of ended children | no | 4,096 in all (7) | when waited for |
| Terminal text | no | 256 KiB and one line of 4 KiB | yes |

## Tried and held

- **Every page charged once and given back.** The crate's random test held here (forks, unmaps, protects, copies, shared maps). By
  reading: failed `install`, failed `fork_cow` half way, exec's `reset`, kill in a call. A failure after `share` gives the hold back.
- **Frames freed while a translation is cached.** `drop_pages`, `prune`, `release` and `drop_page` all cut, flush, then free. Processes of
  a run are on one core, and a dead one's tables are freed only when its tasks are gone (but for finding 1).
  One order is wrong and held only by the arrangement: `cow_break` gives the shared frame back (`cow.rs:203`) before it changes the entry
  and flushes (`:210-213`). If the other holder let go in between, the frame would be free while still mapped. It cannot today:
  nothing between gives the core away and every holder is on this core.
- **A lock left taken by a program ended in a wait.** `diskwait` marks the wait as "do not end here", and it stops at its next look. With
  the table of 64 such waits full, the mark is missing, and I looked for a way to have a program ended there: a sleeper that is asked
  to end is woken and leaves by itself; only a kill from another core between one check and the sleep would do it. No recipe found.
- **Mid-call endings that leave something half done.** Read consumes a pipe only after its buffer is backed; `wait4` forgets the child
  after the status is stored; the futex and signal paths store first or keep the reason. Held.
- **A program that avoids its end** by blocked signals, spinning in ring 3, or being a zombie: the kill does not ask the signal table, the
  timer ends a spinner, a zombie is not a candidate. Only finding 2 avoids it.
- **The ending needs memory.** Snapshot, thread walk, message and name use no heap; the crate's test with a dry heap holds.
- **It picks for ever.** Each choice marks one; a marked one is not chosen again; two within one moment are kept apart by the waiting.
- **Two Linux programs both passing the check.** The ask is pending under one lock before the frame is taken. The reserve held.
- **A Linux program ending a native one.** No path found: native programs are not in the table.
- **Counters.** Bytes and pages are converted where they meet (`no_room`, `size`, `sysinfo`). Subtractions clamp. A frame's count stops at
  32,766 holders and refuses. `IDLE` balances over keep, share, unshare.
- **The terminal's line** at 4,096 bytes and one past, with broken characters; the 256 KiB buffer. Held, by the crate's tests and reading.
- **The Log Out** during a fork: it marks the person, then walks until nobody is left.

## Not read, not checked

- `ldso_core`, the file system below `fs/openobj.rs` and its folder lists, the disk drivers, `selfbuild*.rs`, `history.rs`,
  `writepause.rs`, `writeyield.rs`, most of `sched.rs` (only spawn, yield, sleep, reap, kill, dispatch), the screen side of the card.
- `meta.rs` and the first part of `elf.rs`: not read. aarch64: not read (the Linux layer is x86 only).
- No timing and no boot. Findings 1, 4 and 6c would be worth one each.
