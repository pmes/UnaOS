use crate::as_filename::AsFilename;
use crate::as_symbol_name::AsSymbolName;
use crate::error::DlError;
use crate::util::ensure_compatible_types;
use alloc::ffi::CString;
use alloc::string::ToString;
use core::ffi::{c_void, CStr};
use core::{fmt, marker, mem};

/// The loader's account of what went wrong, as `dlerror` would give it.
fn error(e: unaos_dl::Error) -> DlError {
    let mut text = e.to_string().into_bytes();
    text.retain(|&b| b != 0);
    DlError(CString::new(text).unwrap_or_default())
}

/// A platform-specific counterpart of the cross-platform [`Library`](crate::Library).
///
/// UnaOS never unloads a library: closing or dropping this has no effect on it.
pub struct Library {
    library: unaos_dl::Library,
}

impl Library {
    /// Find and load a shared library (module).
    ///
    /// The `filename` is a path and must contain a `/`. UnaOS does not search for libraries.
    ///
    /// # Safety
    ///
    /// When a library is loaded, initialisation routines contained within the library are executed.
    /// For the purposes of safety, the execution of these routines is conceptually the same calling an
    /// unknown foreign function and may impose arbitrary requirements on the caller for the call
    /// to be sound. In particular they must not load a library themselves with the same copy of this
    /// crate.
    pub unsafe fn new(filename: impl AsFilename) -> Result<Library, crate::Error> {
        filename.posix_filename(|filename| {
            // A name that is not UTF-8 names no file on UnaOS.
            let result = match CStr::from_ptr(filename).to_str() {
                Ok(filename) => unaos_dl::Library::open(filename),
                Err(_) => Err(unaos_dl::Error::Path),
            };
            match result {
                Ok(library) => Ok(Library { library }),
                Err(e) => Err(crate::Error::DlOpen { source: error(e) }),
            }
        })
    }

    /// Get a pointer to a function or static variable by symbol name.
    ///
    /// The `symbol` may not contain any null bytes, with the exception of the last byte. Providing a
    /// null terminated `symbol` may help to avoid an allocation.
    ///
    /// Symbol is interpreted as-is; no mangling is done. This means that symbols like `x::y` are
    /// most likely invalid.
    ///
    /// # Safety
    ///
    /// Users of this API must specify the correct type of the function or variable loaded. Using a
    /// `Symbol` with a wrong type is undefined.
    pub unsafe fn get<T>(&self, symbol: impl AsSymbolName) -> Result<Symbol<T>, crate::Error> {
        ensure_compatible_types::<T, *mut c_void>()?;
        symbol.symbol_name(|symbol| {
            match self.library.symbol(CStr::from_ptr(symbol).to_bytes()) {
                Ok(pointer) => Ok(Symbol {
                    pointer,
                    pd: marker::PhantomData,
                }),
                Err(e) => Err(crate::Error::DlSym { source: error(e) }),
            }
        })
    }

    /// Convert the `Library` to a raw handle.
    pub fn into_raw(self) -> *mut c_void {
        self.library.into_raw()
    }

    /// Convert a raw handle to a `Library`.
    ///
    /// # Safety
    ///
    /// The pointer shall be a pointer returned by [`Library::into_raw`] of the same copy of this
    /// crate.
    pub unsafe fn from_raw(handle: *mut c_void) -> Library {
        Library {
            library: unaos_dl::Library::from_raw(handle),
        }
    }

    /// Unload the library.
    ///
    /// On UnaOS this always succeeds, and the library stays loaded.
    pub fn close(self) -> Result<(), crate::Error> {
        Ok(())
    }
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_fmt(format_args!(
            "Library@{:p} from {:?}",
            self.library.into_raw(),
            self.library.path()
        ))
    }
}

/// Symbol from a library.
///
/// A major difference compared to the cross-platform `Symbol` is that this does not ensure that the
/// `Symbol` does not outlive the `Library` it comes from.
pub struct Symbol<T> {
    pointer: *mut c_void,
    pd: marker::PhantomData<T>,
}

impl<T> Symbol<T> {
    /// Convert the loaded `Symbol` into a raw pointer.
    pub fn into_raw(self) -> *mut c_void {
        self.pointer
    }

    /// Convert the loaded `Symbol` into a raw pointer.
    /// For UnaOS this does the same as into_raw.
    pub fn as_raw_ptr(self) -> *mut c_void {
        self.pointer
    }
}

impl<T> Symbol<Option<T>> {
    /// Lift Option out of the symbol.
    pub fn lift_option(self) -> Option<Symbol<T>> {
        if self.pointer.is_null() {
            None
        } else {
            Some(Symbol {
                pointer: self.pointer,
                pd: marker::PhantomData,
            })
        }
    }
}

unsafe impl<T: Send> Send for Symbol<T> {}
unsafe impl<T: Sync> Sync for Symbol<T> {}

impl<T> Clone for Symbol<T> {
    fn clone(&self) -> Symbol<T> {
        Symbol { ..*self }
    }
}

impl<T> core::ops::Deref for Symbol<T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe {
            // Additional reference level for a dereference on `deref` return value.
            &*(&self.pointer as *const *mut _ as *const T)
        }
    }
}

impl<T> fmt::Debug for Symbol<T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_fmt(format_args!("Symbol@{:p}", self.pointer))
    }
}

const _: () = assert!(mem::size_of::<Symbol<()>>() == mem::size_of::<*mut c_void>());
