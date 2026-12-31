// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! SELFBUILD2 M3 (B349) — Linux SIGNALS for the Linux ABI shim: a per-process handler table, a blocked mask per THREAD (SR10799), a pending set,
//! delivery of a caught signal at the SYSCALL boundary, and a real `rt_sigreturn`.
//!
//! Where SELFBUILD1 accepted `rt_sigaction` and never delivered, a caught signal now runs its handler ONCE:
//! - `kill`/`tgkill` to a process whose action is a handler sets the pending bit (SIG_IGN drops it, SIG_DFL keeps the old
//!   fatal-or-ignore path); a child's exit posts SIGCHLD to a parent that catches it.
//! - On the way out of any syscall (`dispatch`), the lowest pending, unblocked signal is delivered: an `rt_sigframe` (Linux's
//!   layout: pretcode, `ucontext` with the full `sigcontext`, `siginfo`, a 512-byte FXSAVE image) is written below the user
//!   stack's red zone, and the SYSCALL return frame is rewritten to enter the handler. The SYSCALL stub restores rdi/rsi/rdx from its
//!   own frame on the way out (SELFBUILDMETAL; U1b B1 zeroed them), so the handler is entered through a 21-byte TRAMPOLINE page this layer maps at [`TRAMP_VA`]
//!   (`mov rdi,rbx; mov rsi,r12; mov rdx,r13; jmp r14` — the arguments ride the callee-saved registers the stub restores),
//!   followed by a default restorer (`mov eax,15; syscall`) for a handler installed without SA_RESTORER.
//! - `rt_sigreturn` reads the `ucontext` back (rip, rsp, rflags, rbx/rbp/r12-r15, rax, the mask, the FXSAVE image) and returns
//!   to the interrupted point. A blocking syscall is interrupted with `-EINTR` unless the handler has SA_RESTART (then it keeps
//!   blocking and the handler runs when it completes); `rt_sigsuspend`/`pause` always end in `-EINTR`.
//!
//! Limits (stated, not hidden): a blocked SIG_DFL signal is not queued (its default
//! action applies at once); the alternate signal stack is SELFBUILD5's (`remap.rs`); no real-time queueing (one pending bit per signal); delivery happens at
//! a syscall boundary only (a thread spinning in ring 3 sees its signal at its next syscall).

use super::proc::ProcInfo;
use super::{fd, sys, LinuxProc};
use alloc::boxed::Box;
use super::tab::Tab;
use core::sync::atomic::{AtomicU64, Ordering};

const EINTR: i64 = 4;
const EFAULT: i64 = 14;
const EINVAL: i64 = 22;
const ENOMEM: i64 = 12;
const SA_RESTORER: u64 = 0x0400_0000;
const SA_RESTART: u64 = 0x1000_0000;
const SA_NODEFER: u64 = 0x4000_0000;
const SA_RESETHAND: u64 = 0x8000_0000;
/// SIGKILL and SIGSTOP can be neither caught nor blocked.
const UNBLOCKABLE: u64 = (1 << 8) | (1 << 18);
/// The signal trampoline page: just above the stack top, inside PML4[2] (the process-private window).
pub const TRAMP_VA: u64 = super::STACK_TOP + super::PAGE;
const TRAMP: [u8; 21] = [
    0x48, 0x89, 0xdf, // mov rdi, rbx   (signal number)
    0x4c, 0x89, 0xe6, // mov rsi, r12   (&siginfo)
    0x4c, 0x89, 0xea, // mov rdx, r13   (&ucontext)
    0x41, 0xff, 0xe6, // jmp r14        (the handler; its return address is the frame's pretcode)
    0xb8, 0x0f, 0x00, 0x00, 0x00, // TRAMP_VA+12: the default restorer — mov eax, 15 (rt_sigreturn)
    0x0f, 0x05, // syscall
    0x0f, 0x0b, // ud2
];
const UC_SIZE: usize = 304;
const FRAME_SIZE: u64 = 8 + UC_SIZE as u64 + 128;

#[derive(Clone, Copy, Default)]
struct Act {
    handler: u64,
    flags: u64,
    restorer: u64,
    mask: u64,
}

