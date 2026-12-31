//! Loads shared objects into a running UnaOS program.
//!
//! UnaOS has no dynamic linker of its own: programs are linked statically and the kernel starts
//! them. This crate is for a program that takes in more code while it runs, as `rustc` does with
//! procedural macros. An object it loads brings all it needs, its own copy of `std` included. The two
//! symbols it finds here are `__tls_get_addr`, which on every ELF system belongs to the loader, and
//! `__cxa_thread_atexit_impl`, with which it has its thread variables destroyed. On aarch64 it has no
//! use for the first and calls a function that its relocations ask for.
//!
//! What is loaded stays until the program ends.

#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(not(target_os = "unaos"))]
compile_error!("unaos-dl is for UnaOS");

extern crate alloc;

mod memory;
mod tls;

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};
use core::{fmt, ptr};

use dynobj_core::{Dynamic, FileHeader, Headers, Machine, Memory, Name, Outside};
use unaos_abi::{self as abi, FILE_KIND_FILE, FILE_O_READ, FileStat, PAGE};

use crate::memory::Place;
use crate::tls::Module;

/// Why an object could not be loaded, or a symbol not found.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// Not a path to a file: it is empty, not UTF-8 or a folder, or names no folder and so would
    /// have to be searched for.
    Path,
    /// The kernel refused: what was asked for, and its error as a negative number.
    Kernel(&'static str, i64),
    /// The file is no shared object this loader can load.
    Object(dynobj_core::Error),
    /// It needs a library besides itself.
    Needs(String),
    /// It uses a symbol that nobody defines.
    Undefined(String),
    /// It has no symbol of this name for others.
    NoSymbol(String),
}

impl core::error::Error for Error {}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Path => f.write_str("not a path to a file"),
            Error::Kernel(what, errno) => write!(f, "cannot {what} (os error {})", -errno),
            Error::Object(e) => e.fmt(f),
            Error::Needs(name) => write!(f, "it needs the library {name}"),
            Error::Undefined(name) => write!(f, "undefined symbol: {name}"),
            Error::NoSymbol(name) => write!(f, "it has no symbol {name}"),
        }
    }
}

impl From<dynobj_core::Error> for Error {
    fn from(e: dynobj_core::Error) -> Error {
        Error::Object(e)
    }
}

/// The processor whose code can run here, and the other one's number in an ELF header.
#[cfg(target_arch = "x86_64")]
const MACHINE: (Machine, u16) = (Machine::X86_64, 183);
#[cfg(target_arch = "aarch64")]
const MACHINE: (Machine, u16) = (Machine::Aarch64, 62);

/// A call's answer, or what was asked for and why not.
fn cvt(what: &'static str, answer: i64) -> Result<u64, Error> {
    if answer < 0 { Err(Error::Kernel(what, answer)) } else { Ok(answer as u64) }
}

/// A loaded object. It is never unloaded, so this is good for the rest of the program.
#[derive(Clone, Copy)]
pub struct Library(&'static Object);

struct Object {
    path: String,
    /// The file it was loaded from. The same path may name another one later.
    file: FileId,
    place: Place,
    dynamic: Dynamic,
}

/// What tells one file from another, and from itself before a change.
#[derive(Clone, Copy, Default, PartialEq)]
struct FileId {
    volume: u64,
    id: u64,
    size: u64,
    modified: (u64, u32),
}

/// All that is loaded. Whoever adds to it has the lock from before the file is read until the
/// object is ready.
static LOADED: Lock<Vec<Library>> = Lock::new(Vec::new());

impl Library {
    /// Loads the shared object at `path` and runs its initialisers. An object that is loaded
    /// already is not loaded again.
    ///
    /// # Safety
    /// Its initialisers are run, and must be sound in this program at this moment. They must not
    /// load an object with this copy of the loader.
    pub unsafe fn open(path: &str) -> Result<Library, Error> {
        let path = absolute(path)?;
        let file = File::open(&path)?;
        let mut loaded = LOADED.lock();
        if let Some(l) = loaded.iter().find(|l| l.0.file == file.id && l.0.path == path) {
            return Ok(*l);
        }
        // SAFETY: the caller's.
        let object = unsafe { load(path, &file)? };
        let library = Library(Box::leak(Box::new(object)));
        loaded.push(library);
        Ok(library)
    }

    /// The address of what the object calls `name`.
    pub fn symbol(self, name: &[u8]) -> Result<*mut c_void, Error> {
        let Object { place, dynamic, .. } = self.0;
        let missing = || Error::NoSymbol(name.escape_ascii().to_string());
        let symbol = dynamic.lookup(place, name)?.ok_or_else(missing)?;
        let address = symbol.address(place.bias())?;
        Ok(ptr::with_exposed_provenance_mut(address as usize))
    }

    /// The path it was loaded from.
    pub fn path(self) -> &'static str {
        &self.0.path
    }

    /// For a caller that keeps handles as pointers. Never null.
    pub fn into_raw(self) -> *mut c_void {
        ptr::from_ref(self.0).cast_mut().cast()
    }

    /// # Safety
    /// `raw` came from [`Library::into_raw`] of this copy of the loader.
    pub unsafe fn from_raw(raw: *mut c_void) -> Library {
        // SAFETY: the caller's; what it points to is never freed.
        Library(unsafe { &*raw.cast::<Object>() })
    }
}

