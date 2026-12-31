//! Header: `nl_types.h`

use crate::prelude::*;

pub type nl_catd = *mut c_void;

pub const NL_SETD: c_int = 1;
pub const NL_CAT_LOCALE: c_int = 1;

extern "C" {
    pub fn catclose(catalog: nl_catd) -> c_int;
    pub fn catgets(
        catalog: nl_catd,
        set_number: c_int,
        message_number: c_int,
        message: *const c_char,
    ) -> *mut c_char;
    pub fn catopen(name: *const c_char, flag: c_int) -> nl_catd;
}
