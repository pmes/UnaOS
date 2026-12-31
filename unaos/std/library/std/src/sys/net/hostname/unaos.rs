use unaos_abi::host_name;

use crate::ffi::OsString;
use crate::io;
use crate::os::unaos::ffi::OsStringExt;
use crate::sys::pal;

pub fn hostname() -> io::Result<OsString> {
    pal::text(host_name).map(OsString::from_vec)
}
