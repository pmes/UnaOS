//! Header: `err.h`

use crate::prelude::*;

extern "C" {
    pub fn err(eval: c_int, fmt: *const c_char, ...);
    pub fn errx(eval: c_int, fmt: *const c_char, ...);
    pub fn warn(fmt: *const c_char, ...);
    pub fn warnx(fmt: *const c_char, ...);
}
