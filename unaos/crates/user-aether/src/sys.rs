// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERMETAL (SR66): the syscall stubs and the file read, copied from the shape LUMEN.ELF links through
// `vein_ring3::sys` / `vein_ring3::files` (B323, B348) — not linked, so AETHER.ELF carries no TLS stack. x86_64:
// the kernel's `sysretq` tail scrubs rdi/rsi/rdx/r8/r9/r10 on every return, so all are declared clobbered.
//
// FILES (BUSYAPPS LEDGER SR10236): read through `vein_ring3::files` — the ONE ring-3 reader (whole or an error, busy
// asked again on a wall-clock budget, the handle verbs only on ENOSYS). Which surface answered is said on the start
// line (`src=`).

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let mut r: u64;
    unsafe { core::arch::asm!("svc #0", inout("x0") a0 => r, in("x1") a1, in("x2") a2, in("x3") a3, in("x8") n, options(nostack)) };
    r
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let mut r: u64;
    unsafe {
        core::arch::asm!(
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

/// Raw syscall: the kernel's answer as a signed value (negative = errno).
#[inline(never)]
pub fn sys(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    // A host's test links this file too: UnaOS's numbers are other calls there, so none is made.
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        return una_abi::ENOSYS;
    }
    unsafe { sys4(n, a0, a1, a2, a3) as i64 }
}

pub fn sleep_ms(ms: u64) {
    sys(una_abi::SYS_SLEEP_MS, ms, 0, 0, 0);
}

/// Bytes to the console (fd 1 → the serial wire).
pub fn write(b: &[u8]) {
    sys(una_abi::SYS_WRITE, 1, b.as_ptr() as u64, b.len() as u64, 0);
}

/// Milliseconds since boot (SYS_GETINFO's ticks through the per-arch rate).
pub fn now_ms() -> u64 {
    let mut info = [0u64; 2];
    if sys(una_abi::SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) < 0 {
        return 0;
    }
    una_abi::getinfo_ticks_to_ms(info[1])
}

/// The program's end, from any thread: a worker's (its panic) leaves the status for the window's thread (thread.rs).
pub fn exit(code: u64) -> ! {
    #[cfg(test)]
    panic!("exit {code}");
    #[cfg(not(test))]
    exit_all(code)
}

/// The program's window (none yet: a number no window has).
pub static WINDOW: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(u64::MAX);

#[cfg(not(test))]
fn exit_all(code: u64) -> ! {
    crate::thread::ending(code);
    // AETHERLOAD (SR10738): the window goes now. The kernel would keep it until the last worker has left, and one that is in a call for
    // the network leaves up to 2 s later; none is waited for.
    sys(una_abi::SYS_WIN_CLOSE, WINDOW.load(core::sync::atomic::Ordering::Relaxed), 0, 0, 0);
    sys(una_abi::SYS_EXIT, code, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// Which file surface answered a read (the start line's `src=`): the ONE reader's own word (BUSYAPPS LEDGER SR10236 —
/// the private `read_file` / `read_open` that stood here are deleted; every file comes through
/// `vein_ring3::files::read_whole_src`).
pub use vein_ring3::files::Surface as Src;
