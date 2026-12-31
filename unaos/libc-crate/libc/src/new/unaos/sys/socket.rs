//! Header: `sys/socket.h`

use crate::iovec;
use crate::prelude::*;

// The C library has the types that the headers of other systems have here. It has no functions for sockets and none of
// their constants: a Rust program has std::net.

pub type sa_family_t = c_ushort;
pub type socklen_t = c_ulong;

s! {
    pub struct sockaddr {
        pub sa_family: sa_family_t,
        /// Longer than this says: the family has the size of the whole.
        pub sa_data: [c_char; 1],
    }

    #[repr(align(8))]
    pub struct sockaddr_storage {
        pub ss_family: sa_family_t,
        // Eight bytes longer than on other systems, as in the header.
        __ss_padding: [c_char; 134],
    }

    pub struct linger {
        pub l_onoff: c_int,
        pub l_linger: c_int,
    }

    pub struct msghdr {
        pub msg_name: *mut c_void,
        pub msg_namelen: socklen_t,
        pub msg_iov: *mut iovec,
        pub msg_iovlen: size_t,
        pub msg_control: *mut c_void,
        pub msg_controllen: size_t,
        pub msg_flags: c_int,
    }

    pub struct mmsghdr {
        pub msg_hdr: msghdr,
        pub msg_len: c_uint,
    }

    pub struct cmsghdr {
        pub cmsg_len: size_t,
        pub cmsg_level: c_int,
        pub cmsg_type: c_int,
    }
}
