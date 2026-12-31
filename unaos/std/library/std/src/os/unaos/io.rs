//! UnaOS-specific extensions to general I/O primitives.
//!
//! A handle is the number by which the kernel knows an open file, a folder, one end of a pipe, the
//! console or a socket in this program. All threads of the program share them.
//!
//! Just like raw pointers, raw handles point to resources with dynamic lifetimes, and they can
//! dangle if they outlive their resources or be forged if they're created from invalid values.
//!
//! This module provides three types for representing handles with different ownership properties:
//! raw, borrowed, and owned, which are analogous to types used for representing pointers:
//!
//! | Type                   | Analogous to |
//! | ---------------------- | ------------ |
//! | [`RawHandle`]          | `*const _`   |
//! | [`BorrowedHandle<'a>`] | `&'a _`      |
//! | [`OwnedHandle`]        | `Box<_>`     |
//!
//! [`BorrowedHandle<'a>`]: crate::os::unaos::io::BorrowedHandle
#![stable(feature = "rust1", since = "1.0.0")]

use unaos_abi as abi;

use crate::alloc::Allocator;
use crate::marker::PhantomData;
use crate::mem::ManuallyDrop;
use crate::num::NonZero;
use crate::process::{ChildStderr, ChildStdin, ChildStdout, Stdio};
use crate::sys::{AsInner, FromInner, IntoInner};
use crate::{fmt, fs, io, net, sys};

/// Raw handles.
#[stable(feature = "rust1", since = "1.0.0")]
pub type RawHandle = u64;

/// A borrowed handle.
///
/// This has a lifetime parameter to tie it to the lifetime of something that owns the handle.
#[derive(Copy, Clone)]
#[repr(transparent)]
#[stable(feature = "io_safety", since = "1.63.0")]
pub struct BorrowedHandle<'handle> {
    handle: RawHandle,
    _phantom: PhantomData<&'handle OwnedHandle>,
}

/// An owned handle.
///
/// This closes the handle on drop.
#[repr(transparent)]
#[stable(feature = "io_safety", since = "1.63.0")]
pub struct OwnedHandle {
    handle: RawHandle,
}

/// The size of a terminal, as [`HandleExt::terminal_size`] finds it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[stable(feature = "rust1", since = "1.0.0")]
pub struct TerminalSize {
    /// How many characters fit in a line, if that is known.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub columns: Option<NonZero<u32>>,
    /// How many lines it shows, if that is known.
    #[stable(feature = "rust1", since = "1.0.0")]
    pub rows: Option<NonZero<u32>>,
}

/// What only UnaOS can do with a handle.
#[stable(feature = "rust1", since = "1.0.0")]
pub impl(self) trait HandleExt: AsHandle {
    /// Moves the handle into or out of nonblocking mode.
    ///
    /// In nonblocking mode a read from a pipe or the console, a write to a pipe, or anything a
    /// socket does that would wait fails with [`io::ErrorKind::WouldBlock`] instead. Everything
    /// else is as before.
    ///
    /// The mode belongs to this handle alone: not to its duplicates, in this program or a child,
    /// which start out waiting.
    #[stable(feature = "rust1", since = "1.0.0")]
    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()>;

    /// How large the terminal is that this handle writes to. It can change at any time.
    ///
    /// # Errors
    ///
    /// Fails if the handle is not a [terminal].
    ///
    /// [terminal]: io::IsTerminal
    #[stable(feature = "rust1", since = "1.0.0")]
    fn terminal_size(&self) -> io::Result<TerminalSize>;
}

#[stable(feature = "rust1", since = "1.0.0")]
impl<T: AsHandle + ?Sized> HandleExt for T {
    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        let value = if nonblocking { abi::FILE_FLAG_NOWAIT } else { 0 };
        match abi::flags(self.as_handle().as_raw_handle(), abi::FILE_FLAG_NOWAIT, value) {
            r if r < 0 => Err(io::Error::from_raw_os_error(-r as i32)),
            _ => Ok(()),
        }
    }

    fn terminal_size(&self) -> io::Result<TerminalSize> {
        match abi::console_size(self.as_handle().as_raw_handle()) {
            r if r < 0 => Err(io::Error::from_raw_os_error(-r as i32)),
            r => Ok(TerminalSize {
                columns: NonZero::new(r as u32),
                rows: NonZero::new((r >> 32) as u32),
            }),
        }
    }
}

