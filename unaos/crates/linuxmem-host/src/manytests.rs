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
}
