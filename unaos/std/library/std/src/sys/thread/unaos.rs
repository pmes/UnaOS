//! UnaOS threads. A thread's stack and its thread-local data are one piece of memory, with a page
//! below it that nothing may touch. The thread cannot give that memory back while it stands on it,
//! so the kernel does, when the thread is gone.
use unaos_abi::{
    self as abi, ENOMEM, ENOSYS, PAGE, PROT_NONE, PROT_READ, PROT_WRITE, QUERY_CPUS, QUERY_TID,
};

use crate::num::NonZero;
use crate::sys::pal::{self, cvt, tls};
use crate::thread::ThreadInit;
use crate::time::{Duration, Instant};
use crate::{io, mem, ptr};

pub const DEFAULT_MIN_STACK_SIZE: usize = 2 * 1024 * 1024;

pub struct Thread {
    handle: u64,
}

impl Thread {
    // unsafe: see thread::Builder::spawn_unchecked for safety requirements
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Thread> {
        let sizes = || {
            let stack = stack.max(PAGE).checked_next_multiple_of(PAGE)?;
            let tls = tls::room().next_multiple_of(PAGE);
            Some((stack, stack.checked_add(PAGE + tls)?))
        };
        let (stack, map_len) = sizes().ok_or_else(|| pal::os_err(ENOMEM))?;
        let map = cvt(abi::map(map_len, PROT_READ | PROT_WRITE))? as usize;
        let top = map + PAGE + stack;
        let data = Box::into_raw(init);
        // SAFETY: the memory is new and nobody else's: the lowest page, the stack, and then zeroed
        // pages with `room()`. From the start on it is the thread's, and `data` with it.
        let started = unsafe {
            cvt(abi::protect(map, PAGE, PROT_NONE)).and_then(|_| {
                cvt(abi::thread_start(&abi::ThreadStart {
                    entry: thread_start as unsafe extern "C" fn(*mut ThreadInit) -> ! as usize
                        as u64,
                    sp: top as u64,
                    arg: data.expose_provenance() as u64,
                    tp: tls::init(ptr::with_exposed_provenance_mut(top)),
                    map_addr: map as u64,
                    map_len: map_len as u64,
                    flags: 0,
                }))
            })
        };
        started.map(|handle| Thread { handle }).inspect_err(|_| {
            // SAFETY: no thread came to be, so all of it is still ours alone.
            unsafe {
                drop(Box::from_raw(data));
                abi::unmap(map, map_len);
            }
        })
    }

    pub fn join(self) {
        let r = abi::thread_join(mem::ManuallyDrop::new(self).handle);
        assert!(r >= 0, "failed to join thread: {}", pal::os_err(r));
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        let r = abi::thread_detach(self.handle);
        debug_assert!(r >= 0);
    }
}

/// A thread's first instruction. On x86_64 the call puts the stack where a function expects it. On
/// aarch64 the stack is right as it is, and no return address ends the chain for the unwinder.
#[unsafe(naked)]
unsafe extern "C" fn thread_start(data: *mut ThreadInit) -> ! {
    #[cfg(target_arch = "x86_64")]
    crate::arch::naked_asm!("xor ebp, ebp", "call {}", "ud2", sym run);
    #[cfg(target_arch = "aarch64")]
    crate::arch::naked_asm!("mov x29, xzr", "mov x30, xzr", "b {}", sym run);
}

unsafe extern "C" fn run(data: *mut ThreadInit) -> ! {
    // SAFETY: `Thread::new` gave it to this thread.
    let init = unsafe { Box::from_raw(data) };
    let rust_start = init.init();
    rust_start();
    pal::end_thread_locals();
    abi::thread_exit();
    crate::intrinsics::abort_immediate()
}

pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    let n = cvt(abi::query_num(QUERY_CPUS))?;
    NonZero::new(n as usize).ok_or(io::Error::UNKNOWN_THREAD_COUNT)
}

pub fn current_os_id() -> Option<u64> {
    match abi::query_num(QUERY_TID) {
        ENOSYS => Some(pal::info().pid),
        r => Some(r as u64),
    }
}

pub fn yield_now() {
    abi::yield_now();
}

/// Never shorter than `dur`: the clock is asked after each sleep.
pub fn sleep(dur: Duration) {
    let start = Instant::now();
    while let Some(left) = dur.checked_sub(start.elapsed()).filter(|d| !d.is_zero()) {
        abi::sleep_ms(left.as_nanos().div_ceil(1_000_000).min(u32::MAX as u128) as u64);
    }
}
