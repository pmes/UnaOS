//! Header: `link.h`

use crate::prelude::*;
use crate::{
    Elf64_Addr,
    Elf64_Half,
    Elf64_Phdr,
};

s! {
    pub struct dl_phdr_info {
        pub dlpi_addr: Elf64_Addr,
        pub dlpi_name: *const c_char,
        pub dlpi_phdr: *const Elf64_Phdr,
        pub dlpi_phnum: Elf64_Half,
        pub dlpi_adds: u64,
        pub dlpi_subs: u64,
        pub dlpi_tls_modid: size_t,
        pub dlpi_tls_data: *mut c_void,
    }
}

extern "C" {
    pub fn dl_iterate_phdr(
        callback: Option<
            unsafe extern "C" fn(info: *mut dl_phdr_info, size: size_t, data: *mut c_void) -> c_int,
        >,
        data: *mut c_void,
    ) -> c_int;
}