/// # Safety
/// As for [`Library::open`].
unsafe fn load(path: String, file: &File) -> Result<Object, Error> {
    let mut start = [0; FileHeader::LEN];
    file.read(&mut start, 0)?;
    let header = FileHeader::parse(&start)?;
    if header.machine != MACHINE.0 {
        return Err(dynobj_core::Error::WrongMachine(MACHINE.1).into());
    }
    if header.fixed {
        return Err(dynobj_core::Error::WrongKind(2).into());
    }
    let table = header.table()?;
    let mut headers = vec![0; (table.end - table.start) as usize];
    file.read(&mut headers, table.start)?;
    let plan = Headers::new(header, &headers)?.plan(file.len, PAGE as u64)?;
    if !plan.has_separate_pages() {
        return Err(dynobj_core::Error::Malformed("two segments in one page").into());
    }

    let mut place = Place::reserve(&plan)?;
    for load in plan.loads() {
        place.fill(load, file)?;
    }
    let dynamic = Dynamic::parse(&plan, &place)?;
    if let Some(name) = dynamic.needed(&place).next() {
        return Err(Error::Needs(name.to_string()));
    }
    let bias = place.bias();
    let mut ours = Ours {
        module: plan.tls.map(|tls| Box::new(Module::new(&tls, bias))),
        #[cfg(target_arch = "aarch64")]
        indexes: Vec::new(),
    };
    dynamic.relocate(&mut place, bias, &mut ours).map_err(|e| match e {
        dynobj_core::Error::Undefined(i) => match dynamic.name(&place, i) {
            Ok(name) => Error::Undefined(name.to_string()),
            Err(e) => e.into(),
        },
        e => e.into(),
    })?;
    if let Some(relro) = plan.relro.clone() {
        place.seal(relro)?;
    }
    let initialisers = dynamic.initialisers(&place, bias).collect::<Result<Vec<_>, _>>()?;
    // From here on nothing fails, and code that may keep addresses of the object is about to run.
    // The addresses of its module and indexes are in the object already.
    ours.module.map(Box::leak);
    #[cfg(target_arch = "aarch64")]
    for index in ours.indexes {
        Box::leak(index);
    }
    place.keep();
    for f in initialisers {
        let f = ptr::with_exposed_provenance::<()>(f as usize);
        // SAFETY: the object says that this is a function to run now, and the caller of `open` that
        // it may be. It gets no arguments: on UnaOS a program finds those by itself.
        unsafe { core::mem::transmute::<*const (), extern "C" fn()>(f)() };
    }
    Ok(Object { path, file: file.id, place, dynamic })
}

/// What an object gets from this program.
struct Ours {
    module: Option<Box<Module>>,
    /// One for each TLS descriptor.
    #[cfg(target_arch = "aarch64")]
    indexes: Vec<Box<tls::Index>>,
}

