//! Header: `poll.h`

use crate::prelude::*;

pub type nfds_t = c_uint;

s! {
    pub struct pollfd {
        pub fd: c_int,
        pub events: c_short,
        pub revents: c_short,
    }
}

pub const POLLIN: c_short = 0x0001;
pub const POLLPRI: c_short = 0x0002;
pub const POLLOUT: c_short = 0x0004;
pub const POLLERR: c_short = 0x0008;
pub const POLLHUP: c_short = 0x0010;
pub const POLLNVAL: c_short = 0x0020;
pub const POLLRDNORM: c_short = 0x0040;
pub const POLLRDBAND: c_short = 0x0080;
pub const POLLWRNORM: c_short = 0x0100;
pub const POLLWRBAND: c_short = 0x0200;

extern "C" {
    pub fn poll(fds: *mut pollfd, nfds: nfds_t, timeout: c_int) -> c_int;
}
