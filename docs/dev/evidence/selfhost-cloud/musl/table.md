Counts are hello / elf_core / vertex / abiprobe. ldrun's own calls, and cc and collect2 of the glibc runs, are left out.

## Asked by the musl toolchain and not by the glibc one

| call | shape | count | by |
|---|---|---|---|
| (path) | /etc/gitconfig ok | 0 / 1 / 1 / 1 | cargo |
| (path) | access /etc/gitconfig ok | 0 / 3 / 3 / 3 | cargo |
| (path) | stat /etc/gitconfig ok | 0 / 4 / 4 / 4 | cargo |
| (path) | stat /sys/fs/cgroup/cpu/ ok | 1 / 3 / 34 / 9 | rustc |
| clock_gettime | CLOCK_MONOTONIC | 7 / 1379 / 4085 / 826 | cargo, rustc |
| clock_gettime | CLOCK_REALTIME | 1 / 19 / 49 / 24 | cargo, rustc |
| clone | CLONE_VM\|CLONE_FS\|CLONE_FILES\|CLONE_SIGHAND\|CLONE_THREAD\|CLONE_SYSVSEM\|CLONE_SETTLS\|CLONE_PARENT_SETTID\|CLONE_CHILD_CLEARTID\|0x400000 | 9 / 14 / 458 / 82 | cargo, rust-lld, rustc |
| clone | CLONE_VM\|CLONE_VFORK\|SIGCHLD | 0 / 4 / 19 / 7 | build-script, cargo, rustc |
| fcntl | F_SETFL O_RDONLY\|O_LARGEFILE | 1 / 3 / 3 / 5 | cargo, rustc |
| fcntl | F_SETFL O_RDONLY\|O_NONBLOCK\|O_LARGEFILE | 1 / 5 / 77 / 17 | cargo, rustc |
| fork | (plain) | 1 / 1 / 37 / 7 | cargo, rustc |
| fstat | /proc/self/cgroup | 1 / 3 / 34 / 9 | rustc |
| fstat | /proc/self/statm | 1 / 5 / 41 / 11 | rustc |
| fstat | /sys/fs/cgroup/cpu/cpu.cfs_period_us | 1 / 3 / 34 / 9 | rustc |
| fstat | /sys/fs/cgroup/cpu/cpu.cfs_quota_us | 1 / 3 / 34 / 9 | rustc |
| futex | FUTEX_WAIT | 3 / 6 / 122 / 12 | cargo, rustc |
| futex | FUTEX_WAKE | 0 / 0 / 1 / 0 | cargo |
| getegid | (plain) | 0 / 3 / 3 / 3 | cargo |
| getgid | (plain) | 0 / 3 / 3 / 3 | cargo |
| ioctl | TIOCGWINSZ on file | 9 / 9 / 9 / 9 | cargo, rustc |
| lstat | -> ENOENT | 1 / 4 / 35 / 11 | cargo, rustc |
| membarrier | MEMBARRIER_CMD_REGISTER_PRIVATE_EXPEDITED | 2 / 6 / 51 / 14 | cargo, rust-lld, rustc |
| mmap | PROT_NONE MAP_PRIVATE\|MAP_FIXED\|MAP_ANONYMOUS anon addr=given | 2 / 6 / 57 / 15 | build-script, cargo, rust-lld, rustc |
| mremap | MREMAP_MAYMOVE | 1 / 3 / 414 / 349 | cargo, rust-lld, rustc |
| open | -> ENOENT | 0 / 640 / 702 / 333 | cargo, rustc |
| open | -> ENXIO | 0 / 6 / 6 / 7 | rustc |
| open | O_RDONLY\|O_LARGEFILE | 1 / 3 / 12 / 5 | cargo, rust-lld |
| open | O_RDONLY\|O_LARGEFILE\|O_CLOEXEC | 78 / 1184 / 4643 / 1948 | build-script, cargo, rust-lld, rustc |
| open | O_RDONLY\|O_LARGEFILE\|O_CLOEXEC\|O_DIRECTORY | 1 / 790 / 893 / 381 | cargo, rustc |
| open | O_RDWR\|O_CREAT\|O_EXCL\|O_LARGEFILE\|O_CLOEXEC mode=0666 | 1 / 1 / 31 / 7 | rust-lld, rustc |
| open | O_RDWR\|O_CREAT\|O_EXCL\|O_LARGEFILE\|O_CLOEXEC mode=0777 | 1 / 0 / 9 / 2 | rust-lld |
| open | O_RDWR\|O_CREAT\|O_LARGEFILE\|O_CLOEXEC mode=0666 | 0 / 8 / 8 / 14 | cargo |
| open | O_RDWR\|O_CREAT\|O_LARGEFILE\|O_NOFOLLOW\|O_CLOEXEC mode=0644 | 0 / 2 / 1 / 1 | cargo |
| open | O_RDWR\|O_CREAT\|O_TRUNC\|O_LARGEFILE\|O_CLOEXEC mode=0666 | 0 / 2 / 47 / 6 | rustc |
| open | O_WRONLY\|O_CREAT\|O_TRUNC\|O_LARGEFILE\|O_CLOEXEC mode=0666 | 4 / 12 / 410 / 86 | build-script, cargo, rustc |
| open | O_WRONLY\|O_LARGEFILE\|O_CLOEXEC | 0 / 1 / 33 / 5 | build-script, rustc |
| openat | AT_FDCWD O_RDONLY\|O_LARGEFILE\|O_NOFOLLOW\|O_CLOEXEC\|O_DIRECTORY | 2 / 3 / 86 / 15 | build-script, rustc |
| openat | dirfd O_RDONLY\|O_LARGEFILE\|O_NOFOLLOW\|O_CLOEXEC\|O_DIRECTORY | 1 / 0 / 9 / 2 | rustc |
| rt_sigaction | SIGBUS SIG_DFL SA_RESTORER\|SA_ONSTACK\|SA_SIGINFO | 0 / 0 / 6 / 0 | build-script |
| rt_sigaction | SIGINT SIG_DFL SA_RESTORER\|SA_RESTART | 0 / 0 / 9 / 1 | rustc |
| rt_sigaction | SIGINT query | 0 / 0 / 9 / 1 | rustc |
| rt_sigaction | SIGPIPE SIG_DFL SA_RESTORER\|SA_ONSTACK\|SA_SIGINFO | 0 / 0 / 6 / 0 | build-script |
| rt_sigaction | SIGSEGV SIG_DFL SA_RESTORER\|SA_ONSTACK\|SA_SIGINFO | 0 / 0 / 6 / 0 | build-script |
| rt_sigaction | SIGUSR1 SIG_DFL SA_RESTORER\|SA_SIGINFO | 0 / 0 / 9 / 1 | rustc |
| rt_sigaction | SIGUSR1 query | 0 / 0 / 9 / 1 | rustc |
| rt_sigprocmask | SIG_BLOCK ~[RTMIN RT_1 RT_2] | 15 / 31 / 919 / 165 | cargo, rust-lld, rustc |
| rt_sigprocmask | SIG_SETMASK ~[KILL STOP RTMIN RT_1 RT_2] | 2 / 2 / 74 / 14 | cargo, rustc |
| rt_sigprocmask | SIG_SETMASK ~[RTMIN RT_1 RT_2] | 31 / 1 / 444 / 53 | rust-lld, rustc |
| rt_sigprocmask | SIG_UNBLOCK [RT_1 RT_2] | 4 / 11 / 107 / 28 | build-script, cargo, rust-lld, rustc |
| tkill | signal SIGUSR1 | 1 / 2 / 61 / 5 | cargo, rustc |

