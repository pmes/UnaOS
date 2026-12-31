//! Header: `strings.h`

use crate::locale_t;
use crate::prelude::*;

extern "C" {
    pub fn bcmp(lhs: *const c_void, rhs: *const c_void, count: size_t) -> c_int;
    pub fn bcopy(src: *const c_void, dst: *mut c_void, count: size_t);
    pub fn bzero(ptr: *mut c_void, count: size_t);
    pub fn ffs(value: c_int) -> c_int;
    pub fn ffsl(value: c_long) -> c_int;
    pub fn ffsll(value: c_longlong) -> c_int;
    pub fn index(src: *const c_char, c: c_int) -> *mut c_char;
    pub fn rindex(src: *const c_char, c: c_int) -> *mut c_char;
    pub fn strcasecmp(s1: *const c_char, s2: *const c_char) -> c_int;
    pub fn strcasecmp_l(string1: *const c_char, string2: *const c_char, locale: locale_t) -> c_int;
    pub fn strncasecmp(s1: *const c_char, s2: *const c_char, n: size_t) -> c_int;
    pub fn strncasecmp_l(
        string1: *const c_char,
        string2: *const c_char,
        length: size_t,
        locale: locale_t,
    ) -> c_int;
}
