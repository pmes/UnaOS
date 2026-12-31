// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The tests of the second outside read, `docs/dev/evidence/cloud-read/advmem2/adv-tests.rs.txt`, as the reader wrote them: each states
//! the right behaviour, `aNN` as in its report.

use super::*;

const NATIVE: usize = usermem::SLOT_NONE;
fn mbs(i: &Arc<ProcInfo>) -> u64 { i.books.size() / MB }
fn native(bytes: u64) -> Result<usermem::Grant, ()> {
    usermem::ask(usermem::Ask { slot: NATIVE, pool: usermem::Pool::Frames, bytes, kernel_extra: 0, limit: u64::MAX, what: usermem::What::Heap }).map_err(|_| ())
}
/// The kernel takes `mib` MiB of the pool in one piece and never touches it.
fn eat(mib: u64) { std::mem::forget(frames::alloc_run(mib * MB).unwrap()) }
fn a_child_comes_and_goes(p: &Arc<ProcInfo>) {
    let c = fork(p, "c").unwrap();
    exits(&c);
    others();
    proc::reap(c.pid);
    others();
}
fn ktop() -> u64 { Box::leak(Box::new([0u64; 32])).as_ptr() as u64 + 256 }

tests! {
    a01_a_program_that_forks_keeps_its_size {
        boot(1024);
        let p = holding("hog", 200);
        println!("   before: {} MB", mbs(&p));
        for n in 1..=4 { a_child_comes_and_goes(&p); println!("   after {n} children came and went: {} MB, {} pages held", mbs(&p), p.books.pages.load(Relaxed)) }
        assert!(mbs(&p) >= 200, "a program that holds 200 MB is reckoned at {} MB", mbs(&p));
    }

    a02_the_card_names_the_largest {
        boot(1024);
        let hog = holding("hog", 200);
        (0..2).for_each(|_| a_child_comes_and_goes(&hog));
        let small = holding("small", 60);
        while usermem::room_linux() > 60 * MB { eat(2) }
        memcard::begin();
        NOW.fetch_add(1000, Relaxed);
        memcard::look();
        let s = said();
        println!("   {}", s.trim());
        let _ = small;
        assert!(s.contains("hog is using"), "the card names another program");
    }

    a03_a_hog_whose_lock_is_held_still_ends {
        boot(1024);
        let hog = holding("hog", 300);
        (0..2).for_each(|_| a_child_comes_and_goes(&hog));
        let cargo = holding("cargo", 60);
        let small = new("small");
        while usermem::room_linux() > 8 * MB { eat(2) }
        let held = hog.lp.lock(); // a thread of the hog is in a call that waits
        let at = fill(&small);
        (0..4).for_each(|k| { touch(&small, at + k * PAGE); });
        println!("   hog {} MB asked={}, cargo {} MB asked={}", mbs(&hog), asked(&hog), mbs(&cargo), asked(&cargo));
        drop(held);
        assert!(asked(&hog) && !asked(&cargo));
    }

    a04_a_thread_being_made_ends_with_its_process {
        boot(1024);
        let hog = holding("hog", 300);
        let cargo = holding("cargo", 60);
        let small = new("small");
        let sv = map(&small, 4 * MB, true) as u64;
        assert!(touch(&small, sv));
        let ptid = map(&hog, PAGE * 512, true) as u64; // no page behind it yet
        fill(&hog);
        let e0 = ended();
        let tid = as_task(&hog, || thread::clone_thread(&mut hog.lp.lock(), &hog, ktop(), 0x10f00 | 0x100000, 0x1000, ptid, 0, 0, [0; 6]));
        let made = sched::SPAWNED.lock().unwrap().take(); // changed: no thread at all is right too
        println!("   clone answered {tid}; hog asked to end={} ({} ended); the new thread asked to end={}", asked(&hog), ended() - e0, made.as_ref().is_none_or(|m| m.2.is_requested()));
        let t0 = NOW.load(Relaxed);
        let u = used();
        for _ in 0..600 { others() }
        println!("   {} s later: hog alive={}, pages given back {}", (NOW.load(Relaxed) - t0) / 1000, hog.is_live(), u as i64 - used() as i64);
        let got = touch(&small, sv + PAGE);
        println!("   small touches a page: got it={got}; cargo asked to end={}, small={}", asked(&cargo), asked(&small));
        assert!(!hog.is_live(), "the hog lives on, with its memory, and cannot be chosen again (oom={})", hog.oom.load(SeqCst));
        assert!(!asked(&cargo));
    }

    /// Stays red. When its reader judged it, cargo ended for the family, because what the first program shares with its copies counted for nobody.
    /// Since SR11035 it counts: the family of 300 is the first program, it is what ends, and its end is the end of the run, cargo too.
    /// Under a shell the family ends and cargo lives (r05).
    a05_the_family_that_holds_the_memory_ends {
        boot(1024);
        let parent = holding("parent", 300);
        let kids: Vec<_> = (0..12).map(|_| fork(&parent, "kid").unwrap()).collect();
        let cargo = holding("cargo", 40);
        let small = new("small");
        while usermem::room_linux() > 4 * MB { eat(2) }
        let at = fill(&small);
        (0..4).for_each(|k| { touch(&small, at + k * PAGE); });
        parent.lp.lock().asp.measure();
        println!("   parent {} MB of 300 it maps, cargo {} MB; asked: cargo={} family={}", mbs(&parent), mbs(&cargo), asked(&cargo), asked(&parent) as usize + kids.iter().filter(|k| asked(k)).count());
        assert!(!asked(&cargo), "a program of 40 MB ended for a family of 300 MB");
    }

    a06_many_small_ones_do_not_end_the_one {
        boot(1024);
        let cargo = holding("cargo", 40);
        let bomb: Vec<_> = (0..12).map(|_| holding("bomb", 34)).collect();
        while usermem::room_linux() > 2 * MB { eat(2) }
        let b = &bomb[0];
        let at = fill(b);
        (0..4).for_each(|k| { touch(b, at + k * PAGE); });
        println!("   cargo 40 MB asked={}, twelve of 34 MB asked={}", asked(&cargo), bomb.iter().filter(|k| asked(k)).count());
        assert!(!asked(&cargo));
    }

    a07_a_few_pages_do_not_shut_the_pool {
        boot(4096);
        let hog = new("hog");
        let v = map(&hog, 3900 * MB, true) as u64;
        let mut n = 0;
        while usermem::room_linux() > 8 * MB { assert!(touch(&hog, v + n * PAGE)); n += 1 }
        let mut k = 0;
        while k + 511 < n { assert_eq!(vm::munmap(&mut hog.lp.lock(), v + (k + 1) * PAGE, 500 * PAGE), 0); assert_eq!(vm::munmap(&mut hog.lp.lock(), v + (k + 501) * PAGE, 8 * PAGE), 0); k += 511 }
        assert_eq!(vm::munmap(&mut hog.lp.lock(), v + k * PAGE, 3900 * MB - k * PAGE), 0);
        hog.lp.lock().asp.measure();
        println!("   hog holds {} MB; pool free {} MB of 4096, native programs' room {} MB", mbs(&hog), frames::free_bytes() / MB, usermem::room(NATIVE, usermem::Pool::Frames, u64::MAX) / MB);
        let mut biggest = 0;
        for m in (2..2048).step_by(2) { match frames::alloc_run(m * MB) { Some(r) => { frames::free_run(r); biggest = m } None => break } }
        println!("   the largest run the pool gives: {biggest} MB");
        assert!(native(1024 * MB).is_ok(), "the budget refuses");
        assert!(biggest >= 1024);
    }

    a08_a_native_growth_is_counted_once {
        boot(2048);
        let big = holding("big", 700);
        let small = new("small");
        let sv = map(&small, MB, true) as u64;
        while usermem::room_linux() > 100 * MB { eat(2) }
        println!("   Linux room {} MB", usermem::room_linux() / MB);
        let g = native(60 * MB).unwrap(); // as `sys_sbrk`: one ask, then page by page, then settle
        (0..60 * 256).for_each(|_| { frames::alloc_page().unwrap(); });
        let room = usermem::room_linux() / MB;
        println!("   its 60 MB taken, not settled: Linux room {room} MB, free {} MB", frames::free_bytes() / MB);
        let got = touch(&small, sv);
        usermem::settle(g, 60 * MB);
        println!("   settled: Linux room {} MB; small got its page={got}; big asked to end={}", usermem::room_linux() / MB, asked(&big));
        assert!(!asked(&big), "a program of 700 MB ended while there was room");
    }

    a09_a_pipe_holds_what_it_is_charged {
        boot(1024);
        let p = new("p");
        let (r, w) = fd::new_pipe(0, p.books.keep(fd::PIPE_CAP).unwrap());
        let h = heap_out();
        let v = vec![1u8; 65535];
        let h1 = heap_out();
        if let fd::Kind::PipeW(x) = &*w.k.lock() { assert_eq!(x.push(&v, true), 65535); assert_eq!(x.push(&v[..1], true), 1) }
        let got = heap_out() - h1;
        println!("   charged {} bytes, the heap holds {got}", fd::PIPE_CAP);
        let _ = (r, h);
        assert!(got <= fd::PIPE_CAP);
    }

    a10_orphans_do_not_stop_the_run {
        boot(1024);
        let root = new("root");
        assert_eq!(root.pid, 1);
        let mut n = 0;
        while n < 5000 && proc::room_for_one() == Some(0) {
            let c = fork(&root, "c").unwrap();
            let d = fork(&c, "daemon").unwrap();
            exits(&c);
            proc::reap(c.pid);
            others();
            exits(&d);
            others();
            n += 1;
        }
        println!("   after {n} orphans came and went, with {} alive: a fork answers {:?}", proc::live_count(), proc::room_for_one());
        assert_eq!(proc::room_for_one(), Some(0));
    }

    /// Stays red, and not because the run ends: cargo ends and the mapper lives. The mapper is the first program and has started cargo, and of a branch the
    /// deepest part that gives 128 MB goes first: cargo with its 200. The mapper would be next. Under a shell the mapper ends and cargo lives (r11).
    a11_the_mapper_of_a_file_is_reckoned_at_what_its_end_gives {
        boot(4096);
        let m = new("mapper");
        let f = map_file(&m, 512 * MB, 1);
        (0..300 * 256).for_each(|k| assert!(as_task(&m, || vm::fault(f + k * PAGE, 4))));
        let cargo = holding("cargo", 200);
        let small = new("small");
        eat(2500);
        while usermem::room_linux() > 8 * MB { eat(2) }
        let at = fill(&small);
        (0..4).for_each(|k| { touch(&small, at + k * PAGE); });
        println!("   mapper {} MB (its end gives 300 back), cargo {} MB; asked: mapper={} cargo={}", mbs(&m), mbs(&cargo), asked(&m), asked(&cargo));
        assert!(asked(&m) && !asked(&cargo));
    }

    a12_a_program_asked_to_end_makes_no_child {
        boot(1024);
        static P: std::sync::Mutex<Option<Arc<ProcInfo>>> = std::sync::Mutex::new(None);
        let p = new("forker");
        *P.lock().unwrap() = Some(p.clone());
        assert!(as_task(&p, || vm::mmap(&mut p.lp.lock(), 0, 2 * MB, 3, 0x21, u64::MAX, 0)) > 0);
        // where `pause` gives the core away in the fork, the run's end walks the table and asks everyone in it to end
        *fs::diskwait::HOOK.lock().unwrap() = Some(|| P.lock().unwrap().as_ref().unwrap().kill.request());
        let c = as_task(&p, || p.lp.lock().asp.fork_cow());
        println!("   asked to end in the fork={}, a child's space was made={}", asked(&p), c.is_some());
        assert!(asked(&p) && c.is_none());
    }

    a13_the_one_that_was_ended_takes_no_more {
        boot(1024);
        let hog = holding("hog", 200);
        let cargo = holding("cargo", 100);
        let ptid = map(&hog, PAGE * 512, true) as u64;
        let more = map(&hog, 200 * MB, true) as u64;
        fill(&hog);
        let _ = as_task(&hog, || thread::clone_thread(&mut hog.lp.lock(), &hog, ktop(), 0x10f00 | 0x100000, 0x1000, ptid, 0, 0, [0; 6]));
        let made = sched::SPAWNED.lock().unwrap().take(); // changed: no thread at all is right too
        assert!(asked(&hog));
        exits(&cargo); // some memory comes free
        others();
        let n = made.map_or(0, |(id, cr3, kill)| {
            let new = Task { id, cr3, kill: Arc::as_ptr(&kill), own: false };
            (0..90 * 256).take_while(|k| { let o = set_current(Some(new)); let r = vm::fault(more + k * PAGE, 6); set_current(o); r }).count()
        });
        println!("   the thread that was made while its process ended took {} MB more", n / 256);
        assert_eq!(n, 0);
    }

    a14_sizes_for_the_arithmetic {
        println!("   one range entry {} bytes; a full list of 65,530: {} KB", size_of::<vm::Vma>(), 65_530 * size_of::<vm::Vma>() / 1024);
        boot(2048);
        let g = native(64 * MB).unwrap();
        println!("   reserve {} MB; a native 64 MB ask pending: {}", usermem::reserve(2048 * MB) / MB, g.bytes() / MB);
        usermem::cancel(g);
    }
}