struct SigProc {
    acts: [Act; 64],
    /// Sent to the process: the first thread that does not block it takes it.
    pending: u64,
    /// By their numbers.
    threads: Tab<u32, SigThr>,
}

/// SELFBUILD7 (SR10799): what a thread has alone. With one mask for all, a thread that ended with every signal blocked (as every
/// libc does) left them blocked for the process: cargo then never saw SIGINT.
#[derive(Clone, Copy, Default)]
struct SigThr {
    mask: u64,
    /// Sent to this thread (`tgkill`).
    pending: u64,
    /// `rt_sigsuspend`'s saved mask while it waits (restored through the frame's `uc_sigmask`).
    suspend_saved: Option<u64>,
}

impl SigProc {
    fn look(&self, tid: u32) -> SigThr {
        self.threads.get(tid).copied().unwrap_or_default()
    }

    /// Its record, made when there is none. `None`: the heap has nothing.
    fn thr(&mut self, tid: u32) -> Option<&mut SigThr> {
        if self.threads.get(tid).is_none() && !self.threads.put(tid, SigThr::default()) {
            return None;
        }
        self.threads.get_mut(tid)
    }
}

/// The calling thread's id.
fn me(info: &ProcInfo) -> u32 {
    super::thread::gettid(info) as u32
}

static SIGS: crate::sync::Mutex<Tab<u32, Box<SigProc>>> = crate::sync::Mutex::new(Tab::new());
pub static DELIVERED: AtomicU64 = AtomicU64::new(0);
pub static RETURNS: AtomicU64 = AtomicU64::new(0);

/// `None`: the heap has nothing for the record that `f` needs.
fn with<R>(pid: u32, f: impl FnOnce(&mut SigProc) -> Option<R>) -> Option<R> {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = SIGS.lock();
        if g.get(pid).is_none() && !g.put(pid, Box::try_new(SigProc { acts: [Act::default(); 64], pending: 0, threads: Tab::new() }).ok()?) {
            return None;
        }
        f(g.get_mut(pid)?)
    })
}

fn peek<R>(pid: u32, f: impl FnOnce(Option<&SigProc>) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| {
        f(SIGS.lock().get(pid).map(|s| &**s))
    })
}

fn bit(sig: u64) -> u64 {
    1u64 << (sig - 1)
}

fn u64_at(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap_or([0; 8]))
}

/// `rt_sigaction(sig, act, oact, sigsetsize)` (13): the per-process table. Old action written back before the new is stored.
pub fn sigaction(p: &mut LinuxProc, info: &ProcInfo, a: [u64; 6]) -> i64 {
    if a[3] != 8 {
        return -EINVAL; // the kernel's sigset_t is 8 bytes on x86_64
    }
    let sig = a[0];
    if sig == 0 || sig > 64 || (a[1] != 0 && (sig == 9 || sig == 19)) {
        return -EINVAL; // SIGKILL/SIGSTOP cannot be caught
    }
    let mut new = None;
    if a[1] != 0 {
        let mut b = [0u8; 32];
        if !p.asp.copy_in(a[1], &mut b) {
            return -EFAULT;
        }
        new = Some(Act { handler: u64_at(&b, 0), flags: u64_at(&b, 8), restorer: u64_at(&b, 16), mask: u64_at(&b, 24) & !UNBLOCKABLE });
    }
    let old = peek(info.pid, |s| s.map(|s| s.acts[(sig - 1) as usize]).unwrap_or_default());
    if a[2] != 0 {
        let mut o = [0u8; 32];
        o[0..8].copy_from_slice(&old.handler.to_le_bytes());
        o[8..16].copy_from_slice(&old.flags.to_le_bytes());
        o[16..24].copy_from_slice(&old.restorer.to_le_bytes());
        o[24..32].copy_from_slice(&old.mask.to_le_bytes());
        if !p.asp.copy_out(a[2], &o, false) {
            return -EFAULT;
        }
    }
    if let Some(n) = new {
        let kept = with(info.pid, |s| {
            s.acts[(sig - 1) as usize] = n;
            if n.handler == 1 {
                s.pending &= !bit(sig); // SIG_IGN discards a pending one
                s.threads.values_mut().for_each(|t| t.pending &= !bit(sig));
            }
            Some(())
        });
        if kept.is_none() {
            return -ENOMEM;
        }
    }
    0
}

