exec-selfhost read at e565e58a3, and run in our lane on a
Linux host. Your kernel was not booted here.

STILL NOT AS LINUX

1. Nothing stops a build. rustc hello, elf_core, the builder,
   the bootloader and the kernel crate build with nothing
   waived, by the glibc toolchain and by your musl one.
2. chmod is as it was: 0444 is EPERM (sys2.rs:36). We had it
   among the five you call done. sys2.rs is the same file as
   at 9c41ff594, and your SR10881 says EPERM is meant. So it
   is a choice and not a cure. No build met it.
3. rename onto an open file is still EBUSY in two cases: the
   file has kept versions, or the boot has not made the place
   for orphans yet (vfs.rs:2459). Onto a folder, and onto any
   file on FAT, it is EACCES.
4. membarrier has no arm: ENOSYS, 85 times in the musl kernel
   build. musl does not look at the answer. rseq and
   copy_file_range are ENOSYS too. All survived.
5. clock_nanosleep on the clock of processor time answers
   EOPNOTSUPP. Linux serves it. No build met it.
6. Not seen here: frames and page faults, your loader (ldrun
   stands for it with musl), your access list, the disk.

CURED. "Lane" means that our probe asks it under your answers.

7. fsync and fdatasync ask the disk (sys.rs:1065, :1458), of a
   folder too, and an error is told once to each open file. A
   pipe is EINVAL. sync 162 and syncfs 306 are new. Lane: what
   the call answers. The flush itself only your disk shows.
8. A #! file runs by its first line, four deep (proc.rs:493,
   exec.rs, fn script). The execute bit is asked in execve
   (proc.rs:486) and access (sys.rs:1130), and is the one stat
   shows. Lane: yes.
9. clock_nanosleep reads its flags, and nanosleep has no hour's
   cap (sys.rs:988). Lane: yes.
10. rename onto an open file replaces it (vfs.rs:2456, your
   SR10883). Our note had this as not done. It is. Lane: what
   the call answers.
11. TIOCGWINSZ is the console's alone (sys.rs:1306), also when a
   pipe stands at descriptor 0. sched_yield yields (mod.rs:716).
   AT_FDCWD is read in both widths (sys.rs:144, meta.rs:142).
   Lane: yes, but the yield.
12. All five stat numbers give one answer with nanoseconds
   (sys.rs:1273 to 1275, sys3.rs:205, 233, 248). utimensat,
   futimesat, utimes and futimens are real (meta.rs:141).
   Lane: yes, each number.
13. /dev: rename onto it, unlink, rmdir, mkdir and create are
   EACCES (sys.rs:413, :1144). Lane: yes.
14. The memory rule (usermem.rs:251, 258, 293): Linux programs
   may take all but 512 MiB or an eighth. Your pool of 5,872
   MiB gives them 5,138. By reading alone. The kernel's rustc
   took 2,991 MiB here with glibc, 3,049 with musl. With what
   ran beside it, 3,103 at most. So it fits.
15. The range list (vm.rs:149, 168): private maps without a file
   that touch and are alike are one entry. By reading alone.

THE RUNS

16. The kernel ELF is byte for byte the one plain Linux makes
   (663b32ea.., glibc). The musl one was built, not compared.
17. An edit 3 s later is built. Edited in the build's own
   second: 8 of 8 built with glibc, 8 of 8 with musl, and a
   build with nothing changed compiles nothing.
18. Your text of R7a and R12a is the same as at d3440535e, the
   one our set stamps-ns was made from. Four things of it the
   set does not show: rule 5 (a clock of whole seconds); a
   volume with no last time taking the file's own (R12a, last
   lines); the times of folders; your two warnings about files
   without room. And it keeps the count of round-ups from run
   to run, as one boot. None touches the tests above.
19. fsync, by program: cargo 4, at its first run in a new home,
   for its own database, with either toolchain. One of the 4
   is on a FOLDER, .cargo.
   rustc, the linker and build scripts: none. The kernel build
   itself, in a home that has the database: 0.

WHAT THE LANE NAMED AS CHANGED SINCE 9c41ff594: 33, all read

20. 29 functions or arms. New numbers: sync 162, syncfs 306.
21. Two forms our reader did not know, now SR2222: dispatch
   does more for call 24 than ask the table, and handle says
   ENOMEM before its table while the kernel heap is under
   32 MiB (sys.rs:1252). The lane does not show that one.
22. The list is unknown-e565e58a3.txt, the table
   table-e565e58a3.txt, the hand lines hand-bench.tsv.
