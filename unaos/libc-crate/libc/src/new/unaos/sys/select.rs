//! Header: `sys/select.h`

use crate::prelude::*;
use crate::timeval;

const WORD: usize = c_ulong::BITS as usize;

s! {
    pub struct fd_set {
        __set: [c_ulong; FD_SETSIZE as usize / WORD],
    }
}

pub const FD_SETSIZE: c_int = 1024;

// Macros in the header. A number outside 0 to 1023 is a panic here. Not by the crate's `f!`, whose form differs between
// its versions.
#[inline]
pub unsafe extern "C" fn FD_CLR(fd: c_int, set: *mut fd_set) {
    let fd = fd as usize;
    (*set).__set[fd / WORD] &= !(1 << (fd % WORD));
}

#[inline]
pub unsafe extern "C" fn FD_ISSET(fd: c_int, set: *const fd_set) -> bool {
    let fd = fd as usize;
    (*set).__set[fd / WORD] & (1 << (fd % WORD)) != 0
}

#[inline]
pub unsafe extern "C" fn FD_SET(fd: c_int, set: *mut fd_set) {
    let fd = fd as usize;
    (*set).__set[fd / WORD] |= 1 << (fd % WORD);
}

#[inline]
pub unsafe extern "C" fn FD_ZERO(set: *mut fd_set) {
    (*set).__set = [0; FD_SETSIZE as usize / WORD];
}

extern "C" {
    pub fn select(
        nfds: c_int,
        readfds: *mut fd_set,
        writefds: *mut fd_set,
        exceptfds: *mut fd_set,
        timeout: *mut timeval,
    ) -> c_int;
}
