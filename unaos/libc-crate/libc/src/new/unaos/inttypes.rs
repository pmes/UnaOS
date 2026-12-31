//! Header: `inttypes.h`

use crate::prelude::*;
use crate::{
    intmax_t,
    uintmax_t,
    wchar_t,
};

s! {
    pub struct imaxdiv_t {
        pub quot: intmax_t,
        pub rem: intmax_t,
    }
}

extern "C" {
    pub fn imaxabs(a: intmax_t) -> intmax_t;
    pub fn imaxdiv(x: intmax_t, y: intmax_t) -> imaxdiv_t;
    pub fn strtoimax(str: *const c_char, str_end: *mut *mut c_char, base: c_int) -> intmax_t;
    pub fn strtoumax(str: *const c_char, str_end: *mut *mut c_char, base: c_int) -> uintmax_t;
    pub fn wcstoimax(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> intmax_t;
    pub fn wcstoumax(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> uintmax_t;
}
