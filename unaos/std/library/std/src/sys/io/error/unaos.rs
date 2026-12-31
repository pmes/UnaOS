//! UnaOS: the raw OS error is the kernel's errno as a positive number.
use unaos_abi as abi;

use crate::{fmt, io};

/// UnaOS keeps no "last error": each call's answer carries its own. 0 is no errno.
pub fn errno() -> io::RawOsError {
    0
}

pub fn is_interrupted(_code: io::RawOsError) -> bool {
    false // no signals
}

pub fn decode_error_kind(code: io::RawOsError) -> io::ErrorKind {
    use io::ErrorKind::*;
    match -(code as i64) {
        abi::EPERM | abi::EACCES => PermissionDenied,
        abi::ENOENT => NotFound,
        abi::EAGAIN => WouldBlock,
        abi::ENOMEM => OutOfMemory,
        abi::EEXIST => AlreadyExists,
        abi::ENOTDIR => NotADirectory,
        abi::EISDIR => IsADirectory,
        abi::ENOTEMPTY => DirectoryNotEmpty,
        abi::ENAMETOOLONG => InvalidFilename,
        abi::EXDEV => CrossesDevices,
        abi::ESPIPE => NotSeekable,
        abi::ETIMEDOUT => TimedOut,
        abi::EINVAL => InvalidInput,
        abi::ENOSPC => StorageFull,
        abi::EPIPE => BrokenPipe,
        abi::EBUSY => ResourceBusy,
        abi::E2BIG => ArgumentListTooLong,
        abi::ENOSYS | abi::ENOTSUP => Unsupported,
        abi::ECONNREFUSED => ConnectionRefused,
        abi::ECONNRESET => ConnectionReset,
        abi::ENOTCONN => NotConnected,
        abi::EINPROGRESS => InProgress,
        _ => Uncategorized,
    }
}

pub fn format_error(code: io::RawOsError, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match -(code as i64) {
        abi::EPERM => "not allowed",
        abi::EACCES => "permission denied",
        abi::ENOENT => "no such file or folder",
        abi::EIO => "the device reported an error",
        abi::EAGAIN => "busy, try again",
        abi::ENOMEM => "out of memory",
        abi::EEXIST => "it already exists",
        abi::ENOTDIR => "not a folder",
        abi::EISDIR => "it is a folder",
        abi::ENOTEMPTY => "the folder is not empty",
        abi::ENAMETOOLONG => "the name is too long",
        abi::EXDEV => "on another volume",
        abi::ESPIPE => "it has no position",
        abi::EMFILE => "too many open handles",
        abi::ETIMEDOUT => "timed out",
        abi::EINVAL => "invalid argument",
        abi::ENOSPC => "the volume is full",
        abi::EPIPE => "the other end is closed",
        abi::EBUSY => "in use",
        abi::E2BIG => "too long: arguments or program",
        abi::ENOEXEC => "not a program this machine can run",
        abi::ENOSYS => "this kernel does not have the call",
        abi::ENOTSUP => "not supported here",
        abi::ENODEV => "no such device",
        abi::EBADF => "bad handle",
        abi::EFAULT => "bad address",
        abi::ESRCH => "no such program",
        abi::ECHILD => "no such child",
        abi::ERANGE => "result too large",
        abi::ENODATA => "no such attribute",
        abi::ECONNREFUSED => "connection refused",
        abi::ECONNRESET => "connection reset",
        abi::ENOTCONN => "not connected",
        abi::EINPROGRESS => "still in progress",
        _ => return write!(f, "unknown error {code}"),
    })
}
