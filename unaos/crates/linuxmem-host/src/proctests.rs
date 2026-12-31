// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! `execve` of a program with threads, as the call loop asks for it: `proc.rs`, `signal.rs` and `thread.rs` are the kernel's own text.

use super::*;
use l::{signal, sys::RETRY};

/// A program file: a static program of one segment that ends inside a page, so that a part of it is read when it is loaded.
fn program(name: &'static str) {
    let mut b = vec![0u8; 5000];
    let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(0, b"\x7fELF\x02\x01\x01");
    put(16, &3u16.to_le_bytes());
    put(18, &62u16.to_le_bytes());
    put(24, &0x100u64.to_le_bytes());
    put(32, &64u64.to_le_bytes());
    put(54, &56u16.to_le_bytes());
    put(56, &1u16.to_le_bytes());
    put(64, &1u32.to_le_bytes());
    put(68, &5u32.to_le_bytes());
    put(64 + 32, &5000u64.to_le_bytes());
    put(64 + 40, &5000u64.to_le_bytes());
    *fs::openobj::PROGRAM.lock().unwrap() = Some((name, b));
}
const ENTRY: u64 = l::elf::PIE_BASE + 0x100;

/// The return frame of a call.
pub fn frame() -> u64 { Box::leak(vec![0u64; 64].into_boxed_slice()).as_ptr() as u64 + 512 }
fn word(ktop: u64, off: u64) -> u64 { unsafe { *((ktop - off) as *const u64) } }

/// `p`, with "/bin/x" at the address given back.
pub fn caller(name: &str) -> (Arc<ProcInfo>, u64) {
    let p = new(name);
    let v = map(&p, MB, true) as u64;
    p.store(v, b"/bin/x\0");
    program("/bin/x");
    (p, v)
}
/// One more thread of `p`, that has not run yet.
pub fn thread(p: &Arc<ProcInfo>) -> Task {
    assert!(as_task(p, || thread::clone_thread(&mut p.lp.lock(), p, frame(), 0x10f00, 0x1000, 0, 0, 0, [0; 6])) > 0);
    let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
    let kill = Arc::into_raw(kill);
    Task { id, cr3, kill, own: true }
}
/// `f` while the thread `t` runs.
pub fn by<R>(t: Task, f: impl FnOnce() -> R) -> R {
    let old = set_current(Some(t));
    let r = f();
    set_current(old);
    r
}
/// One pass of the call loop with `execve("/bin/x", 0, 0)`.
pub fn pass(p: &Arc<ProcInfo>, path: u64, ktop: u64) -> i64 {
    as_task(p, || {
        let r = l::replace::call(&mut thread::begin(&p.lp).expect("asked to end"), p, ktop, 59, [path, 0, 0, 0, 0, 0]);
        if r == RETRY { r } else { signal::deliver(p, ktop, [0; 6], r) }
    })
}

