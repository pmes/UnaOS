//! Header: `sys/uio.h`

use crate::prelude::*;

s! {
    pub struct iovec {
        pub iov_base: *mut c_void,
        pub iov_len: size_t,
    }
}