/// `rt_sigprocmask(how, set, oset, sigsetsize)` (14): the calling thread's blocked mask.
pub fn sigprocmask(p: &mut LinuxProc, info: &ProcInfo, a: [u64; 6]) -> i64 {
    if a[3] != 8 {
        return -EINVAL;
    }
    let mut set = None;
    if a[1] != 0 {
        if a[0] > 2 {
            return -EINVAL; // how: SIG_BLOCK / SIG_UNBLOCK / SIG_SETMASK
        }
        let mut b = [0u8; 8];
        if !p.asp.copy_in(a[1], &mut b) {
            return -EFAULT;
        }
        set = Some(u64::from_le_bytes(b));
    }
    let tid = me(info);
    let old = peek(info.pid, |s| s.map_or(0, |s| s.look(tid).mask));
    if a[2] != 0 && !p.asp.copy_out(a[2], &old.to_le_bytes(), false) {
        return -EFAULT;
    }
    if let Some(v) = set {
        let how = a[0];
        let kept = with(info.pid, |s| {
            let t = s.thr(tid)?;
            t.mask = match how {
                0 => t.mask | v,
                1 => t.mask & !v,
                _ => v,
            } & !UNBLOCKABLE;
            Some(())
        });
        if kept.is_none() {
            return -ENOMEM;
        }
    }
    0
}

/// `rt_sigsuspend(mask, sigsetsize)` (130): swap the mask in and wait; the dispatch loop ends it with `-EINTR` at the first
/// deliverable signal, and the delivery restores the old mask through the frame.
pub fn sigsuspend(p: &mut LinuxProc, info: &ProcInfo, a: [u64; 6]) -> i64 {
    let tid = me(info);
    if peek(info.pid, |s| s.is_some_and(|s| s.look(tid).suspend_saved.is_some())) {
        return sys::RETRY;
    }
    if a[1] != 8 {
        return -EINVAL;
    }
    let mut b = [0u8; 8];
    if !p.asp.copy_in(a[0], &mut b) {
        return -EFAULT;
    }
    let m = u64::from_le_bytes(b) & !UNBLOCKABLE;
    let kept = with(info.pid, |s| {
        let t = s.thr(tid)?;
        t.suspend_saved = Some(t.mask);
        t.mask = m;
        Some(())
    });
    if kept.is_none() {
        return -ENOMEM;
    }
    sys::RETRY
}

/// `kill`/`tgkill`: `true` = the signal was taken by this table (queued for a handler, or dropped by SIG_IGN) and must not
/// take the default (fatal) path. A process that never touched its handlers has no entry: default action.
pub fn post(pid: u32, sig: u64) -> bool {
    post_to(pid, None, sig)
}

/// [`post`], to one thread when `tid` is given.
pub fn post_to(pid: u32, tid: Option<u32>, sig: u64) -> bool {
    if sig == 0 || sig > 64 || pid == 0 {
        return false;
    }
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = SIGS.lock();
        let Some(s) = g.get_mut(pid) else { return false };
        match s.acts[(sig - 1) as usize].handler {
            0 => false,
            1 => true,
            _ => {
                match tid {
                    Some(t) if let Some(t) = s.thr(t) => t.pending |= bit(sig),
                    _ => s.pending |= bit(sig), // or there is no memory for the thread's record: any thread of it takes it, and it is not lost
                }
                true
            }
        }
    })
}

/// The lowest pending signal the calling thread does not block, and whether its handler asked SA_RESTART.
fn deliverable(info: &ProcInfo) -> Option<(u64, bool)> {
    let tid = me(info);
    peek(info.pid, |s| {
        let s = s?;
        let t = s.look(tid);
        let ready = (s.pending | t.pending) & !t.mask;
        if ready == 0 {
            return None;
        }
        let sig = ready.trailing_zeros() as u64 + 1;
        Some((sig, s.acts[(sig - 1) as usize].flags & SA_RESTART != 0))
    })
}