tests! {
    /// SR11045: what can fail is done once, before the other threads are asked to end: whatever becomes of the file, the program is replaced.
    e01_a_retry_of_execve_does_not_ask_again {
        boot(1024);
        for gone in [true, false] {
            let (p, path) = caller("p");
            thread(&p);
            let k = frame();
            assert_eq!(pass(&p, path, k), RETRY);
            sched::tick();
            if gone { *fs::openobj::PROGRAM.lock().unwrap() = Some(("/bin/y", vec![])) } else { p.lp.lock().asp.unmap(path); }
            let r = pass(&p, path, k);
            assert!(r == 0 || p.is_ending(), "gone={gone}: {r} came back to a program whose threads are gone");
            end_all();
        }
    }

    /// SR11045: a failure after that ends the program, and does not come back into it.
    e02_a_failure_past_the_threads_ends_the_program {
        boot(1024);
        let (p, path) = caller("p");
        thread(&p);
        let k = frame();
        assert_eq!(pass(&p, path, k), RETRY);
        sched::tick();
        fs::BUSY.store(true, SeqCst);
        let r = pass(&p, path, k);
        fs::BUSY.store(false, SeqCst);
        assert!(p.is_ending(), "{r}, and it is not ending");
    }

    /// SR11046: a thread of the old program that waited for a word is not woken in the place of one of the new program.
    e03_the_new_program_wakes_its_own_threads {
        boot(1024);
        let (p, path) = caller("p");
        let word = path + 64;
        let wait = |t: Task| by(t, || thread::futex(&mut p.lp.lock(), &p, [word, 128, 0, 0, 0, 0]));
        let old = thread(&p);
        assert_eq!(wait(old), RETRY);
        let k = frame();
        assert_eq!(pass(&p, path, k), RETRY);
        sched::tick();
        assert_eq!(pass(&p, path, k), 0);
        // The new program maps at the same address.
        assert_eq!(map(&p, MB, true) as u64, path);
        let young = thread(&p);
        assert_eq!(wait(young), RETRY);
        assert_eq!(as_task(&p, || thread::futex(&mut p.lp.lock(), &p, [word, 129, 1, 0, 0, 0])), 1);
        assert_eq!(wait(young), 0, "the wake went to a thread of the old program");
    }

    /// SR11047: a caught signal that comes while `execve` waits is the new program's, which has no handler: it ends by it, or has it pending
    /// when the caller had it blocked.
    e04_a_signal_during_the_wait_is_not_lost {
        boot(1024);
        for blocked in [false, true] {
            let (p, path) = caller("p");
            let act = path + 128;
            p.store(act, &0x4000u64.to_le_bytes());
            p.store(act + 64, &(1u64 << 14).to_le_bytes());
            as_task(&p, || {
                assert_eq!(signal::sigaction(&mut p.lp.lock(), &p, [15, act, 0, 8, 0, 0]), 0);
                if blocked { assert_eq!(signal::sigprocmask(&mut p.lp.lock(), &p, [0, act + 64, 0, 8, 0, 0]), 0) }
            });
            thread(&p);
            let k = frame();
            assert_eq!(pass(&p, path, k), RETRY);
            assert!(signal::post(p.pid, 15) && !as_task(&p, || signal::interrupts(&p, 59)));
            sched::tick();
            assert_eq!(pass(&p, path, k), 0);
            assert_eq!(p.is_ending(), !blocked, "blocked={blocked}");
            if !blocked { assert_eq!(p.killsig.load(SeqCst), 15) }
            else {
                // It sets a handler and lets it come.
                let at = map(&p, MB, true) as u64;
                p.store(at, &0x5000u64.to_le_bytes());
                p.store(at + 64, &(1u64 << 14).to_le_bytes());
                as_task(&p, || {
                    assert_eq!(signal::sigaction(&mut p.lp.lock(), &p, [15, at, 0, 8, 0, 0]), 0);
                    assert_eq!(signal::sigprocmask(&mut p.lp.lock(), &p, [1, at + 64, 0, 8, 0, 0]), 0);
                    unsafe { *((k - 16) as *mut u64) = at + MB / 2 };
                    assert_eq!(signal::deliver(&p, k, [0; 6], 0), 0);
                });
                assert_eq!(word(k, 40), 15, "the handler was not entered");
            }
            end_all();
        }
    }

    /// SR11126: what fails when the old program is gone is said where the new one would have said it, on its descriptor 2, in one line, and the
    /// program ends as one whose loader found that: with 127, not by a signal. What is known before is refused before.
    e05_a_library_that_is_missing_is_no_crash {
        boot(1024);
        for pipe in [false, true] {
            let (p, path) = caller("p");
            let books = p.books.clone();
            let (r, w) = if pipe { fd::new_pipe(0, books.keep(fd::PIPE_CAP).unwrap()) } else { let d = fd::Desc::new(fd::Kind::Console, 0); (d.clone(), d) };
            p.lp.lock().fds = vec![None, None, Some(fd::FdEnt { d: w, cloexec: false })];
            said();
            l::ldso::MISSING.store(true, SeqCst);
            pass(&p, path, frame());
            l::ldso::MISSING.store(false, SeqCst);
            let t = if pipe { match &*r.k.lock() { fd::Kind::PipeR(q) => String::from_utf8(q.buf.lock().iter().copied().collect()).unwrap(), _ => panic!() } } else { said() };
            println!("   {t}");
            assert_eq!(t, "/bin/x: error while loading shared libraries: libm.so: cannot open shared object file\n");
            assert!(p.is_ending());
            others(); others();
            assert_eq!(p.state.load(SeqCst), 127 << 8, "it looks like a crash");
            end_all();
        }
    }

    /// SR11126: a program whose segments cannot lie where it wants them is refused, and the old one goes on.
    e06_what_can_be_known_is_known_before {
        boot(1024);
        let (p, path) = caller("p");
        // A second segment, to be written, begins in the page in which the first, to be run, ends.
        let mut second = [0u8; 56];
        for (at, x) in [(8, 5000u64), (16, 5000), (40, 100)] { second[at..at + 8].copy_from_slice(&x.to_le_bytes()) }
        (second[0], second[4]) = (1, 6);
        let mut f = fs::openobj::PROGRAM.lock().unwrap();
        let b = &mut f.as_mut().unwrap().1;
        b[120..176].copy_from_slice(&second);
        b[56] = 2;
        drop(f);
        assert_eq!(pass(&p, path, frame()), -8);
        assert!(!p.is_ending());
        let mut b = [0u8; 6];
        assert!(p.lp.lock().asp.copy_in(path, &mut b) && &b == b"/bin/x");
    }
}
