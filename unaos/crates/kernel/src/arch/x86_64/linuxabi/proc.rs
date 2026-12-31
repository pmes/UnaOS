// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! LINUXABI2 M2 — the process table and the process syscalls (fork, execve, wait4/waitid, kill, pgid, clone).
//!
//! Lock order: a process's own `lp` mutex may be held while taking [`TABLE`]; [`TABLE`] is NEVER held while locking an `lp`
//! (gc and wait4 snapshot the `Arc`s first). Everything wait4/kill/getppid need lives in [`ProcInfo`]'s atomics, so no
//! process ever locks another's `lp` except gc freeing a settled zombie.

use super::{elf, sys, LinuxProc, BRK_BASE, CANON_MAX, MMAP_BASE, TASK_NAME};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

pub use super::table::*;

pub const MAX_PROCS: usize = 16;
#[allow(dead_code)] // SELFBUILD4: fork is copy-on-write (cow.rs); the eager bound is retired
pub const FORK_MAX_PAGES: usize = 16384; // 64 MiB eager-copy bound
const ECHILD: i64 = 10;
const EAGAIN: i64 = 11;
const ENOMEM: i64 = 12;
const EFAULT: i64 = 14;
const EINVAL: i64 = 22;
const ESRCH: i64 = 3;
const ENOENT: i64 = 2;
const ENOEXEC: i64 = 8;
const E2BIG: i64 = 7;
const WNOHANG: u64 = 1;

// ---------------------------------------------------------------------------------------------
// fork / clone
// ---------------------------------------------------------------------------------------------

#[inline]
fn frame_w(ktop: u64, off: u64) -> u64 {
    unsafe { *((ktop - off) as *const u64) }
}

pub fn fork(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, child_sp: u64) -> i64 {
    if live_count() >= MAX_PROCS {
        return -EAGAIN;
    }
    // SELFBUILD4: copy-on-write — the child SHARES the parent's frames (cow.rs), so the 64 MiB eager bound is gone.
    let Some(mut casp) = p.asp.fork_cow() else { return -ENOMEM };
    if !super::fpu::fork_into(casp.pml4) {
        casp.free_frames(); // LINUXABI3: no FP slot for the child — refuse the fork rather than run it without its x87/XMM state
        return -EAGAIN;
    }
    let rip = frame_w(ktop, 32);
    let usp = if child_sp != 0 { child_sp } else { frame_w(ktop, 8) };
    let regs = [
        frame_w(ktop, 40),
        frame_w(ktop, 48),
        frame_w(ktop, 56),
        frame_w(ktop, 64),
        frame_w(ktop, 72),
        frame_w(ktop, 80),
    ];
    let a6 = super::frame_args(ktop); // SELFBUILDMETAL (B367): a fork child returns with the parent's rdi rsi rdx r10 r8 r9 too, as on Linux
    let regs = [regs[0], regs[1], regs[2], regs[3], regs[4], regs[5], a6[0], a6[1], a6[2], a6[3], a6[4], a6[5]];
    let pid = new_pid();
    let kill = Arc::new(crate::arch::sched::KillSwitch::new());
    let fds = p.fds.clone();
    let (brk, brk_mapped, mmap_next, fs_base, cwd, umask) = (p.brk, p.brk_mapped, p.mmap_next, p.fs_base, p.cwd.clone(), p.umask);
    let fs_base = super::fs_tab_get(super::thread::key_for(info.pml4)).unwrap_or(fs_base); // SELFBUILD2: the calling thread's FS
    let exe = p.exe.clone();
    let principal = p.principal.clone(); // PATHAUTH3 R1a: the child acts as its parent's captured principal
    let cinfo = make_info(pid, info.pid, info.pgid.load(Ordering::Acquire), casp, kill.clone(), |asp| LinuxProc {
        asp,
        brk,
        brk_mapped,
        mmap_next,
        fds,
        fs_base,
        cwd,
        umask,
        sleep_until: None,
        exe,
        principal,
        exe_obj: p.exe_obj.clone(), // PATHAUTH3 R2.4: the child runs the same image object
    });
    let pml4 = cinfo.pml4;
    register(cinfo);
    super::ldso::fork_copy(info.pml4, pml4); // SELFBUILD6: the child inherits the loader's tables (same objects, COW)
    super::fs_tab_set(pml4, fs_base);
    super::push_fork_regs(pml4, &regs);
    super::signal::fork_copy(info, pid); // SELFBUILD2: handlers + mask inherited
    super::remap::fork_copy(info, pid, pml4); // SELFBUILD5: the calling thread's alternate stack is inherited
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let _ = crate::arch::sched::spawn_user_preemptible(TASK_NAME, rip, usp, cpu, pml4, kill);
    FORKS.fetch_add(1, Ordering::AcqRel);
    pid as i64
}

