//! Header: `sched.h`

use crate::prelude::*;

s! {
    pub struct sched_param {
        pub sched_priority: c_int,
    }
}

pub const SCHED_OTHER: c_int = 0;
pub const SCHED_FIFO: c_int = 1;
pub const SCHED_RR: c_int = 2;

extern "C" {
    pub fn sched_yield() -> c_int;
}