impl BorrowedHandle<'_> {
    /// Returns a `BorrowedHandle` holding the given raw handle.
    ///
    /// # Safety
    ///
    /// The resource pointed to by `handle` must remain open for the duration of the returned
    /// `BorrowedHandle`.
    #[inline]
    #[rustc_const_stable(feature = "io_safety", since = "1.63.0")]
    #[stable(feature = "io_safety", since = "1.63.0")]
    pub const unsafe fn borrow_raw(handle: RawHandle) -> Self {
        Self { handle, _phantom: PhantomData }
    }

    /// Creates a new `OwnedHandle` instance that shares the same underlying object as the existing
    /// `BorrowedHandle` instance.
    #[stable(feature = "io_safety", since = "1.63.0")]
    pub fn try_clone_to_owned(&self) -> io::Result<OwnedHandle> {
        let handle = abi::dup(self.handle);
        if handle < 0 {
            return Err(io::Error::from_raw_os_error(-handle as i32));
        }
        // SAFETY: the kernel has just made it for us.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) })
    }
}

impl OwnedHandle {
    /// Creates a new `OwnedHandle` instance that shares the same underlying object as the existing
    /// `OwnedHandle` instance.
    #[stable(feature = "io_safety", since = "1.63.0")]
    pub fn try_clone(&self) -> io::Result<Self> {
        self.as_handle().try_clone_to_owned()
    }
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl Drop for OwnedHandle {
    #[inline]
    fn drop(&mut self) {
        abi::close(self.handle);
    }
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl fmt::Debug for BorrowedHandle<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BorrowedHandle").field("handle", &self.handle).finish()
    }
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl fmt::Debug for OwnedHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnedHandle").field("handle", &self.handle).finish()
    }
}

macro_rules! impl_is_terminal {
    ($($t:ty),*$(,)?) => {$(
        #[stable(feature = "is_terminal", since = "1.70.0")]
        impl io::IsTerminal for $t {
            #[inline]
            fn is_terminal(&self) -> bool {
                crate::sys::io::is_terminal(self)
            }
        }
    )*}
}

impl_is_terminal!(BorrowedHandle<'_>, OwnedHandle);

/// A trait to borrow the handle from an underlying object.
#[stable(feature = "io_safety", since = "1.63.0")]
pub trait AsHandle {
    /// Borrows the handle.
    #[stable(feature = "io_safety", since = "1.63.0")]
    fn as_handle(&self) -> BorrowedHandle<'_>;
}

/// A trait to extract the raw handle from an underlying object.
#[stable(feature = "rust1", since = "1.0.0")]
pub trait AsRawHandle {
    /// Extracts the raw handle.
    ///
    /// This function is typically used to **borrow** an owned handle. When used in this way, this
    /// method does **not** pass ownership of the raw handle to the caller, and the handle is only
    /// guaranteed to be valid while the original object has not yet been destroyed.
    #[stable(feature = "rust1", since = "1.0.0")]
    fn as_raw_handle(&self) -> RawHandle;
}

/// A trait to express the ability to construct an object from a raw handle.
#[stable(feature = "from_raw_os", since = "1.1.0")]
pub trait FromRawHandle {
    /// Constructs a new instance of `Self` from the given raw handle.
    ///
    /// This function is typically used to **consume ownership** of the specified handle. When used
    /// in this way, the returned object will take responsibility for closing it when the object
    /// goes out of scope.
    ///
    /// # Safety
    ///
    /// The `handle` passed in must be an owned handle; in particular, it must be open.
    #[stable(feature = "from_raw_os", since = "1.1.0")]
    unsafe fn from_raw_handle(handle: RawHandle) -> Self;
}

/// A trait to express the ability to consume an object and acquire ownership of its raw handle.
#[stable(feature = "into_raw_os", since = "1.4.0")]
pub trait IntoRawHandle {
    /// Consumes this object, returning the raw underlying handle.
    ///
    /// This function is typically used to **transfer ownership** of the underlying handle to the
    /// caller. When used in this way, callers are then the unique owners of the handle and must
    /// close it once it's no longer needed.
    #[must_use = "losing the raw handle may leak resources"]
    #[stable(feature = "into_raw_os", since = "1.4.0")]
    fn into_raw_handle(self) -> RawHandle;
}

#[stable(feature = "rust1", since = "1.0.0")]
impl AsRawHandle for BorrowedHandle<'_> {
    #[inline]
    fn as_raw_handle(&self) -> RawHandle {
        self.handle
    }
}