impl Outside for Ours {
    fn symbol<M: Memory>(&mut self, name: Name<'_, M>) -> Option<u64> {
        let f = tls::__tls_get_addr as unsafe extern "C" fn(*const tls::Index) -> *mut u8;
        if name.is(b"__tls_get_addr") {
            return Some(f as usize as u64);
        }
        let f = tls::__cxa_thread_atexit_impl as unsafe extern "C" fn(_, _, _) -> _;
        name.is(b"__cxa_thread_atexit_impl").then_some(f as usize as u64)
    }

    fn tls_module(&mut self) -> Option<u64> {
        self.module.as_deref().map(|m| ptr::from_ref(m).expose_provenance() as u64)
    }

    #[cfg(target_arch = "aarch64")]
    fn tls_descriptor(&mut self, offset: u64) -> Option<[u64; 2]> {
        let index = Box::new(tls::Index::new(self.module.as_deref()?, offset));
        let address = ptr::from_ref(&*index).expose_provenance() as u64;
        self.indexes.push(index);
        let f = tls::descriptor as unsafe extern "C" fn();
        Some([f as usize as u64, address])
    }
}

/// An open file.
struct File {
    handle: u64,
    len: u64,
    id: FileId,
}

impl File {
    fn open(path: &str) -> Result<File, Error> {
        let handle = cvt("open the file", abi::open(path, FILE_O_READ))?;
        let mut file = File { handle, len: 0, id: FileId::default() };
        let mut stat = FileStat::default();
        cvt("ask about the file", abi::stat(handle, &mut stat))?;
        if stat.kind != FILE_KIND_FILE {
            return Err(Error::Path);
        }
        file.len = stat.size;
        file.id = FileId {
            volume: stat.volume,
            id: stat.id,
            size: stat.size,
            modified: (stat.modified, stat.modified_ns),
        };
        Ok(file)
    }

    fn read(&self, to: &mut [u8], offset: u64) -> Result<(), Error> {
        // SAFETY: a slice is writable.
        unsafe { self.read_to(to.as_mut_ptr(), to.len(), offset) }
    }

    /// Fills `len` bytes at `to`.
    ///
    /// # Safety
    /// They are writable and nobody else uses them.
    unsafe fn read_to(&self, to: *mut u8, len: usize, offset: u64) -> Result<(), Error> {
        let mut done = 0;
        while done < len {
            // SAFETY: inside what the caller gave.
            let r =
                unsafe { abi::read(self.handle, to.add(done), len - done, offset + done as u64) };
            match cvt("read the file", r)? {
                0 => return Err(dynobj_core::Error::Malformed("the file is cut short").into()),
                n => done += n as usize,
            }
        }
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        abi::close(self.handle);
    }
}

/// The path as the kernel takes it: from the root, without empty, `.` or `..` parts. There are no
/// symbolic links, so the part before a `..` can be dropped.
fn absolute(path: &str) -> Result<String, Error> {
    if !path.contains('/') || path.contains('\0') {
        return Err(Error::Path);
    }
    let base = if path.starts_with('/') { String::new() } else { working_folder()? };
    let mut parts = Vec::new();
    for part in base.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    Ok("/".to_owned() + &parts.join("/"))
}

fn working_folder() -> Result<String, Error> {
    let mut b = vec![0; 256];
    loop {
        let n = cvt("find the working folder", abi::cwd(&mut b))? as usize;
        let fits = n <= b.len();
        b.resize(n, 0);
        if fits {
            return String::from_utf8(b).map_err(|_| Error::Path);
        }
    }
}

/// Loading is rare and seldom contended, so whoever has to wait sleeps a little and tries again.
struct Lock<T> {
    taken: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: one thread at a time gets at the value.
unsafe impl<T: Send> Sync for Lock<T> {}

struct Guard<'a, T>(&'a Lock<T>);

impl<T> Lock<T> {
    const fn new(value: T) -> Lock<T> {
        Lock { taken: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    fn lock(&self) -> Guard<'_, T> {
        while self.taken.swap(true, Ordering::Acquire) {
            abi::sleep_ms(1);
        }
        Guard(self)
    }
}

impl<T> core::ops::Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this thread has the lock.
        unsafe { &*self.0.value.get() }
    }
}

impl<T> core::ops::DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: this thread has the lock, and `self` is borrowed for as long.
        unsafe { &mut *self.0.value.get() }
    }
}

impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        self.0.taken.store(false, Ordering::Release);
    }
}
