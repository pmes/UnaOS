# advmem, second read: the cures at abc9db563, and the rule that is to replace one of them

Read on this branch at the merge 353a825f7b. Nothing was booted. Paths are under `unaos/crates/kernel/src/`; `L/` is `arch/x86_64/linuxabi/`.
RUN = the kernel's own files did it in a host test; READ = by reading alone; PAPER = thought about a rule that has no code yet. My tests are
`probe2/rounds.rs`, `runs.rs` and `tree.rs`, what they printed is `probe2/OUTPUT.txt`. They run in the frame of `crates/linuxmem-host`, with
`remap.rs` compiled for real as well.

**In short.** Most cures hold beyond the state my first harness used. Three things do not. A thread made while its process is being ended
survives, and the memory stays with it (A). The new way to say who is the largest lets a large program hide (C, D). The new way to print
lines can keep the shell's loop from returning (B). Their 24 tests pass here too. The planned rule over the process tree cures C, and finds
one runaway compiler. But where nobody holds half, it ends the shell and everything in it, and a program can bring that about.

## Findings, worst first

### A. A program that is ended for memory while it makes a thread is not ended, keeps its memory, and is never chosen again
RUN with the kernel's own `clone_thread`. Older than the cures. One core.
- `clone_thread` writes the new thread's number to the caller's memory (`L/thread.rs:288`) before it puts the thread on the list (`:307`)
  and starts it (`:313`). That write can need a page.
- With memory full and the caller the largest, the rule ends the caller there: it asks every thread *on the list* to end. The write fails,
  its answer is thrown away, and the call goes on. The new thread gets a kill switch of its own that nobody has asked.
- Result: the process was asked to end, the thread was not. A minute later the process still lived with its 300 MB, and `oom` is set, so it
  can never be chosen again. The others wait 31 s, then the next largest ends.
- The thread ends if it touches a new page. One that sleeps or spins stays to the end of the run.
- On purpose it is easy. By accident it is rare: a library has usually touched that page just before.
- `fork` has the like: a program already asked to end goes on in `fork_cow` and gets its child (RUN), which `L/proc.rs:87-94` starts (READ).
- READ: at the end of a run that is worse. The run's loop asks all to end and waits for them (`L/mod.rs:634-650`). A program asleep in
  `fork` wakes, makes its child and goes. The loop then frees the memory of everyone still listed (`:671-677`), the new child too, whose
  task is waiting to run on tables that are free by then. `fork` gives up the core once for each MiB of a shared mapping it fills
  (`L/cow.rs:149`). It takes Ctrl-C at that moment.
- Missing: the question "am I ending?" in one step with putting the new task on its list.

### B. A program that keeps printing can keep the shell's loop from ever returning (new, from the cure of 1)
RUN for the loop; READ for the speeds. One core.
- `drain_out` now takes 1 KiB at a time until the terminal buffer is empty (`L/lines.rs:21-41`). Before, it took what was there once.
- While it hands out lines, the taker sleeps whenever its 512 lines are full (`shelltask.rs:263-284`). Then the program runs and writes more.
- With a stand-in program that writes 4 KiB each time 512 lines have been taken, one call gave 5,097,984 lines. It came back only because
  the stand-in stopped at five million. Before the cure one call could give 131,072 at most.
- While it does not return, the run's loop does nothing else (`L/mod.rs:608-624`): no Ctrl-C from its own key pump, no ten-minute limit,
  no memory card, no Stop button. `linux /apps/BUSYBOX.LNX yes` should show it.
- Missing: a bound on one call, for instance what the buffer held at its start.

### C. A large program with idle children is no longer the largest (new, from the cure of 7)
RUN. One core.
- A page now counts divided by its holders. A program with 1,100 MB and 11 idle forked children had a size of 93 MB, and so had each
  child. When memory was full, `cargo` with 280 MB of its own was ended.
- The same with 1,000 MB of shared memory in 12 programs: `cargo` (320 MB) was ended, then the small program that asked. The twelve lost
  nothing. They go only when nothing larger than 85 MB is left, and then only the last one of them frees anything much.
- At e565e58a3 the group would have gone first. That rule ended children for nothing; this one ends bystanders. On purpose it needs only
  `fork`. In a build it is unlikely: compilers do not keep idle children.

