//! Header: `time.h`

use crate::prelude::*;
use crate::{
    clockid_t,
    locale_t,
    time_t,
    timeval,
};

pub type clock_t = c_long;

s! {
    pub struct timespec {
        pub tv_sec: time_t,
        pub tv_nsec: c_long,
    }

    pub struct tm {
        pub tm_sec: c_int,
        pub tm_min: c_int,
        pub tm_hour: c_int,
        pub tm_mday: c_int,
        pub tm_mon: c_int,
        pub tm_year: c_int,
        pub tm_wday: c_int,
        pub tm_yday: c_int,
        pub tm_isdst: c_int,
        pub tm_gmtoff: c_long,
        pub tm_zone: *const c_char,
    }
}

pub const CLOCK_REALTIME: clockid_t = 0;
pub const CLOCK_MONOTONIC: clockid_t = 1;
pub const CLOCK_PROCESS_CPUTIME_ID: clockid_t = 2;
pub const CLOCK_THREAD_CPUTIME_ID: clockid_t = 3;
pub const CLOCKS_PER_SEC: clock_t = 1000000;
pub const TIME_UTC: c_int = 1;
pub const TIME_MONOTONIC: c_int = 2;
pub const TIME_ACTIVE: c_int = 3;
pub const TIME_THREAD_ACTIVE: c_int = 4;

extern "C" {
    pub fn asctime(tm: *const tm) -> *mut c_char;
    pub fn asctime_r(tm: *const tm, buf: *mut c_char) -> *mut c_char;
    pub fn clock() -> clock_t;
    pub fn clock_gettime(clk_id: clockid_t, tp: *mut timespec) -> c_int;
    pub fn ctime(clock: *const time_t) -> *mut c_char;
    pub fn ctime_r(timep: *const time_t, buf: *mut c_char) -> *mut c_char;
    pub fn difftime(time1: time_t, time0: time_t) -> c_double;
    pub fn gettimeofday(tp: *mut timeval, tz: *mut c_void) -> c_int;
    pub fn gmtime(time_p: *const time_t) -> *mut tm;
    pub fn gmtime_r(time_p: *const time_t, result: *mut tm) -> *mut tm;
    pub fn localtime(time_p: *const time_t) -> *mut tm;
    pub fn localtime_r(time_p: *const time_t, result: *mut tm) -> *mut tm;
    pub fn mktime(tm: *mut tm) -> time_t;
    pub fn nanosleep(rqtp: *const timespec, rmtp: *mut timespec) -> c_int;
    pub fn strftime(s: *mut c_char, max: size_t, format: *const c_char, tm: *const tm) -> size_t;
    pub fn strftime_l(
        s: *mut c_char,
        max: size_t,
        format: *const c_char,
        tm: *const tm,
        locale: locale_t,
    ) -> size_t;
    pub fn time(time: *mut time_t) -> time_t;
    pub fn timespec_get(ts: *mut timespec, base: c_int) -> c_int;
    pub fn unaos_wall_clock_is_set() -> c_int;
}
