// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A child of `vfork` runs in its maker's memory and holds it, until it calls `execve` or ends (SR11048). What ring 3 sees is read by a walk of
//! the page tables from the address the scheduler loads, as the processor does it.

use super::proctests::{by, caller, frame, thread};
use super::*;
use l::{signal, sys::RETRY};

const VFORK: u64 = 0x4111;

/// One pass of the call loop for call `nr` by the task `t` of `p`.
fn call(p: &Arc<ProcInfo>, t: Task, nr: u64, a: [u64; 6]) -> i64 {
    by(t, || l::replace::call(&mut thread::begin(&p.lp).expect("asked to end"), p, frame(), nr, a))
}
/// The child that was made last, and its task.
fn child() -> (Arc<ProcInfo>, Task) {
    let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().expect("no child was made");
    let c = proc::snapshot().into_iter().find(|i| i.pml4 == cr3).unwrap();
    (c, Task { id, cr3, kill: Arc::into_raw(kill), own: true })
}
/// The place of `va` as the processor finds it from `cr3`, for a write when `w`.
fn seen(cr3: u64, va: u64, w: bool) -> Option<*mut u64> {
    let mut t = cr3;
    for s in [39, 30, 21, 12] {
        let e = unsafe { *((t & 0x000F_FFFF_FFFF_F000) as *const u64).add((va >> s & 511) as usize) };
        if e & 5 != 5 || w && e & 2 == 0 { return None }
        t = e;
    }
    Some(((t & 0x000F_FFFF_FFFF_F000) + (va & 4095)) as *mut u64)
}
/// Ring 3 of the task `t` writes `x` at `va`, and faults as often as it must.
fn put(t: Task, va: u64, x: u64) {
    for _ in 0..4 {
        if let Some(a) = seen(t.cr3, va, true) { return unsafe { *a = x } }
        assert!(by(t, || vm::fault(va, 6 | seen(t.cr3, va, false).is_some() as u64)), "the program ends at {va:#x}");
    }
    panic!("no way to {va:#x}")
}
fn get(t: Task, va: u64) -> u64 {
    for _ in 0..4 {
        if let Some(a) = seen(t.cr3, va, false) { return unsafe { *a } }
        assert!(by(t, || vm::fault(va, 4)), "the program ends at {va:#x}");
    }
    panic!("no way to {va:#x}")
}
/// The task `t` of `p` ends by `exit`.
fn leaves(p: &Arc<ProcInfo>, t: Task) { on_stack(t, exit_call, p.pid as u64) }
fn vfork(p: &Arc<ProcInfo>, t: Task) -> (Arc<ProcInfo>, Task) {
    assert_eq!(call(p, t, 56, [VFORK, 0, 0, 0, 0, 0]), RETRY, "the parent goes on at once");
    child()
}

fn two_end(asks: u32) {
    boot(1024);
    let shell = new("shell");
    let p = mk("p", shell.pid, AddrSpace::new().unwrap(), Some(&shell)).unwrap();
    proc::starts(&p);
    let v = map(&p, 1024 * MB, true) as u64;
    (0..200 * 256).for_each(|k| assert!(touch(&p, v + k * PAGE)));
    let q = mk("q", shell.pid, AddrSpace::new().unwrap(), Some(&shell)).unwrap();
    proc::starts(&q);
    let t = task(&p);
    let (c, ct) = vfork(&p, t);
    let (was, at) = (ended(), map(&q, 1024 * MB, true) as u64);
    let mut n = 0;
    // q has less than they; the page that is lacking is q's, or the child's own.
    while usermem::room_linux() > 0 && n < 150 * 256 { assert!(touch(&q, at + n * PAGE)); n += 1 }
    full(0);
    let t0 = NOW.load(SeqCst);
    match asks {
        0 => assert!(touch(&q, at + n * PAGE), "q ended for it"),
        1 => assert!(!by(Task { own: false, ..ct }, || vm::fault(v + 300 * MB, 6))),
        _ => { p.kill.request(); p.mark(1); others(); assert!(touch(&q, at + n * PAGE)) } // its maker was ended by hand before
    }
    assert!(!asked(&q) && !asked(&shell));
    assert!(c.is_ending() && p.is_ending(), "asks={asks}: {} {}", c.is_ending(), p.is_ending());
    assert!(ended() - was <= 2);
    assert!(asks == 2 || p.oom.load(SeqCst) == c.oom.load(SeqCst), "it took two choices");
    assert!(NOW.load(SeqCst) - t0 < 5_000, "somebody waited {} ms for memory that could not come", NOW.load(SeqCst) - t0);
    others(); others();
    assert!(p.freed.load(SeqCst) && c.freed.load(SeqCst), "it did not come back");
    end_all();
}