#[stable(feature = "rust1", since = "1.0.0")]
impl AsRawHandle for OwnedHandle {
    #[inline]
    fn as_raw_handle(&self) -> RawHandle {
        self.handle
    }
}

#[stable(feature = "from_raw_os", since = "1.1.0")]
impl FromRawHandle for OwnedHandle {
    #[inline]
    unsafe fn from_raw_handle(handle: RawHandle) -> Self {
        Self { handle }
    }
}

#[stable(feature = "into_raw_os", since = "1.4.0")]
impl IntoRawHandle for OwnedHandle {
    #[inline]
    fn into_raw_handle(self) -> RawHandle {
        ManuallyDrop::new(self).handle
    }
}

#[stable(feature = "raw_fd_reflexive_traits", since = "1.48.0")]
impl AsRawHandle for RawHandle {
    #[inline]
    fn as_raw_handle(&self) -> RawHandle {
        *self
    }
}

#[stable(feature = "raw_fd_reflexive_traits", since = "1.48.0")]
impl FromRawHandle for RawHandle {
    #[inline]
    unsafe fn from_raw_handle(handle: RawHandle) -> RawHandle {
        handle
    }
}

#[stable(feature = "raw_fd_reflexive_traits", since = "1.48.0")]
impl IntoRawHandle for RawHandle {
    #[inline]
    fn into_raw_handle(self) -> RawHandle {
        self
    }
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl AsHandle for BorrowedHandle<'_> {
    #[inline]
    fn as_handle(&self) -> BorrowedHandle<'_> {
        *self
    }
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl AsHandle for OwnedHandle {
    #[inline]
    fn as_handle(&self) -> BorrowedHandle<'_> {
        // SAFETY: it stays open while `self` is borrowed.
        unsafe { BorrowedHandle::borrow_raw(self.handle) }
    }
}

