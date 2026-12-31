use unaos_abi::{FILE_KIND_CONSOLE, FileStat, stat};

use crate::os::unaos::io::{AsHandle, AsRawHandle};

pub fn is_terminal(handle: &impl AsHandle) -> bool {
    let mut s = FileStat::default();
    stat(handle.as_handle().as_raw_handle(), &mut s) == 0 && s.kind == FILE_KIND_CONSOLE
}