### D. A program's size is wrong whenever nobody has just reckoned it: the card, Activity, and the choice itself
RUN. One core. It outlives the change of rule, if Activity keeps today's figures.
- The shares are kept as pages come and go, but nothing tells a parent that a child has gone (`L/space.rs:56-57` says so). It is put
  right only by `measure`, and only the memory rule calls that, when memory is already full, or a fork that failed.
- A program with 300 MB of its own whose children came and went one by one: 300, 150, 0, 0, 0 MB. Two children are enough for 0.
- **The person sees this in every build.** `cargo`, `make` and a shell start each compiler with a fork, so from the second one on they
  stand in Activity with nearly 0 MB. The memory card names the wrong program: "other is using 60 MB of 511 MB" beside a `make` with 300.
- **The choice too.** A program in a system call holds its own lock, so it is not reckoned (`L/oom.rs:48`). One with 260 MB that had
  twice forked and was reading a file counted 0 MB, and `cargo` with 150 MB was ended.

### E. One program can stop everybody's `fork`, and a whole run can lose it by accident
RUN. One core.
- The list of ended children nobody waited for holds 4,096 for the whole run, not for each parent (`L/table.rs:122`, `:184`). At 4,096
  every `fork` answers EAGAIN, also for a program that has no children.
- *A parent that never waits:* 4,096 forks and it is so. It clears when that parent ends.
- *Orphans:* when a parent ends first, its living child is given to process 1 (`:239`). If process 1 waits only for its own, as `cargo` may,
  each such child stays to the end of the run. A program that starts 4,096 background helpers does it.
- *A program that faults* does not pass its children on at all: `note_fault` calls `finish`, not `orphans` (`L/mod.rs:245`), and `gc` calls
  it only for a killed one (`table.rs:397-401`). The living child still names the dead parent, and nobody can ever wait for it.
- At e565e58a3 there was no such limit. A build of 111 programs comes nowhere near it. Missing: a count per parent; the first process's
  orphans dropped at once; `orphans` for a fault.

### F. A typed line is not shown when Enter is pressed (new, from the cure of 1)
RUN for `drain_out`, with what `pump_keys` puts in. One core.
- `pump_keys` adds the typed text and a newline to `pend` and calls `drain_out` (`L/mod.rs:467-473`). The new `drain_out` looks for newlines
  only in what the program wrote, not in `pend`.
- After "hello" and Enter nothing appears. With the program's next line both come as one text, "hello\nanswer".

### G. One file mapped several times still ends a program on an idle machine (the second half of 7, not closed)
RUN. One core.
- The limit for one program still counts whole pages (`L/oom.rs:32`, `L/vm.rs:420-422`). A program read a 900 MB file through five
  mappings. With 3,185 of 4,096 MB free, its next page of its own ended it: "the memory for programs is full. It held 1,313 MB."

### H. The kernel heap: the floor holds against one program, but who keeps it down is never ended
- RUN. With the heap under its floor because of one program's pipes, another program's `mmap` answers ENOMEM and its pipe is refused.
  Nobody is ended for it, for the memory rule acts only for frames. By the sums of my first report, some three or four programs with 32 MB
  each can bring it there and keep it there.
- RUN. A pipe is on the books of the program that made it. The maker ended and its child kept 512 full pipes: 32 MB of heap, and a child
  of 4 KB.
- READ. A folder's listing is built whole, with appends that cannot refuse, and only then charged (`L/sys.rs:372-380`, `:250`, `:280-305`).
  It asks the disk for each name and can sleep there. By my estimate 16 programs that open a folder of 20,000 names together need more than
  the floor, and all have passed the check by then.
- READ. A shorter file on a volume without that step is read whole into the heap, up to 128 MB, the same way (`L/sys3.rs:332`).

### I. Ctrl-C in the shell window ends the run's own loop, and Linux programs are over until reboot
READ, not from these commits; it matters more since B. Not checked: which of the two key readers gets the key first.
- In the window, Ctrl-C on a running `linux` line asks the shell's job task to end (`shellux.rs:131`, `shelltask.rs:484-514`). That task is
  the one inside `run_path`, and it is dropped where it stands.
