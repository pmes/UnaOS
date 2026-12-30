# Our linuxabi against the bench's

Ours: 222374180. Theirs: exec-selfhost 4c3af92d6 and 9c41ff594; the kernel source of the two is the same (`git diff` over `unaos/crates/kernel/src` and `una-abi` is
empty), so the list of what changed between them is empty and every line below holds for both. Files are under `linuxabi/` unless `^` (under `kernel/src`).
"Read" is the source; "run" is the lane's stand-in on a Linux host, never their kernel. The two tables whole: `table-ours-222374180.txt`, `table-9c41ff594.txt`.
130 calls are served by ours, 138 by theirs. None is gone. `gate` 7504 to 7507 is in neither count.

## Newly served (8)

`link` 86, `linkat` 265 (meta.rs:179), `statfs` 137 (meta.rs:211), `fstatfs` 138 (meta.rs:223), `utimes` 235, `futimesat` 261, `utimensat` 280 (meta.rs:141), `faccessat2` 439 (sys.rs:1049).
New requests of a call served before: `ioctl` FIONBIO, FIONREAD, FIOCLEX, FIONCLEX (sys3.rs:149); `fcntl` F_GETLK, F_SETLK, F_SETLKW (sys.rs:1101, reclock.rs:58).
New names: `/dev/null`, `/dev/zero`, `/dev/urandom` (dev.rs:30).

## Our findings

| finding | ours | theirs | where | by |
|---|---|---|---|---|
| `/dev/null` | ENOENT | cured | dev.rs:30, sys.rs:320 | read, run |
| `ioctl(FIONBIO)` on a pipe | ENOTTY | cured, any descriptor | sys3.rs:153 | read, run |
| `mkdir` of the home folder | EACCES | cured: EEXIST first | sys.rs:895 | read, run |
| `rename` onto a file that is there | EACCES | cured on UnaFS; EBUSY while the replaced file is open or mapped; EACCES on FAT and for folders | sys.rs:949, ^fs/vfs.rs:2430 (EBUSY :2458), :397 | read |
| the execute bit in `stat` | never | cured by contents and name | dev.rs:71 | read, run |
| the execute bit in `execve`, `access(X_OK)` | not asked | **not cured**: no mode is asked | exec.rs:56, sys.rs:856 | read |
| `CLOCK_REALTIME`, `time`, `gettimeofday` | uptime | cured, cut to ms | dev.rs:113, sys.rs:972 | read, run |
| `statfs`, `fstatfs` | ENOSYS | cured on UnaFS; ENOSYS on another volume | meta.rs:194 | read, run |
| `linkat` | ENOSYS | EPERM, Linux's word for such a volume; cargo then copies | meta.rs:179 | read, run |
| `utimensat`, `futimesat`, `utimes` | ENOSYS | cured, all three real, nanoseconds; EPERM on FAT | meta.rs:141, :98, :120 | read; `utimensat` run |
| `faccessat2` | ENOSYS | served, its flags not looked at | sys.rs:1049 | read, run |
| `fcntl(F_SETLK)` and its two kin | EINVAL | cured; F_OFD_* stay EINVAL, no EDEADLK | reclock.rs:58 | read, run |
| a signal mask per thread | one for all | cured | signal.rs:72, :177 | read |
| threads of a session | 12 | 64, and the tables follow (thread.rs:35) | thread.rs:33 | read, run |
| `tgkill`, `tkill` | to the process | cured: to the thread | proc.rs:668 | read |
| times by path: `stat` 4, `lstat` 6, `newfstatat` 262, `statx` 332 | 0, 0, 0, whole seconds | cured: one answer | sys.rs:999, :1001, sys3.rs:227, :242 | read, run |
| times by descriptor: `fstat` 5 | 0 | cured, the same answer | sys.rs:1000, sys3.rs:205 | read, run |
| `fsync`, `fdatasync` | 0 at once | **half**: mapped pages and FAT's entry go home, EIO is said; no device flush | vm.rs:1096 | read |
| `execve` of 344 arguments and more | E2BIG at 256 | cured: 384 KiB in all | proc.rs:426 | read, run |
| `getrandom` over 4096 bytes | cut | cured, 32 MiB | meta.rs:230 | read |

## Other answers that changed

| call | ours | theirs |
|---|---|---|
| `open` with O_TRUNC | unlink and create anew | in place (sys.rs:353) |
| `unlink` of an open file | later reads found nothing | lives until its last close (sys.rs:908) |
| `unlink`, `rmdir`, `mkdir` outside the home | EACCES before anything is looked at | ENOENT and EEXIST first |
| who may write | under `/home/<user>/`, by the letters | the volume's access list as the person (sys.rs:873); `/dev` never |
| `chmod`, `fchmod` | 0 | 0, and EPERM for a mode without the owner's read and write, 0444 among them (sys2.rs:36) |
| `chown` and kin | 0 | 0 for user and group 0 or -1, else EPERM (sys2.rs:41) |
| `setrlimit`, `prlimit64` with a new limit | 0, forgotten | EPERM unless it is the one in force (sys2.rs:46) |
| `clock_gettime` of a clock past 11 | uptime | EINVAL (sys.rs:1182) |
| an inode number | a hash of the path | the object's: it stays with a rename (^fs/openobj.rs:654) |
| a page of a mapped file that cannot be read | zeroes | SIGBUS, and said (vm.rs:378) |

## The runs under their answers (9c41ff594), nothing waived

Sources: our tree at 222374180, vendored, `cargo --offline --locked`, one job, sealed; toolchain nightly-2026-10-26, glibc. Scripts in `../tools/lane-bench/`.
Host: 4 cores shared with other builders, so no wall time here is a cost of the lane.

| stage | exit | wall | report |
|---|---|---|---|
| rustc hello, run | 0 | 0.5 s | hello-b.txt |
| `elf_core` (no_std) | 0 | 0.7 s | core-b.txt |
| builder, release | 0 | 13.7 s | builder-b.txt |
| bootloader, x86_64-unknown-uefi | 0 | 45 s | boot-b.txt |
| kernel crate, the builder's own line, image-line features | 0 | 580 s | kernel-b.txt |
| the same, shaping off | 0 | 465 s | stages.txt |

Both kernels: sha256 033490c33f9a0ccd35cc984891653617d9a70a9ed8c1a4d7ad390918cf53024d. Largest rustc: 3,019 MiB resident, 3,823 mapped, 5 threads. At once: 3 processes,
10 threads, 8 of them not the first of their process. `edits.txt`: the edit tests, with our older answers and Linux's as controls.
A run where nothing differed would also pass: 24,535 answers in the kernel build were given otherwise than Linux gives them, by name in its report.
`mutations.txt`: twelve faults planted in the lane, twelve seen red.
