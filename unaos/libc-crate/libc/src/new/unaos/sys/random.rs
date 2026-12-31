//! Header: `sys/random.h`

use crate::prelude::*;

pub const GRND_RANDOM: c_uint = 0x0001;
pub const GRND_NONBLOCK: c_uint = 0x0002;
pub const GRND_INSECURE: c_uint = 0x0004;

extern "C" {
    pub fn getrandom(buf: *mut c_void, buflen: size_t, flags: c_uint) -> ssize_t;
}
