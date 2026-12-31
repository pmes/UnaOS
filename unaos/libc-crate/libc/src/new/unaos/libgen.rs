//! Header: `libgen.h`

use crate::prelude::*;

extern "C" {
    pub fn basename(path: *mut c_char) -> *mut c_char;
    pub fn dirname(path: *mut c_char) -> *mut c_char;
}
