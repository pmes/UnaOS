//! Header: `wctype.h`

use crate::prelude::*;
use crate::wint_t;

pub type wctype_t = c_uint;

extern "C" {
    pub fn iswalnum(c: wint_t) -> c_int;
    pub fn iswalpha(c: wint_t) -> c_int;
    pub fn iswblank(c: wint_t) -> c_int;
    pub fn iswcntrl(c: wint_t) -> c_int;
    pub fn iswctype(wc: wint_t, ttype: wctype_t) -> c_int;
    pub fn iswdigit(wc: wint_t) -> c_int;
    pub fn iswgraph(c: wint_t) -> c_int;
    pub fn iswlower(wc: wint_t) -> c_int;
    pub fn iswprint(c: wint_t) -> c_int;
    pub fn iswpunct(c: wint_t) -> c_int;
    pub fn iswspace(wc: wint_t) -> c_int;
    pub fn iswupper(wc: wint_t) -> c_int;
    pub fn iswxdigit(c: wint_t) -> c_int;
    pub fn towlower(wc: wint_t) -> wint_t;
    pub fn towupper(wc: wint_t) -> wint_t;
    pub fn wctype(property: *const c_char) -> wctype_t;
}
