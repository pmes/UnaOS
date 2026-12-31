//! Header: `wchar.h`

use crate::prelude::*;
use crate::{
    wchar_t,
    FILE,
};

pub type wint_t = c_int;

s! {
    pub struct mbstate_t {
        __field1: u32,
        __field2: u8,
        __field3: u8,
    }
}

pub const WEOF: wint_t = -1;

extern "C" {
    pub fn btowc(c: c_int) -> wint_t;
    pub fn fgetwc(stream: *mut FILE) -> wint_t;
    pub fn fgetws(ws: *mut wchar_t, count: c_int, stream: *mut FILE) -> *mut wchar_t;
    pub fn fputwc(wc: wchar_t, stream: *mut FILE) -> wint_t;
    pub fn fputws(str: *const wchar_t, stream: *mut FILE) -> c_int;
    pub fn fwide(stream: *mut FILE, mode: c_int) -> c_int;
    pub fn getwc(stream: *mut FILE) -> wint_t;
    pub fn getwchar() -> wint_t;
    pub fn mbrlen(s: *const c_char, n: size_t, ps: *mut mbstate_t) -> size_t;
    pub fn mbrtowc(wc: *mut wchar_t, src: *const c_char, n: size_t, st: *mut mbstate_t) -> size_t;
    pub fn mbsinit(ps: *mut mbstate_t) -> c_int;
    pub fn mbsnrtowcs(
        dst: *mut wchar_t,
        src: *mut *const c_char,
        nmc: size_t,
        len: size_t,
        ps: *mut mbstate_t,
    ) -> size_t;
    pub fn mbsrtowcs(
        dst: *mut wchar_t,
        src: *mut *const c_char,
        len: size_t,
        ps: *mut mbstate_t,
    ) -> size_t;
    pub fn putwc(wc: wchar_t, stream: *mut FILE) -> wint_t;
    pub fn putwchar(wc: wchar_t) -> wint_t;
    pub fn swprintf(buffer: *mut wchar_t, bufsz: size_t, format: *const wchar_t, ...) -> c_int;
    pub fn ungetwc(wc: wint_t, stream: *mut FILE) -> wint_t;
    pub fn wcpcpy(s1: *mut wchar_t, s2: *const wchar_t) -> *mut wchar_t;
    pub fn wcpncpy(s1: *mut wchar_t, s2: *const wchar_t, n: size_t) -> *mut wchar_t;
    pub fn wcrtomb(s: *mut c_char, wc: wchar_t, st: *mut mbstate_t) -> size_t;
    pub fn wcscat(s1: *mut wchar_t, s2: *const wchar_t) -> *mut wchar_t;
    pub fn wcschr(s: *const wchar_t, c: wchar_t) -> *const wchar_t;
    pub fn wcscmp(left: *const wchar_t, right: *const wchar_t) -> c_int;
    pub fn wcscoll(s1: *const wchar_t, s2: *const wchar_t) -> c_int;
    pub fn wcscpy(s1: *mut wchar_t, s2: *const wchar_t) -> *mut wchar_t;
    pub fn wcscspn(s1: *const wchar_t, s2: *const wchar_t) -> size_t;
    pub fn wcsdup(wcs: *const wchar_t) -> *mut wchar_t;
    pub fn wcslcat(dst: *mut wchar_t, src: *const wchar_t, dstsize: size_t) -> size_t;
    pub fn wcslcpy(dst: *mut wchar_t, src: *const wchar_t, dstsize: size_t) -> size_t;
    pub fn wcslen(buf: *const wchar_t) -> size_t;
    pub fn wcsncat(s1: *mut wchar_t, s2: *const wchar_t, n: size_t) -> *mut wchar_t;
    pub fn wcsncmp(left: *const wchar_t, right: *const wchar_t, n: size_t) -> c_int;
    pub fn wcsncpy(s1: *mut wchar_t, s2: *const wchar_t, n: size_t) -> *mut wchar_t;
    pub fn wcsnlen(str: *const wchar_t, numberOfElements: size_t) -> size_t;
    pub fn wcsnrtombs(
        s: *mut c_char,
        pwcs: *mut *const wchar_t,
        nwc: size_t,
        len: size_t,
        ps: *mut mbstate_t,
    ) -> size_t;
    pub fn wcspbrk(src: *const wchar_t, breakset: *const wchar_t) -> *const wchar_t;
    pub fn wcsrchr(s: *const wchar_t, c: wchar_t) -> *const wchar_t;
    pub fn wcsrtombs(
        s: *mut c_char,
        pwcs: *mut *const wchar_t,
        n: size_t,
        ps: *mut mbstate_t,
    ) -> size_t;
    pub fn wcsspn(s1: *const wchar_t, s2: *const wchar_t) -> size_t;
    pub fn wcsstr(s1: *const wchar_t, s2: *const wchar_t) -> *const wchar_t;
    pub fn wcstod(s: *const wchar_t, p: *mut *mut wchar_t) -> c_double;
    pub fn wcstof(str: *const wchar_t, str_end: *mut *mut wchar_t) -> c_float;
    pub fn wcstok(
        str: *mut wchar_t,
        delims: *const wchar_t,
        context: *mut *mut wchar_t,
    ) -> *mut wchar_t;
    pub fn wcstol(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> c_long;
    pub fn wcstoll(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> c_longlong;
    pub fn wcstoul(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> c_ulong;
    pub fn wcstoull(str: *const wchar_t, str_end: *mut *mut wchar_t, base: c_int) -> c_ulonglong;
    pub fn wcsxfrm(dest: *mut wchar_t, src: *const wchar_t, n: size_t) -> size_t;
    pub fn wctob(c: wint_t) -> c_int;
    pub fn wmemchr(s: *const wchar_t, c: wchar_t, n: size_t) -> *const wchar_t;
    pub fn wmemcmp(s1: *const wchar_t, s2: *const wchar_t, n: size_t) -> c_int;
    pub fn wmemcpy(s1: *mut wchar_t, s2: *const wchar_t, n: size_t) -> *mut wchar_t;
    pub fn wmemmove(dest: *mut wchar_t, src: *const wchar_t, n: size_t) -> *mut wchar_t;
    pub fn wmempcpy(to: *mut wchar_t, from: *const wchar_t, size: size_t) -> *mut wchar_t;
    pub fn wmemset(s: *mut wchar_t, c: wchar_t, n: size_t) -> *mut wchar_t;
}
