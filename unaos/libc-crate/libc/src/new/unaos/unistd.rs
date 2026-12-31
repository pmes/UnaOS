//! Header: `unistd.h`

use crate::prelude::*;
use crate::{
    gid_t,
    off_t,
    pid_t,
    uid_t,
    useconds_t,
};

pub const STDIN_FILENO: c_int = 0;
pub const STDOUT_FILENO: c_int = 1;
pub const STDERR_FILENO: c_int = 2;
pub const SEEK_SET: c_int = 0;
pub const SEEK_CUR: c_int = 1;
pub const SEEK_END: c_int = 2;
pub const F_OK: c_int = 0;
pub const X_OK: c_int = 1;
pub const W_OK: c_int = 2;
pub const R_OK: c_int = 4;
pub const _SC_ARG_MAX: c_int = 0;
pub const _SC_PAGESIZE: c_int = 1;
pub const _SC_PAGE_SIZE: c_int = _SC_PAGESIZE;
pub const _SC_OPEN_MAX: c_int = 4;
pub const _SC_THREADS: c_int = 67;
pub const _SC_GETPW_R_SIZE_MAX: c_int = 70;
pub const _SC_NPROCESSORS_CONF: c_int = 83;
pub const _SC_NPROCESSORS_ONLN: c_int = 84;
pub const _PC_LINK_MAX: c_int = 1;
pub const _PC_NAME_MAX: c_int = 4;
pub const _PC_PATH_MAX: c_int = 5;
pub const _PC_2_SYMLINKS: c_int = 7;
pub const _PC_NO_TRUNC: c_int = 15;

extern "C" {
    pub static mut environ: *mut *mut c_char;
    pub static mut optarg: *mut c_char;
    pub static mut opterr: c_int;
    pub static mut optind: c_int;
    pub static mut optopt: c_int;

    pub fn access(path: *const c_char, amode: c_int) -> c_int;
    pub fn alarm(seconds: c_uint) -> c_uint;
    pub fn chdir(dir: *const c_char) -> c_int;
    pub fn chown(path: *const c_char, uid: uid_t, gid: gid_t) -> c_int;
    pub fn close(fd: c_int) -> c_int;
    pub fn dup(fd: c_int) -> c_int;
    pub fn dup2(src: c_int, dst: c_int) -> c_int;
    pub fn dup3(oldfd: c_int, newfd: c_int, flags: c_int) -> c_int;
    pub fn execv(prog: *const c_char, argv: *const *const c_char) -> c_int;
    pub fn execve(
        prog: *const c_char,
        argv: *const *const c_char,
        envp: *const *const c_char,
    ) -> c_int;
    pub fn _exit(status: c_int) -> !;
    pub fn fchown(fd: c_int, owner: uid_t, group: gid_t) -> c_int;
    pub fn fork() -> pid_t;
    pub fn fpathconf(filedes: c_int, name: c_int) -> c_long;
    pub fn fsync(fd: c_int) -> c_int;
    pub fn ftruncate(fd: c_int, length: off_t) -> c_int;
    pub fn getcwd(buf: *mut c_char, size: size_t) -> *mut c_char;
    pub fn getegid() -> gid_t;
    pub fn getentropy(buf: *mut c_void, buflen: size_t) -> c_int;
    pub fn geteuid() -> uid_t;
    pub fn getgid() -> gid_t;
    pub fn gethostname(name: *mut c_char, len: size_t) -> c_int;
    pub fn getopt(argc: c_int, argv: *const *mut c_char, optstr: *const c_char) -> c_int;
    pub fn getpagesize() -> c_int;
    pub fn getpid() -> pid_t;
    pub fn getsid(pid: pid_t) -> pid_t;
    pub fn gettid() -> pid_t;
    pub fn getuid() -> uid_t;
    pub fn isatty(fd: c_int) -> c_int;
    pub fn link(src: *const c_char, dst: *const c_char) -> c_int;
    pub fn lseek(fd: c_int, offset: off_t, whence: c_int) -> off_t;
    pub fn pathconf(path: *const c_char, name: c_int) -> c_long;
    pub fn pipe(fds: *mut c_int) -> c_int;
    pub fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    pub fn pread(fd: c_int, buf: *mut c_void, count: size_t, offset: off_t) -> ssize_t;
    pub fn pwrite(fd: c_int, buf: *const c_void, count: size_t, offset: off_t) -> ssize_t;
    pub fn read(fd: c_int, buf: *mut c_void, count: size_t) -> ssize_t;
    pub fn readlink(path: *const c_char, buf: *mut c_char, bufsz: size_t) -> ssize_t;
    pub fn rmdir(path: *const c_char) -> c_int;
    pub fn setsid() -> pid_t;
    pub fn sleep(seconds: c_uint) -> c_uint;
    pub fn swab(from: *const c_void, to: *mut c_void, n: ssize_t);
    pub fn symlink(path1: *const c_char, path2: *const c_char) -> c_int;
    pub fn sysconf(name: c_int) -> c_long;
    pub fn truncate(path: *const c_char, length: off_t) -> c_int;
    pub fn unlink(c: *const c_char) -> c_int;
    pub fn unlinkat(dirfd: c_int, pathname: *const c_char, flags: c_int) -> c_int;
    pub fn usleep(usec: useconds_t) -> c_int;
    pub fn write(fd: c_int, buf: *const c_void, count: size_t) -> ssize_t;
}
