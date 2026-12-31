//! UnaOS-specific extensions to primitives in the [`std::process`] module.
//!
//! [`std::process`]: crate::process
#![stable(feature = "rust1", since = "1.0.0")]

use crate::os::unaos::io::{OwnedHandle, RawHandle};
use crate::process;
use crate::sys::AsInnerMut;

/// UnaOS-specific extensions to the [`process::Command`] builder.
#[stable(feature = "process_extensions", since = "1.2.0")]
pub impl(self) trait CommandExt {
    /// Gives the child one more handle, `old_handle`, under the number `new_handle`.
    ///
    /// A child gets its three standard streams and what is named here, and nothing else. It has no
    /// way of its own to learn of the handle: tell it the number, in a word or a variable.
    ///
    /// `new_handle` is 3 or more, and below the most handles a program can have; spawning fails
    /// otherwise. If a number is given twice, the later handle counts. The command keeps
    /// `old_handle` open until it is dropped.
    #[stable(feature = "process_extensions", since = "1.2.0")]
    fn handle<H: Into<OwnedHandle>>(
        &mut self,
        new_handle: RawHandle,
        old_handle: H,
    ) -> &mut process::Command;
}

#[stable(feature = "process_extensions", since = "1.2.0")]
impl CommandExt for process::Command {
    fn handle<H: Into<OwnedHandle>>(
        &mut self,
        new_handle: RawHandle,
        old_handle: H,
    ) -> &mut process::Command {
        self.as_inner_mut().handle(new_handle, old_handle.into());
        self
    }
}
