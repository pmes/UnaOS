//! Header: `dirent.h`

use crate::prelude::*;
use crate::{
    ino_t,
    off_t,
};

/// Only the C library knows what is in it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DIR {
    _private: [u8; 0],
}

s! {
    pub struct dirent {
        pub d_ino: ino_t,
        pub d_off: off_t,
        pub d_reclen: c_ushort,
        pub d_type: c_uchar,
        /// The name ends with a zero and is longer than this says: `d_reclen` has the size of the whole.
        pub d_name: [c_char; 1],
    }
}

extern "C" {
    pub fn closedir(dirp: *mut DIR) -> c_int;
    pub fn dirfd(dirp: *mut DIR) -> c_int;
    pub fn fdopendir(fd: c_int) -> *mut DIR;
    pub fn opendir(dirname: *const c_char) -> *mut DIR;
    pub fn readdir(dirp: *mut DIR) -> *mut dirent;
}
