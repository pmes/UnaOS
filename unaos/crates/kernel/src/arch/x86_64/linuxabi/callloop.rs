// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! LINUXMEM (LEDGER SR11127): the life of one system call of a Linux program: tried again and again until it has its answer, with no lock held
//! between two tries. A file of its own so that the host tests run it with the calls themselves (`linuxmem-host`, `looptests.rs`).

use super::{calls, cost, fd, loan, proc, replace, signal, sys, sys_name, table::ProcInfo, thread};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};

/// `nr + 1` of the syscall a process of this session is blocked in right now (0 = none), its first arg, and since when (ms).
pub static BLOCKED: AtomicU64 = AtomicU64::new(0);
pub static BLOCKED_A0: AtomicU64 = AtomicU64::new(0);
pub static BLOCKED_T: AtomicU64 = AtomicU64::new(0);

/// What a call holds of its process between two tries.
struct Held {
    info: Arc<ProcInfo>,
    lp: Arc<crate::sync::Mutex<super::LinuxProc>>,
    /// SELFBUILD2: `None` for a process without threads.
    me: Option<Arc<thread::Thr>>,
}

impl Held {
    fn of(info: Arc<ProcInfo>) -> Held {
        Held { lp: info.lp.clone(), me: thread::cur(&info), info }
    }

    fn call(&self) -> &proc::InCall {
        self.me.as_ref().map_or(&self.info.call, |m| &m.call) // SR10522
    }

    /// The others run. A task that was asked to end ends in there, and nothing on its stack is dropped any more: so nothing is held (SR11127).
    fn others_run(self) -> Held {
        drop(self);
        crate::arch::sched::yield_now();
        proc::cur_info().map_or_else(|| proc::killed(()), Held::of)
    }
}

/// The call `nr` of the current task, a thread of `info`, to its end. Does not return when the task is asked to end.
pub fn run(info: Arc<ProcInfo>, ktop: u64, nr: u64, args: [u64; 6], traced: bool) -> i64 {
    let t0 = cost::call_t0();
    let kind = cost::kind(nr, args[1], args[2]);
    cost::inside(kind);
    let mut blocked = false;
    let mut held = Held::of(info);
    held.call().enter(nr);
    #[cfg(feature = "witness")]
    super::spans::call(true);
    let rc = loop {
        let Held { info, lp, me } = &held;
        let rc = {
            let Some(mut p) = thread::begin(lp) else { proc::killed(held) };
            thread::sleep_in(me, &mut p);
            p.asp.vm.disk.set(0);
            info.wait_t0.store(0, Ordering::Release);
            let r = match (replace::call(&mut p, info, ktop, nr, args), p.asp.vm.disk.get()) {
                (-14, d) if d != 0 => d, // LNXZEROPAGE (SR10336): the address is good; the disk did not give its page
                (r, _) => r,
            };
            info.wait_t0.store(0, Ordering::Release);
            thread::sleep_out(me, &mut p);
            r
        };
        if crate::arch::sched::current_kill_armed() {
            proc::killed(held);
        } // SR10528: before anything is looked up by pid, which may be the next session's by now
        crate::fs::openobj::reap(); // PATHAUTH3 R2.5 (SR10269): an orphan whose last pin this call dropped (no-op when none)
        if rc != sys::RETRY {
            break rc;
        }
        if signal::interrupts(info, nr) {
            // SELFBUILD2 M3: a caught signal ends the blocking syscall (no SA_RESTART); the handler runs on the way out.
            thread::cancel_wait();
            {
                let mut p = fd::lk(lp);
                thread::sleep_in(me, &mut p);
                let left = loan::with(info, &mut p, |p| sys::sleep_left(p, nr, args));
                p.sleep_until = None;
                thread::sleep_out(me, &mut p);
                if let Err(e) = left {
                    break e;
                }
            }
            break signal::eintr();
        }
        if !blocked {
            // LINUXABI3 M5: name every syscall that BLOCKS (always, not capped), and publish it so a timeout can say which.
            blocked = true;
            BLOCKED.store(nr + 1, Ordering::Release);
            BLOCKED_A0.store(args[0], Ordering::Release);
            BLOCKED_T.store(crate::arch::ms(), Ordering::Release);
            serial_println!("[linux] sys={} {} pid={} a0={:#x} a1={:#x} a2={:#x} -> blocks", nr, sys_name(nr), info.pid, args[0], args[1], args[2]);
        }
        // would block: no lock is held now. Let the others (pipe peer, children, the verb's key pump) run.
        proc::gc_in_turn();
        if crate::arch::sched::current_kill_armed() {
            proc::killed(held);
        }
        held = held.others_run();
    };
    if blocked {
        let _ = BLOCKED.compare_exchange(nr + 1, 0, Ordering::AcqRel, Ordering::Acquire);
    }
    if nr == 24 {
        held = held.others_run(); // sched_yield: here no lock is held
    }
    let info = &held.info;
    let rc = signal::deliver(info, ktop, args, rc); // SELFBUILD2 M3: a pending caught signal enters its handler here
    if traced || blocked {
        serial_println!("[linux] sys={} {} pid={} a0={:#x} a1={:#x} a2={:#x} -> {}", nr, sys_name(nr), info.pid, args[0], args[1], args[2], rc);
    }
    held.call().leave();
    #[cfg(feature = "witness")]
    super::spans::call(false);
    calls::note(info.pid, nr, rc);
    cost::call(kind, t0, blocked);
    cost::refused(nr, rc);
    sys::breathe(); // SR10885; the task is not ended in there
    if crate::arch::sched::current_kill_armed() {
        proc::killed(held);
    }
    rc
}
