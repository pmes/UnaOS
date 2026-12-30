exec-selfhost read at 9c41ff594. Its kernel source is that of
4c3af92d6, so all below holds for both. We ran una-lane with
your answers, on a Linux host. Your kernel was not booted here.

STILL FAILING

1. Nothing stops the build. rustc hello, elf_core, the
   builder, the bootloader and the kernel crate with the image
   line's features build with nothing waived. The kernel ELF
   is byte for byte the one plain Linux makes (033490c3..).
2. MEMORY, by reading. A Linux program does not get the whole
   frame pool. vm.rs:201 asks usermem for each frame, and
   global_room (usermem.rs:245) gives one only while what is
   held is under half of the pool: `free` has fallen by what
   is held, and `h` is taken off again. So all Linux programs
   together have half the pool and 96 MiB. In your 6 GB guest
   that is 2,985 MiB, not the 5,874 of MAP.md 3c. rustc on the
   kernel crate took 2,537 MiB with you and 3,019 here (glibc,
   shared pages in it). It fits with little left, or not. The
   16 GB machine has room. limit_pages (vm.rs:264) should say
   the true number. The pages you keep count in it too.
3. rename onto a file that is open or mapped anywhere is EBUSY
   (vfs.rs:2458). Linux allows it. No build here met it.
4. fsync flushes no device (vm.rs:1096). cargo's database is
   made with 4 of them. Take your diskflush here when joined.
5. stat says 0755 for a file that begins with #!, and execve
   answers ENOEXEC to it. dev.rs:15 says the bit is "what
   execve here would run". One of the two is wrong.
6. execve and access(X_OK) ask for no execute bit
   (exec.rs:56, sys.rs:856).
7. chmod to 0444 is EPERM (sys2.rs:36). No build met it. tar
   and git set such modes.
8. clock_nanosleep does not read its flags (sys.rs:1068): a
   sleep until a time becomes a sleep of up to an hour. No
   build met it.
9. ENOSYS that every program survived: rseq (111 calls),
   copy_file_range (2). No /proc, no /sys: 84 looks at each of
   four names, all survived.
10. Not judged here: your loader (our toolchain is glibc, and
   ldso_core refuses glibc by name), page faults, speed.

CURED, BY READING AND BY THE LANE

11. /dev/null (dev.rs:30). FIONBIO on any descriptor
   (sys3.rs:153). mkdir of the home: EEXIST (sys.rs:895).
12. All five stat numbers give one answer, with nanoseconds
   (sys.rs:999 to 1001, sys3.rs:205, 227, 242).
13. An edit 3 s after a build is built again. An edit in the
   build's own second: 8 tries, 8 built again. Under our own
   answers the same test kept the old program 8 times of 8.
14. The dates (dev.rs:113), statfs (meta.rs:211), faccessat2
   (sys.rs:1049), record locks (reclock.rs:58): cargo no
   longer warns of its database. 64 threads (thread.rs:33).
   linkat says EPERM (meta.rs:179), and cargo copies.
   utimensat is real (meta.rs:141).
15. By reading alone: rename onto a file, on UnaFS
   (sys.rs:949). futimesat and utimes (meta.rs:258, 260). A
   signal mask for each thread (signal.rs:177). tgkill to the
   thread (proc.rs:668).
16. The full table is DIFFERENCES.md beside this note. 130
   calls served by ours, 138 by yours, none gone.

THE PLACES THE LANE DID NOT KNOW: 96, all read

17. The first run said 85. Our reader had a fixed list of
   three table files and passed over your meta.rs without a
   word. It follows the tables now (SR2221).
18. 68 functions or arms had changed: each was read against
   our line, and its answer written anew or kept.
19. 5 are arms with a condition: 72 if 5..=7, 228 if over 11,
   91 and 93 on a closed descriptor, 235 with no path. Each
   has a line of its own with its condition.
20. 12 numbers were new: 86, 92, 94, 137, 138, 160, 235, 260,
   261, 265, 280, 439. 4 ioctl requests, in fd_ioctl. 5 names
   under /dev. 2 functions gone: stat_path and fstat, now
   meta_at and fd_meta. ARG_BYTES, a new form of execve's
   bound, was among the first 85.
21. The lines are tools/una-lane/hand-bench.tsv. To run it on
   a newer copy of yours:
     una-lane table --linuxabi DIR --hand hand-bench.tsv
   It stops with exit 3 and names what has changed.
22. From 4c3af92d6 to 9c41ff594 it names nothing. Your tip was
   fc377cb6f when we wrote this. We have not read it.