/// `clone(flags, stack, ptid, ctid, tls)`: only the fork-shaped flag sets (and vfork) are honoured.
pub fn clone(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, a: [u64; 6]) -> i64 {
    const CLONE_VM: u64 = 0x100;
    const CLONE_THREAD: u64 = 0x10000;
    const CLONE_VFORK: u64 = 0x4000;
    let flags = a[0];
    if flags & CLONE_THREAD != 0 {
        return super::thread::clone_thread(p, info, ktop, flags, a[1], a[2], a[3], a[4], a); // SELFBUILD2 M1
    }
    if flags & CLONE_VM != 0 && flags & CLONE_VFORK == 0 {
        return -38; // a shared-VM clone that is not a thread (nor vfork): not answered
    }
    let pid = fork(p, info, ktop, a[1]);
    super::sys2::clone_settid(p, flags, a, pid); // SELFBUILD1: CLONE_PARENT_SETTID / CLONE_CHILD_SETTID (glibc's fork asks for the latter)
    pid
}

// ---------------------------------------------------------------------------------------------
// execve
// ---------------------------------------------------------------------------------------------

/// What the arguments and the environment of a program may take together, each string with its end and its pointer: they
/// lie in the 512 KiB of the stack that a program starts with, and count as its memory (SR10805).
const ARG_BYTES: usize = 384 << 10;

/// The strings at `va`; `left` is what may still be taken.
fn read_strv(p: &LinuxProc, mut va: u64, left: &mut usize) -> Result<Vec<String>, i64> {
    let mut v = Vec::new();
    if va == 0 {
        return Ok(v);
    }
    loop {
        let mut b = [0u8; 8];
        if !p.asp.copy_in(va, &mut b) {
            return Err(-EFAULT);
        }
        let ptr = u64::from_le_bytes(b);
        if ptr == 0 {
            return Ok(v);
        }
        let Some(s) = p.asp.read_cstr(ptr, 32768) else { return Err(-EFAULT) };
        *left = left.checked_sub(s.len() + 9).ok_or(-E2BIG)?;
        v.push(String::from_utf8_lossy(&s).into_owned());
        va += 8;
    }
}

