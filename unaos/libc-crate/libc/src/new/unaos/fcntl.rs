//! Header: `fcntl.h`

use crate::prelude::*;
use crate::{
    mode_t,
    off_t,
    pid_t,
};

s! {
    pub struct flock {
        pub l_type: i16,
        pub l_whence: i16,
        pub l_start: off_t,
        pub l_len: off_t,
        pub l_pid: pid_t,
    }
}

pub const O_RDONLY: c_int = 0x1;
pub const O_WRONLY: c_int = 0x2;
pub const O_RDWR: c_int = 0x3;
pub const O_ACCMODE: c_int = 0x3;
pub const O_APPEND: c_int = 0x4;
pub const O_CREAT: c_int = 0x8;
pub const O_EXCL: c_int = 0x10;
pub const O_TRUNC: c_int = 0x20;
pub const O_CLOEXEC: c_int = 0x100;
pub const O_DIRECTORY: c_int = 0x200;
pub const O_NOFOLLOW: c_int = 0x400;
pub const O_NONBLOCK: c_int = 0x800;
pub const AT_FDCWD: c_int = -100;
pub const AT_SYMLINK_NOFOLLOW: c_int = 0x100;
pub const AT_EACCESS: c_int = 0x200;
pub const AT_REMOVEDIR: c_int = 0x200;
pub const F_DUPFD: c_int = 0;
pub const F_GETFD: c_int = 1;
pub const F_SETFD: c_int = 2;
pub const F_GETFL: c_int = 3;
pub const F_SETFL: c_int = 4;
pub const F_GETLK: c_int = 5;
pub const F_SETLK: c_int = 6;
pub const F_SETLKW: c_int = 7;
pub const F_DUPFD_CLOEXEC: c_int = 8;
pub const F_OFD_GETLK: c_int = 36;
pub const F_OFD_SETLK: c_int = 37;
pub const F_OFD_SETLKW: c_int = 38;
pub const FD_CLOEXEC: c_int = 1;
pub const F_RDLCK: c_int = 0;
pub const F_WRLCK: c_int = 1;
pub const F_UNLCK: c_int = 2;

extern "C" {
    pub fn creat(path: *const c_char, mode: mode_t) -> c_int;
    pub fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    pub fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
    pub fn openat(dirfd: c_int, pathname: *const c_char, flags: c_int, ...) -> c_int;
}