macro_rules! impl_through_pointer {
    ($($(#[$attr:meta])* [$($params:tt)*] $t:ty),*$(,)?) => {$(
        $(#[$attr])*
        impl<$($params)*> AsHandle for $t {
            #[inline]
            fn as_handle(&self) -> BorrowedHandle<'_> {
                (**self).as_handle()
            }
        }
    )*}
}

impl_through_pointer! {
    #[stable(feature = "io_safety", since = "1.63.0")]
    [T: AsHandle + ?Sized] &T,
    #[stable(feature = "io_safety", since = "1.63.0")]
    [T: AsHandle + ?Sized] &mut T,
    #[stable(feature = "as_windows_ptrs", since = "1.71.0")]
    [T: AsHandle + ?Sized] crate::sync::Arc<T>,
    #[stable(feature = "as_windows_ptrs", since = "1.71.0")]
    [T: AsHandle + ?Sized] crate::rc::Rc<T>,
    #[unstable(feature = "unique_rc_arc", issue = "112566")]
    [T: AsHandle + ?Sized] crate::rc::UniqueRc<T>,
    #[stable(feature = "as_windows_ptrs", since = "1.71.0")]
    [T: AsHandle + ?Sized, A: Allocator] Box<T, A>,
}

/// What owns one handle, and how to borrow what it has.
macro_rules! impl_owner {
    ($($t:ty: $inner:tt $(($($call:tt)*))?),*$(,)?) => {$(
        #[stable(feature = "io_safety", since = "1.63.0")]
        impl AsHandle for $t {
            #[inline]
            fn as_handle(&self) -> BorrowedHandle<'_> {
                self.$inner$(($($call)*))?.as_handle()
            }
        }

        #[stable(feature = "io_safety", since = "1.63.0")]
        impl From<$t> for OwnedHandle {
            /// Takes ownership of the underlying handle.
            #[inline]
            fn from(owner: $t) -> OwnedHandle {
                owner.into_inner().into_inner()
            }
        }

        #[stable(feature = "io_safety", since = "1.63.0")]
        impl From<OwnedHandle> for $t {
            /// Returns an object that takes ownership of the given handle.
            #[inline]
            fn from(handle: OwnedHandle) -> Self {
                Self::from_inner(FromInner::from_inner(handle))
            }
        }

        #[stable(feature = "rust1", since = "1.0.0")]
        impl AsRawHandle for $t {
            #[inline]
            fn as_raw_handle(&self) -> RawHandle {
                self.as_handle().as_raw_handle()
            }
        }

        #[stable(feature = "from_raw_os", since = "1.1.0")]
        impl FromRawHandle for $t {
            #[inline]
            unsafe fn from_raw_handle(handle: RawHandle) -> Self {
                // SAFETY: the caller's.
                unsafe { OwnedHandle::from_raw_handle(handle) }.into()
            }
        }

        #[stable(feature = "into_raw_os", since = "1.4.0")]
        impl IntoRawHandle for $t {
            #[inline]
            fn into_raw_handle(self) -> RawHandle {
                OwnedHandle::from(self).into_raw_handle()
            }
        }
    )*}
}

impl_owner! {
    fs::File: as_inner(),
    fs::Dir: as_inner(),
    io::PipeReader: 0,
    io::PipeWriter: 0,
    ChildStdin: as_inner(),
    ChildStdout: as_inner(),
    ChildStderr: as_inner(),
    net::TcpStream: as_inner(),
    net::TcpListener: as_inner(),
    net::UdpSocket: as_inner(),
}

/// The handles that every program starts with, and that std never closes.
macro_rules! impl_standard {
    ($($n:literal $t:ty),*$(,)?) => {$(
        #[stable(feature = "io_safety", since = "1.63.0")]
        impl AsHandle for $t {
            #[inline]
            fn as_handle(&self) -> BorrowedHandle<'_> {
                // SAFETY: std never closes it.
                unsafe { BorrowedHandle::borrow_raw($n) }
            }
        }

        #[stable(feature = "rust1", since = "1.0.0")]
        impl AsRawHandle for $t {
            #[inline]
            fn as_raw_handle(&self) -> RawHandle {
                $n
            }
        }
    )*}
}

impl_standard! {
    0 io::Stdin, 0 io::StdinLock<'_>,
    1 io::Stdout, 1 io::StdoutLock<'_>,
    2 io::Stderr, 2 io::StderrLock<'_>,
}

#[stable(feature = "io_safety", since = "1.63.0")]
impl From<OwnedHandle> for Stdio {
    /// Takes ownership of a handle and returns a [`Stdio`] that can attach a stream to it.
    #[inline]
    fn from(handle: OwnedHandle) -> Stdio {
        Stdio::from_inner(sys::process::Stdio::InheritPipe(FromInner::from_inner(handle)))
    }
}

#[stable(feature = "process_extensions", since = "1.2.0")]
impl FromRawHandle for Stdio {
    #[inline]
    unsafe fn from_raw_handle(handle: RawHandle) -> Stdio {
        // SAFETY: the caller's.
        unsafe { OwnedHandle::from_raw_handle(handle) }.into()
    }
}
