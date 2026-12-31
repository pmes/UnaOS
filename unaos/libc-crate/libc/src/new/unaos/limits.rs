//! Header: `limits.h`

use crate::prelude::*;

pub const INT_MIN: c_int = -2147483648;
pub const INT_MAX: c_int = 2147483647;
pub const MB_LEN_MAX: c_int = 4;
pub const PTHREAD_DESTRUCTOR_ITERATIONS: c_int = 4;
pub const PATH_MAX: c_int = 4096;
pub const NAME_MAX: c_int = 255;
pub const IOV_MAX: c_int = 1024;
pub const SSIZE_MAX: ssize_t = isize::MAX;
