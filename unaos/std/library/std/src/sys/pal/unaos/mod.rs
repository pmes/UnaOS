//! UnaOS: the calls, the entry point, and the pieces every other `unaos.rs` in this std stands on.
//!
//! Every number and layout comes from `unaos_abi`. There is no libc here.
#![deny(unsafe_op_in_unsafe_fn)]

use unaos_abi::*;

use crate::io;
use crate::sync::Mutex;

pub mod path;

#[cfg(not(target_arch = "x86_64"))]
compile_error!("std for UnaOS: only x86_64 has its call and entry code so far");

/// One UnaOS call. The answer is signed: negative is `-errno`.
///
/// The kernel zeroes rdi, rsi, rdx, r8, r9 and r10 on every return and `syscall` itself takes rcx
/// and r11, so all of them are declared lost.
///
/// # Safety
/// Pointer arguments must be valid for what the call does with them.
#[inline]
pub unsafe fn call(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let r: i64;
    // SAFETY: the caller answers for the pointers; the clobbers are the kernel's whole contract.
    unsafe {
        crate::arch::asm!(
            "syscall",
            inlateout("rax") n => r,
            inlateout("rdi") a0 => _,
            inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _,
            inlateout("r10") a3 => _,
            lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            options(nostack),
        )
    };
    r
}

/// A call's answer as an `io::Result`. The raw OS error is the errno as a positive number.
#[inline]
pub fn cvt(r: i64) -> io::Result<u64> {
    if r < 0 { Err(os_err(r)) } else { Ok(r as u64) }
}

/// The `io::Error` for a negative errno.
pub fn os_err(errno: i64) -> io::Error {
    io::Error::from_raw_os_error(errno.wrapping_neg() as i32)
}

/// `-EAGAIN` from storage means the device stayed busy and nothing changed. Ask again every 20 ms
/// for two seconds from the first ask (the bound every other UnaOS program uses). Only for a call
/// that is safe to repeat as it is.
pub fn retry_busy(mut f: impl FnMut() -> i64) -> i64 {
    let start = ticks_ms();
    loop {
        let r = f();
        if r != EAGAIN || ticks_ms().saturating_sub(start) >= 2000 {
            return r;
        }
        sleep_ms(20);
    }
}

pub fn sleep_ms(ms: u64) {
    // SAFETY: no pointers.
    unsafe { call(SYS_SLEEP_MS, ms, 0, 0, 0) };
}

/// The calling task's id and the kernel's tick count.
pub fn info() -> UserInfo {
    let mut i = UserInfo::default();
    // SAFETY: `i` is a writable UserInfo.
    let r = unsafe { call(SYS_GETINFO, (&raw mut i) as u64, 0, 0, 0) };
    assert!(r >= 0, "SYS_GETINFO failed: {r}");
    i
}

pub const NO_USER: io::Error = io::const_error!(
    io::ErrorKind::Other,
    "nobody is logged in, so this program has no home folder: use whole paths, or log in",
);

/// Whether the program that started this one reads its output. The kernel answers `EBADF` to a
/// question about a pipe that does not exist and something else about a pipe that does, so the
/// question is asked with this program's own pid.
///
/// NOT CERTAIN in a program's first moments: the kernel lets a child run, looks up its icon, which
/// may read the disk, and only then names its pipe. Until then the answer is `EBADF` as if there
/// were none, no other call tells the two apart, and nothing bounds the time.
pub fn output_is_piped() -> bool {
    // SAFETY: a zero length reads nothing.
    unsafe { call(SYS_PIPE_READ, info().pid, 0, 0, 0) != EBADF }
}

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
    // SAFETY: `b` is writable for its length.
    let n = match unsafe { call(SYS_WHOAMI, b.as_mut_ptr() as u64, b.len() as u64, 0, 0) } {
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
#[cfg(not(test))]
#[unsafe(no_mangle)]
#[unsafe(naked)]
unsafe extern "C" fn _start() -> ! {
    crate::arch::naked_asm!("xor ebp, ebp", "and rsp, -16", "push 0", "jmp {}", sym start)
}

#[cfg(not(test))]
extern "C" fn start() -> ! {
    type Ctor = extern "C" fn();
    unsafe extern "C" {
        static __init_array_start: [Ctor; 0];
        static __init_array_end: [Ctor; 0];
        fn main(argc: isize, argv: *const *const u8) -> i32;
    }
    let argc = argc() as isize;
    let argv = (USER_ARGS_VA as usize + ARGS_HDR_LEN) as *const *const u8;
    // SAFETY: the linker brackets the constructor table with these two symbols (equal when there
    // are none), and `main` is the one rustc writes for the program. The argv table on the args
    // page ends in a null.
    let code = unsafe {
        let mut p = (&raw const __init_array_start).cast::<Ctor>();
        let end = (&raw const __init_array_end).cast::<Ctor>();
        while p < end {
            (*p)();
            p = p.add(1);
        }
        main(argc, argv)
    };
    exit(code)
}

/// This program's arguments page. The kernel fills it before the first instruction and leaves it.
fn args_page() -> &'static [u8; USER_ARGS_BYTES] {
    // SAFETY: the page is mapped readable at this address in every program and is never written
    // again.
    unsafe { &*(USER_ARGS_VA as *const [u8; USER_ARGS_BYTES]) }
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

/// Ends the program. (The kernel ends the calling task and frees the address space with its last
/// one; this std makes no second task.)
pub fn exit(code: i32) -> ! {
    crate::sys::pipe::Link::end_inputs();
    // SAFETY: no pointers; the call does not come back.
    unsafe { call(SYS_EXIT, code as u32 as u64, 0, 0, 0) };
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
    crate::sys::pipe::Link::end_inputs();
    crate::intrinsics::abort_immediate()
}