- `ACTIVE` stays set (`L/mod.rs:441-446`), so every later `linux` says another one is running. Nobody ends the programs or frees their
  memory at the end of the run.

### J. Smaller
- READ. One table still keeps a freed address. When a dynamic program has been loaded and its stack is refused, `run_inner` frees the
  address space without `ldso::forget` (`L/mod.rs:539-543`; the path for a failed load has it). The loader's record stays under that address.
- RUN. One program can still push another's words out: B's error line was gone after A wrote 280 KiB before the shell looked, and nothing
  says that some was lost. As before the cures.
- READ. When the heap cannot give 1 MiB for a write-back, it is called a busy disk (`L/vm.rs:679-687`). It does not try a smaller piece, and a
  program that is ending loses those changes after 30 s, though the disk was well.
- READ. While the heap is low, the run's loop drops up to 4,096 kept file pages ten times a second (`L/memcard.rs:160`), also when the heap
  is low for another reason. A build then reads its libraries again and again.
- READ. Activity still has 12 rows for everyone (`video/activity.rs:40`), and a window surface waiting to be freed is still charged twice.
- A line of more than 4,096 bytes is shown in pieces, each as a line of its own. Nothing of it is lost. The writer is not blocked.

## The rule over the process tree, judged as an idea

The rule: frees(P) is what comes back when P and all below it end: frames whose every holder is in that subtree, page tables, heap charge.
Start at the run's first program. While one child's subtree has at least half of the current node's frees, step into it. End the subtree
where you stop, whole. And: ending is a state set first; an address space is freed only by the last task leaving it.

I wrote that reckoning and that walk as a test over today's process records (`probe2/tree.rs`), without the heap charge. "[sh 1009 > rustc1
701]" is the way it took, in MB.

**Verdict.** The figure is right: forking cannot shrink it, and C is cured. The walk is right when one branch clearly holds the most. As
worded it breaks in three places: with no branch at half it ends the typed program and everything with it; today's tree has holes; and
"the last task leaving" does not exist for a killed program.

**1. The walk.** RUN, all of it.
- *Right:* one compiler of 700 MB under `sh`, `make` and `cargo`, beside another of 200: it ends that compiler alone. My C (1,100 MB with 11
  idle children, beside `cargo`): it ends the hog with its children.
- *Too high.* When it stops at the first program, the run is over.

  | In the shell | What ends |
  |---|---|
  | a hog of 490 MB and ten jobs of 51 | all twelve, the shell too |
  | two hogs of 500 MB and an editor | the shell, both hogs, the editor |
  | a build whose compilers hold 1,525, 800 and 800 | `cargo` and all three: the largest has 47 % |
  | three compilers of 350 MB | `cargo` and all three, as they intend |

  The third is the ordinary shape of a build with three at once. A wrapper script does no harm: it is passed through.
- *Too low.* "At least half" is asked anew at each step, so what is ended can be far less than half of the whole. Eight programs, each the
  child of the one before and each holding no more than all below it (512, 256, ... 8, 9): 1,027 MB in all, and it ended the last one, for
  9 MB. The next shortage then ended the other seven.
- *Copy-on-write:* a child that has written nothing frees only its tables, so it never draws the walk. One that has rewritten most of what
  it shared does, and rightly: that much comes back. Pages shared by two children count at their parent, as they say.

**2. Who belongs to whom.** Today a living child of a program that ends is given to process 1 (`L/table.rs:239`). `exec` changes nothing,
threads are no nodes, and no call sets a parent. So nobody can make itself the child of a neighbour (READ).
- *It can make itself an orphan*, by a double fork. Alone, that does not hide it: it becomes a branch of process 1 and is found there.
- *An idle orphan spoils the choice.* RUN: a hog of 1,000 MB forks a helper twice, without `exec`. Before the middle one exits: `[sh 1037 >
  hog 1005]`. After: `[sh 1036]`, and the shell, the editor, the hog and the helper all end. The two share every page, and only process 1
  stands above both. Many daemons start their helpers just so.
- *A swarm of orphans does the same.* RUN: nine of 120 MB took the shell and the editor with them.
- *After a fault the branch is lost.* RUN: the hog's parent died of a fault, and faults give nobody to process 1 (E). The hog's 1,200 MB were
  in no subtree, and the walk ended a 100 MB editor. The same happens to everything below that hog, and to frames shared with it.