## Asked by the glibc toolchain and not by the musl one

| call | shape | count | by |
|---|---|---|---|
| (path) | /proc/self/maps ok | 2 / 5 / 56 / 14 | build-script, cargo, lld-wrapper, rustc |
| (path) | /proc/sys/vm/overcommit_memory ok | 1 / 4 / 40 / 11 | rustc |
| (path) | /sys/kernel/mm/transparent_hugepage/enabled ok | 1 / 4 / 40 / 11 | rustc |
| (path) | readlinkat /proc/self/exe ok | 3 / 5 / 59 / 15 | cargo, lld-wrapper, rust-lld, rustc |
| (path) | statx /sys/fs/cgroup/cpu/ ok | 1 / 2 / 33 / 9 | rustc |
| clone | CLONE_CHILD_CLEARTID\|CLONE_CHILD_SETTID\|SIGCHLD | 1 / 1 / 46 / 8 | cargo, rustc |
| clone3 | CLONE_VM\|CLONE_FS\|CLONE_FILES\|CLONE_SIGHAND\|CLONE_THREAD\|CLONE_SYSVSEM\|CLONE_SETTLS\|CLONE_PARENT_SETTID\|CLONE_CHILD_CLEARTID | 9 / 12 / 456 / 82 | cargo, rust-lld, rustc |
| clone3 | CLONE_VM\|CLONE_VFORK\|CLONE_CLEAR_SIGHAND | 0 / 3 / 9 / 6 | build-script, cargo |
| execve | -> ENOENT | 3 / 0 / 27 / 3 | rustc |
| faccessat2 | F_OK AT_EACCESS | 1 / 4 / 39 / 268 | cargo, rustc |
| fcntl | F_SETFL O_RDONLY | 1 / 2 / 2 / 5 | cargo, rustc |
| fcntl | F_SETFL O_RDONLY\|O_NONBLOCK | 1 / 4 / 76 / 17 | cargo, rustc |
| fstat | /proc/self/maps | 2 / 5 / 56 / 14 | build-script, cargo, lld-wrapper, rustc |
| futex | FUTEX_WAIT_BITSET_PRIVATE\|FUTEX_CLOCK_REALTIME | 215 / 4 / 1867 / 291 | rust-lld, rustc |
| futex | FUTEX_WAIT_BITSET\|FUTEX_CLOCK_REALTIME | 4 / 4 / 108 / 18 | cargo, rustc |
| getrandom | len=8 GRND_NONBLOCK | 2 / 1 / 25 / 5 | build-script, cargo, lld-wrapper, rust-lld |
| gettid | (plain) | 13 / 32 / 926 / 170 | build-script, cargo, lld-wrapper, rustc |
| ioctl | TCGETS on /dev/null | 0 / 0 / 9 / 0 | rustc |
| ioctl | TCGETS on file | 9 / 9 / 9 / 9 | cargo, rustc |
| ioctl | TCGETS on pipe | 1 / 24 / 370 / 232 | rust-lld, rustc |
| madvise | MADV_DONTNEED | 41 / 70 / 10861 / 8879 | cargo, rustc |
| madvise | MADV_FREE | 1 / 4 / 40 / 11 | rustc |
| mmap | PROT_NONE MAP_PRIVATE\|MAP_ANONYMOUS anon addr=given | 0 / 0 / 6 / 2 | cargo, rust-lld |
| mmap | PROT_NONE MAP_PRIVATE\|MAP_ANONYMOUS\|MAP_DENYWRITE anon addr=NULL | 3 / 8 / 89 / 24 | rust-lld, rustc |
| mmap | PROT_NONE MAP_PRIVATE\|MAP_ANONYMOUS\|MAP_STACK anon addr=NULL | 9 / 12 / 223 / 52 | cargo, rust-lld, rustc |
| mmap | PROT_READ MAP_PRIVATE\|MAP_DENYWRITE file addr=NULL | 17 / 34 / 392 / 102 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| mmap | PROT_READ MAP_PRIVATE\|MAP_FIXED\|MAP_DENYWRITE file addr=given | 20 / 42 / 477 / 126 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| mmap | PROT_READ\|PROT_EXEC MAP_PRIVATE\|MAP_FIXED\|MAP_DENYWRITE file addr=given | 23 / 50 / 570 / 150 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| mmap | PROT_READ\|PROT_WRITE MAP_PRIVATE\|MAP_ANONYMOUS\|MAP_NORESERVE anon addr=NULL | 17 / 40 / 842 / 189 | rustc |
| mmap | PROT_READ\|PROT_WRITE MAP_PRIVATE\|MAP_FIXED\|MAP_ANONYMOUS anon addr=given | 6 / 13 / 154 / 40 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| mmap | PROT_READ\|PROT_WRITE MAP_PRIVATE\|MAP_FIXED\|MAP_DENYWRITE file addr=given | 23 / 50 / 574 / 150 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| newfstatat | -> ENOENT | 30 / 55 / 748 / 179 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| newfstatat | path 0 | 34 / 60 / 846 / 198 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| open | O_RDONLY | 1 / 4 / 40 / 11 | rustc |
| open | O_RDONLY\|O_CLOEXEC | 1 / 4 / 40 / 11 | rustc |
| openat | -> ENOENT | 49 / 520 / 1767 / 415 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| openat | -> ENXIO | 0 / 0 / 0 / 4 | rustc |
| openat | AT_FDCWD O_RDONLY | 1 / 3 / 12 / 5 | cargo, rust-lld |
| openat | AT_FDCWD O_RDONLY\|O_CLOEXEC | 164 / 743 / 4832 / 1447 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| openat | AT_FDCWD O_RDONLY\|O_NOFOLLOW\|O_CLOEXEC\|O_DIRECTORY | 2 / 3 / 86 / 15 | build-script, rustc |
| openat | AT_FDCWD O_RDONLY\|O_NONBLOCK\|O_CLOEXEC\|O_DIRECTORY | 1 / 534 / 614 / 130 | cargo, rustc |
| openat | AT_FDCWD O_RDWR\|O_CREAT\|O_CLOEXEC mode=0666 | 0 / 8 / 8 / 14 | cargo |
| openat | AT_FDCWD O_RDWR\|O_CREAT\|O_EXCL\|O_CLOEXEC mode=0666 | 1 / 1 / 31 / 7 | rust-lld, rustc |
| openat | AT_FDCWD O_RDWR\|O_CREAT\|O_EXCL\|O_CLOEXEC mode=0777 | 1 / 0 / 9 / 2 | rust-lld |
| openat | AT_FDCWD O_RDWR\|O_CREAT\|O_NOFOLLOW\|O_CLOEXEC mode=0644 | 0 / 1 / 1 / 2 | cargo |
| openat | AT_FDCWD O_RDWR\|O_CREAT\|O_TRUNC\|O_CLOEXEC mode=0666 | 0 / 2 / 47 / 6 | rustc |
| openat | AT_FDCWD O_WRONLY\|O_CLOEXEC | 0 / 1 / 33 / 5 | build-script, rustc |
| openat | AT_FDCWD O_WRONLY\|O_CREAT\|O_TRUNC\|O_CLOEXEC mode=0666 | 4 / 11 / 410 / 86 | build-script, cargo, rustc |
| openat | dirfd O_RDONLY\|O_NOFOLLOW\|O_CLOEXEC\|O_DIRECTORY | 1 / 0 / 9 / 2 | rustc |
| prlimit64 | RLIMIT_NOFILE get | 0 / 18 / 50 / 36 | build-script, cargo |
| prlimit64 | RLIMIT_STACK get | 6 / 10 / 130 / 32 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| read | /proc/self/maps | 12 / 38 / 386 / 102 | build-script, cargo, lld-wrapper, rustc |
| read | /proc/sys/vm/overcommit_memory | 1 / 4 / 40 / 11 | rustc |
| read | /sys/kernel/mm/transparent_hugepage/enabled | 1 / 4 / 40 / 11 | rustc |
| readlinkat | (plain) | 3 / 5 / 59 / 15 | cargo, lld-wrapper, rust-lld, rustc |
| restart_syscall | (plain) | 0 / 0 / 1 / 0 | cargo |
| rseq | 0x20 0 0x53053053 | 12 / 17 / 520 / 97 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| rt_sigaction | SIGBUS handler SA_RESTORER\|SA_ONSTACK\|SA_NODEFER\|SA_RESETHAND\|0xffffffff00000000 | 1 / 4 / 40 / 11 | rustc |
| rt_sigaction | SIGILL handler SA_RESTORER\|SA_ONSTACK\|SA_NODEFER\|SA_RESETHAND\|0xffffffff00000000 | 1 / 4 / 40 / 11 | rustc |
| rt_sigaction | SIGRT_1 handler SA_RESTORER\|SA_ONSTACK\|SA_RESTART\|SA_SIGINFO | 2 / 5 / 50 / 14 | cargo, rust-lld, rustc |
| rt_sigaction | SIGSEGV handler SA_RESTORER\|SA_ONSTACK\|SA_NODEFER\|SA_RESETHAND\|0xffffffff00000000 | 1 / 4 / 40 / 11 | rustc |
| rt_sigprocmask | SIG_BLOCK NULL | 0 / 3 / 9 / 6 | build-script, cargo |
| rt_sigprocmask | SIG_BLOCK ~[RT_1] | 4 / 7 / 379 / 62 | cargo, rustc |
| rt_sigprocmask | SIG_SETMASK ~[RTMIN RT_1] | 43 / 1 / 552 / 65 | rust-lld, rustc |
| rt_sigprocmask | SIG_UNBLOCK [RTMIN RT_1] | 2 / 5 / 50 / 14 | cargo, rust-lld, rustc |
| sched_getaffinity | size=32 | 7 / 17 / 473 / 87 | build-script, cargo, lld-wrapper, rustc |
| set_robust_list | 24 | 13 / 18 / 566 / 105 | build-script, cargo, lld-wrapper, rust-lld, rustc |
| sigaltstack | disable | 4 / 7 / 379 / 62 | cargo, rustc |
| sigaltstack | set ss_size=77488 | 1 / 4 / 40 / 11 | rustc |
| statfs | (plain) | 0 / 13 / 13 / 23 | cargo |
| statx | -> ENOENT | 10 / 672 / 1459 / 1082 | cargo, rustc |
| statx | fd AT_STATX_SYNC_AS_STAT\|AT_EMPTY_PATH STATX_ALL | 49 / 586 / 2688 / 1483 | cargo, rustc |
| statx | path AT_STATX_SYNC_AS_STAT STATX_ALL | 75 / 4283 / 7757 / 2384 | cargo, rustc |
| statx | path AT_STATX_SYNC_AS_STAT\|AT_SYMLINK_NOFOLLOW STATX_ALL | 4 / 7 / 153 / 47 | build-script, cargo, rustc |
| tgkill | (plain) | 1 / 2 / 59 / 6 | cargo, rustc |

