//! Header: `stdlib.h`

use crate::prelude::*;
use crate::{
    locale_t,
    wchar_t,
};

s! {
    pub struct div_t {
        pub quot: c_int,
        pub rem: c_int,
    }

    pub struct ldiv_t {
        pub quot: c_long,
        pub rem: c_long,
    }

    pub struct lldiv_t {
        pub quot: c_longlong,
        pub rem: c_longlong,
    }
}

pub const EXIT_SUCCESS: c_int = 0;
pub const EXIT_FAILURE: c_int = 1;
pub const RAND_MAX: c_int = 2147483647;

extern "C" {
    pub fn _Exit(status: c_int) -> !;
    pub fn a64l(s: *const c_char) -> c_long;
    pub fn abort() -> !;
    pub fn abs(i: c_int) -> c_int;
    pub fn aligned_alloc(alignment: size_t, size: size_t) -> *mut c_void;
    pub fn at_quick_exit(callback: Option<unsafe extern "C" fn()>) -> c_int;
    pub fn atexit(cb: extern "C" fn()) -> c_int;
    pub fn atof(s: *const c_char) -> c_double;
    pub fn atoi(s: *const c_char) -> c_int;
    pub fn atol(s: *const c_char) -> c_long;
    pub fn atoll(s: *const c_char) -> c_longlong;
    pub fn bsearch(
        key: *const c_void,
        base: *const c_void,
        num: size_t,
        size: size_t,
        compar: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> c_int>,
    ) -> *mut c_void;
    pub fn calloc(nobj: size_t, size: size_t) -> *mut c_void;
    pub fn div(x: c_int, y: c_int) -> div_t;
    pub fn exit(status: c_int) -> !;
    pub fn free(p: *mut c_void);
    pub fn getenv(s: *const c_char) -> *mut c_char;
    pub fn labs(i: c_long) -> c_long;
    pub fn ldiv(x: c_long, y: c_long) -> ldiv_t;
    pub fn llabs(n: c_longlong) -> c_longlong;
    pub fn lldiv(x: c_longlong, y: c_longlong) -> lldiv_t;
    pub fn malloc(size: size_t) -> *mut c_void;
    pub fn mblen(s: *const c_char, n: size_t) -> c_int;
    pub fn mbstowcs(pwcs: *mut wchar_t, s: *const c_char, n: size_t) -> size_t;
    pub fn mbtowc(pwc: *mut wchar_t, s: *const c_char, n: size_t) -> c_int;
    pub fn memalignment(p: *const c_void) -> size_t;
    pub fn mkstemp(template: *mut c_char) -> c_int;
    pub fn posix_memalign(memptr: *mut *mut c_void, align: size_t, size: size_t) -> c_int;
    pub fn qsort(
        base: *mut c_void,
        num: size_t,
        size: size_t,
        compar: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> c_int>,
    );
    pub fn qsort_r(
        base: *mut c_void,
        num: size_t,
        size: size_t,
        compar: Option<unsafe extern "C" fn(*const c_void, *const c_void, *mut c_void) -> c_int>,
        arg: *mut c_void,
    );
    pub fn quick_exit(status: c_int) -> !;
    pub fn rand() -> c_int;
    pub fn realloc(p: *mut c_void, size: size_t) -> *mut c_void;
    pub fn realpath(pathname: *const c_char, resolved: *mut c_char) -> *mut c_char;
    pub fn setenv(name: *const c_char, val: *const c_char, overwrite: c_int) -> c_int;
    pub fn srand(seed: c_uint);
    pub fn strfromd(s: *mut c_char, n: size_t, format: *const c_char, fp: c_double) -> c_int;
    pub fn strfromf(s: *mut c_char, n: size_t, format: *const c_char, fp: c_float) -> c_int;
    pub fn strtod(s: *const c_char, endp: *mut *mut c_char) -> c_double;
    pub fn strtod_l(str: *const c_char, str_end: *mut *mut c_char, locale_t: locale_t) -> c_double;
    pub fn strtof(s: *const c_char, endp: *mut *mut c_char) -> c_float;
    pub fn strtof_l(str: *const c_char, str_end: *mut *mut c_char, locale_t: locale_t) -> c_float;
    pub fn strtol(s: *const c_char, endp: *mut *mut c_char, base: c_int) -> c_long;
    pub fn strtol_l(
        str: *const c_char,
        str_end: *mut *mut c_char,
        base: c_int,
        locale_t: locale_t,
    ) -> c_long;
    pub fn strtoll(s: *const c_char, endp: *mut *mut c_char, base: c_int) -> c_longlong;
    pub fn strtoll_l(
        str: *const c_char,
        str_end: *mut *mut c_char,
        base: c_int,
        locale_t: locale_t,
    ) -> c_longlong;
    pub fn strtoul(s: *const c_char, endp: *mut *mut c_char, base: c_int) -> c_ulong;
    pub fn strtoul_l(
        str: *const c_char,
        str_end: *mut *mut c_char,
        base: c_int,
        locale_t: locale_t,
    ) -> c_ulong;
    pub fn strtoull(s: *const c_char, endp: *mut *mut c_char, base: c_int) -> c_ulonglong;
    pub fn strtoull_l(
        str: *const c_char,
        str_end: *mut *mut c_char,
        base: c_int,
        locale_t: locale_t,
    ) -> c_ulonglong;
    pub fn unsetenv(name: *const c_char) -> c_int;
    pub fn wcstombs(dest: *mut c_char, src: *const wchar_t, n: size_t) -> size_t;
    pub fn wctomb(s: *mut c_char, wc: wchar_t) -> c_int;
}