/// The dispatch RETRY loop asks this between tries: does a pending signal end this blocking syscall (`-EINTR`)?
pub fn interrupts(info: &ProcInfo, nr: u64) -> bool {
    if matches!(nr, 56 | 58 | 59 | 435) {
        return false; // `execve` waits for the other threads to have gone: there is no way back (SR11042); a `vfork` for its child (SR11048)
    }
    match deliverable(info) {
        Some((_, restart)) => nr == 130 || nr == 34 || !restart,
        None => false,
    }
}

pub const fn eintr() -> i64 {
    -EINTR
}

fn fw(ktop: u64, off: u64) -> u64 {
    unsafe { *((ktop - off) as *const u64) }
}

fn fset(ktop: u64, off: u64, v: u64) {
    unsafe { *((ktop - off) as *mut u64) = v };
}

fn ensure_tramp(p: &mut LinuxProc) -> bool {
    if p.asp.is_mapped(TRAMP_VA) {
        let mut b = [0u8; 21];
        return p.asp.copy_in(TRAMP_VA, &mut b) && b == TRAMP;
    }
    if !p.asp.map_new(TRAMP_VA, false, true) {
        return false;
    }
    let ok = p.asp.copy_out(TRAMP_VA, &TRAMP, true);
    unsafe { super::memory::load_cr3(super::memory::current_cr3()) };
    ok
}