## Every call

| call | nr | musl | glibc |
|---|---|---|---|
| mmap | 9 | 1416 / 7805 / 507194 / 250859 | 211 / 314 / 5690 / 1172 |
| munmap | 11 | 927 / 7012 / 500450 / 249326 | 68 / 57 / 2037 / 295 |
| futex | 202 | 1277 / 155 / 72636 / 31860 | 1747 / 1127 / 31834 / 6932 |
| readlink | 89 | 1086 / 235 / 31296 / 18565 | 692 / 164 / 21749 / 10478 |
| stat | 4 | 84 / 5061 / 8526 / 4119 | 2 / 14 / 34 / 22 |
| read | 0 | 54 / 2599 / 7115 / 3948 | 94 / 1380 / 4285 / 2265 |
| open | 2 | 86 / 2003 / 6087 / 2455 | 2 / 8 / 80 / 22 |
| fcntl | 72 | 93 / 1388 / 5888 / 2219 | 8 / 31 / 512 / 114 |
| close | 3 | 96 / 1395 / 5800 / 2222 | 135 / 814 / 4697 / 1396 |
| fstat | 5 | 88 / 1177 / 3974 / 2557 | 77 / 182 / 1683 / 318 |
| clock_gettime | 228 | 8 / 1398 / 4134 / 850 | 0 / 0 / 0 / 0 |
| rt_sigprocmask | 14 | 110 / 102 / 3505 / 589 | 121 / 66 / 3054 / 487 |
| brk | 12 | 21 / 185 / 1619 / 1595 | 23 / 308 / 600 / 96 |
| write | 1 | 6 / 69 / 1475 / 1466 | 6 / 56 / 1464 / 1463 |
| lseek | 8 | 47 / 28 / 1136 / 714 | 53 / 24 / 1187 / 721 |
| getdents64 | 217 | 9 / 342 / 763 / 196 | 8 / 232 / 564 / 88 |
| ioctl | 16 | 13 / 72 / 469 / 286 | 13 / 42 / 439 / 277 |
| mremap | 25 | 1 / 3 / 414 / 349 | 0 / 0 / 0 / 0 |
| rt_sigaction | 13 | 20 / 30 / 471 / 104 | 32 / 52 / 703 / 176 |
| getcwd | 79 | 7 / 17 / 368 / 210 | 4 / 14 / 365 / 210 |
| clone | 56 | 9 / 18 / 477 / 89 | 1 / 1 / 46 / 8 |
| mprotect | 10 | 9 / 14 / 472 / 83 | 404 / 92 / 6324 / 712 |
| exit | 60 | 4 / 8 / 380 / 62 | 4 / 7 / 379 / 62 |
| mkdir | 83 | 3 / 15 / 354 / 71 | 4 / 16 / 355 / 72 |
| prctl | 157 | 4 / 10 / 319 / 62 | 4 / 9 / 319 / 61 |
| poll | 7 | 2 / 30 / 254 / 68 | 3 / 22 / 259 / 78 |
| lstat | 6 | 5 / 19 / 174 / 71 | 1 / 3 / 12 / 5 |
| unlink | 87 | 3 / 4 / 181 / 64 | 3 / 3 / 181 / 65 |
| unlinkat | 263 | 5 / 6 / 185 / 31 | 5 / 6 / 185 / 31 |
| dup2 | 33 | 2 / 15 / 157 / 40 | 2 / 12 / 154 / 40 |
| pipe2 | 293 | 3 / 17 / 132 / 40 | 3 / 10 / 110 / 33 |
| pread64 | 17 | 12 / 2 / 122 / 16 | 33 / 31 / 529 / 126 |
| set_tid_address | 218 | 3 / 7 / 94 / 22 | 3 / 5 / 65 / 16 |
| openat | 257 | 3 / 3 / 95 / 17 | 175 / 1307 / 6092 / 1721 |
| getrandom | 318 | 2 / 8 / 76 / 18 | 4 / 8 / 100 / 23 |
| access | 21 | 5 / 6 / 71 / 15 | 84 / 11 / 802 / 105 |
| getpid | 39 | 1 / 18 / 48 / 23 | 2 / 18 / 106 / 30 |
| sched_getaffinity | 204 | 4 / 3 / 61 / 15 | 12 / 23 / 573 / 113 |
| execve | 59 | 2 / 6 / 57 / 15 | 6 / 5 / 92 / 19 |
| exit_group | 231 | 2 / 6 / 57 / 15 | 2 / 5 / 56 / 15 |
| arch_prctl | 158 | 2 / 6 / 57 / 15 | 3 / 5 / 65 / 16 |
| wait4 | 61 | 1 / 5 / 56 / 14 | 1 / 4 / 55 / 14 |
| flock | 73 | 0 / 20 / 20 / 34 | 0 / 20 / 20 / 34 |
| membarrier | 324 | 2 / 6 / 51 / 14 | 0 / 0 / 0 / 0 |
| tkill | 200 | 1 / 2 / 61 / 5 | 0 / 0 / 0 / 0 |
| rt_sigreturn | 15 | 1 / 2 / 61 / 5 | 1 / 2 / 58 / 6 |
| sched_yield | 24 | 1 / 2 / 61 / 5 | 1 / 2 / 59 / 6 |
| rename | 82 | 1 / 2 / 54 / 11 | 1 / 2 / 54 / 11 |
| socketpair | 53 | 1 / 1 / 37 / 7 | 1 / 1 / 46 / 8 |
| fork | 57 | 1 / 1 / 37 / 7 | 0 / 0 / 0 / 0 |
| recvfrom | 45 | 1 / 1 / 37 / 7 | 1 / 1 / 46 / 8 |
| chdir | 80 | 0 / 1 / 37 / 6 | 0 / 1 / 37 / 6 |
| utimensat | 280 | 0 / 1 / 37 / 6 | 0 / 1 / 37 / 6 |
| sigaltstack | 131 | 2 / 0 / 30 / 6 | 21 / 45 / 1381 / 251 |
| ftruncate | 77 | 2 / 0 / 18 / 4 | 2 / 0 / 18 / 4 |
| linkat | 265 | 0 / 0 / 1 / 18 | 0 / 0 / 1 / 18 |
| geteuid | 107 | 0 / 7 / 6 / 6 | 0 / 3 / 3 / 4 |
| getuid | 102 | 0 / 6 / 6 / 6 | 0 / 3 / 3 / 3 |
| pwrite64 | 18 | 0 / 16 / 0 / 0 | 0 / 0 / 0 / 14 |
| getegid | 108 | 0 / 3 / 3 / 3 | 0 / 0 / 0 / 0 |
| getgid | 104 | 0 / 3 / 3 / 3 | 0 / 0 / 0 / 0 |
| fsync | 74 | 0 / 4 / 0 / 0 | 0 / 0 / 0 / 4 |
| fchown | 93 | 0 / 1 / 0 / 0 | 0 / 0 / 0 / 1 |
| rseq | 334 | 0 / 0 / 0 / 0 | 12 / 17 / 520 / 97 |
| restart_syscall | 219 | 0 / 0 / 0 / 0 | 0 / 0 / 1 / 0 |
| faccessat2 | 439 | 0 / 0 / 0 / 0 | 1 / 4 / 39 / 268 |
| clone3 | 435 | 0 / 0 / 0 / 0 | 9 / 15 / 465 / 88 |
| newfstatat | 262 | 0 / 0 / 0 / 0 | 34 / 60 / 846 / 198 |
| readlinkat | 267 | 0 / 0 / 0 / 0 | 3 / 5 / 59 / 15 |
| statfs | 137 | 0 / 0 / 0 / 0 | 0 / 13 / 13 / 23 |
| set_robust_list | 273 | 0 / 0 / 0 / 0 | 13 / 18 / 566 / 105 |
| madvise | 28 | 0 / 0 / 0 / 0 | 42 / 74 / 10901 / 8890 |
| tgkill | 234 | 0 / 0 / 0 / 0 | 1 / 2 / 59 / 6 |
| gettid | 186 | 0 / 0 / 0 / 0 | 13 / 32 / 926 / 170 |
| prlimit64 | 302 | 0 / 0 / 0 / 0 | 6 / 28 / 180 / 68 |
| statx | 332 | 0 / 0 / 0 / 0 | 128 / 4876 / 10598 / 3914 |
