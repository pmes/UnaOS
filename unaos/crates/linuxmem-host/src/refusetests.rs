// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The kernel heap has nothing at each place where a program, a thread or an address space is made (SR11150): the caller gets an errno, and
//! nothing is left half made.

use super::proctests::{by, caller, frame, pass, thread};
use super::*;
use l::{fpu, loan::VFORK, sys::RETRY};

/// What a refusal must leave as it was: the frames, the programs, the places for x87/SSE state.
fn there() -> (u64, usize, usize, usize) { (used(), frames::free_bytes() as usize, proc::snapshot().len(), fpu::HELD.lock().unwrap().len()) }

/// `p` makes a child by call `nr` with a heap that answers 0, 1, 2 … allocations, until it is made: the child's number, and how often not.
fn made(p: &Arc<ProcInfo>, nr: u64, a: [u64; 6]) -> (i64, usize) {
    let (t, k) = (task(p), frame());
    sched::DRY_AFTER.store(true, SeqCst);
    for n in 0.. {
        let was = there();
        let r = by(t, || { let mut lp = p.lp.lock(); after(n, || l::replace::call(&mut lp, p, k, nr, a)) });
        if r > 0 || r == RETRY { return (r, n) }
        assert!(r == -11 || r == -12, "{n}: {r}");
        assert_eq!(there(), was, "refused at {n}: something is left of it");
        assert!(!p.lends(), "refused at {n}: a loan is left");
    }
    unreachable!()
}

/// `p` with files, a folder and a person.
fn whole(name: &str) -> Arc<ProcInfo> {
    let (p, _) = caller(name);
    let mut lp = p.lp.lock();
    let d = fd::Desc::new(fd::Kind::Console, 0);
    lp.fds = (0..3).map(|_| Some(fd::FdEnt { d: d.clone(), cloexec: false })).collect();
    lp.asp.vm.who = "a".into();
    drop(lp);
    p
}

tests! {
    h01_a_fork_is_refused_at_every_place {
        boot(1024);
        let p = whole("p");
        let (c, n) = made(&p, 57, [0; 6]);
        println!("   fork: refused at {n} places");
        let c = proc::snapshot().into_iter().find(|i| i.pid as i64 == c).unwrap();
        assert!(n >= 10 && c.lp.lock().fds.len() == 3 && c.lp.lock().asp.vm.who == "a" && c.owner == "a");
    }

    /// The place in the list of who waits is there before the child is: once it runs, nothing is refused any more.
    h02_a_vfork_is_refused_at_every_place {
        boot(1024);
        let p = whole("p");
        let (r, n) = made(&p, 56, [VFORK, 0, 0, 0, 0, 0]);
        println!("   vfork: refused at {n} places");
        assert!(r == RETRY && p.lends(), "{r}: the maker is not held");
        let c = proc::snapshot().into_iter().find(|i| i.made_by(&p)).unwrap();
        exits(&c);
        others(); others();
        assert_eq!(by(task(&p), || l::replace::call(&mut p.lp.lock(), &p, frame(), 56, [VFORK, 0, 0, 0, 0, 0])), c.pid as i64);
    }

    /// More refusals than there are numbers for address spaces: none is lost.
    h03_an_address_space_is_refused_at_every_place {
        boot(1024);
        drop(AddrSpace::new().map(|mut a| a.free_frames())); // what is made once
        let mut places = 0;
        for n in 0.. {
            let was = there();
            if let Some(mut a) = after(n, || AddrSpace::new()) { a.free_frames(); break }
            places += 1;
            assert_eq!(there(), was, "{n}");
            for _ in 0..2 * l::who::MOST { assert!(after(n, || AddrSpace::new()).is_none()) }
        }
        assert!(places >= 1);
        AddrSpace::new().expect("the numbers are used up").free_frames();
    }

    h04_a_record_is_refused_and_its_space_comes_back {
        boot(1024);
        let was = there();
        let mut asp = AddrSpace::new().unwrap();
        for n in 0.. {
            let kill = Arc::new(sched::KillSwitch::new());
            let (exe, principal, cwd) = ("job".to_string(), "a".to_string(), "/".to_string());
            let r = after(n, || proc::make_info(7, 1, 1, asp, kill, |asp| LinuxProc {
                asp, brk: BRK_BASE, brk_mapped: BRK_BASE, mmap_next: MMAP_BASE, fds: vec![], fs_base: 0, cwd, umask: 0,
                sleep_until: None, exe, principal, exe_obj: None,
            }));
            match r {
                Ok(i) => { assert!(n == 4, "{n} places"); i.give_back(&mut i.lp.lock()); break }
                Err(a) => asp = a,
            }
        }
        assert_eq!(there(), was);
    }

    /// `execve`: what it has found has no place. The old program runs on.
    h05_execve_is_refused_while_there_is_a_way_back {
        boot(1024);
        let (p, path) = caller("p");
        let was = there();
        assert_eq!(without::<l::replace::New, _>(false, || pass(&p, path, frame())), -12);
        assert!(there() == was && !p.is_ending() && p.lp.lock().asp.is_mapped(path));
        assert_eq!(pass(&p, path, frame()), 0);
    }

    /// `execve` by a second thread: the record it has as the first one is made while there is a way back, and is not asked for after it.
    h06_a_thread_that_becomes_the_first_has_its_record_before {
        boot(1024);
        let (p, path) = caller("p");
        let (u, k) = (thread(&p), frame());
        let go = |dry: bool| {
            let f = || by(u, || l::replace::call(&mut p.lp.lock(), &p, k, 59, [path, 0, 0, 0, 0, 0]));
            if dry { without::<thread::Thr, _>(true, f) } else { f() }
        };
        assert_eq!(go(true), -12);
        assert!(!p.is_ending() && !asked(&p) && p.lp.lock().asp.is_mapped(path), "the old program is gone");
        assert_eq!(go(false), RETRY);
        sched::tick();
        assert_eq!(go(true), 0, "the new program has no first thread");
        assert_eq!(by(u, || thread::gettid(&p)), p.pid as i64);
    }

    /// The number of a thread that is not made is not in the program's memory, where a C library would take its stack for one in use (SR11158).
    h07_a_thread_that_is_refused_has_left_no_number {
        boot(1024);
        const WORDS: u64 = 0x10_0000 | 0x100_0000 | 0x20_0000; // the parent's, the child's, and that the end of it is told there
        let p = whole("p");
        let v = map(&p, 3 * PAGE, true) as u64;
        let (a, b) = (v + 8, v + PAGE + 8);
        let read = |va: u64| { let mut w = [0u8; 4]; assert!(p.lp.lock().asp.copy_in(va, &mut w)); u32::from_le_bytes(w) };
        for va in [a, b] { p.store(va, &77u32.to_le_bytes()) }
        let k = frame();
        for n in 0..100 {
            let r = as_task(&p, || { let mut lp = p.lp.lock(); after(n, || thread::clone_thread(&mut lp, &p, k, 0x10f00 | WORDS, 0x1000, a, b, 0, [0; 6])) });
            if r > 0 {
                println!("   a thread: refused at {n} places");
                assert!(n >= 5 && read(a) == r as u32 && read(b) == r as u32);
                return;
            }
            assert_eq!((r, read(a), read(b)), (-11, 77, 77), "refused at {n}");
        }
        panic!("never made");
    }
}
