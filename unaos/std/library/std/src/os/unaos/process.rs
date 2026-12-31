//! UnaOS-specific extensions to primitives in the [`std::process`] module.
//!
//! [`std::process`]: crate::process

#![unstable(feature = "unaos_ext", issue = "none")]

use crate::process::Command;
use crate::sys::AsInnerMut;

/// UnaOS-specific extensions to [`Command`].
pub impl(self) trait CommandExt {
    /// Sends what the child writes to stderr into its stdout, in the order it was written.
    ///
    /// A UnaOS child has one output stream, so this is the only way to read its output: a command
    /// whose stdout is piped does not start without it. It takes the place of any
    /// [`stderr`](Command::stderr) setting. There is no [`Child::stderr`], and [`Output::stderr`]
    /// is empty.
    ///
    /// [`Child::stderr`]: crate::process::Child::stderr
    /// [`Output::stderr`]: crate::process::Output::stderr
    fn stderr_to_stdout(&mut self) -> &mut Command;
}

impl CommandExt for Command {
    fn stderr_to_stdout(&mut self) -> &mut Command {
        self.as_inner_mut().stderr_to_stdout();
        self
    }
}