/// On the way out of syscall `a` (result `rc`): deliver the lowest pending unblocked caught signal, if any. Returns what rax
/// must carry (0 into a handler, else `rc` unchanged).
pub fn deliver(info: &ProcInfo, ktop: u64, a: [u64; 6], rc: i64) -> i64 {
    let Some((sig, _)) = deliverable(info) else { return rc };
    let tid = me(info);
    let taken = with(info.pid, |s| {
        let act = s.acts[(sig - 1) as usize];
        let t = s.thr(tid)?;
        let old = t.suspend_saved.take().unwrap_or(t.mask);
        let to_me = t.pending & bit(sig) != 0; // one of the two is taken: the thread's own first
        t.pending &= !bit(sig);
        t.mask = old;
        if act.handler > 1 {
            t.mask = (old | act.mask | if act.flags & SA_NODEFER != 0 { 0 } else { bit(sig) }) & !UNBLOCKABLE;
            if act.flags & SA_RESETHAND != 0 {
                s.acts[(sig - 1) as usize] = Act::default();
            }
        }
        if !to_me {
            s.pending &= !bit(sig);
        }
        Some((act, old))
    });
    let Some((act, oldmask)) = taken else { return rc }; // it stays pending, and is asked for again after the next call
    if act.handler < 2 {
        // Reset since it was posted, by the program or by its `execve`: now it does what it does by itself (SR11047).
        if act.handler == 0 && super::proc::fatal_sig(sig) {
            if !info.is_ending() {
                info.killsig.store(sig as u32, Ordering::Release);
            }
            info.end(None);
        }
        return rc;
    }
    let mut p = fd::lk(&info.lp);
    let usp = fw(ktop, 16);
    let (top, uc_stack) = super::remap::sig_stack(info, usp, act.flags); // SELFBUILD5: SA_ONSTACK = the alternate stack's top
    let fp = top.wrapping_sub(512) & !63;
    let frame = (fp.wrapping_sub(FRAME_SIZE) & !15).wrapping_sub(8);
    let (uc_va, si_va) = (frame + 8, frame + 8 + UC_SIZE as u64);
    let mut img = [0u8; 512];
    let has_fp = super::fpu::save_live(&mut img);
    let rflags = fw(ktop, 24);
    let rip = fw(ktop, 32);
    let mut f = [0u8; FRAME_SIZE as usize];
    let restorer = if act.flags & SA_RESTORER != 0 && act.restorer != 0 { act.restorer } else { TRAMP_VA + 12 };
    f[0..8].copy_from_slice(&restorer.to_le_bytes());
    let uc = 8usize;
    f[uc + 16..uc + 40].copy_from_slice(&uc_stack); // uc_stack (SELFBUILD5; SS_DISABLE when none is installed)
    let mc = uc + 40;
    let sels = (crate::arch::gdt::USER_CODE_SEL as u64) | ((crate::arch::gdt::USER_DATA_SEL as u64) << 48);
    let regs: [u64; 24] = [
        a[4], a[5], a[3], rflags, // r8 r9 r10 r11
        fw(ktop, 56), fw(ktop, 64), fw(ktop, 72), fw(ktop, 80), // r12 r13 r14 r15
        a[0], a[1], fw(ktop, 48), fw(ktop, 40), a[2], rc as u64, rip, usp, // rdi rsi rbp rbx rdx rax rcx rsp
        rip, rflags, sels, 0, 0, oldmask, 0, if has_fp { fp } else { 0 }, // rip eflags cs..ss err trapno oldmask cr2 fpstate
    ];
    for (i, r) in regs.iter().enumerate() {
        f[mc + i * 8..mc + i * 8 + 8].copy_from_slice(&r.to_le_bytes());
    }
    f[uc + 296..uc + 304].copy_from_slice(&oldmask.to_le_bytes());
    let si = 8 + UC_SIZE;
    f[si..si + 4].copy_from_slice(&(sig as i32).to_le_bytes()); // si_signo; si_errno 0; si_code 0 = SI_USER
    f[si + 16..si + 20].copy_from_slice(&info.pid.to_le_bytes()); // si_pid (sender: this layer does not track it — the receiver)
    let ok = super::loan::with(info, &mut p, |p| ensure_tramp(p) && (!has_fp || p.asp.copy_out(fp, &img, false)) && p.asp.copy_out(frame, &f, false));
    drop(p);
    if !ok {
        // No room for the frame (or no trampoline): Linux forces SIGSEGV.
        serial_println!("[linuxabi] signal {} pid={}: frame at {:#x} unwritable -> SIGSEGV", sig, info.pid, frame);
        if info.oom.load(Ordering::Acquire) == 0 {
            info.killsig.store(11, Ordering::Release); // else it is ending for want of memory, and that is what its parent is told (SR10937)
        }
        info.end(None);
        return rc;
    }
    fset(ktop, 8, frame);
    fset(ktop, 16, frame);
    fset(ktop, 24, rflags & !(0x100 | 0x400)); // TF, DF clear on handler entry
    fset(ktop, 32, TRAMP_VA);
    fset(ktop, 40, sig); // rbx -> rdi
    fset(ktop, 56, si_va); // r12 -> rsi (Linux passes &siginfo whether or not SA_SIGINFO asked)
    fset(ktop, 64, uc_va); // r13 -> rdx
    fset(ktop, 72, act.handler); // r14 -> jmp
    DELIVERED.fetch_add(1, Ordering::AcqRel);
    serial_println!("[linuxabi] signal {} pid={} -> handler {:#x} frame={:#x}", sig, info.pid, act.handler, frame);
    0
}

