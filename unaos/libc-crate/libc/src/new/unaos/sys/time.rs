//! Header: `sys/time.h`

use crate::prelude::*;
use crate::{
    suseconds_t,
    time_t,
};

s! {
    pub struct timeval {
        pub tv_sec: time_t,
        pub tv_usec: suseconds_t,
    }

    pub struct itimerval {
        pub it_interval: timeval,
        pub it_value: timeval,
    }
}

extern "C" {
    pub fn utimes(filename: *const c_char, times: *const timeval) -> c_int;
}
