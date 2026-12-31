// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Who gives a program's memory back when several come to do it at once (SR11151): the sweep of a call or of the `linux` verb (`gc`), the run's end
//! (`last_sweep`), what is left after it (`left_settle`), and the Log Out, which writes the mapped files home. Each pair, one let in at every lock the other
//! asks for with interrupts open: the memory comes back, and once.

use super::proctests::{by, caller, frame};
use super::*;

/// One that has ended for want of memory: when it is given back that is said on the terminal.
fn ended_one() -> Arc<ProcInfo> {
    let (p, _) = caller("p");
    let now = NOW.fetch_add(5, SeqCst);
    assert!(p.mark(now));
    p.oom.store(now, SeqCst);
    p.end(None);
    sched::tick();
    said();
    p
}
/// `second` runs just before the `skip`th lock of `p` that is asked for from now on.
fn let_in(p: &Arc<ProcInfo>, skip: usize, second: fn()) {
    let (a, b) = (Arc::as_ptr(p) as usize, Arc::as_ptr(&p.lp) as usize);
    *AT.lock().unwrap() = Some(([(a, a + size_of::<ProcInfo>()), (b, b + 8)], skip, second));
}
fn run_ends() { let _ = proc::last_sweep(); proc::reset_session() }
fn settle() { proc::left_settle(); }

/// `first`, and `second` let in at each place; then what is still left is settled. How many places there are.
fn pair(name: &str, before: fn(&Arc<ProcInfo>), first: fn(), second: fn()) {
    ONLY_OPEN.store(true, SeqCst);
    for skip in 0.. {
        let p = ended_one();
        before(&p);
        let was = used();
        let_in(&p, skip, second);
        first();
        let over = AT.lock().unwrap().take().is_some();
        run_ends(); settle();
        assert!(p.freed.load(SeqCst) && !proc::is_left(&p), "{name} {skip}: it is not given back");
        let s = said();
        assert_eq!(s.matches("gave back").count(), 1, "{name} {skip}: {s}");
        assert!(used() < was);
        if over { println!("   {name}: let in at {skip} places"); assert!(skip >= 1); return }
    }
}
/// A program with 20 MB of a file changed.
fn writer() -> (Arc<ProcInfo>, u64) {
    let p = new("w");
    p.lp.lock().asp.vm.who = "a".into();
    let v = map_file(&p, 20 * MB, 3);
    (0..20 * 256).for_each(|k| { assert!(touch(&p, v + k * PAGE)); l::stored(&p.lp.lock().asp, v + k * PAGE) });
    (p, v)
}

tests! {
    s01_two_that_sweep_give_back_once {
        boot(1024);
        let left = |p: &Arc<ProcInfo>| { proc::left_add(p, 0); proc::reset_session() };
        let no = |_: &Arc<ProcInfo>| {};
        pair("gc, the run's end", no, proc::gc, run_ends);
        pair("the run's end, gc", no, run_ends, proc::gc);
        pair("gc, the run's end and what is left", no, proc::gc, || { run_ends(); settle() });
        pair("what is left, twice", left, settle, settle);
        pair("what is left, gc", left, settle, proc::gc);
    }

    /// The run ends while a call's sweep is at a program, and that one meets a busy disk and goes away: the program is on the list of those left.
    s02_the_runs_end_keeps_who_another_sweep_has {
        boot(1024);
        let (p, _) = writer();
        p.end(None);
        sched::tick();
        fs::BUSY.store(true, SeqCst);
        // Before the lock of its record: the sweep is at it.
        let b = Arc::as_ptr(&p.lp) as usize;
        *AT.lock().unwrap() = Some(([(b, b + 8), (b, b)], 0, run_ends));
        proc::gc();
        assert!(AT.lock().unwrap().is_none() && !p.freed.load(SeqCst));
        fs::BUSY.store(false, SeqCst);
        settle();
        assert!(p.freed.load(SeqCst), "nobody gives it back any more");
    }

    /// The Log Out writes the files home, and rests; the run ends meanwhile. It does not say that the program died with its lock.
    s03_the_log_out_is_a_sweep_too {
        boot(1024);
        let (p, _) = writer();
        p.end(None);
        sched::tick();
        SERIAL.lock().unwrap().clear();
        LISTEN.store(true, SeqCst);
        *fs::diskwait::REST.lock().unwrap() = Some(run_ends);
        proc::write_home("a", 2_000);
        LISTEN.store(false, SeqCst);
        assert!(fs::diskwait::REST.lock().unwrap().is_none(), "it did not rest");
        settle();
        let s = SERIAL.lock().unwrap().join("\n");
        assert!(p.freed.load(SeqCst) && !s.contains("holding its own lock"), "{s}");
    }

    /// One that sweeps dies in the kernel, of a stack that is too small, say: its locks are taken back, and the next sweep is not kept out.
    s04_a_sweeper_that_dies_leaves_nothing_taken {
        boot(1024);
        let verb = new("verb");
        let p = ended_one();
        let b = Arc::as_ptr(&p.lp) as usize;
        *AT.lock().unwrap() = Some(([(b, b + 8), (b, b)], 0, || sched::exit()));
        on_stack(task(&verb), |_| proc::gc(), 0);
        assert!(!p.freed.load(SeqCst));
        crate::sync::release_task(verb.pid as u64);
        proc::gc();
        assert!(p.freed.load(SeqCst), "it is being swept for ever");
    }

    /// Who may be ended where it stands does not sweep: nothing is left half given back, and nothing runs with interrupts masked. The next one does it.
    s05_who_is_not_kept_does_not_sweep {
        boot(1024);
        static SEEN: AtomicU64 = AtomicU64::new(0);
        let verb = new("verb");
        let p = ended_one();
        let b = Arc::as_ptr(&p.lp) as usize;
        for keeps in [false, true] {
            crate::drivers::block::KEEPS.store(keeps, SeqCst);
            *AT.lock().unwrap() = Some(([(b, b + 8), (b, b)], 0, || { SEEN.fetch_add(1, SeqCst); assert_eq!(MASKED.load(SeqCst), 0) }));
            as_task(&verb, || proc::gc());
            assert_eq!((SEEN.load(SeqCst), p.freed.load(SeqCst)), (keeps as u64, keeps));
        }
    }
}
