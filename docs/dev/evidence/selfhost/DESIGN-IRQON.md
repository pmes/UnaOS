# DESIGN: a Linux file call runs its disk work with interrupts on

2026-12-30, by reading the tree at 0e8542570; nothing built, nothing run. It answers exec-storage's AHCI-SLEEPWAIT.md ("turn them on
before file work"). It gains little alone: the volume's lock masks for itself, so the gain comes with that note's step 3.

## What leans on the mask today

1. **Entry and exit.** `syscall` arrives masked (SFMASK) and the stack top is read from the core's own block. `dispatch` reads it first and
   keeps it. The way out needs the mask again. Nothing in between needs either.
2. **The tables of the personality** (processes, threads, signals, locks of files, input, output, names, pages, frame counts): each is taken
   inside its own `without_interrupts`. They do not lean on the call's mask. One bare lock was not followed to its callers:
   `FORK_REGS` (mod.rs:597).
3. **The process's lock and a descriptor's lock** are taken with `fd::lk`, which gives the core up when it does not get them. A holder
   that loses its core is no deadlock. The same cannot be said yet of locks below the personality (VFS, open objects): to be read.
4. **User memory.** `copy_in` and `copy_out` look the pages up, then copy. Another thread's page fault between the two is kept out only by
   the mask on this core, or by the process's lock if the fault path takes it: to be read. This is the reason not to open the whole call.
5. **Being ended.** A program loses its core inside a call only at places we chose, and `diskwait::kept` guards those. With interrupts on the
   timer may take the core anywhere, with the process's lock, a descriptor's turn or the commit ticket in hand, and a Log Out may
   end the task there. **This is the real work.**
6. **The stack.** Interrupt handlers would run on top of the file road's depth on a 32 KiB stack. The depth is measured since 76c1a78c3.

## The proposal

Not the call: only its disk work. One function, `on_disk_time(f)`, around `obj_read`, `obj_write`, `vfs` and the write-back of mapped
pages. By then the arguments are copied in, and nothing is copied out yet, so point 4 does not arise. It

- does nothing if preemption is off or there is no task;
- takes `diskwait::kept`, so that an ending waits for `f` (point 5);
- turns interrupts on, runs `f`, turns them off again.

`breathe` and the yields between pieces then go: the timer does their work, at its own quantum.

## Order and tests

1. Read points 3 and 4 to their end. 2. The function around `obj_read` alone. 3. The writes, after the storage builder's step 3.
Tests: `writeyield` (bound 50 ms, unchanged); a Log Out and a Ctrl-C at many moments of a 64 MB write, with every lock free after it;
the stack's deepest use with handlers on top; a red run with `kept` left out.