**3. Holders that are no program of the tree.**
- *The cache of file pages.* RUN: 100 MB of its own and a 301 MB library mapped count 100 or 401 MB, as the cache is outside or not. Those
  frames can be had once the program has ended. If the cache counts as outside, a program can put up to a quarter of the pool out of sight
  by mapping a large file. The rule has to name the cache.
- *Native programs and the kernel* hold no frame of a Linux program (READ: only `cow.rs` shares, and only the Linux layer calls it).
- *Changed pages of a shared file* are the program's own and come back, but only after they are written: up to 30 s with a busy disk.
- *A program of an earlier run* that hangs in a kernel call holds frames, is in no tree and cannot be ended again (`table.rs:281`).
- *Pipes* are charged to their maker, also when a child or an orphan has them (H).

**4. The count when memory is short.**
- *Cost.* RUN: every node at once, in two walks over all pages: 57 ms for five programs with 5,502 MB mapped in all, on this host. It grows
  with pages, not with programs or maps. At most 16 programs live at once, whatever the build starts in all, and the 43,000 maps play no
  part, for page tables are walked and not ranges. If interrupts stay off for it, that is a long time on that core.
- *Memory.* Yes, it needs some. A frame has a count of holders but no list of them, so who they are is found only by walking every program.
  My way takes 3 bytes a frame, 3 MB for 4 GiB. That has to be set aside beforehand. Without it each frame is looked for in every program.
- *Programs that are on their way.* RUN: a child that shared all of an 800 MB hog had ended but was not swept yet. Counting the living only,
  the hog held nothing, and the walk went to the editor. 50 ms later it was right. So ended programs that still have their memory must be
  in the count, but their children no longer hang on them.
- *Programs in a call* hold their own lock, and the counter cannot take it (RUN). Left out, their frames look held from outside, and every
  sharer looks small: that is D again. In a build somebody is nearly always in a call that reads a file.
- *Fork and exit during the walk:* with one run on one core and interrupts off, nothing moves. The child of a fork is counted as holder from
  `fork_cow` on and is in the table only after `register`; nothing sleeps between the two today (READ), and nothing may be put there.

**5. The threshold.**
- *Ties.* RUN: two like children are each a little under half, for the parent has pages too. So a tie stops the walk above them.
- *Just under it:* a hog that splits its memory between two children is never picked by itself. Whoever stands above both goes with them,
  and if they are orphans that is the whole run.
- *Just over it, by offering a child.* RUN: a hog keeps 500 MB and gives a child 505. The child is ended, the hog starts another, three times
  over, and lives. Each time half of the memory does come back.

**6. After the ending.** RUN on today's rule: the page came 120 ms after the ending, and no second program was asked, for `again` waits
while one that was ended still has its memory (`L/oom.rs:37-42`). That can carry a subtree, if
- every program in it has the mark before the first one is asked to end, for the wait goes by the mark;
- a new child or thread cannot appear without it (A). Today it can, and then the wait runs its full 31 s and a second subtree goes;
- the one that asks is told when it is in the subtree itself, as today.
- After a walk that went too low, the memory is back but too little, and a second subtree ends rightly by the rule (the chain in 1).

**The state "ending", and "freed by the last task leaving".** Where the question has to stand. Today none of these asks it: the four calls
ask only whether the person's session has ended (`L/sys.rs:1357-1360`).

| Place | Today | Mark |
|---|---|---|
| `fork`, entry | `L/proc.rs:41` | READ |
| `fork`, after the copy, in one step with `register` | `:48`, `:87`, `:94`; it can sleep in the copy | RUN: the copy goes on |
| `clone_thread`, in one step with the list | `L/thread.rs:288`, `:307`, `:313` | RUN: finding A |
| `exec`, before the old image goes | `L/proc.rs:211` | READ |
| `exec`, after the load, before the new start | `:243`; the load can sleep for long | READ |
| the first process of a run | `L/mod.rs:586-603`, registered and then started | READ |

- Asking at entry and at the point of no return is not enough. For `fork` and `clone` the second question and the entry in the list must be
  one step under one lock, or the ender walks the list in between.
