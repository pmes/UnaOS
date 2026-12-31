//! Header: `sys/stat.h`

use crate::prelude::*;
use crate::{
    blkcnt_t,
    blksize_t,
    dev_t,
    gid_t,
    ino_t,
    mode_t,
    nlink_t,
    off_t,
    timespec,
    uid_t,
};

s! {
    pub struct stat {
        pub st_dev: dev_t,
        pub st_ino: ino_t,
        pub st_mode: mode_t,
        pub st_nlink: nlink_t,
        pub st_uid: uid_t,
        pub st_gid: gid_t,
        pub st_rdev: dev_t,
        pub st_size: off_t,
        pub st_atim: timespec,
        pub st_mtim: timespec,
        pub st_ctim: timespec,
        pub st_blksize: blksize_t,
        pub st_blocks: blkcnt_t,
    }
}

pub const S_IFMT: mode_t = 0o170000;
pub const S_IFSOCK: mode_t = 0o140000;
pub const S_IFLNK: mode_t = 0o120000;
pub const S_IFREG: mode_t = 0o100000;
pub const S_IFBLK: mode_t = 0o060000;
pub const S_IFDIR: mode_t = 0o040000;
pub const S_IFCHR: mode_t = 0o020000;
pub const S_IFIFO: mode_t = 0o010000;
pub const S_ISUID: mode_t = 0o004000;
pub const S_ISGID: mode_t = 0o002000;
pub const S_ISVTX: mode_t = 0o001000;
pub const S_IRWXU: mode_t = 0o000700;
pub const S_IRUSR: mode_t = 0o000400;
pub const S_IWUSR: mode_t = 0o000200;
pub const S_IXUSR: mode_t = 0o000100;
pub const S_IRWXG: mode_t = 0o000070;
pub const S_IRGRP: mode_t = 0o000040;
pub const S_IWGRP: mode_t = 0o000020;
pub const S_IXGRP: mode_t = 0o000010;
pub const S_IRWXO: mode_t = 0o000007;
pub const S_IROTH: mode_t = 0o000004;
pub const S_IWOTH: mode_t = 0o000002;
pub const S_IXOTH: mode_t = 0o000001;
pub const UTIME_NOW: c_long = (1 << 30) - 1;
pub const UTIME_OMIT: c_long = (1 << 30) - 2;

extern "C" {
    pub fn chmod(path: *const c_char, mode: mode_t) -> c_int;
    pub fn fchmod(fd: c_int, mode: mode_t) -> c_int;
    pub fn fchmodat(dirfd: c_int, pathname: *const c_char, mode: mode_t, flags: c_int) -> c_int;
    pub fn fstat(fildes: c_int, buf: *mut stat) -> c_int;
    pub fn fstatat(dirfd: c_int, pathname: *const c_char, buf: *mut stat, flags: c_int) -> c_int;
    pub fn futimens(fd: c_int, times: *const timespec) -> c_int;
    pub fn lstat(path: *const c_char, buf: *mut stat) -> c_int;
    pub fn mkdir(path: *const c_char, mode: mode_t) -> c_int;
    pub fn mkdirat(dirfd: c_int, pathname: *const c_char, mode: mode_t) -> c_int;
    pub fn stat(path: *const c_char, buf: *mut stat) -> c_int;
    pub fn umask(mask: mode_t) -> mode_t;
    pub fn utimensat(
        dirfd: c_int,
        path: *const c_char,
        times: *const timespec,
        flag: c_int,
    ) -> c_int;
}
