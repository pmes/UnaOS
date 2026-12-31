// advmem2, second read: tests that go round the cures (a module beside advtests.rs). Each states the right behaviour.
use super::*;
const NATIVE: usize = usermem::SLOT_NONE;
fn native(bytes: u64) -> usermem::Grant {
    usermem::ask(usermem::Ask { slot: NATIVE, pool: usermem::Pool::Frames, bytes, kernel_extra: 0, limit: u64::MAX, what: usermem::What::Heap }).map_err(|_| ()).unwrap()
}
fn take(mib: u64) { (0..mib * 256).for_each(|_| { frames::alloc_page().unwrap(); }) }
fn eat(mib: u64) { std::mem::forget(frames::alloc_run(mib * MB).unwrap()) }
fn ktop() -> u64 { Box::leak(Box::new([0u64; 32])).as_ptr() as u64 + 256 }

tests! {
    /// A program that was asked to end by `kill` is on its way out: nobody else ends for a page meanwhile.
    b01_memory_of_a_killed_program_is_waited_for {
        boot(1024);
        let killed = holding("killed", 200);
        let other = holding("other", 250);
        let small = new("small");
        let at = fill(&small);
        killed.killsig.store(9, SeqCst);
        killed.end(None); // as `kill -9`: it has not left yet
        let got = touch(&small, at);
        println!("   small got its page={got}; killed is ending={}; other, 250 MB, asked to end={}", killed.is_ending(), asked(&other));
        assert!(!asked(&other), "a second program ended while the killed one's 200 MB came back");
    }

    /// A thread that `execve` of another has ended makes no thread in the new program. (It waits for the process's lock in `dispatch`,
    /// gets it when `execve` is done, and its call is then carried out.)
    b02_a_thread_that_exec_ended_makes_no_thread {
        boot(1024);
        let p = new("p");
        assert!(as_task(&p, || thread::clone_thread(&mut p.lp.lock(), &p, ktop(), 0x10f00, 0x1000, 0, 0, 0, [0; 6])) > 0);
        let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
        as_task(&p, || thread::exec_kill_others(&p)); // the leader's `execve` ends the other thread
        let old = set_current(Some(Task { id, cr3, kill: Arc::as_ptr(&kill), own: false }));
        let r = thread::clone_thread(&mut p.lp.lock(), &p, ktop(), 0x10f00, 0x1000, 0, 0, 0, [0; 6]);
        set_current(old);
        println!("   the ended thread's clone answers {r}; asked to end={}, the process ends={}", kill.is_requested(), p.is_ending());
        let old = set_current(Some(Task { id, cr3, kill: Arc::as_ptr(&kill), own: false }));
        let child = fork(&p, "child").is_some();
        set_current(old);
        println!("   its fork makes a child of the new program: {child}");
        assert!(kill.is_requested() && r < 0 && !child);
    }

    /// Two native programs grow at once; one of them gives up. The other's memory is still counted once.
    b03_two_native_growths_are_counted_once {
        boot(2048);
        let big = holding("big", 700);
        let small = new("small");
        let sv = map(&small, MB, true) as u64;
        while usermem::room_linux() > 122 * MB { eat(2) }
        println!("   Linux room {} MB", usermem::room_linux() / MB);
        let (a, b) = (native(60 * MB), native(60 * MB));
        take(60); // all of them for a
        println!("   a has taken its 60, b none: room {} MB", usermem::room_linux() / MB);
        usermem::cancel(b);
        let room = usermem::room_linux() / MB;
        println!("   b gives up: room {room} MB (61 are there)");
        // Ruled by its reader (REPORT-5): the page is touched while the 61 are there; and when none is left one has to end.
        touch(&small, sv);
        println!("   with {room} left: big asked to end={}", asked(&big));
        assert!(room >= 58 && !asked(&big));
        while usermem::room_linux() > 0 { eat(2) }
        touch(&small, sv + PAGE);
        println!("   with none left: big asked to end={}", asked(&big));
        usermem::settle(a, 60 * MB);
        assert!(asked(&big)); // the first program: its end is the run's
    }

    /// The copies a window's change of size takes (`frames::alloc_run_top`, under a grant: `video/wm.rs`) are counted once too.
    b08_a_run_from_the_top_is_counted_once {
        boot(2048);
        let big = holding("big", 700);
        let small = new("small");
        let sv = map(&small, MB, true) as u64;
        while usermem::room_linux() > 100 * MB { eat(2) }
        let g = native(60 * MB);
        let r = frames::alloc_run_top(60 * MB).unwrap();
        println!("   60 MB asked and taken from the top: room {} MB, 39 are there", usermem::room_linux() / MB);
        touch(&small, sv);
        println!("   big asked to end={}", asked(&big));
        let bad = asked(&big);
        usermem::settle(g, 60 * MB);
        std::mem::forget(r);
        assert!(!bad);
    }

    /// The kernel takes memory of its own while a native grant is open: Linux programs still stop at the reserve.
    b04_the_reserve_holds_while_a_grant_is_open {
        boot(2048);
        let p = new("p");
        while usermem::room_linux() > 200 * MB { eat(2) }
        let g = native(60 * MB); // asked, nothing taken yet
        eat(60); // the kernel itself, no grant
        let at = map(&p, 1024 * MB, true) as u64;
        let mut n = 0;
        while usermem::room_linux() > 0 { assert!(touch(&p, at + n * PAGE)); n += 1 }
        let left = frames::free_bytes() / MB;
        println!("   Linux programs stopped with {left} MB free, 60 of them promised; the reserve is {} MB", usermem::reserve(2048 * MB) / MB);
        usermem::cancel(g);
        assert!(left >= 512 + 58, "{left}");
    }

    /// Finding 11: the call's 30 s are used up, a large program that ended by itself is not swept yet: the small one is not ended for it.
    b05_a_spent_clock_ends_nobody {
        boot(1024);
        let big = holding("big", 300);
        let small = new("small");
        let mut w = fs::diskwait::Wait::new();
        as_task(&small, || w.again()); // the disk was busy, early in this call
        NOW.fetch_add(31_000, Relaxed);
        fill(&small);
        let hold = big.lp.lock(); // whoever sweeps has it just now
        exits_held(&big);
        let r = as_task(&small, || oom::again(&mut w, None));
        println!("   again={r}, small asked to end={}", asked(&small));
        drop(hold);
        assert!(r && !asked(&small));
    }

    /// Some programs hold all the pipes there may be: a shell can still make one.
    b06_a_shell_can_make_a_pipe {
        boot(1024);
        let sh = new("sh");
        let hogs: Vec<_> = (0..4).map(|_| new("hog")).collect();
        let mut kept = vec![];
        for h in &hogs { for _ in 0..256 { kept.extend(h.books.keep(fd::PIPE_CAP)) } } // 128 socket pairs each: 256 descriptors
        println!("   four programs hold {} MB of pipes; the shell's pipe: {}", kept.len() * fd::PIPE_CAP >> 20, if sh.books.keep(fd::PIPE_CAP).is_some() { "made" } else { "refused" });
        assert!(sh.books.keep(fd::PIPE_CAP).is_some());
    }

    /// What the terminal says a program held is what came back.
    b07_what_is_said_of_the_ended_is_true {
        boot(1024);
        let parent = holding("parent", 300);
        let kids: Vec<_> = (0..12).map(|_| fork(&parent, "kid").unwrap()).collect();
        let small = new("small");
        while usermem::room_linux() > 4 * MB { eat(2) }
        let at = fill(&small);
        let before = used();
        touch(&small, at);
        others();
        let s = said();
        println!("   {} | came back: {} MB", s.trim(), before.saturating_sub(used()) / 256);
        let _ = kids;
        assert!(!s.contains("It held 30"), "300 MB are said, and not one came back");
    }
}
/// `i` has exited by itself, its lock is held by another.
fn exits_held(i: &Arc<ProcInfo>) { i.finish(0) }