tests! {
    /// The memory is one, both ways and for pages that come later, and the thread is held; from the `execve` on each has its own.
    v01_one_memory_until_the_execve {
        boot(1024);
        for how in 0..3 {
            let (p, path) = caller("p");
            let t = task(&p);
            put(t, path + 8 * PAGE, 1);
            let had = used();
            let args = path + 512;
            for (k, x) in [VFORK, 0, 0, 0, 17, 0, 0, 0].iter().enumerate() { p.store(args + 8 * k as u64, &x.to_le_bytes()) }
            let (nr, a) = [(56, [VFORK, 0, 0, 0, 0, 0]), (58, [0; 6]), (435, [args, 64, 0, 0, 0, 0])][how];
            assert_eq!(call(&p, t, nr, a), RETRY);
            let (c, ct) = child();
            assert_eq!(used(), had + 1, "a table, no page and no copy of one");
            // Ring 3 of the child, on a page that is there and on one that is not.
            assert_eq!(get(ct, path + 8 * PAGE), 1);
            put(ct, path + 8 * PAGE, 2);
            put(ct, path + 9 * PAGE, 3);
            assert_eq!((get(t, path + 8 * PAGE), get(t, path + 9 * PAGE)), (2, 3));
            // What the kernel does for it: a map, far from the others.
            let far = by(ct, || l::loan::with(&c, &mut c.lp.lock(), |q| vm::mmap(q, 0, 2 * MB, 3, 0x22, u64::MAX, 0))) as u64;
            put(ct, far, 4);
            assert_eq!(get(t, far), 4);
            assert_eq!((c.books.pages.load(SeqCst), c.books.tables.load(SeqCst)), (0, 1), "it is on its maker's books");
            books_are_right(true);
            assert_eq!(call(&p, t, nr, a), RETRY, "still held");
            // The program is not there: the child says so in the memory, and tries another.
            let no = path + 256;
            p.store(no, b"/bin/none\0");
            assert_eq!(call(&c, ct, 59, [no, 0, 0, 0, 0, 0]), -2);
            assert_eq!(call(&p, t, nr, a), RETRY);
            assert_eq!(call(&c, ct, 59, [path, 0, 0, 0, 0, 0]), 0);
            assert_eq!(call(&p, t, nr, a), c.pid as i64);
            assert_eq!((get(t, path + 8 * PAGE), get(t, far)), (2, 4));
            assert!(seen(c.pml4, path + 8 * PAGE, false).is_none() && seen(c.pml4, far, false).is_none(), "the new program sees the old memory");
            let v = map(&c, MB, true) as u64;
            put(ct, v, 9);
            assert!(get(t, path) != 9 && !p.lends());
            books_are_right(true);
            leaves(&c, ct);
            others();
            assert_eq!(get(t, path + 8 * PAGE), 2);
            assert_eq!(proc::child(&p, c.pid as i64), (true, Some((c.pid, 0))));
            end_all();
            assert_eq!(used(), 0);
        }
    }

    /// The child ends without an `execve`, by its own `exit`, by a `kill` or by a fault: its maker goes on, with its memory whole and what the child left in it.
    v02_a_child_that_ends_lets_go {
        boot(1024);
        for how in 0..3 {
            let (p, path) = caller("p");
            let t = task(&p);
            let (c, ct) = vfork(&p, t);
            put(ct, path + 64, 2);
            match how {
                0 => leaves(&c, ct),
                1 => assert_eq!(by(t, || proc::kill(&p, c.pid as i64, 9)), 0),
                _ => { by(ct, || { c.finish(11); thread::fault_current(&c) }); unsafe { (*ct.kill).request() } }
            }
            others();
            assert_eq!(call(&p, t, 56, [0; 6]), c.pid as i64);
            assert!(c.freed.load(SeqCst) && !p.is_ending());
            assert_eq!(get(t, path + 64), 2);
            put(t, path + 5 * PAGE, 5);
            assert_eq!(proc::child(&p, -1).1, Some((c.pid, [0, 9, 11][how])));
            end_all();
            assert_eq!(used(), 0);
        }
    }

    /// The held program is ended: its thread goes at once, its memory when the child has no use for it any more.
    v03_the_memory_stays_while_the_child_runs_in_it {
        boot(1024);
        for execs in [true, false] {
            let (p, path) = caller("p");
            let t = task(&p);
            put(t, path + 8 * PAGE, 1);
            let (c, ct) = vfork(&p, t);
            p.killsig.store(9, SeqCst);
            p.end(None);
            others(); others();
            assert!(p.gone() && !p.is_live() && !p.freed.load(SeqCst), "it went from under the child");
            put(ct, path + 9 * PAGE, 7);
            assert_eq!((get(ct, path + 8 * PAGE), get(ct, path + 9 * PAGE)), (1, 7));
            if execs { assert_eq!(call(&c, ct, 59, [path, 0, 0, 0, 0, 0]), 0) } else { leaves(&c, ct) }
            others();
            assert!(p.freed.load(SeqCst) && c.freed.load(SeqCst) != execs);
            end_all();
            assert_eq!(used(), 0);
        }
    }

    /// Only the thread that called is held; the others go on in the same memory, and may not take it from under the child by an `execve`.
    v04_the_other_threads_go_on {
        boot(1024);
        let (p, path) = caller("p");
        let o = thread(&p);
        let (c, ct) = vfork(&p, task(&p));
        put(o, path + 4 * PAGE, 4);
        let far = by(o, || vm::mmap(&mut p.lp.lock(), 0, 2 * MB, 3, 0x22, u64::MAX, 0)) as u64;
        put(o, far, 6);
        assert_eq!((get(ct, path + 4 * PAGE), get(ct, far)), (4, 6));
        // They wake each other.
        let w = path + 640;
        assert_eq!(call(&p, o, 202, [w, 128, 0, 0, 0, 0]), RETRY);
        assert_eq!(call(&c, ct, 202, [w, 129, 1, 0, 0, 0]), 1);
        assert_eq!(call(&p, o, 202, [w, 128, 0, 0, 0, 0]), 0);
        // `execve` by the other: the held thread ends, the memory waits for the child.
        assert_eq!(call(&p, o, 59, [path, 0, 0, 0, 0, 0]), RETRY);
        sched::tick();
        assert_eq!(call(&p, o, 59, [path, 0, 0, 0, 0, 0]), RETRY, "the memory went from under the child");
        assert_eq!(get(ct, far), 6);
        leaves(&c, ct);
        others();
        assert_eq!(call(&p, o, 59, [path, 0, 0, 0, 0, 0]), 0);
        assert!(seen(p.pml4, far, false).is_none());
    }

    /// A child of `vfork` that calls `vfork`, `fork` and starts a thread.
    v05_a_child_that_makes_children {
        boot(1024);
        let (p, path) = caller("p");
        let t = task(&p);
        let (c, ct) = vfork(&p, t);
        let (d, dt) = vfork(&c, ct);
        put(dt, path + 4 * PAGE, 4);
        assert_eq!((get(t, path + 4 * PAGE), get(ct, path + 4 * PAGE)), (4, 4));
        // The middle one ends: the last still runs in the first one's memory.
        c.end(None);
        others(); others();
        assert!(c.freed.load(SeqCst) && p.lends());
        assert_eq!(call(&p, t, 56, [0; 6]), c.pid as i64);
        put(dt, path + 5 * PAGE, 5);
        assert_eq!(get(t, path + 5 * PAGE), 5);
        // A plain fork of the borrower has a copy.
        let pid = call(&d, dt, 57, [0; 6]);
        let (f, ft) = child();
        assert_eq!(pid, f.pid as i64);
        put(ft, path + 5 * PAGE, 55);
        assert_eq!((get(t, path + 5 * PAGE), get(dt, path + 5 * PAGE), get(ft, path + 5 * PAGE)), (5, 5, 55));
        put(t, path + 5 * PAGE, 6);
        assert_eq!((get(dt, path + 5 * PAGE), get(ft, path + 5 * PAGE)), (6, 55));
        books_are_right(true);
    }

    /// Memory is full, and the two hold the most: it is counted once, both end together, and it comes back. The page is another program's.
    v06_the_two_end_as_one { two_end(0) }
    /// The page is the child's.
    v06_when_the_child_asks { two_end(1) }
    /// Its maker was ended by hand before: the child alone holds the memory, and is chosen for it at once.
    v06_when_its_maker_has_ended { two_end(2) }

    /// A first program that holds little is spared, and its child of `vfork` is no copy that could end for it: that would give nothing.
    v07_a_borrower_is_never_the_smallest_way_out {
        boot(1024);
        let p = holding("p", 60);
        let q = mk("q", p.pid, AddrSpace::new().unwrap(), Some(&p)).unwrap();
        proc::starts(&q);
        let v = map(&q, 64 * MB, true) as u64;
        (0..40 * 256).for_each(|k| assert!(touch(&q, v + k * PAGE)));
        let (c, _) = vfork(&p, task(&p));
        full(0);
        touch(&q, v + 50 * MB);
        assert!(q.is_ending() && !p.is_ending() && !c.is_ending());
    }

    /// A signal does not take the thread out of its wait; a run that ends while a child is out gives everything back.
    v08_signals_and_the_end_of_the_run {
        boot(1024);
        let (p, path) = caller("p");
        let t = task(&p);
        p.store(path + 128, &0x4000u64.to_le_bytes());
        by(t, || assert_eq!(signal::sigaction(&mut p.lp.lock(), &p, [15, path + 128, 0, 8, 0, 0]), 0));
        let (c, _) = vfork(&p, t);
        assert!(signal::post(p.pid, 15));
        for nr in [56, 58, 435] { assert!(!by(t, || signal::interrupts(&p, nr))) }
        proc::end_run();
        others(); others();
        assert!(p.freed.load(SeqCst) && c.freed.load(SeqCst));
        assert_eq!(used(), 0);
    }

    /// `CLONE_VFORK` alone: a copy, and the parent waits.
    v09_held_with_a_copy {
        boot(1024);
        let (p, path) = caller("p");
        let t = task(&p);
        assert_eq!(call(&p, t, 56, [0x4011, 0, 0, 0, 0, 0]), RETRY);
        let (c, ct) = child();
        put(ct, path + 64, 2);
        assert!(get(t, path + 64) != 2);
        assert_eq!(call(&p, t, 56, [0x4011, 0, 0, 0, 0, 0]), RETRY);
        assert_eq!(call(&c, ct, 59, [path, 0, 0, 0, 0, 0]), 0);
        assert_eq!(call(&p, t, 56, [0x4011, 0, 0, 0, 0, 0]), c.pid as i64);
    }

    /// The parent has no page yet where the child takes its first: the upper table that is made for it is one for both.
    v10_the_first_page_is_the_childs {
        boot(1024);
        for store in [false, true] {
            let p = new("p");
            let t = task(&p);
            let v = map(&p, MB, true) as u64;
            let (c, ct) = vfork(&p, t);
            if store { c.store(v, &7u64.to_le_bytes()) } else { put(ct, v, 7) }
            assert_eq!((get(ct, v), get(t, v)), (7, 7));
            leaves(&c, ct);
            others();
            assert_eq!(get(t, v), 7);
            end_all();
        }
    }

    /// SR11124: its maker was killed long ago, and the child runs on in the memory. The child is chosen; while it has not left yet, whoever asks waits,
    /// and nobody else ends.
    v11_a_borrower_that_ends_brings_its_makers_memory {
        boot(1024);
        let shell = new("shell");
        let p = mk("p", shell.pid, AddrSpace::new().unwrap(), Some(&shell)).unwrap();
        proc::starts(&p);
        let v = map(&p, 1024 * MB, true) as u64;
        (0..250 * 256).for_each(|k| assert!(touch(&p, v + k * PAGE)));
        let kin = |n: &str| { let i = mk(n, shell.pid, AddrSpace::new().unwrap(), Some(&shell)).unwrap(); proc::starts(&i); i };
        let editor = kin("editor");
        let at = map(&editor, 300 * MB, true) as u64;
        (0..150 * 256).for_each(|k| assert!(touch(&editor, at + k * PAGE)));
        let (a, b) = (kin("a"), kin("b"));
        let (c, _) = vfork(&p, task(&p));
        p.kill.request(); p.mark(NOW.load(SeqCst));
        others(); others();
        assert!(!p.is_live() && !p.freed.load(SeqCst));
        NOW.fetch_add(32_000, SeqCst);
        full(0);
        let asks = |i: &Arc<ProcInfo>| as_task(i, || oom::again(&mut fs::diskwait::Wait::alone(), None));
        sched::IN_A_CALL.store(Arc::as_ptr(&c.kill) as u64, SeqCst);
        assert!(asks(&a) && c.is_ending());
        for _ in 0..20 { assert!(asks(&b) && asks(&a), "one ended for memory that is on its way") }
        // It leaves. Its loan is back; somebody looks at its maker just then, whose memory goes a little later: who asks waits for that.
        sched::IN_A_CALL.store(0, SeqCst);
        sched::tick();
        let looks = p.lp.lock();
        proc::gc();
        assert!(!p.lends() && !p.freed.load(SeqCst));
        assert!(asks(&b));
        drop(looks);
        assert!(!a.is_ending() && !b.is_ending() && !editor.is_ending(), "one ended for memory that is just coming back");
        others(); others();
        assert!(p.freed.load(SeqCst) && c.freed.load(SeqCst));
    }

    /// SR11125: the child is killed after it has waited 30 s for its maker's lock with its own taken: nobody gives that one back any more. The loan
    /// comes back all the same: its maker goes on.
    v12_a_child_that_dies_with_its_lock_lets_go {
        boot(1024);
        let (p, path) = caller("p");
        let t = task(&p);
        put(t, path + 8 * PAGE, 1);
        let (c, _) = vfork(&p, t);
        std::mem::forget(c.lp.lock());
        c.killsig.store(9, SeqCst);
        c.end(None);
        for _ in 0..4 { others() }
        assert!(c.gone() && !c.is_live());
        assert_eq!(call(&p, t, 56, [0; 6]), c.pid as i64, "its maker is held for ever");
        assert!(!p.lends());
        assert_eq!(get(t, path + 8 * PAGE), 1);
        assert_eq!(proc::child(&p, -1).1, Some((c.pid, 9)));
        exits(&p);
        others(); others();
        assert!(p.freed.load(SeqCst), "its maker's memory never comes back");
    }
    /// Two such children that ended for want of memory, at two times. Their makers' memory is back and nothing of it is awaited: that is not
    /// two choices that came to nothing, and the next shortage ends who holds the memory, not who asks.
    v13_two_that_died_with_their_locks_are_no_failed_choices {
        boot(1024);
        let shell = holding("shell", 2);
        for _ in 0..2 {
            let (p, _) = caller("p");
            let t = task(&p);
            let (c, _) = vfork(&p, t);
            std::mem::forget(c.lp.lock());
            let now = NOW.fetch_add(5, SeqCst);
            assert!(c.mark(now));
            c.oom.store(now, SeqCst);
            c.killsig.store(9, SeqCst);
            c.end(None);
            for _ in 0..4 { others() }
            assert!(c.gone() && !c.is_live() && !p.lends());
            exits(&p);
            others(); others();
            assert!(p.freed.load(SeqCst));
        }
        NOW.fetch_add(40_000, SeqCst);
        assert!(!oom::all_coming(&proc::snapshot(), NOW.load(SeqCst)).over, "they count for ever");
        let hog = new("hog");
        let at = fill(&hog);
        full(0);
        let v = map(&shell, MB, true) as u64;
        assert!(touch(&shell, v), "the shell ended for its page");
        assert!(hog.is_ending() && !shell.is_ending(), "hog at {at:#x}");
    }
    /// The loop of the `linux` verb sweeps with interrupts open: the timer may let a call's sweep in at any place. Whoever has ended gives its memory
    /// back once, and what goes by the address of its top table is the next program's from then on. With a child of `vfork` and without.
    v14_two_sweeps_give_back_once {
        boot(1024);
        static Q: std::sync::Mutex<Vec<Arc<ProcInfo>>> = std::sync::Mutex::new(Vec::new());
        fn second() {
            proc::gc();
            for _ in 0..4 {
                let q = new("next");
                l::fs_tab_set(q.pml4, 77);
                Q.lock().unwrap().push(q);
            }
        }
        for lent in [false, true] {
            let mut n = 0;
            for skip in 0..100 {
                let (p, _) = caller("p");
                let c = if lent { vfork(&p, task(&p)).0 } else { p.clone() };
                let now = NOW.fetch_add(5, SeqCst);
                assert!(c.mark(now));
                c.oom.store(now, SeqCst);
                c.end(None);
                sched::tick();
                said();
                let (a, b) = (Arc::as_ptr(&c) as usize, Arc::as_ptr(&c.lp) as usize);
                *AT.lock().unwrap() = Some(([(a, a + size_of::<ProcInfo>()), (b, b + 8)], skip, second));
                proc::gc();
                let over = AT.lock().unwrap().take().is_some();
                others();
                assert!(c.freed.load(SeqCst), "lent={lent} {skip}: it is not given back");
                let s = said();
                assert_eq!(s.matches("gave back").count(), 1, "lent={lent} {skip}: {s}");
                for q in Q.lock().unwrap().drain(..) {
                    assert_eq!(l::fs_tab_get(q.pml4), Some(77), "lent={lent} {skip}: the next program's registers are gone");
                    exits(&q);
                }
                if lent { exits(&p) }
                others(); others();
                if over { break }
                n += 1;
            }
            println!("   lent={lent}: let in at {n} places");
            assert!(n > 3);
        }
    }
    /// Ctrl-C asks the task of the `linux` verb to end. It is kept to the end of the run, but not when the kernel's heap had no place for that: then it
    /// may be ended at any tick, and a program it was sweeping would stay half given back. So it sweeps with interrupts masked.
    v15_who_can_be_ended_does_not_sweep_open {
        boot(1024);
        static OPEN: AtomicU64 = AtomicU64::new(0);
        static SEEN: AtomicU64 = AtomicU64::new(0);
        fn look() {
            SEEN.fetch_add(1, SeqCst);
            OPEN.fetch_add((MASKED.load(SeqCst) == 0) as u64, SeqCst);
        }
        let verb = new("verb"); // whoever the task is that sweeps
        for keeps in [true, false] {
            crate::drivers::block::KEEPS.store(keeps, SeqCst);
            OPEN.store(0, SeqCst);
            for left in [false, true] {
                let p = new("p");
                p.end(None);
                sched::tick();
                if left {
                    proc::left_add(&p, 0);
                    l::proc::reset_session();
                }
                let b = Arc::as_ptr(&p.lp) as usize;
                *AT.lock().unwrap() = Some(([(b, b + 8), (b, b)], 0, look));
                as_task(&verb, || if left { proc::left_settle(); } else { proc::gc() });
                assert!(AT.lock().unwrap().take().is_none(), "left={left}: nobody took its lock");
                assert!(p.freed.load(SeqCst), "left={left}");
            }
            println!("   keeps={keeps}: open at {} of the looks", OPEN.load(SeqCst));
            assert_eq!(OPEN.load(SeqCst), if keeps { 2 } else { 0 }, "keeps={keeps}: it can be ended in the middle, or masks without need");
        }
        crate::drivers::block::KEEPS.store(true, SeqCst);
        assert_eq!(SEEN.load(SeqCst), 4);
    }
}
