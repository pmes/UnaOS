// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The kernel heap has nothing at each place where a program, a thread or an address space is made (SR11150): the caller gets an errno, and
//! nothing is left half made.

use super::proctests::{by, caller, frame, pass, thread};
use super::*;
use l::{fpu, loan::VFORK, sys::RETRY};

/// What a refusal must leave as it was: the frames, the programs, the places for x87/SSE state.
fn there() -> (u64, usize, usize, usize) { (used(), frames::free_bytes() as usize, proc::snapshot().len(), fpu::HELD.lock().unwrap().len()) }

/// More places than any of these ways has: a test that gets here does not end.
const PLACES: usize = 100;

/// A program makes a child by call `nr` with a heap that answers 0, 1, 2 … allocations, until it is made: the program, the child's number, and how often
/// not. Another program each time: what one was refused may have left it room that it asks for only once, and that place would hide the next.
fn made(nr: u64, a: [u64; 6]) -> (Arc<ProcInfo>, i64, usize) {
    sched::DRY_AFTER.store(true, SeqCst);
    for n in 0..PLACES {
        let p = &whole("p");
        let (t, k) = (task(p), frame());
        let was = there();
        let r = by(t, || { let mut lp = p.lp.lock(); after(n, || l::replace::call(&mut lp, p, k, nr, a)) });
        if r > 0 || r == RETRY { return (p.clone(), r, n) }
        assert!(r == -11 || r == -12, "{n}: {r}");
        assert_eq!(there(), was, "refused at {n}: something is left of it");
        assert!(!p.lends(), "refused at {n}: a loan is left");
    }
    panic!("call {nr} is refused with room for {PLACES}")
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
        let (_, c, n) = made(57, [0; 6]);
        println!("   fork: refused at {n} places");
        let c = proc::snapshot().into_iter().find(|i| i.pid as i64 == c).unwrap();
        assert!(n >= 14 && c.lp.lock().fds.len() == 3 && c.lp.lock().asp.vm.who == "a" && c.owner == "a");
    }

    /// The place in the list of who waits is there before the child is: once it runs, nothing is refused any more.
    h02_a_vfork_is_refused_at_every_place {
        boot(1024);
        let (p, r, n) = made(56, [VFORK, 0, 0, 0, 0, 0]);
        println!("   vfork: refused at {n} places");
        // 15 places; the table's list is refused at two sizes, for it grows with the programs made here.
        assert!(n >= 15 && r == RETRY && p.lends(), "{r}: the maker is not held");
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
        for n in 0..=PLACES {
            assert!(n < PLACES, "the numbers are used up");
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
        for n in 0..=PLACES {
            assert!(n < PLACES, "it is never made");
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

    /// One string may have 128 KiB with its end, as on Linux, and all together 384 KiB, each with its pointer. One byte more is E2BIG, and only an
    /// address that is none is EFAULT.
    h08_the_limits_of_execves_strings {
        boot(1024);
        let (p, path) = caller("p");
        let v = map(&p, 2 * MB, true) as u64;
        let (list, text) = (v, v + MB);
        assert!(p.lp.lock().asp.copy_out(text, &vec![b'x'; 1 << 19], false));
        // Strings that end where a zero is: of `n` bytes, so many bytes before it.
        let zero = text + (1 << 19);
        let go = |lens: &[u64], env: &[u64]| {
            let at: Vec<u8> = lens.iter().map(|n| zero - n).chain([0]).chain(env.iter().map(|n| zero - n)).chain([0]).flat_map(|a| a.to_le_bytes()).collect();
            p.store(list, &at);
            by(task(&p), || proc::execve(&mut p.lp.lock(), &p, path, list, list + 8 * (lens.len() as u64 + 1)))
        };
        let forget = || assert!(l::forget_next(&p));
        for n in [0, 32_767, 32_768, 131_071] { assert_eq!(go(&[1, n], &[]), 0, "{n}"); forget() }
        for n in [131_072, 200_000] { assert_eq!((go(&[1, n], &[]), go(&[], &[n])), (-7, -7), "{n}") }
        let last = (384 << 10) - 3 * (131_071 - 1000 + 9) - 9;
        for (n, r) in [(last, 0), (last + 1, -7)] {
            assert_eq!(go(&[130_071, 130_071], &[130_071, n]), r, "{n}");
            if r == 0 { forget() }
        }
        assert_eq!(by(task(&p), || proc::execve(&mut p.lp.lock(), &p, path, 0x7000_0000_0000, 0)), -14);
        p.store(list, &0x7000_0000_0000u64.to_le_bytes());
        assert_eq!(by(task(&p), || proc::execve(&mut p.lp.lock(), &p, path, list, 0)), -14);
    }

    /// 38,000 arguments of one byte: the kernel keeps them as the bytes they are, asks for them so that it can be told no, and the new program finds
    /// them on its stack without one more ask.
    h09_many_arguments_do_not_empty_the_heap {
        boot(1024);
        const N: u64 = 38_000;
        let (p, path) = caller("p");
        let v = map(&p, MB, true) as u64;
        let list: Vec<u8> = (0..N).map(|k| v + 2 * (k % 26)).chain([0]).flat_map(|a| a.to_le_bytes()).collect();
        p.store(v, &(0..26).flat_map(|k| [b'a' + k, 0]).collect::<Vec<u8>>());
        p.store(v + PAGE, &list);
        let k = frame();
        let go = || by(task(&p), || l::replace::call(&mut p.lp.lock(), &p, k, 59, [path, v + PAGE, 0, 0, 0, 0]));
        // No large piece to be had; and the heap near the floor that is everybody's.
        MOST.store(16 << 10, SeqCst);
        assert_eq!(go(), -12);
        MOST.store(usize::MAX, SeqCst);
        allocator::FREE.store((32 << 20) + 1000, SeqCst);
        assert_eq!(go(), -12);
        allocator::FREE.store(200 << 20, SeqCst);
        assert!(!p.is_ending() && p.lp.lock().asp.is_mapped(path), "the old program is gone");
        // What is kept while it waits for its other threads: no more than the bytes, and as much again for their growth.
        let u = thread(&p);
        let before = heap_out();
        assert_eq!(go(), RETRY);
        let kept = heap_out() - before;
        println!("   kept for {N} arguments of one byte: {kept} bytes");
        assert!(kept < 200 << 10, "{kept}");
        unsafe { (*u.kill).request() }
        sched::tick();
        MOST.store(16 << 10, SeqCst);
        let r = go();
        MOST.store(usize::MAX, SeqCst);
        assert_eq!(r, 0, "refused after the point of no return");
        let sp = unsafe { *((k - 8) as *const u64) };
        let word = |va: u64| { let mut w = [0u8; 8]; assert!(p.lp.lock().asp.copy_in(va, &mut w)); u64::from_le_bytes(w) };
        assert_eq!((word(sp), sp % 16, word(sp + 8 * (N + 1)), word(sp + 8 * (N + 2))), (N, 0, 0, 0));
        for k in [0, 1, 25, 26, N - 1] {
            let at = word(sp + 8 * (k + 1));
            assert_eq!(p.lp.lock().asp.read_cstr(at, 10).unwrap(), [b'a' + (k % 26) as u8], "{k}");
        }
    }

    /// The words of a script's first line take the place of the first argument; the others stay as they are, the empty ones too.
    h10_a_scripts_words_go_before_the_arguments {
        boot(64);
        use l::elf::Strings;
        let of = |v: &[&str]| Strings::of(v).unwrap();
        for (had, is) in [(&["a", "", "b"][..], &["/bin/sh", "-e", "./x", "", "b"][..]), (&["a"], &["/bin/sh", "-e", "./x"]), (&[], &["/bin/sh", "-e", "./x"])] {
            assert!(of(had).instead_of_first(&[b"/bin/sh", b"-e", b"./x"]).unwrap() == of(is), "{had:?}");
        }
        assert_eq!(of(&["ab", ""]).size(), 4 + 16);
    }

    /// Who a program's threads are is asked where nothing can be refused: when `execve` ends them, and when a run leaves them behind.
    h11_its_threads_are_found_with_an_empty_heap {
        boot(1024);
        let p = whole("p");
        let us: Vec<Task> = (0..5).map(|_| thread(&p)).collect();
        assert!(!by(task(&p), || after(0, || thread::exec_kill_others(&p))));
        assert!(us.iter().all(|u| unsafe { (*u.kill).is_requested() }) && !asked(&p));
        after(0, || proc::left_add(&p, 1));
        assert!(proc::is_left(&p));
        p.end(None);
        others();
    }
}