pub fn execve(p: &mut LinuxProc, info: &Arc<ProcInfo>, ktop: u64, path_va: u64, argv_va: u64, envp_va: u64) -> i64 {
    let mut full = match if super::sys2::is_self_exe(p, path_va) { Ok(p.exe.clone()) } else { sys::resolve(p, sys::AT_FDCWD, path_va) } { // SELFBUILD1: execve("/proc/self/exe") = this image (busybox applets)
        Ok(f) => f,
        Err(e) => return e,
    };
    let mut left = ARG_BYTES;
    let mut args = match read_strv(p, argv_va, &mut left) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let envs = match read_strv(p, envp_va, &mut left) {
        Ok(v) => v,
        Err(e) => return e,
    };
    // PATHAUTH3 R2.4 (SR10269): bind the image object first, as the process's principal. A refusal or an absent image
    // answers here, before anything of this process is torn down. `/proc/self/exe` is the object this image came from.
    let self_exe = super::sys2::is_self_exe(p, path_va) && p.exe_obj.is_some();
    let mut pin = if self_exe {
        p.exe_obj.clone().unwrap()
    } else {
        match super::exec::bind(&full, &p.principal) {
            Ok(x) => x,
            Err(e) => return e,
        }
    };
    if !self_exe {
        if let Err(e) = sys::no_run(&full, &p.principal) {
            return e; // SR10881
        }
    }
    // A script: the program its first line names is run, with the rest of that line, the script's path and the arguments (SR10881).
    let mut named = p.asp.read_cstr(path_va, 4096).map_or_else(|| full.clone(), |s| String::from_utf8_lossy(&s).into_owned());
    for depth in 0.. {
        let (interp, arg) = match super::exec::script(&pin) {
            Ok(None) => break,
            Ok(Some(_)) if depth == 4 => return -40, // ELOOP
            Ok(Some(x)) => x,
            Err(e) => return e,
        };
        let rest = if args.is_empty() { Vec::new() } else { args.split_off(1) };
        args = [Some(interp.clone()), arg, Some(named)].into_iter().flatten().chain(rest).collect();
        full = sys::resolve_str(p, &interp);
        pin = match super::exec::bind(&full, &p.principal) {
            Ok(x) => x,
            Err(e) => return e,
        };
        if let Err(e) = sys::no_run(&full, &p.principal) {
            return e;
        }
        named = interp;
    }
    let dynamic = match super::ldso::wants(&pin) { Ok(d) => d, Err(e) => return e }; // SELFBUILD6: a PT_INTERP program goes through the loader (ldso.rs)
    // SELFBUILD4: read the head only; the image pages in through file VMAs (exec.rs).
    let img = if dynamic { None } else { Some(match super::exec::image(&pin) {
        Ok(v) => v,
        Err(e) if e.contains("-ENOENT") || e.contains("-EISDIR") => return -ENOENT,
        Err(e) if e.contains("-EAGAIN") => return -EAGAIN, // SR10299: busy, and the old image still runs
        Err(e) if e.contains("-EIO") => return -5, // LNXZEROPAGE (SR10336): the disk's error, not a bad program
        Err(_) => return -ENOEXEC,
    }) };
    // LNXZEROPAGE (SR10336): the old image's changed mapped pages go home while there is still a program to tell.
    if !p.asp.may_go(0, CANON_MAX) {
        return -5;
    }
    // ---- point of no return: the old image is gone (same PML4, so Task.user_cr3 stays valid) ----
    p.asp.reset();
    super::ldso::forget(info.pml4); // SELFBUILD6: the old image's loader state
    let (full, plan) = match img {
        Some(img) => {
            super::exec::begin(&img);
            if super::exec::load(&mut p.asp, &img).is_err() {
                serial_println!("[linuxabi] execve {}: load failed after reset — process ends", full);
                return -ENOEXEC; // returns into unmapped memory: the process dies SIGSEGV
            }
            (img.full, img.plan)
        }
        None => match super::ldso::load(&mut p.asp, &pin, &p.principal.clone()) {
            Ok(plan) => (full, plan),
            Err(e) => {
                serial_println!("[linuxabi] execve {}: dynamic load failed after reset ({}) — process ends", full, e);
                let why = if e.contains("(-EIO)") { super::vm::Refuse::Io.sentence() } else if e.contains("(-EAGAIN)") { super::vm::Refuse::Busy.sentence() } else { None };
                if let Some(t) = why {
                    super::fd::out_push(t.as_bytes()); // LNXZEROPAGE (SR10336): the program cannot be told any more; the person is
                }
                return -ENOEXEC;
            }
        },
    };
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let envp: Vec<&str> = envs.iter().map(|s| s.as_str()).collect();
    let sp = match elf::build_stack(&mut p.asp, &plan, &full, &argv, &envp) {
        Ok(s) => s,
        Err(_) => return -ENOMEM,
    };
    p.brk = BRK_BASE;
    p.brk_mapped = BRK_BASE;
    p.mmap_next = MMAP_BASE;
    p.fs_base = 0;
    p.exe = full.clone();
    *info.name.lock() = full.clone();
    p.exe_obj = Some(pin); // PATHAUTH3 R2.4 (SR10269): what `/proc/self/exe` executes
    super::fs_tab_clear(super::thread::key_for(info.pml4)); // SELFBUILD2: the calling thread's key
    super::thread::exec_kill_others(info); // SELFBUILD2: exec de-threads the process
    super::signal::exec_reset(info); // caught signals back to SIG_DFL
    super::fpu::exec_reset(); // LINUXABI3: the new image starts from the Linux initial x87/SSE state
    for s in p.fds.iter_mut() {
        if s.as_ref().is_some_and(|e| e.cloexec) {
            *s = None;
        }
    }
    unsafe {
        let w = |off: u64, v: u64| *((ktop - off) as *mut u64) = v;
        w(8, sp);
        w(16, sp);
        w(32, plan.entry);
        for off in [40, 48, 56, 64, 72, 80] {
            w(off, 0);
        }
    }
    super::set_frame_args(ktop, [0; 6]); // SELFBUILDMETAL (B367): the new image starts with zero rdi..r9 (glibc's _start reads rdx as rtld_fini)
    serial_println!("[linuxabi] execve pid={} path={} entry={:#x}", info.pid, full, plan.entry);
    0
}

