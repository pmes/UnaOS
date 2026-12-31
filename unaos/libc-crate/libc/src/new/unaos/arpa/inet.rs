//! Header: `arpa/inet.h`

use crate::prelude::*;
use crate::{
    in_addr,
    in_addr_t,
};

extern "C" {
    pub fn inet_addr(cp: *const c_char) -> in_addr_t;
    pub fn inet_aton(cp: *const c_char, inp: *mut in_addr) -> c_int;
}