/// `rt_sigreturn` (15): restore the context the delivery saved (the frame's `ucontext` sits at the user rsp: the handler's
/// `ret` popped the pretcode). Returns the interrupted syscall's rax.
pub fn sigreturn(p: &mut LinuxProc, info: &ProcInfo, ktop: u64) -> i64 {
    let usp = fw(ktop, 16);
    let mut uc = [0u8; UC_SIZE];
    if !p.asp.copy_in(usp, &mut uc) {
        if info.oom.load(Ordering::Acquire) == 0 {
            info.killsig.store(11, Ordering::Release); // else it is ending for want of memory, and that is what its parent is told (SR10937)
        }
        info.end(None);
        return -EFAULT;
    }
    let mc = |i: usize| u64_at(&uc, 40 + i * 8);
    let fpst = mc(23);
    let mut img = [0u8; 512];
    let fp_ok = fpst != 0 && p.asp.copy_in(fpst, &mut img);
    fset(ktop, 40, mc(11)); // rbx
    fset(ktop, 48, mc(10)); // rbp
    fset(ktop, 56, mc(4)); // r12
    fset(ktop, 64, mc(5)); // r13
    fset(ktop, 72, mc(6)); // r14
    fset(ktop, 80, mc(7)); // r15
    super::set_frame_args(ktop, [mc(8), mc(9), mc(12), mc(2), mc(0), mc(1)]); // SELFBUILDMETAL (B367): rdi rsi rdx r10 r8 r9 from the frame
    fset(ktop, 32, mc(16)); // rip (the stub refuses a non-canonical one)
    fset(ktop, 8, mc(15)); // rsp
    fset(ktop, 16, mc(15));
    fset(ktop, 24, (mc(17) & 0xCD5) | 0x202); // CF PF AF ZF SF DF OF from the frame; IF on
    super::remap::sigreturn_restore(info, &uc[16..40]); // SELFBUILD5: re-arm an SS_AUTODISARM stack
    let mask = u64_at(&uc, 296) & !UNBLOCKABLE;
    let tid = me(info);
    let _ = with(info.pid, |s| s.thr(tid).map(|t| t.mask = mask)); // the delivery made the record
    if fp_ok {
        super::fpu::restore_live(&img);
    }
    RETURNS.fetch_add(1, Ordering::AcqRel);
    let rax = mc(13) as i64;
    if rax == sys::RETRY { 0 } else { rax }
}

/// fork: the child inherits the handler table and the calling thread's mask (not the pending set). `false`: the heap has nothing.
pub fn fork_copy(parent: &ProcInfo, child: u32) -> bool {
    let tid = me(parent);
    let st = peek(parent.pid, |s| s.map(|s| (s.acts, s.look(tid).mask)));
    st.is_none_or(|(acts, mask)| {
        let kept = with(child, |s| {
            s.acts = acts;
            s.thr(child).map(|t| t.mask = mask)
        });
        kept.is_some()
    })
}

/// clone: a new thread starts with its creator's mask and nothing pending. `false`: the heap has nothing.
pub fn thread_new(info: &ProcInfo, tid: u32) -> bool {
    let by = me(info);
    let kept = with(info.pid, |s| {
        let mask = s.look(by).mask;
        s.thr(tid).map(|t| t.mask = mask)
    });
    kept.is_some()
}

/// A thread ended: its mask ends with it.
pub fn thread_end(pid: u32, tid: u32) {
    x86_64::instructions::interrupts::without_interrupts(|| SIGS.lock().get_mut(pid).and_then(|s| s.threads.remove(tid)));
}

/// The thread `tid` is its process's first from now on (`thread::becomes_first`).
pub fn renumber(pid: u32, tid: u32) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        if let Some(s) = SIGS.lock().get_mut(pid) && let Some(t) = s.threads.remove(tid) {
            let _ = s.threads.put(pid, t); // in the place of the other
        }
    });
}

/// execve: caught signals return to SIG_DFL (SIG_IGN and the calling thread's mask survive, as on Linux).
pub fn exec_reset(info: &ProcInfo) {
    let (pid, tid) = (info.pid, me(info));
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut g = SIGS.lock();
        if let Some(s) = g.get_mut(pid) {
            for a in s.acts.iter_mut() {
                if a.handler > 1 {
                    *a = Act::default();
                }
            }
            s.threads.retain(|t| t == tid);
            s.threads.values_mut().for_each(|t| t.suspend_saved = None);
        }
    });
    super::remap::forget_pid(pid); // SELFBUILD5: execve drops the alternate stacks
}

pub fn forget(pid: u32) {
    super::remap::forget_pid(pid); // SELFBUILD5
    x86_64::instructions::interrupts::without_interrupts(|| drop(SIGS.lock().remove(pid)));
}

pub fn reset() {
    x86_64::instructions::interrupts::without_interrupts(|| SIGS.lock().clear());
    super::remap::forget_all(); // SELFBUILD5
    DELIVERED.store(0, Ordering::Release);
    RETURNS.store(0, Ordering::Release);
}
