// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The kernel's own call loop (`callloop.rs`), from the entry of a call to its answer, with what the others do between two tries (SR11127).

use super::proctests::{by, caller, frame, thread};
use super::*;
use l::{callloop, signal, thread as th};
use std::sync::atomic::AtomicUsize;

/// The call as ring 3 makes it.
fn enters(p: &Arc<ProcInfo>, t: Task, nr: u64, a: [u64; 6]) -> i64 { by(t, || callloop::run(p.clone(), frame(), nr, a, false)) }
/// What the others do at the next yield.
fn then(f: fn()) { *sched::YIELD.lock().unwrap() = Some(f) }
static PID: AtomicU64 = AtomicU64::new(0);
static AT: AtomicU64 = AtomicU64::new(0);
fn it() -> Arc<ProcInfo> { proc::snapshot().into_iter().find(|i| i.pid as u64 == PID.load(SeqCst)).unwrap().clone() }
/// Nobody has its lock, and it is in no call.
fn is_idle(p: &Arc<ProcInfo>) { assert!(p.lp.try_lock().is_some(), "its lock was kept"); assert_eq!(callloop::BLOCKED.load(SeqCst), 0) }

tests! {
    k01_execve_waits_for_the_threads_and_goes_through {
        boot(1024);
        let (p, path) = caller("p");
        thread(&p);
        PID.store(p.pid as u64, SeqCst);
        then(|| { assert!(it().lp.try_lock().is_some(), "a lock is held while the others run"); sched::tick() });
        assert_eq!(enters(&p, task(&p), 59, [path, 0, 0, 0, 0, 0]), 0);
        assert!(!p.lp.lock().asp.is_mapped(path), "the old program is there");
        is_idle(&p);
    }

    k02_vfork_answers_when_the_child_has_left {
        boot(1024);
        let (p, _) = caller("p");
        PID.store(p.pid as u64, SeqCst);
        static YIELDS: AtomicUsize = AtomicUsize::new(0);
        fn leave() {
            if YIELDS.fetch_add(1, SeqCst) < 3 { return then(leave) }
            let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
            let c = proc::snapshot().into_iter().find(|i| i.pml4 == cr3).unwrap().clone();
            on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, c.pid as u64);
            others();
        }
        then(leave);
        let pid = enters(&p, task(&p), 56, [0x4111, 0, 0, 0, 0, 0]);
        assert!(pid > 0 && YIELDS.load(SeqCst) == 4, "{pid}");
        assert_eq!(enters(&p, task(&p), 61, [u64::MAX, 0, 0, 0, 0, 0]), pid);
        assert_eq!(enters(&p, task(&p), 61, [u64::MAX, 0, 0, 0, 0, 0]), -10);
        is_idle(&p);
    }

    /// A caught signal ends a wait with -EINTR and its handler is entered; one that is to restart the call does not end it.
    k03_a_signal_ends_a_wait {
        boot(1024);
        for restart in [false, true] {
            let (p, at) = caller("p");
            for (o, x) in [(128, 0x4000u64), (136, if restart { 0x1000_0000 } else { 0 })] { p.store(at + o, &x.to_le_bytes()) }
            as_task(&p, || assert_eq!(signal::sigaction(&mut p.lp.lock(), &p, [15, at + 128, 0, 8, 0, 0]), 0));
            PID.store(p.pid as u64, SeqCst);
            AT.store(at + 256, SeqCst);
            fn woken() { let p = it(); as_task(&p, || assert_eq!(th::futex(&mut p.lp.lock(), &p, [AT.load(SeqCst), 1, 1, 0, 0, 0]), 1)); }
            then(|| { assert!(signal::post(it().pid, 15)); then(woken) });
            let k = frame();
            unsafe { *((k - 16) as *mut u64) = at + MB / 2 };
            by(task(&p), || callloop::run(p.clone(), k, 202, [at + 256, 0, 0, 0, 0, 0], false));
            assert_eq!(unsafe { *((k - 40) as *const u64) }, 15, "the handler was not entered");
            // The first ended with the signal, the second went on until it was woken.
            assert_eq!(sched::YIELD.lock().unwrap().take().is_some(), !restart);
            is_idle(&p);
            end_all();
        }
    }

    /// A task that is ended while it waits lets go of all that its stack holds.
    k04_who_is_ended_in_a_wait_holds_nothing {
        boot(1024);
        let (p, at) = caller("p");
        PID.store(p.pid as u64, SeqCst);
        AT.store(at + 256, SeqCst);
        let counts = (Arc::strong_count(&p), Arc::strong_count(&p.lp));
        then(|| { let p = it(); p.killsig.store(9, SeqCst); p.end(None) });
        on_stack(task(&p), |_| { callloop::run(proc::cur_info().unwrap(), frame(), 202, [AT.load(SeqCst), 0, 0, 0, 0, 0], false); unreachable!() }, 0);
        assert!(p.lp.try_lock().is_some(), "it died with its lock");
        assert_eq!((Arc::strong_count(&p), Arc::strong_count(&p.lp)), counts);
        others(); others();
        assert!(p.freed.load(SeqCst));
    }
}
