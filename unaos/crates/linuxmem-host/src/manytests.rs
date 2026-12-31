// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Many programs and many threads at once (SR11120), and who a program is after a second thread's `execve` (SR11122, SR11123).

use super::proctests::{by, caller, frame, pass, thread};
use super::*;
use l::{signal, sys::RETRY};

/// One thread more of `p`, or the errno.
fn more(p: &Arc<ProcInfo>) -> Result<Task, i64> { more_by(p, task(p)) }
/// The same, made by the task `t` of it.
fn more_by(p: &Arc<ProcInfo>, t: Task) -> Result<Task, i64> {
    let r = by(t, || thread::clone_thread(&mut p.lp.lock(), p, frame(), 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
    if r <= 0 { return Err(r) }
    let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
    Ok(Task { id, cr3, kill: Arc::into_raw(kill), own: true })
}

tests! {
    /// SR11120: a terminal, an editor and a build are more than 16 programs, and a build of 16 jobs more than 64 threads.
    g01_two_hundred_programs_live_at_once {
        boot(1024);
        let shell = new("shell");
        let v: Vec<_> = (0..200).map_while(|_| fork(&shell, "job")).collect();
        assert_eq!(v.len(), 200, "so many programs live at once");
    }

    g02_a_thousand_threads_live_at_once {
        boot(1024);
        let (a, b) = (new("a"), new("b"));
        let v: Vec<_> = (0..1024).map_while(|k| more(if k % 2 == 0 { &a } else { &b }).ok()).collect();
        assert_eq!(v.len(), 1024, "so many threads live at once");
        // Each is who it is: its number is its own.
        let ids: std::collections::BTreeSet<i64> = v.iter().enumerate().map(|(k, t)| { let p = if k % 2 == 0 { &a } else { &b }; by(*t, || thread::gettid(p)) }).collect();
        assert_eq!(ids.len(), 1024);
    }

    /// SR11122: the program that a second thread's `execve` starts has one thread, and that one's number is the program's.
    g03_after_execve_the_thread_is_the_program {
        boot(1024);
        let (p, path) = caller("p");
        let t = thread(&p);
        // It has a signal blocked, and one that was sent to it alone.
        let m = path + 128;
        p.store(m, &(1u64 << 9).to_le_bytes());
        by(t, || assert_eq!(signal::sigprocmask(&mut p.lp.lock(), &p, [0, m, 0, 8, 0, 0]), 0));
        let k = frame();
        let go = || by(t, || l::replace::call(&mut thread::begin(&p.lp).expect("asked to end"), &p, k, 59, [path, 0, 0, 0, 0, 0]));
        assert_eq!(go(), RETRY);
        sched::tick();
        assert_eq!(go(), 0);
        assert_eq!(by(t, || thread::gettid(&p)), p.pid as i64, "gettid is not getpid");
        let at = map(&p, MB, true) as u64;
        by(t, || assert_eq!(signal::sigprocmask(&mut p.lp.lock(), &p, [0, 0, at, 8, 0, 0]), 0));
        let mut b = [0; 8];
        assert!(p.lp.lock().asp.copy_in(at, &mut b));
        assert_eq!(u64::from_le_bytes(b), 1 << 9, "the mask did not stay");
        // It can have threads again, and it ends as any other.
        let u = more_by(&p, t).unwrap();
        assert_ne!(by(u, || thread::gettid(&p)), p.pid as i64);
        assert!(by(t, || !thread::on_exit(&p, false)), "a thread is left");
        assert!(by(u, || thread::on_exit(&p, false)), "it was the last");
    }

    /// SR11123: the line that `execve` writes every 10 s names whom it waits for, and what that one is in.
    g04_the_wait_of_execve_names_its_cause {
        boot(1024);
        let (p, path) = caller("p");
        let (a, _b) = (thread(&p), thread(&p));
        let (ta, tb) = (by(a, || thread::gettid(&p)), by(_b, || thread::gettid(&p)));
        by(a, || thread::enter(&p, 202));
        let k = frame();
        assert_eq!(pass(&p, path, k), RETRY);
        NOW.fetch_add(10_001, SeqCst);
        LISTEN.store(true, SeqCst);
        assert_eq!(pass(&p, path, k), RETRY);
        let s = SERIAL.lock().unwrap().concat();
        println!("   {s}");
        assert!(s.contains(&format!("thread {ta} ")) && s.contains("call=202") && s.contains("in_ms=10001"));
        assert!(s.contains(&format!("thread {tb} ")) && s.contains("its own code"));
    }

    g05_the_wait_of_execve_names_the_child_of_vfork {
        boot(1024);
        let (p, path) = caller("p");
        let t = thread(&p);
        assert_eq!(by(t, || l::replace::call(&mut thread::begin(&p.lp).unwrap(), &p, frame(), 56, [0x4111, 0, 0, 0, 0, 0])), RETRY);
        let c = proc::snapshot().into_iter().find(|i| i.pid != p.pid).unwrap();
        let k = frame();
        assert_eq!(pass(&p, path, k), RETRY);
        sched::tick();
        NOW.fetch_add(10_001, SeqCst);
        LISTEN.store(true, SeqCst);
        assert_eq!(pass(&p, path, k), RETRY);
        let s = SERIAL.lock().unwrap().concat();
        println!("   {s}");
        assert!(s.contains(&format!("child {} ", c.pid)), "it does not say that a child has its memory");
    }

    /// SR11121: a thousand programs, each with pages of its own and with some it shares with its maker. One more is refused, and with it nobody ends.
    /// What each look at all of them costs is printed, on this machine.
    g06_a_thousand_programs_and_what_a_look_costs {
        boot(4096);
        let shell = new("shell");
        let v = map(&shell, 4 * MB, true) as u64;
        (0..64).for_each(|k| assert!(touch(&shell, v + k * PAGE)));
        let mut jobs: Vec<Arc<ProcInfo>> = vec![];
        while let Some(j) = fork(if jobs.len() % 8 == 0 { &shell } else { jobs.last().unwrap() }, "job") {
            assert!(touch(&j, v + (jobs.len() as u64 % 64) * PAGE));
            jobs.push(j);
        }
        println!("   {} live", jobs.len() + 1);
        assert_eq!(jobs.len() + 1, proc::MAX_PROCS);
        assert_eq!(ended(), 0);
        let t = |what: &str, n: u32, f: &mut dyn FnMut()| { let t = std::time::Instant::now(); (0..n).for_each(|_| f()); println!("   {what}: {:?}", t.elapsed() / n) };
        let last = jobs.last().unwrap().clone();
        t("the sweep, each turn of a call that waits", 200, &mut || proc::gc());
        t("who runs here", 200, &mut || as_task(&last, || { proc::cur_info().unwrap(); }));
        t("a look for an ended child", 200, &mut || { proc::child(&shell, -1); });
        t("a snapshot", 200, &mut || { proc::snapshot(); });
        t("is memory coming", 50, &mut || { oom::all_coming(&proc::snapshot(), NOW.load(SeqCst)); });
        full(0);
        let all = proc::snapshot();
        let (on, mut got) = ((0..all.len()).collect::<l::who::Who>(), l::who::Who::NONE);
        t("who ends", 5, &mut || got = l::choice::pick(&all, on, l::who::Who::NONE).0);
        assert!(!got.is_empty());
        // One goes, and there is room for one again.
        exits(&last);
        others(); others();
    }

    /// SR11120: a program that makes threads until the heap says no is told so, and leaves room for others.
    g07_the_heap_says_when_there_are_too_many_threads {
        boot(1024);
        let (a, b) = (new("a"), new("b"));
        for _ in 0..64 { more(&a).unwrap(); }
        crate::allocator::FREE.store(90 << 20, SeqCst);
        assert_eq!(more(&a).err(), Some(-11), "one with many leaves room");
        assert!(more(&b).is_ok(), "one with few has it");
        crate::allocator::FREE.store(20 << 20, SeqCst);
        assert_eq!(more(&b).err(), Some(-11));
        assert!(!a.is_ending() && !b.is_ending() && ended() == 0);
    }

    /// The walks over all threads at a thousand and more, on this machine.
    g08_what_a_look_costs_among_a_thousand_threads {
        boot(1024);
        let (a, b) = (new("a"), new("b"));
        let v: Vec<_> = (0..1024).map(|_| more(&a).unwrap()).collect();
        let t = |what: &str, n: u32, f: &mut dyn FnMut()| { let t = std::time::Instant::now(); (0..n).for_each(|_| f()); println!("   {what}: {:?}", t.elapsed() / n) };
        t("who am I", 1000, &mut || { by(v[1000], || thread::gettid(&a)); });
        t("the sweep", 200, &mut || proc::gc());
        t("one thread more", 100, &mut || { more(&b).unwrap(); });
        a.end(None);
        t("the sweep, when they have been asked to end", 1, &mut || proc::gc());
        others(); others();
        assert!(a.freed.load(SeqCst));
    }
    /// The heap has nothing at all, past every floor: a program that would join is refused, nobody is lost, and it can join later.
    g09_a_program_is_refused_when_the_heap_is_empty {
        boot(1024);
        let shell = new("shell");
        // At every size of the table: where it grows is its own affair.
        for k in 0..40 {
            let i = proc::make_info(proc::new_pid(), shell.pid, 1, AddrSpace::new().unwrap(), Arc::new(sched::KillSwitch::new()), |asp| LinuxProc {
                asp, brk: BRK_BASE, brk_mapped: BRK_BASE, mmap_next: MMAP_BASE, fds: vec![], fs_base: 0, cwd: "/".into(), umask: 0,
                sleep_until: None, exe: "job".into(), principal: "a".into(), exe_obj: None,
            }).ok().unwrap();
            let n = proc::snapshot().len();
            for left in 0.. {
                let joined = after(left, || proc::register(&i, Some(&shell)));
                if joined { break }
                assert!(proc::snapshot().len() == n, "{k} {left}");
                assert!(as_task(&i, || proc::cur_info()).is_none(), "{k} {left}: half of it is there");
            }
            assert_eq!(as_task(&i, || proc::cur_info()).unwrap().pid, i.pid);
        }
    }

    g10_signals_are_refused_when_the_heap_is_empty {
        boot(1024);
        for k in 0..20 {
            let p = new("p");
            let at = map(&p, MB, true) as u64;
            p.store(at, &[1; 32]);
            let set = |a: [u64; 6]| by(task(&p), || signal::sigaction(&mut p.lp.lock(), &p, a));
            let mask = |a: [u64; 6]| by(task(&p), || signal::sigprocmask(&mut p.lp.lock(), &p, a));
            DRY.store(true, SeqCst);
            let r = (set([10, at, 0, 8, 0, 0]), mask([0, at, 0, 8, 0, 0]));
            DRY.store(false, SeqCst);
            assert_eq!(r, (-12, -12), "{k}");
            assert_eq!((set([10, at, 0, 8, 0, 0]), mask([0, at, 0, 8, 0, 0])), (0, 0));
            DRY.store(true, SeqCst);
            // A signal to a thread that has no record yet is not lost: the program has it.
            let taken = signal::post_to(p.pid, Some(999_999), 10);
            DRY.store(false, SeqCst);
            assert!(taken);
        }
    }

    g11_a_futex_is_refused_when_the_heap_is_empty {
        boot(1024);
        let p = new("p");
        let at = map(&p, MB, true) as u64;
        p.store(at, &0u32.to_le_bytes());
        let wait = || by(task(&p), || thread::futex(&mut p.lp.lock(), &p, [at, 0, 0, 0, 0, 0]));
        DRY.store(true, SeqCst);
        let r = wait();
        DRY.store(false, SeqCst);
        assert_eq!(r, -11, "it looks at the word again");
        assert_eq!(wait(), RETRY);
    }

    /// The same for a thread, at each thing that is asked of the heap for it: it is not made, and leaves nothing.
    g12_a_thread_is_refused_when_the_heap_is_empty {
        boot(1024);
        for old in [0, 1, 3, 4, 7, 11, 100] {
            let p = new("p");
            for _ in 0..old { more(&p).unwrap(); }
            let (t, k) = (task(&p), frame());
            let mut refused = 0;
            let made = loop {
                let r = by(t, || { let mut lp = p.lp.lock(); after(refused, || thread::clone_thread(&mut lp, &p, k, 0x10f00, 0x1000, 0, 0, 0, [0; 6])) });
                if r > 0 { break r }
                assert_eq!(r, -11);
                refused += 1;
            };
            println!("   {old} threads: refused at {refused} places");
            let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
            let u = Task { id, cr3, kill: Arc::into_raw(kill), own: true };
            assert_eq!(by(u, || thread::gettid(&p)), made);
            p.end(None);
            others(); others();
            assert!(p.freed.load(SeqCst), "one that was never started is waited for");
        }
    }
}