- *Roads that pass none of them:* page faults and calls that take pages. They make no new task, but one part of an ending subtree could ask
  for a page and have a second subtree ended. `again` asks only the caller's own mark, so the whole subtree needs it.
- *A killed task never leaves.* READ. The scheduler drops it where it stands (`arch/x86_64/sched.rs`, `reap_killed`), often in the middle of
  its own code. It frees nothing, and the scheduler, with interrupts off, cannot wait for the disk while changed pages are written. Somebody
  else has to do it. What must hold is that every task is gone and no new one can come, not who frees.
- *Spaces that never had a task:* a fork that fails half way (`L/proc.rs:50`, `L/cow.rs:179`), a load that fails (`L/mod.rs:503-542`).
- *Freed by others today:* `gc` in any program's call (`L/table.rs:393`), the run's loop (`L/mod.rs:677`), and `left_settle`, also from
  another core (`:319`).
- *`exec` with other threads alive* frees the old pages first and asks the others to end afterwards (`L/proc.rs:211`, `:248`).

**Their test a06.** I cannot rule on it. No test of that name is in the tree at abc9db563, and none of mine is called so. If it is a newer
test of theirs, I need its text. Of the tests I do know:
- *Theirs, `f07`* (shared pages counted in shares) asserts that the 190 MB private holder ends and the family of 200 MB lives. RUN with all of
  them under one shell: nobody has half, `[sh 495]`, and everything ends. That outcome must change under the rule, and it changes for the
  worse for the person.
- *Mine, `r07_a_large_program_hides_behind_idle_children`* asserts that `cargo` is not the first to end. It fails today and should pass:
  RUN, `[sh 1406 > hog 1125]`.

### The first form, withdrawn by its writers: "the largest run"
Kept because it shows why. The victim was to be the largest run, all that came from one typed command, sized by the frames whose every holder
is in it.
- READ. The kernel lets one `linux` line run at a time (`ACTIVE`, `L/mod.rs:441`); the process table *is* that run, and what is left when the
  typed program ends is ended (`:633-637`). So the largest run is always the only one, and a shell would go for one of its jobs.
- RUN. The hog of C as one run is 1,125 MB, against 280 for `cargo`. As twelve runs that share, 2 MB each; as two, 2 and 23 MB. Together they
  held 1,100 MB nobody answered for, and ending them one by one gave 2 MB eleven times and then 1,104.
- READ. The process group could not have carried it: `setpgid` puts any program into any group, also a neighbour, without asking whose
  child it is (`L/proc.rs:378-391`), and `setsid` is open to all.

## The sixteen

| # | What | Now | Seen by |
|---|---|---|---|
| 1 | output without a newline | memory closed; **made worse** beside it (B, F) | RUN |
| 2 | a dead program's address | closed; one load path left (J) | RUN, READ |
| 3 | records left by exits and threads | closed; the new limit is a new way to stop `fork` (E) | RUN |
| 4 | page tables not counted | closed | RUN |
| 5 | ranges without limit | closed, by every call I tried at the limit | RUN |
| 6 | pipes, sockets, folders | closed in the probed state only (H) | RUN, READ |
| 7 | who is the largest | closed in the probed state only; **made worse** the other way (C, D); the limit is not closed (G) | RUN |
| 8 | exec and first signal on full memory | exec closed; the signal goes the same way | RUN, READ |
| 9 | the low-memory card | it comes; it may name the wrong program (D) | RUN |
| 10 | a second program for a slow disk | closed, also when the disk stays away | RUN |
| 11 | cost of a page | closed: 353 ns at 1 %, 341 at 90 % of 4 GiB | RUN |
| 12 | the name's lock | closed | READ |
| 13 | a killed waiter keeps its lock | closed for both calls, up to 64 waiters | READ |
| 14 | whole 2 MiB pieces | closed for kept pages (their test); living programs still spoil them | RUN |
| 15 | hints and forks that end others | closed (their tests) | RUN |
| 16 | the ending needs the heap | closed (their test) | RUN |

