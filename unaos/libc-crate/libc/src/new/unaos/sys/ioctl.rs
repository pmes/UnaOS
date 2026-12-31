//! Header: `sys/ioctl.h`

use crate::prelude::*;

s! {
    pub struct winsize {
        pub ws_row: c_ushort,
        pub ws_col: c_ushort,
        pub ws_xpixel: c_ushort,
        pub ws_ypixel: c_ushort,
    }
}

pub const TIOCGWINSZ: c_ulong = 0x5413;
pub const FIONREAD: c_ulong = 0x541b;
pub const FIONBIO: c_ulong = 0x5421;

extern "C" {
    pub fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}
