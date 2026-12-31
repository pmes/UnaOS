// Copyright (c) 2017 CtrlC developers
// Licensed under the Apache License, Version 2.0
// <LICENSE-APACHE or
// http://www.apache.org/licenses/LICENSE-2.0> or the MIT
// license <LICENSE-MIT or http://opensource.org/licenses/MIT>,
// at your option. All files in the project carrying such
// notice may not be copied, modified, or distributed except
// according to those terms.

use std::io;
use std::sync::OnceLock;

/// Platform specific error type
pub type Error = io::Error;

/// Platform specific signal type. UnaOS has one request, to stop, and no numbers for it.
pub type Signal = u32;

/// The kernel puts one record in here for each time the program is asked to stop. It stays open as
/// long as the program runs: without it, the first request ends the program.
static STOP: OnceLock<u64> = OnceLock::new();

/// A call's answer: zero or more, or an errno as a negative number.
fn cvt(answer: i64) -> io::Result<u64> {
    if answer < 0 {
        Err(io::Error::from_raw_os_error(-answer as i32))
    } else {
        Ok(answer as u64)
    }
}

/// Register os signal handler.
///
/// Must be called before calling [`block_ctrl_c()`](fn.block_ctrl_c.html)
/// and should only be called once.
///
/// # Errors
/// Will return an error if a system error occurred.
///
#[inline]
pub unsafe fn init_os_handler(_overwrite: bool) -> Result<(), Error> {
    let handle = cvt(unaos_abi::stop_handle())?;
    STOP.set(handle)
        .map_err(|_| io::ErrorKind::AlreadyExists.into())
}

/// Blocks until a Ctrl-C signal is received.
///
/// Must be called after calling [`init_os_handler()`](fn.init_os_handler.html).
///
/// # Errors
/// Will return an error if a system error occurred.
///
#[inline]
pub unsafe fn block_ctrl_c() -> Result<(), Error> {
    let handle = *STOP.get().ok_or(io::ErrorKind::NotConnected)?;
    let mut items = [unaos_abi::PollItem {
        handle,
        want: unaos_abi::POLL_READ,
        ready: 0,
    }];
    while cvt(unaos_abi::poll(&mut items, unaos_abi::FUTEX_FOREVER))? == 0 {}
    // What a record says does not matter here, only that there was one.
    let mut record = [0u8; 64];
    let len = cvt(unaos_abi::read(
        handle,
        record.as_mut_ptr(),
        record.len(),
        unaos_abi::FILE_AT_POS,
    ))?;
    if len == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
