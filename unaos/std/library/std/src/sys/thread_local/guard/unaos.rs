//! In a program `std` runs the destructors itself when one of its threads ends, see
//! `pal::end_thread_locals`. In a shared object it is not the one that ends the program's threads.
//! There it asks the loader for that.
use crate::cell::Cell;
use crate::ffi::{c_int, c_void};
use crate::ptr;
use crate::sys::pal::linked;
use crate::sys::thread_local::destructors;

#[thread_local]
static ENABLED: Cell<bool> = Cell::new(false);

pub fn enable() {
    type AtEnd = unsafe extern "C" fn(*mut c_void);
    unsafe extern "C" {
        #[linkage = "extern_weak"]
        static __cxa_thread_atexit_impl:
            Option<unsafe extern "C" fn(AtEnd, *mut c_void, *mut c_void) -> c_int>;
    }
    if ENABLED.replace(true) {
        return;
    }
    // SAFETY: a loader's function, or that of a C library in this program. `run` can be called at
    // any time when the thread ends.
    unsafe {
        if let Some(at_end) = linked(&raw const __cxa_thread_atexit_impl)
            && at_end(run, ptr::null_mut(), ptr::null_mut()) != 0
        {
            rtabort!("no memory to have thread-local destructors run");
        }
    }
}

unsafe extern "C" fn run(_: *mut c_void) {
    // What registers a destructor after this has to ask again.
    ENABLED.set(false);
    // SAFETY: the thread ends, so nothing borrows its variables any more.
    unsafe { destructors::run() };
    crate::rt::thread_cleanup();
}
