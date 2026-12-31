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
    /// Gives the child a duplicate of `handle` as its handle number `child`.
    ///
    /// A child gets its three standard streams and what is named here, and nothing else. It has no
    /// way of its own to learn of the handle: tell it the number, in a word or a variable.
    ///
    /// `child` is 3 or more, and below the most handles a program can have; spawning fails
    /// otherwise. If a number is given twice, the later handle counts. The command keeps `handle`
    /// open until it is dropped.
    #[stable(feature = "process_extensions", since = "1.2.0")]
    fn handle<H: Into<OwnedHandle>>(
        &mut self,
        child: RawHandle,
        handle: H,
    ) -> &mut process::Command;
}

#[stable(feature = "process_extensions", since = "1.2.0")]
impl CommandExt for process::Command {
    fn handle<H: Into<OwnedHandle>>(
        &mut self,
        child: RawHandle,
        handle: H,
    ) -> &mut process::Command {
        self.as_inner_mut().handle(child, handle.into());
        self
    }
}