// ---------------------------------------------------------------------------------------------
// wait / kill / ids
// ---------------------------------------------------------------------------------------------

/// Children of `me` matching a wait4 `pid` selector: `(any_child, first_zombie)`.
fn scan_children(me: &ProcInfo, sel: i64) -> (bool, Option<Arc<ProcInfo>>) {
    let (mut any, mut z) = (false, None);
    for c in snapshot() {
        if c.ppid.load(Ordering::Acquire) != me.pid || c.pid == me.pid || c.reaped.load(Ordering::Acquire) {
            continue;
        }
        let ok = match sel {
            -1 => true,
            0 => c.pgid.load(Ordering::Acquire) == me.pgid.load(Ordering::Acquire),
            s if s > 0 => c.pid as i64 == s,
            s => c.pgid.load(Ordering::Acquire) as i64 == -s,
        };
        if !ok {
            continue;
        }
        any = true;
        if z.is_none() && !c.is_live() {
            z = Some(c);
        }
    }
    (any, z)
}

pub fn wait4(p: &mut LinuxProc, me: &Arc<ProcInfo>, pid: i64, status_va: u64, options: u64) -> i64 {
    let (any, z) = scan_children(me, pid);
    if !any {
        return -ECHILD;
    }
    if let Some(c) = z {
        let st = (c.state.load(Ordering::Acquire) as i32).to_le_bytes();
        if status_va != 0 && !p.asp.copy_out(status_va, &st, false) {
            return -EFAULT;
        }
        c.reaped.store(true, Ordering::Release);
        return c.pid as i64;
    }
    if options & WNOHANG != 0 {
        0
    } else {
        sys::RETRY
    }
}

