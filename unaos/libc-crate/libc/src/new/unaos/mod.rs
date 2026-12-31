//! UnaOS C library.
//!
//! * Headers: LLVM's libc for `*-unknown-unaos`, <https://github.com/llvm/llvm-project/tree/main/libc>
//!
//! One module for each header, with what is in the header and has a Rust type. Left out are the functions that take a
//! `va_list` or a `long double`, and the headers `complex.h`, `endian.h`, `fenv.h`, `math.h`, `search.h`, `netinet/udp.h`,
//! `setjmp.h`, `stdbit.h`, `threads.h` and `uchar.h`.

pub(crate) mod arpa;
pub(crate) mod ctype;
pub(crate) mod dirent_;
pub(crate) mod dlfcn;
pub(crate) mod elf;
pub(crate) mod err;
pub(crate) mod errno;
pub(crate) mod fcntl;
pub(crate) mod inttypes;
pub(crate) mod libgen;
pub(crate) mod limits;
pub(crate) mod link;
pub(crate) mod locale;
pub(crate) mod netdb;
pub(crate) mod netinet;
pub(crate) mod nl_types;
pub(crate) mod poll;
pub(crate) mod pthread;
pub(crate) mod pwd;
pub(crate) mod sched;
pub(crate) mod signal;
pub(crate) mod spawn;
pub(crate) mod stddef;
pub(crate) mod stdint;
pub(crate) mod stdio;
pub(crate) mod stdlib;
pub(crate) mod string;
pub(crate) mod strings;
pub(crate) mod sys;
pub(crate) mod time;
pub(crate) mod unistd;
pub(crate) mod wchar;
pub(crate) mod wctype;

pub use arpa::inet::*;
pub use ctype::*;
pub use dirent_::*;
pub use dlfcn::*;
pub use elf::*;
pub use err::*;
pub use errno::*;
pub use fcntl::*;
pub use inttypes::*;
pub use libgen::*;
pub use limits::*;
pub use link::*;
pub use locale::*;
pub use netdb::*;
pub use netinet::in_::*;
pub use netinet::tcp::*;
pub use nl_types::*;
pub use poll::*;
pub use pthread::*;
pub use pwd::*;
pub use sched::*;
pub use signal::*;
pub use spawn::*;
pub use stddef::*;
pub use stdint::*;
pub use stdio::*;
pub use stdlib::*;
pub use string::*;
pub use strings::*;
pub use sys::auxv::*;
pub use sys::file::*;
pub use sys::ioctl::*;
pub use sys::mman::*;
pub use sys::random::*;
pub use sys::resource::*;
pub use sys::select::*;
pub use sys::socket::*;
pub use sys::stat::*;
pub use sys::statvfs::*;
pub use sys::time::*;
pub use sys::types::*;
pub use sys::uio::*;
pub use sys::utsname::*;
pub use sys::wait::*;
pub use time::*;
pub use unistd::*;
pub use wchar::*;
pub use wctype::*;
