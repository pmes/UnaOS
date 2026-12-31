//! Header: `dlfcn.h`

use crate::prelude::*;

s! {
    pub struct Dl_info {
        pub dli_fname: *const c_char,
        pub dli_fbase: *mut c_void,
        pub dli_sname: *const c_char,
        pub dli_saddr: *mut c_void,
    }
}

pub const RTLD_BINDING_MASK: c_int = 0x00003;
pub const RTLD_DEEPBIND: c_int = 0x00008;
pub const RTLD_GLOBAL: c_int = 0x00100;
pub const RTLD_LAZY: c_int = 0x00001;
pub const RTLD_LOCAL: c_int = 0;
pub const RTLD_NODELETE: c_int = 0x01000;
pub const RTLD_NOLOAD: c_int = 0x00004;
pub const RTLD_NOW: c_int = 0x00002;

pub const RTLD_DEFAULT: *mut c_void = 0 as *mut c_void;
pub const RTLD_NEXT: *mut c_void = -1isize as *mut c_void;

extern "C" {
    pub fn dladdr(addr: *const c_void, info: *mut Dl_info) -> c_int;
    pub fn dlclose(handle: *mut c_void) -> c_int;
    pub fn dlerror() -> *mut c_char;
    pub fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    pub fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
