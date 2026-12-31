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
    for at_kept in [true, false] { for skip in 0.. {
        let p = ended_one();
        before(&p);
        let was = used();
        if at_kept { *fs::diskwait::AT_KEPT.lock().unwrap() = Some((skip, second)) } else { let_in(&p, skip, second) }
        first();
        let over = AT.lock().unwrap().take().is_some() | fs::diskwait::AT_KEPT.lock().unwrap().take().is_some();
        run_ends(); settle();
        assert!(p.freed.load(SeqCst) && !proc::is_left(&p), "{name} {skip}: it is not given back");
        let s = said();
        assert_eq!(s.matches("gave back").count(), 1, "{name} {skip}: {s}");
        assert!(used() < was);
        if over { println!("   {name}: let in at {skip} places"); assert!(skip >= 1); break }
    } }
}
/// A program with 20 MB of a file changed.
fn writer() -> (Arc<ProcInfo>, u64) {
    let p = new("w");
    p.lp.lock().asp.vm.who = "a".into();
    let v = map_file(&p, 20 * MB, 3);
    (0..20 * 256).for_each(|k| { assert!(touch(&p, v + k * PAGE)); l::stored(&p.lp.lock().asp, v + k * PAGE) });
    (p, v)
}
/// `p` is asked to end and is in a call that does not return, until [`lets_go`].
fn hang(p: &Arc<ProcInfo>) {
    sched::IN_A_CALL.store(Arc::as_ptr(&p.kill) as u64, SeqCst);
    p.end(None);
    sched::tick();
}
fn lets_go() { sched::IN_A_CALL.store(0, SeqCst) }
fn home() -> u64 { l::filewait::HOME.load(Relaxed) }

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
        assert_eq!(home(), 20 * MB, "its changed pages are lost");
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
        for listed in [true, false] {
            let verb = new("verb");
            let p = ended_one();
            let b = Arc::as_ptr(&p.lp) as usize;
            *AT.lock().unwrap() = Some(([(b, b + 8), (b, b)], 0, || sched::exit()));
            on_stack(task(&verb), |_| proc::gc(), 0);
            assert!(!p.freed.load(SeqCst));
            proc::gc();
            assert!(!p.freed.load(SeqCst), "who has it is not known to be dead yet");
            crate::sync::REGISTRY.store(listed, SeqCst);
            crate::sync::release_task(verb.pid as u64);
            crate::sync::REGISTRY.store(true, SeqCst);
            proc::gc();
            assert!(p.freed.load(SeqCst), "it is being swept for ever (its locks were known: {listed})");
        }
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

    // ---- a program that its run's end left behind: its changed pages go home before its memory goes (SR11157) ----

    /// It was in a call when the run ended. No second sweep and no busy disk is needed for that.
    s06_one_left_in_a_call_writes_its_pages_home {
        boot(1024);
        let (p, _) = writer();
        hang(&p);
        run_ends();
        settle();
        assert!(proc::is_left(&p) && !p.freed.load(SeqCst), "it is in a call");
        lets_go();
        settle();
        assert_eq!((home(), p.freed.load(SeqCst), proc::left_any()), (20 * MB, true, false));
    }

    /// Ctrl-C while its call waits for the disk, which stays busy: it is kept, that is said once, and it goes when the disk answers. Or never answers:
    /// then the loss is said, once, and the memory comes back.
    s07_one_left_with_a_busy_disk_is_kept_and_said {
        boot(1024);
        for answers in [true, false] {
            let (p, _) = writer();
            hang(&p);
            fs::BUSY.store(true, SeqCst);
            SERIAL.lock().unwrap().clear();
            LISTEN.store(true, SeqCst);
            let was = home();
            run_ends();
            lets_go();
            for _ in 0..3 { settle(); assert!(proc::is_left(&p) && !p.freed.load(SeqCst), "its pages are lost") }
            let s = SERIAL.lock().unwrap().join("\n");
            assert_eq!(s.matches("not written yet").count(), 1, "{s}");
            if answers { fs::BUSY.store(false, SeqCst) } else { NOW.fetch_add(fs::diskwait::BOUND_MS, SeqCst); }
            settle();
            fs::BUSY.store(false, SeqCst);
            LISTEN.store(false, SeqCst);
            let s = SERIAL.lock().unwrap().join("\n");
            assert!(p.freed.load(SeqCst) && !proc::left_any());
            assert_eq!((home() - was, s.matches("changes lost").count()), if answers { (20 * MB, 0) } else { (0, 1) }, "{s}");
        }
    }

    /// The Log Out has it and rests, the run ends, the disk is busy, and what is left is settled before the Log Out asks again.
    s08_one_left_during_the_log_out_writes_its_pages_home {
        boot(1024);
        let (p, _) = writer();
        p.end(None);
        sched::tick();
        fs::BUSY.store(true, SeqCst);
        *fs::diskwait::REST.lock().unwrap() = Some(run_ends);
        *sched::YIELD.lock().unwrap() = Some(|| { assert!(proc::left_any(), "the run has not ended"); settle(); fs::BUSY.store(false, SeqCst) });
        proc::write_home("a", 2_000);
        assert!(sched::YIELD.lock().unwrap().is_none(), "the disk was not busy");
        assert_eq!(home(), 20 * MB);
        settle();
        assert!(p.freed.load(SeqCst) && !proc::left_any());
    }

    /// One left from an earlier run is in no table: the Log Out finds it all the same, and only its owner's.
    s09_the_log_out_finds_who_is_left {
        boot(1024);
        let (p, _) = writer();
        hang(&p);
        run_ends();
        lets_go();
        proc::write_home("b", 2_000);
        assert_eq!(home(), 0);
        proc::write_home("a", 2_000);
        assert_eq!(home(), 20 * MB);
        settle();
        assert!(p.freed.load(SeqCst) && home() == 20 * MB);
    }

    /// Settled between the run's last sweep and the end of its table: it stays listed, for nobody else frees it after that.
    s10_one_left_is_not_forgotten_while_it_is_in_the_table {
        boot(1024);
        let was = used();
        let (p, _) = writer();
        hang(&p);
        let _ = proc::last_sweep();
        lets_go();
        settle();
        proc::reset_session();
        settle();
        assert!(p.freed.load(SeqCst) && used() == was && home() == 20 * MB, "nobody frees it any more");
        assert!(!proc::left_any());
    }

    /// The first program ends well, by `exit_group`, while a thread of it, or a child, is still in a call half a second later. The person reads 0.
    s11_the_first_ends_well_and_nothing_is_lost {
        boot(1024);
        for child in [false, true] {
            let was = home();
            let (p, _) = writer();
            let (q, t) = if child { (writer().0, None) } else { (p.clone(), Some(super::proctests::thread(&p))) };
            sched::IN_A_CALL.store(t.map_or(Arc::as_ptr(&q.kill) as u64, |t| t.kill as u64), SeqCst);
            on_stack(task(&p), |pid| { let i = proc::cur_info().unwrap(); assert_eq!(i.pid as u64, pid); proc::leave(i, 231, 0) }, p.pid as u64);
            assert_eq!(p.state.load(SeqCst), 0, "it ended well");
            proc::end_run();
            sched::tick();
            run_ends();
            assert!(proc::is_left(&q) && !q.freed.load(SeqCst));
            lets_go();
            settle();
            assert!(p.freed.load(SeqCst) && q.freed.load(SeqCst) && !proc::left_any());
            assert_eq!(home() - was, if child { 40 * MB } else { 20 * MB });
        }
    }

    /// A task of it was ended with the program's lock: nobody can reach its pages any more. That is said to the person, once, and only when it had a
    /// file to change. A lock that is only busy costs nothing.
    s12_what_a_dead_tasks_lock_costs_is_told {
        boot(1024);
        for (maps, comes_back) in [(true, false), (false, false), (true, true)] {
            let p = if maps { writer().0 } else { let p = new("p"); let v = map_file(&p, MB, 1); assert!(as_task(&p, || vm::fault(v, 4))); p };
            SERIAL.lock().unwrap().clear();
            LISTEN.store(true, SeqCst);
            let g = p.lp.lock();
            p.end(None);
            sched::tick();
            run_ends();
            settle();
            assert!(proc::is_left(&p), "nobody comes back to it");
            let g = if comes_back { drop(g); None } else { Some(g) };
            for _ in 0..3 { NOW.fetch_add(fs::diskwait::BOUND_MS, SeqCst); settle() }
            LISTEN.store(false, SeqCst);
            let s = SERIAL.lock().unwrap().join("\n");
            assert_eq!((p.freed.load(SeqCst), s.matches("changes lost").count()), (comes_back, (maps && !comes_back) as usize), "{s}");
            assert_eq!((proc::left_any(), s.matches("holding its own lock").count()), (!comes_back, !comes_back as usize), "{s}");
            drop(g); // for the books' sake
            settle();
            assert!(p.freed.load(SeqCst));
        }
    }
}