pub fn waitid(p: &mut LinuxProc, me: &Arc<ProcInfo>, idtype: u64, id: u64, infop: u64, options: u64) -> i64 {
    let sel = match idtype {
        0 => -1,
        1 => id as i64,
        2 => -(id as i64),
        _ => return -EINVAL,
    };
    let (any, z) = scan_children(me, sel);
    if !any {
        return -ECHILD;
    }
    if let Some(c) = z {
        let st = c.state.load(Ordering::Acquire);
        let mut si = [0u8; 128];
        si[0..4].copy_from_slice(&17i32.to_le_bytes()); // SIGCHLD
        let (code, status) = if st >= 256 || st == 0 { (1i32, (st >> 8) as i32) } else { (2i32, st as i32) };
        si[8..12].copy_from_slice(&code.to_le_bytes()); // CLD_EXITED / CLD_KILLED
        si[16..20].copy_from_slice(&c.pid.to_le_bytes());
        si[24..28].copy_from_slice(&status.to_le_bytes());
        if infop != 0 && !p.asp.copy_out(infop, &si, false) {
            return -EFAULT;
        }
        if options & 0x0100_0000 == 0 {
            c.reaped.store(true, Ordering::Release); // not WNOWAIT
        }
        return 0;
    }
    if options & WNOHANG != 0 {
        if infop != 0 {
            let _ = p.asp.copy_out(infop, &[0u8; 128], false);
        }
        0
    } else {
        sys::RETRY
    }
}

fn fatal_sig(sig: u64) -> bool {
    !matches!(sig, 0 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 28)
}

pub fn kill(me: &Arc<ProcInfo>, pid: i64, sig: u64) -> i64 {
    if sig > 64 {
        return -EINVAL;
    }
    let targets: Vec<Arc<ProcInfo>> = if pid > 0 {
        match find(pid as u32).or_else(|| super::thread::tgid_of(pid as u32).and_then(find)) { // SELFBUILD2: a tid names its process
            Some(t) if t.is_live() => alloc::vec![t],
            _ => return -ESRCH,
        }
    } else if pid == 0 || pid < -1 {
        let g = if pid == 0 { me.pgid.load(Ordering::Acquire) as i64 } else { -pid };
        snapshot().into_iter().filter(|i| i.is_live() && i.pgid.load(Ordering::Acquire) as i64 == g).collect()
    } else {
        snapshot().into_iter().filter(|i| i.is_live() && i.pid != me.pid && i.pid != 1).collect()
    };
    if targets.is_empty() {
        return -ESRCH;
    }
    for t in targets {
        if super::signal::post(t.pid, sig) {
            continue; // SELFBUILD2 M3: caught (queued for its handler) or ignored — not the default action
        }
        if sig != 0 && fatal_sig(sig) {
            t.killsig.store(sig as u32, Ordering::Release);
            t.kill.request(); // ends the task at its next kill boundary; gc turns it into a signalled zombie
            super::thread::kill_group(t.pid); // SELFBUILD2: every thread of it
        }
    }
    0
}

/// `tgkill` / `tkill`: a caught signal goes to THAT thread (rustc ends its own jobserver thread's `read` so); a default action
/// takes the whole process, as on Linux.
pub fn tgkill(me: &Arc<ProcInfo>, tgid: Option<u32>, tid: u32, sig: u64) -> i64 {
    let pid = super::thread::tgid_of(tid).or_else(|| find(tid).map(|t| t.pid));
    match pid {
        _ if sig > 64 || tid == 0 => -EINVAL,
        Some(pid) if tgid.is_none_or(|g| g == pid) => {
            if super::signal::post_to(pid, Some(tid), sig) { 0 } else { kill(me, pid as i64, sig) }
        }
        _ => -ESRCH,
    }
}

pub fn setpgid(me: &Arc<ProcInfo>, pid: u64, pgid: u64) -> i64 {
    let t = if pid == 0 || pid as u32 == me.pid {
        me.clone()
    } else {
        match find(pid as u32) {
            Some(t) => t,
            None => return -ESRCH,
        }
    };
    let g = if pgid == 0 { t.pid } else { pgid as u32 };
    t.pgid.store(g, Ordering::Release);
    0
}

pub fn getpgid(me: &Arc<ProcInfo>, pid: u64) -> i64 {
    if pid == 0 || pid as u32 == me.pid {
        return me.pgid.load(Ordering::Acquire) as i64;
    }
    match find(pid as u32) {
        Some(t) => t.pgid.load(Ordering::Acquire) as i64,
        None => -ESRCH,
    }
}