## What they say still stands
- **Whole pieces beside living programs.** RUN: two programs grew together; the large one (3,352 MB) ended beside one of 209 MB. 3,879 MB
  were free, 518 in whole pieces, that is the reserve. With up to three compilers at once this is likely the normal state of a build. It
  hurts only a taker who needs more than the reserve, 734 MB on a 6 GB machine. Each refused surface then also throws away every idle kept
  page.
- **No pause.** RUN on this host for 3,050 MB: fork 94 ms, unmapping 115 ms, sweeping a forked child 25 ms. Reckoning a size, which is new,
  takes 23 ms and is done for every program when one has to be ended. In a build: a fork each time the largest compiler starts its linker,
  and about an unmapping's worth each time one ends.
- **exec's page map.** RUN: 1.8 MB for an image of 64 MiB. A file of a few KB that asks for 1 GiB of empty memory costs 28 MB in one piece of
  work, 4 MB under the floor. `execve` can sleep between the check and the map, so two of them at once can pass it. Only on purpose.
- **The table of sleepers has 64 places, not 16** (`drivers/block.rs:5589`; an old comment says 16, and my first report repeated it). New:
  each task that waits for a process's or a descriptor's lock now takes a place too (`L/fd.rs:227-243`). A build has some 20 tasks, so it
  does not fill. 80 Linux tasks can exist, so a hostile program can fill it; the next then sleeps unprotected, as 13 was, and native file
  calls that share the table are refused at once when a disk is busy.

## Their tests and mine
- **Their count holds:** 24 passed, none failed, 5.8 s.
- **My originals on the new code** (`probe2/originals.rs`). Their text is mine but for moved names: `held` became `books.pages`,
  `kill.requested` a function, the running program is set through their scheduler. One unused line went, the pool of the cost probe is 4 GiB,
  not 8, and `row` also prints the new size. None of it makes a probe easier.
  - `reuse`, `cow`, `exec`, `scan`, `books`: the fault is gone.
  - `tables`, `ranges`: they stop on their own assertion, because what they try to build up can no longer be built up.
  - `threads`, `frag`: they copy the old expression and free pages by hand, so they show the old result and say nothing about the cure.
    Their `f03` and `f14` run the real code and are better.
- **What changed on the way in.** `f02`, `f03` and `f14` are stricter than mine. `books` runs 12 rounds for my 40. In `f07` the children
  have just been forked and the innocent program is the largest single holder, so neither C nor D can show. `f01`'s taker costs no time, so B
  cannot show. Their stand-ins for `pause` and `kept` do nothing, so 12 and 13 are not tested, as they say themselves.
- One thing to know in their frame: tasks are numbered from 100 and process numbers can reach that. Past 100 processes a thread can be
  taken for a leader. I started them higher.

## Held
- **160,000 random calls**, now also over `mremap` (moved, shrunk, fixed onto another, kept), private and shared file mappings, a new image in
  the old space, and threads. Pages against leaves, frames, budget, the count of idle kept pages: right at each of the random checks and after
  each of 40 rounds. 1,136 bytes of heap over the start. The disk never failed, and `execve` was its memory part only.
- **The sum of sizes**, when all have just been reckoned, differs from the frames really held by at most 16 KB, by rounding down. A page
  shared with the file cache counts the cache as one holder, and the sum allows for it.
- **At 65,530 ranges**: `mprotect`, `mmap`, `mmap` onto a middle and `mremap` answer ENOMEM. With 1 MB of heap left, whole ranges and
  everything can still be unmapped.
- **Empty tables**: the entry goes, then the translations, then the frame; a table with anything in it stays, also the copies of the kernel's.
- **The mark on kept pages**: I looked for an order of keep, share, unshare and evict that counts one twice, and found none.
- **A dead program whose lock is lost** delays the others by 31 s, then the next is chosen. It does not stop them for good.
- **The other hunks.** `signal`, `reclock`, `sys3`, `keyring`, `wm`, `remap`, `thread`: each new charge comes back on every early return I
  followed, and I found no lock held where they now wait but the process's own, as before.

## Not read
- `ldso_core`, the file systems under `openobj`, and everything for aarch64.
- Whether `unafs` or FAT limits how many names a folder can have, which H depends on.
- How fast the shell window really takes lines, which decides how easily B happens. A boot with `yes` would say.
