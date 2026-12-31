//! Header: `sys/wait.h`

use crate::prelude::*;
use crate::{
    pid_t,
    rusage,
};

pub const WNOHANG: c_int = 1;
pub const WUNTRACED: c_int = 2;

pub const fn WEXITSTATUS(status: c_int) -> c_int {
    (status >> 8) & 0xff
}

pub const fn WTERMSIG(status: c_int) -> c_int {
    status & 0x7f
}

pub const fn WIFEXITED(status: c_int) -> bool {
    WTERMSIG(status) == 0
}

pub const fn WIFSIGNALED(status: c_int) -> bool {
    WTERMSIG(status) != 0
}

// No program is stopped, continued, or dumped on UnaOS, and the C library's macros say so.

pub const fn WCOREDUMP(_status: c_int) -> bool {
    false
}

pub const fn WIFSTOPPED(_status: c_int) -> bool {
    false
}

pub const fn WSTOPSIG(_status: c_int) -> c_int {
    0
}

pub const fn WIFCONTINUED(_status: c_int) -> bool {
    false
}

extern "C" {
    pub fn wait(status: *mut c_int) -> pid_t;
    pub fn wait4(pid: pid_t, status: *mut c_int, options: c_int, rusage: *mut rusage) -> pid_t;
    pub fn waitpid(pid: pid_t, status: *mut c_int, options: c_int) -> pid_t;
}
