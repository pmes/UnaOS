//! UnaOS-specific extensions to primitives in the [`std::ffi`] module.
//!
//! On UnaOS an [`OsStr`] is any bytes, as on Unix. What the kernel takes for a path or a word is
//! narrower: UTF-8 without a zero byte.
//!
//! [`std::ffi`]: crate::ffi
//! [`OsStr`]: crate::ffi::OsStr
#![stable(feature = "rust1", since = "1.0.0")]

#[path = "../unix/ffi/os_str.rs"]
mod os_str;

#[stable(feature = "rust1", since = "1.0.0")]
pub use self::os_str::{OsStrExt, OsStringExt};
