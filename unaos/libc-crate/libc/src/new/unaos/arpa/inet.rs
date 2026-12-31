//! Header: `arpa/inet.h`

use crate::prelude::*;
use crate::{
    in_addr,
    in_addr_t,
    socklen_t,
};

extern "C" {
    pub fn inet_addr(cp: *const c_char) -> in_addr_t;
    pub fn inet_aton(cp: *const c_char, inp: *mut in_addr) -> c_int;
    pub fn inet_ntop(
        af: c_int,
        src: *const c_void,
        dst: *mut c_char,
        size: socklen_t,
    ) -> *const c_char;
    pub fn inet_pton(af: c_int, src: *const c_char, dst: *mut c_void) -> c_int;
}
