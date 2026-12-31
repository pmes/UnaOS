//! UnaOS: the entry point and the pieces every other `unaos.rs` in this std stands on.
//!
//! Every call, number and layout comes from `unaos_abi`. There is no libc here.
#![deny(unsafe_op_in_unsafe_fn)]

use unaos_abi::{self as abi, *};

use crate::sync::Mutex;
use crate::{io, ptr};

#[cfg(not(test))]
mod eh_frame;
pub mod handle;
#[cfg(not(test))]
// Some of it is for backtraces only.
#[cfg_attr(not(feature = "backtrace"), allow(dead_code))]
pub mod objects;
pub mod path;
pub mod tls;

/// A call's answer as an `io::Result`. The raw OS error is the errno as a positive number.
#[inline]
pub fn cvt(r: i64) -> io::Result<u64> {
    if r < 0 { Err(os_err(r)) } else { Ok(r as u64) }
}

/// The `io::Error` for a negative errno.
pub fn os_err(errno: i64) -> io::Error {
    io::Error::from_raw_os_error(errno.wrapping_neg() as i32)
}

/// The calling thread's id and the kernel's tick count.
pub fn info() -> UserInfo {
    let mut i = UserInfo::default();
    let r = abi::get_info(&mut i);
    assert!(r >= 0, "SYS_GETINFO failed: {r}");
    i
}

pub const NO_USER: io::Error = io::const_error!(
    io::ErrorKind::Other,
    "nobody is logged in, so this program has no home folder: use whole paths, or log in",
);

/// Milliseconds since boot.
pub fn ticks_ms() -> u64 {
    info().ticks * 1000 / GETINFO_TICK_HZ
}

/// The home folder of the user this program runs as, asked once. Without a login there is none, and
/// so no folder that a relative path could start from: an error of its own, not "no such file".
pub fn home() -> io::Result<String> {
    static HOME: Mutex<Option<String>> = Mutex::new(None);
    let mut h = HOME.lock().unwrap();
    if let Some(p) = &*h {
        return Ok(p.clone());
    }
    let mut b = [0u8; WHOAMI_MAX];
    let n = match abi::who_am_i(&mut b) {
        ENOENT => return Err(NO_USER),
        r => cvt(r)?,
    };
    let record = b.get(..n as usize).unwrap_or(&[]);
    let p = home_of(record).filter(|p| p.starts_with('/')).ok_or(io::const_error!(
        io::ErrorKind::InvalidData,
        "the kernel's record of this program's user has no home folder",
    ))?;
    Ok(h.insert(p.to_owned()).clone())
}

/// The first instruction of every program. The kernel enters here with a 16-aligned stack and
/// nothing in the registers; the arguments are on their own page.
///
/// Weak: in a program with a C library that library's own is taken. It does what `start` does and
/// calls the same `main`; nothing else in std counts on `start`.
#[cfg(not(test))]
#[unsafe(no_mangle)]
#[linkage = "weak"]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    #[cfg(target_arch = "x86_64")]
    crate::arch::naked_asm!("xor ebp, ebp", "and rsp, -16", "push 0", "jmp {}", sym start);
    #[cfg(target_arch = "aarch64")]
    crate::arch::naked_asm!(
        "mov x29, xzr",
        "mov x30, xzr",
        "mov x9, sp",
        "and sp, x9, #-16",
        "b {}",
        sym start,
    );
}

#[cfg(not(test))]
extern "C" fn start() -> ! {
    type Ctor = extern "C" fn();
    unsafe extern "C" {
        static __init_array_start: [Ctor; 0];
        static __init_array_end: [Ctor; 0];
        #[linkage = "extern_weak"]
        static main: Option<unsafe extern "C" fn(isize, *const *const u8) -> i32>;
    }
    start_thread_locals();
    let argc = argc() as isize;
    let argv: *const *const u8 = ptr::with_exposed_provenance(USER_ARGS_VA as usize + ARGS_HDR_LEN);
    // SAFETY: the linker brackets the constructor table with these two symbols (equal when there
    // are none), and `main` is the one rustc writes for the program. A shared object has std's
    // start code too, but no `main`, and is never started. The argv table on the args page ends in
    // a null.
    let code = unsafe {
        let mut p = (&raw const __init_array_start).cast::<Ctor>();
        let end = (&raw const __init_array_end).cast::<Ctor>();
        while p < end {
            (*p)();
            p = p.add(1);
        }
        linked(&raw const main).map_or(1, |f| f(argc, argv))
    };
    end_thread_locals();
    exit(code)
}

