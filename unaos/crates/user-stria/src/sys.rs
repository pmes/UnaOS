// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the syscall stubs (the file read is vein_ring3::files::read_whole since BUSYAPPS SR10236) — user-aether's sys.rs (AETHERMETAL SR66) shape, with the
// file sized by SYS_STAT first so a media file is read into ONE allocation (a growing Vec would hold two size classes
// of a large file at once). x86_64: the kernel's `sysretq` tail scrubs rdi/rsi/rdx/r8/r9/r10 on every return, so all
// are declared clobbered.
//
// FILES. Through `vein_ring3::files` (BUSYAPPS LEDGER SR10236): `SYS_PATH_READ` (59; `stria` implies `selfdiag`, which
// serves it on both arches), the classic `SYS_OPEN` + `SYS_READ` only when that verb is absent (ENOSYS).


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
    unsafe { sys4(n, a0, a1, a2, a3) as i64 }
}

pub fn sleep_ms(ms: u64) {
    sys(una_abi::SYS_SLEEP_MS, ms, 0, 0, 0);
}

/// Bytes to the console (fd 1 → the serial wire).
pub fn write(b: &[u8]) {
    sys(una_abi::SYS_WRITE, 1, b.as_ptr() as u64, b.len() as u64, 0);
}

/// Milliseconds since boot (SYS_GETINFO's ticks through the per-arch rate) — the wall clock.
pub fn now_ms() -> u64 {
    let mut info = [0u64; 2];
    if sys(una_abi::SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) < 0 {
        return 0;
    }
    una_abi::getinfo_ticks_to_ms(info[1])
}

pub fn exit(code: u64) -> ! {
    sys(una_abi::SYS_EXIT, code, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// `SYS_STAT(path)`: the file's size, or -errno (a directory is -EISDIR) — the ONE stat (`vein_ring3::files::stat`,
/// busy asked again within its budget; BUSYAPPS LEDGER SR10236).
pub fn stat_size(path: &[u8]) -> Result<u64, i64> {
    let st = vein_ring3::files::stat(path)?;
    if st.kind == 1 {
        return Err(una_abi::EISDIR);
    }
    Ok(st.size)
}
