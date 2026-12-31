//! Header: `sys/statvfs.h`

use crate::prelude::*;

pub type fsblkcnt_t = u64;
pub type fsfilcnt_t = u64;

s! {
    pub struct statvfs {
        pub f_bsize: c_ulong,
        pub f_frsize: c_ulong,
        pub f_blocks: fsblkcnt_t,
        pub f_bfree: fsblkcnt_t,
        pub f_bavail: fsblkcnt_t,
        pub f_files: fsfilcnt_t,
        pub f_ffree: fsfilcnt_t,
        pub f_favail: fsfilcnt_t,
        pub f_fsid: c_ulong,
        pub f_flag: c_ulong,
        pub f_namemax: c_ulong,
    }
}

pub const ST_NOSUID: c_ulong = 2;
pub const ST_RDONLY: c_ulong = 1;

extern "C" {
    pub fn fstatvfs(fd: c_int, buf: *mut statvfs) -> c_int;
    pub fn statvfs(path: *const c_char, buf: *mut statvfs) -> c_int;
}