/// The first thread's `#[thread_local]` data. Nothing before this may use any.
#[cfg(not(test))]
fn start_thread_locals() {
    use crate::alloc::{GlobalAlloc, Layout, System};
    // SAFETY: the memory is `room()` zeroed bytes, for this thread alone and never freed.
    let r = unsafe {
        let at = System.alloc_zeroed(Layout::from_size_align_unchecked(tls::room(), 16));
        if at.is_null() { ENOMEM } else { abi::set_thread_pointer(tls::init(at)) }
    };
    if r < 0 {
        // Without thread-local data std cannot even panic.
        abi::write_console(match r {
            ENOSYS => b"this program needs a UnaOS kernel with thread pointers (call 90)\n",
            _ => b"no memory for this program's thread-local data\n",
        });
        exit(1);
    }
}

/// Drops the calling thread's thread-local values, and then those of C++ code in the program.
pub fn end_thread_locals() {
    unsafe extern "C" {
        #[linkage = "extern_weak"]
        static __cxa_thread_finalize: Option<unsafe extern "C" fn()>;
    }
    // SAFETY: the thread's own code has come back, so nothing borrows them any more.
    unsafe {
        crate::sys::thread_local::destructors::run();
        if let Some(finalize) = linked(&raw const __cxa_thread_finalize) {
            finalize();
        }
    }
    crate::rt::thread_cleanup();
    // SAFETY: as above, and this copy of std needs no thread-local data of a loaded object. If it
    // is in one, it has none after this.
    unsafe { tls::end_loaded() };
}

/// This program's arguments page. The kernel fills it before the first instruction and leaves it.
fn args_page() -> &'static [u8; USER_ARGS_BYTES] {
    // SAFETY: the page is mapped readable at this address in every program and is never written
    // again.
    unsafe { &*ptr::with_exposed_provenance::<[u8; USER_ARGS_BYTES]>(USER_ARGS_VA as usize) }
}

pub fn argc() -> usize {
    let word = |at: usize| u32::from_le_bytes(*args_page()[at..].first_chunk().unwrap());
    if word(0) == ARGS_MAGIC { (word(4) as usize).min(ARGS_MAX) } else { 0 }
}

/// Word `i` of the program's arguments.
pub fn arg(i: usize) -> Option<&'static [u8]> {
    if i >= argc() {
        return None;
    }
    let page = args_page();
    let va = u64::from_le_bytes(*page[ARGS_HDR_LEN + i * 8..].first_chunk()?);
    let word = page.get(va.checked_sub(USER_ARGS_VA)? as usize..)?;
    word.split(|&b| b == 0).next()
}

/// The home folder in the kernel's record of the user this program runs as.
fn home_of(record: &[u8]) -> Option<&str> {
    let len = |at: usize| Some(u16::from_le_bytes(*record.get(at..)?.first_chunk()?) as usize);
    let start = WHOAMI_HDR_LEN + len(8)?;
    crate::str::from_utf8(record.get(start..start + len(10)?)?).ok()
}

/// A text of any length, from a call that writes what fits and answers the whole length.
pub fn text(call: impl Fn(&mut [u8]) -> i64) -> io::Result<Vec<u8>> {
    let mut b = vec![0; 256];
    loop {
        let n = cvt(call(&mut b))? as usize;
        let fits = n <= b.len();
        b.resize(n, 0);
        if fits {
            return Ok(b);
        }
    }
}

/// The program's pid, in whichever thread.
pub fn pid() -> u64 {
    match abi::query_num(QUERY_PID) {
        // A kernel without the call runs programs of one thread.
        ENOSYS => info().pid,
        r => r as u64,
    }
}

/// A function that only a C library in the program has.
///
/// The compiler must not see through this: it would call the function directly, and nothing at
/// address 0 is within reach of a direct call from where programs are.
///
/// # Safety
/// `f` is a weak symbol's.
pub unsafe fn linked<F: Copy>(f: *const Option<F>) -> Option<F> {
    // SAFETY: the caller's.
    unsafe { f.read_volatile() }
}

/// Ends the program, with every thread of it.
pub fn exit(code: i32) -> ! {
    unsafe extern "C" {
        #[linkage = "extern_weak"]
        static exit: Option<unsafe extern "C" fn(i32) -> !>;
    }
    // SAFETY: a C library in the program writes out its buffers here.
    unsafe {
        if let Some(c_exit) = linked(&raw const exit) {
            c_exit(code)
        }
    }
    abi::exit(code as u32 as u64);
    crate::intrinsics::abort_immediate()
}

// SAFETY: must be called only once during runtime initialization.
pub unsafe fn init(_argc: isize, _argv: *const *const u8, _sigpipe: u8) {}

// SAFETY: must be called only once during runtime cleanup.
pub unsafe fn cleanup() {}

pub fn unsupported<T>() -> io::Result<T> {
    Err(unsupported_err())
}

pub fn unsupported_err() -> io::Error {
    io::Error::UNSUPPORTED_PLATFORM
}

/// An illegal instruction: the kernel ends the program as faulted, so nobody can take it for an
/// exit code.
pub fn abort_internal() -> ! {
    crate::intrinsics::abort_immediate()
}
