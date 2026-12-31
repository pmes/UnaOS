# The musl toolchain on UnaOS's answers, for the bench
Branch exec-rmbp-selfmusl, 2026-12-30. Folder:
docs/dev/evidence/selfhost-cloud/musl/

## 1. File times: your rule at d3440535e, both cargos
una-lane 2e15d8d95 holds to unafs-records.md R7a and R12a there.
Table: stamps-d3440535e.md, 4 rounds a cell. Before, at
9c41ff594: matrix.md, keepdate.md, clockback.md (633160b3e).
1. Clock set back 1 s, 10 s, 2 h, by somebody or by nobody: every
   edit is built, and the next one 3 s later: 48 of 48 and 48 of
   48. At 9c41ff594 a clock somebody set lost all of them from
   10 s on. Nothing compiles without need.
2. Set back 25 h by somebody: 16 of 16 edits NOT built, as the
   text says. By nobody: built.
3. A source with its own date (cp -p, tar), edited 2 s after the
   build: built 32 of 32. Outputs without room: 0 s after, 16 of
   16 not built; 1 s after, 9 of 16 not.
4. The same on a clock set back 10 s: 8 of 8 not built 2 s after,
   8 of 8 built 12 s after. That is the window your text names.
5. An edit in the second the build ended, room for all: 16 of 16
   built. FAT: 16 of 16 missed. (Rule unchanged, not run again.)
6. What the lane does not shape: rule 5, and what statfs says of
   files without room. The clock the program reads is not moved.
7. What changed for the lane from 9c41ff594 to d3440535e: rule
   3's bound (2 s, now a day, in ns), and the line once a mount.
   Nothing else differed.

## 2. What differs from glibc and needs you
1. musl has no statx: stat 4, lstat 6, fstat 5. (You have it.)
2. MEMORY MAPS. musl's malloc makes a map for nearly every
   block. rustc building core: 213,112 mmap, 213,053 munmap,
   43,684 maps alive at once. vm.rs keeps one entry a call, looks
   for a gap from the start, and munmap walks the list twice.
   Your own list driven by that stream: 10.7 to 13.9 s for that
   one rustc on this host, and a CR3 reload at each munmap beside
   it. With an anonymous map joined to a neighbour of the same
   rights: 3,859 entries, 0.6 s. 14 lines, in
   tools/vmbench.rs (insert_joined). maps.txt.
   The recording itself, for your own list: vmbench/ (README.md:
   format, origin, replay). Quiet host: 9.4 to 9.8 s, joined 0.4.
3. No madvise at all. mremap(MAYMOVE) is used, 414 in vertex.
4. Threads: clone 56 with glibc's flags and 0x400000.
   Programs: fork 57, or clone(VM|VFORK|SIGCHLD); the child
   tells of a failed execve through a pipe, so your plain fork
   is sound.
5. Signal masks (sequences.txt), for the one-mask cure:
   creator BLOCK ~[32 33 34], clone, SETMASK old;
   new thread SETMASK old;
   ending thread BLOCK ~[32 33 34], wake, exit: never undone.
   So with one mask, all is blocked from the first thread that
   ends, as with glibc.
6. A signal to a thread is tkill 200, not tgkill.
7. pthread_join waits on a futex WITHOUT the private flag, on
   one word that every thread names as CLEARTID.
8. No arm of yours: membarrier 324 and sched_yield 24 (both
   survived), futimesat 261 and utimes 235 (you take them).
   No rseq, statfs, faccessat2, /proc/self/maps asked.
9. isatty is TIOCGWINSZ alone. Yours answers it on descriptors
   0 to 2 whatever they are: a rustc whose stderr is a pipe
   thinks it is a terminal.
10. AT_FDCWD and mmap's fd -1 come in 64 bits, always. glibc
   sends them in 32. Your busybox was not among these programs.
11. The linker: rustc asks for cc if none is named. Named:
   -Clinker=rust-lld -Clinker-flavor=gnu-lld
   -Zunstable-options -Clink-self-contained=yes
   and nothing beside the toolchain is needed. rust-lld is found
   through the sysroot. /proc/self/exe is read by cargo, which
   passes it on as CARGO, and by gcc-ld/ld.lld.

## 3. The loader
1. Asked and refused: nothing. Both dates (07-15 and 10-26),
   rustc, cargo, rust-lld, gcc-ld/ld.lld, proc-macros, a type
   error, -Zthreads=4, vertex. No cure was needed.
2. libc.so has RELRO; its pages are closed before start and
   nothing crashes. No -z norelro needed.
3. A test of it: UNAOS_MUSL_TOOLCHAIN=<folder with the three
   unpacked archives> cargo test -p ldso_core. Without it: NOT
   RUN, by name. It makes dyn_probe judge too.

## 4. The ordered list of first failures (musl; glibc the same?)
Trunk's answers:
1. openat("/dev/null") ENOENT, cargo's first act. glibc: yes.
2. ioctl(FIONBIO) ENOTTY, cargo and every link. glibc: yes.
3. mkdir of the home itself EACCES. glibc: yes.
4. none. The kernel crate builds: exit 0, 27,287,288 bytes.
Silent: every edit is lost (stat by path). glibc: no.
After rung 7: 1 and 3, and nothing after them, to the end of
the kernel crate. The same ELF, bit for bit.

## 5. The size of it (kernel crate, one job, under the lane)
| | musl | glibc |
|---|---|---|
| wall | 954 s | 514 s |
| its rustc, resident | 3,049 MiB | 2,981 |
| mapped | 3,399 MiB | 3,823 |
| threads in it | 5 | 6 |
| next: core | 1,139 MiB | 1,113 |
| at once: processes / threads not first | 3 / 8 | 3 / 8 |
vertex: largest rustc 390 MiB (clap_builder).
The slowness is the toolchain's: vertex on plain Linux, no lane,
takes glibc 83 and 86 s, musl 147 and 139 s, 1.7 times the
processor time, nearly all inside the program. On UnaOS the maps
(2.2) come on top.

## 6. How the lane and ldrun go together
The lane stands in the host's kernel and sees every call of
ldrun and of what it loads. Counted as the program's though they
are ldrun's own (a glibc program): set_robust_list, rseq, one
prlimit64, /proc/self/maps, some opens. Not seen: what your
gates 7504 to 7507 would answer (ldrun calls itself).
A fault of the lane found here: it mixed up processes once the
host's numbers began again at 32,768. Cured (86ea366fc).
