//! Header: `sys/utsname.h`

use crate::prelude::*;

s! {
    pub struct utsname {
        pub sysname: [c_char; 65],
        pub nodename: [c_char; 65],
        pub release: [c_char; 65],
        pub version: [c_char; 65],
        pub machine: [c_char; 65],
    }
}

extern "C" {
    pub fn uname(buf: *mut utsname) -> c_int;
}
