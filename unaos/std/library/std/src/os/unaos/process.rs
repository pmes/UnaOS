//! UnaOS-specific extensions to primitives in the [`std::process`] module.
//!
//! [`std::process`]: crate::process
#![stable(feature = "rust1", since = "1.0.0")]

use crate::os::unaos::io::{OwnedHandle, RawHandle};
use crate::sys::{AsInner, AsInnerMut};
use crate::{io, process};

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

/// UnaOS-specific extensions to [`process::Child`].
#[stable(feature = "process_extensions", since = "1.2.0")]
pub impl(self) trait ChildExt {
    /// Asks the child, and every program that comes from it, to stop, as Ctrl-C does.
    ///
    /// A program that has said that it wants to know is told, and may first finish what it does or
    /// go on. Any other is ended. [`Child::kill`] ends the child in every case. If the child has
    /// already ended, `Ok(())` is returned.
    ///
    /// [`Child::kill`]: process::Child::kill
    #[stable(feature = "process_extensions", since = "1.2.0")]
    fn stop(&self) -> io::Result<()>;
}

#[stable(feature = "process_extensions", since = "1.2.0")]
impl ChildExt for process::Child {
    fn stop(&self) -> io::Result<()> {
        self.as_inner().stop()
    }
}
