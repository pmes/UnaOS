// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! One test for each thing the reader of `docs/dev/evidence/cloud-read/advmem/REPORT.md` RAN against the memory rule: it states the
//! right behaviour. `fNN` = the finding. `books` is the reader's own check that held, kept against a relapse.

use crate::arch::linuxabi::{self as l, cow, fd, lines, memcard, oom, pages, proc, thread, vm, AddrSpace, LinuxProc, BRK_BASE, MMAP_BASE};
use crate::arch::sched::{self, on_stack, set_current, Task};
use crate::*;
use proc::ProcInfo;
use std::sync::Arc;

const MB: u64 = 1 << 20;
const PAGE: u64 = 4096;

// ---- the frame of a test ----

/// Run `f` in a process of its own, one test at a time.
fn alone(name: &str, f: fn()) {
    if std::env::var_os("LINUXMEM_ALONE").is_some() {
        return f();
    }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let o = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env("LINUXMEM_ALONE", "1")
        .env("MALLOC_ARENA_MAX", "1") // a thread that ends as the kernel's do leaves its arena
        .env("RUST_BACKTRACE", "0")
        .output()
        .unwrap();
    print!("{}", String::from_utf8_lossy(&o.stdout));
    assert!(o.status.success(), "{name}: {}\n{}", o.status, String::from_utf8_lossy(&o.stderr));
}
macro_rules! tests { ($($(#[$m:meta])* $n:ident $b:block)*) => { $($(#[$m])* #[test] fn $n() { fn body() { $b; books_are_right(true); } alone(concat!(module_path!(), "::", stringify!($n)), body) })* } }

/// The set of these numbers.
fn who<T: Copy + TryInto<usize>>(k: &[T]) -> l::who::Who { k.iter().map(|k| (*k).try_into().ok().unwrap()).collect() }
/// Everyone.
fn everyone() -> l::who::Who { (0..l::who::MOST).collect() }

/// The books of who holds what (`holders.rs`) against a walk over every page, after every test: the kernel's own check, and the test's,
/// which goes by the page tables alone. `all` = every space there is, is a program's in the table.
fn books_are_right(all: bool) {
    let ps: Vec<_> = proc::snapshot().into_iter().collect();
    let locks: Vec<_> = ps.iter().filter_map(|i| i.lp.try_lock()).filter(|p| p.asp.books().tables.load(Relaxed) != 0).collect();
    for p in &locks { assert_eq!(l::holders::check(&p.asp), 0, "the books of {}", p.exe) }
    if !all || locks.len() != ps.iter().filter(|i| i.books.tables.load(Relaxed) != 0).count() { return }
    let none = l::who::Who::NONE;
    let mut of = std::collections::HashMap::<u64, l::who::Who>::new();
    for p in &locks { for (_, e) in p.asp.leaves(0, 1 << 47).filter(|e| e.1 & (1 << 52) != 0) { of.entry(e & 0x000F_FFFF_FFFF_F000).or_insert(none).add(p.asp.books().number as usize) } }
    let mut sets = std::collections::HashMap::<l::who::Who, u64>::new();
    of.values().for_each(|w| *sets.entry(*w).or_default() += 1);
    let mut r = 88172645463325252u64;
    let nums: Vec<usize> = locks.iter().map(|p| p.asp.books().number as usize).collect();
    for k in 0..64 + 64 {
        let w = if k < 64 { who(&[k * 37 % l::who::MOST]) | nums.get(k).map_or(none, |n| who(&[*n])) } else { nums.iter().copied().filter(|_| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % 2 == 0 }).collect() };
        let (n, more) = l::holders::comes_back(w);
        let is = sets.iter().filter(|s| s.0.within(&w)).map(|s| s.1).sum::<u64>();
        assert!(n <= is && is <= n + more, "who {w:?}: {is} pages, the books {n} and at most {more} more");
    }
}

/// The pool: `mib` MiB at a fixed place, taken page by page as they are touched.
fn boot(mib: u64) { boot_in(mib, 0, 0) }
/// The same with the lowest `short` ranges `each` MiB long, a 2 MiB hole after each.
fn boot_in(mib: u64, short: u64, each: u64) {
    unsafe extern "C" { fn mmap(a: *mut u8, l: usize, p: i32, f: i32, fd: i32, o: i64) -> *mut u8; }
    // SAFETY: a fresh anonymous mapping at an address nothing of this process uses (MAP_FIXED_NOREPLACE).
    let a = unsafe { mmap(0x10_0000_0000 as *mut u8, (mib * MB) as usize, 3, 0x22 | 0x4000 | 0x100000, -1, 0) } as u64;
    assert_eq!(a, 0x10_0000_0000);
    let k = Box::leak(vec![0u64; 1024].into_boxed_slice());
    arch::memory::KPML4.set((k.as_ptr() as u64 + 4095) & !4095).unwrap();
    let at = |k: u64| a + k * (each + 2) * MB;
    arch::memory::POOL.set((0..short).map(|k| (at(k), at(k) + each * MB)).chain([(at(short), a + mib * MB)]).collect()).unwrap();
    frames::init();
    assert!(fd::out_room());
}

/// The other tasks of the core run: who was asked to end is gone, time passes, the sweep runs.
pub fn others() {
    sched::tick();
    for _ in 0..2 {
        if NOW.fetch_add(60, Relaxed) > fs::BACK.load(Relaxed) { fs::BUSY.store(false, Relaxed) }
        proc::gc();
    }
}

/// The kernel takes memory until Linux programs have less than `mib` MiB of room.
fn full(mib: u64) { while usermem::room_linux() > mib * MB { std::mem::forget(frames::alloc_run(2 * MB).unwrap()) } }

/// What the terminal got.
fn said() -> String { let mut b = vec![0; 4096]; let n = fd::out_take(&mut b); b.truncate(n); String::from_utf8(b).unwrap() }
fn used() -> u64 { vm::POOL_PAGES_USED.load(Relaxed) }
fn ended() -> u64 { oom::ENDED.load(Relaxed) }
fn asked(i: &Arc<ProcInfo>) -> bool { i.kill.is_requested() }

fn mk(name: &str, ppid: u32, asp: AddrSpace, parent: Option<&ProcInfo>) -> Option<Arc<ProcInfo>> {
    let i = proc::make_info(proc::new_pid(), ppid, 1, asp, Arc::new(sched::KillSwitch::new()), |asp| LinuxProc {
        asp, brk: BRK_BASE, brk_mapped: BRK_BASE, mmap_next: MMAP_BASE, fds: vec![], fs_base: 0, cwd: "/".into(), umask: 0,
        sleep_until: None, exe: name.into(), principal: "a".into(), exe_obj: None,
    }).ok()?;
    if proc::register(&i, parent) { return Some(i) }
    i.give_back(&mut i.lp.lock());
    None
}
fn new(name: &str) -> Arc<ProcInfo> { mk(name, 1, AddrSpace::new().unwrap(), None).unwrap() }
fn fork(p: &Arc<ProcInfo>, name: &str) -> Option<Arc<ProcInfo>> {
    let c = p.lp.lock().asp.fork_cow()?;
    mk(name, p.pid, c, Some(p))
}
fn task(i: &ProcInfo) -> Task { Task { id: i.pid as u64, cr3: root(i), kill: Arc::as_ptr(&i.kill), own: false } }
fn root(i: &ProcInfo) -> u64 { i.pml4 }

/// `f` while `i` is the running program.
fn as_task<R>(i: &Arc<ProcInfo>, f: impl FnOnce() -> R) -> R {
    let old = set_current(Some(task(i)));
    let r = f();
    set_current(old);
    r
}
/// A write to `va` by `i` in ring 3: the page-fault path. `false` = the program ends.
fn touch(i: &Arc<ProcInfo>, va: u64) -> bool {
    let there = i.lp.lock().asp.is_mapped(va);
    as_task(i, || vm::fault(va, 4 | 2 | there as u64))
}
fn map(i: &Arc<ProcInfo>, len: u64, noreserve: bool) -> i64 {
    vm::mmap(&mut i.lp.lock(), 0, len, 3, 0x22 | if noreserve { 0x4000 } else { 0 }, u64::MAX, 0)
}
/// `len` bytes of a file, mapped to be read (`prot` 1) or, shared, written (3).
fn map_file(i: &Arc<ProcInfo>, len: u64, prot: u64) -> u64 {
    let mut p = i.lp.lock();
    let pin = Arc::new(fs::openobj::Pin { key: fs::openobj::ObjKey::Native(5), path: "/lib".into() });
    p.fds = vec![Some(fd::FdEnt { d: fd::Desc::new(fd::Kind::File { path: "/lib".into(), pos: 0, read: true, write: true, pin }, 0), cloexec: false })];
    vm::mmap(&mut p, 0, len, prot, if prot == 1 { 2 } else { 1 }, 0, 0) as u64
}
/// A program that holds `mib` MiB of its own.
fn holding(name: &str, mib: u64) -> Arc<ProcInfo> {
    let i = new(name);
    let v = map(&i, mib * MB, true) as u64;
    (0..mib * 256).for_each(|k| assert!(touch(&i, v + k * PAGE)));
    i
}
/// `i` takes pages until Linux programs have no room: their addresses.
fn fill(i: &Arc<ProcInfo>) -> u64 {
    let v = map(i, 2048 * MB, true) as u64;
    let mut n = 0;
    while usermem::room_linux() > 0 && ended() == 0 && touch(i, v + n * PAGE) { n += 1 }
    v + n * PAGE
}

/// What a task of process `pid` does in its last system call, as `dispatch` does it: it looks itself up and leaves. Never returns.
fn exit_call(pid: u64) {
    let info = proc::cur_info().expect("no process");
    assert_eq!(info.pid as u64, pid);
    proc::leave(info, 60, 0)
}
/// `i` ends by its own `exit`, on its own stack.
fn exits(i: &Arc<ProcInfo>) { on_stack(task(i), exit_call, i.pid as u64) }

/// `i` starts a thread that ends at once.
fn thread_once(i: &Arc<ProcInfo>, ktop: u64) {
    let tid = as_task(i, || thread::clone_thread(&mut i.lp.lock(), i, ktop, 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
    assert!(tid > 0, "clone: {tid}");
    let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
    on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, i.pid as u64);
}

#[path = "advtests.rs"]
mod advtests;
#[path = "advtests2.rs"]
mod advtests2;
#[path = "victim.rs"]
mod victim;
#[path = "proctests.rs"]
mod proctests;
#[path = "vforktests.rs"]
mod vforktests;
#[path = "manytests.rs"]
mod manytests;
#[path = "refusetests.rs"]
mod refusetests;
#[path = "sweeptests.rs"]
mod sweeptests;
#[path = "slottests.rs"]
mod slottests;
#[path = "looptests.rs"]
mod looptests;

tests! {
    /// Finding 1: a program that writes 8 MiB and never a line end makes the kernel keep no more than a terminal's line of it, and all of
    /// it is shown.
    f01_a_line_without_an_end_is_cut {
        for byte in [b'x', 0xffu8] {
            let (mut pend, mut shown, mut most) = (String::new(), 0usize, 0usize);
            assert!(fd::out_room());
            for _ in 0..2048 {
                fd::out_push(&[byte; 4096]);
                lines::drain_out(&mut pend, &mut |s| shown += s.chars().count(), false);
                most = most.max(pend.capacity());
            }
            lines::drain_out(&mut pend, &mut |s| shown += s.chars().count(), true);
            assert_eq!(shown, 8 << 20, "byte {byte:#x}: characters shown");
            assert!(most <= 64 << 10, "byte {byte:#x}: the kernel held {most} bytes for one line");
        }
    }

    /// What is kept of the terminal's text is bounded, the newest of it, and characters are not cut in two.
    f01_the_terminal_keeps_whole_characters {
        assert!(fd::out_room());
        let (mut pend, mut got) = (String::new(), String::new());
        for k in 0..5_000 {
            fd::out_push(format!("é{k}€\r\n").as_bytes());
            if k % 700 == 0 { lines::drain_out(&mut pend, &mut |s| { got.push_str(s); got.push('|') }, false) }
        }
        lines::drain_out(&mut pend, &mut |s| { got.push_str(s); got.push('|') }, true);
        assert_eq!(got, (0..5_000).map(|k| format!("é{k}€|")).collect::<String>());
        let before = heap_out();
        (0..100).for_each(|_| fd::out_push(&[b'y'; 100_000]));
        fd::out_push(b"last");
        assert_eq!(heap_out(), before);
        lines::drain_out(&mut pend, &mut |s| got = s.into(), true);
        assert!(got.ends_with("yylast"));
    }

    /// Finding 2: the child that gets a dead child's top table is itself, not the dead one.
    f02_the_running_program_is_never_a_dead_one {
        boot(1024);
        let sh = holding("sh", 4);
        let a = fork(&sh, "first").unwrap();
        exits(&a);
        others(); // nobody waits for it
        assert_eq!(proc::child(&sh, -1), (true, Some((a.pid, 0))), "a zombie stays for its parent");
        for _ in 0..4 {
            let b = fork(&sh, "second").unwrap();
            let who = as_task(&b, || proc::cur_info().map(|i| i.pid));
            assert_eq!(who, Some(b.pid), "who is running");
            let v = map(&b, MB, false) as u64;
            assert!(touch(&b, v), "its own new page");
        }
    }

    /// Finding 3: 4,000 threads, one after another, leave nothing behind while the program still runs.
    f03_ended_threads_leave_nothing {
        boot(1024);
        let p = new("sh");
        let frame = Box::leak(Box::new([0u64; 32]));
        let ktop = frame.as_ptr() as u64 + 256;
        (0..100).for_each(|_| thread_once(&p, ktop));
        others();
        let before = heap_out();
        (0..4000).for_each(|_| thread_once(&p, ktop));
        others();
        let left = heap_out().saturating_sub(before);
        println!("   4,000 threads left {left} bytes of kernel heap");
        assert!(left <= 4 << 10, "{left} bytes left");
    }

    /// Finding 3: 1,000 processes, each started and ended and waited for, leave nothing; also their range lists.
    f03_ended_processes_leave_nothing {
        boot(1024);
        let sh = holding("sh", 1);
        for k in 0..64 { // some ranges for the children to inherit
            assert_eq!(vm::munmap(&mut sh.lp.lock(), MMAP_BASE + k * 8192, PAGE), 0);
        }
        let run = |n: usize| (0..n).for_each(|_| {
            let c = fork(&sh, "c").unwrap();
            exits(&c);
            assert_eq!(proc::child(&sh, -1), (true, Some((c.pid, 0))));
            proc::reap(c.pid);
            drop(c);
            others();
            assert_eq!(proc::child(&sh, -1), (false, None));
        });
        run(50);
        let before = (heap_out(), used());
        run(1000);
        assert_eq!(proc::snapshot().iter().count(), 1);
        let left = heap_out().saturating_sub(before.0);
        println!("   1,000 processes left {left} bytes of kernel heap");
        assert_eq!(used(), before.1, "pages");
        assert!(left <= 4 << 10, "{left} bytes left");
    }

    /// Finding 3: a zombie nobody waits for keeps a small record, not its parent's range list.
    f03_a_zombie_keeps_a_small_record {
        boot(1024);
        let sh = new("sh");
        let h = map(&sh, 1 << 30, true) as u64;
        (0..20_000).for_each(|k| assert_eq!(vm::munmap(&mut sh.lp.lock(), h + PAGE + k * 8192, PAGE), 0));
        let before = heap_out();
        for _ in 0..20 {
            let c = fork(&sh, "c").unwrap();
            exits(&c);
            drop(c);
            others();
        }
        let each = heap_out().saturating_sub(before) / 20;
        println!("   a zombie keeps {each} bytes");
        assert!(each <= 64, "{each} bytes each");
        assert_eq!((0..20).filter(|_| proc::child(&sh, -1).1.map(|c| proc::reap(c.0)).is_some()).count(), 20);
        assert_eq!(proc::child(&sh, -1), (false, None));
    }

    /// Finding 3: a program that is ended in a call, or whose threads are, leaves no more than one that exits; and its children pass on.
    f03_killed_programs_leave_nothing {
        boot(1024);
        let sh = holding("sh", 1);
        let frame = Box::leak(Box::new([0u64; 32]));
        let ktop = frame.as_ptr() as u64 + 256;
        fn killed_in_a_call(_: u64) {
            let info = proc::cur_info().unwrap();
            let (lp, me) = (info.lp.clone(), thread::cur(&info));
            proc::killed((info, lp, me))
        }
        let run = |n: usize| (0..n).for_each(|_| {
            let c = fork(&sh, "c").unwrap();
            let grandchild = fork(&c, "g").unwrap();
            exits(&grandchild);
            as_task(&c, || thread::clone_thread(&mut c.lp.lock(), &c, ktop, 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
            let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
            c.killsig.store(9, SeqCst);
            c.end(None);
            on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, killed_in_a_call, 0);
            on_stack(task(&c), killed_in_a_call, 0);
            let pid = c.pid;
            drop((c, grandchild));
            others();
            assert_eq!(proc::child(&sh, -1), (true, Some((pid, 9))));
            proc::reap(pid);
            others();
        });
        run(1500); // the places of `slots.rs` stay: 256 lists, and each has one by then
        let before = (heap_out(), used());
        run(300);
        let left = heap_out().saturating_sub(before.0);
        println!("   300 killed families left {left} bytes of kernel heap");
        assert_eq!(used(), before.1);
        assert!(left <= 4 << 10, "{left} bytes left");
    }

    /// Finding 4: memory in page tables is a program's own: who holds the most in tables is who ends.
    f04_a_holder_of_page_tables_is_the_largest {
        boot(1024);
        let cargo = holding("cargo", 200);
        let hog = new("hog");
        let h = map(&hog, 400 << 30, true) as u64;
        // One page touched in each 2 MiB, and given back: with every page gone, the table that led to it is of no use either.
        for k in 0..20_000 {
            let va = h + k * 2 * MB;
            assert!(touch(&hog, va));
            assert_eq!(vm::madvise(&mut hog.lp.lock(), va, PAGE, 4), 0);
        }
        // Then tables that ARE in use: a page in each, none given back.
        let (mut k, before) = (20_000, ended());
        while usermem::room_linux() > 4 * PAGE { assert!(touch(&hog, h + k * 2 * MB)); k += 1 }
        assert_eq!(ended(), before);
        (0..4).for_each(|j| { touch(&hog, h + (k + j) * 2 * MB); });
        assert!(asked(&hog), "nobody, or the wrong one, was ended");
        assert!(!asked(&cargo), "cargo, with 200 MB, was ended for the holder of the tables");
    }

    /// Finding 4: what is unmapped takes its page tables with it.
    f04_munmap_gives_the_page_tables_back {
        boot(1024);
        let p = new("p");
        let u0 = used();
        let h = map(&p, 100 << 30, true) as u64;
        (0..5_000).for_each(|k| assert!(touch(&p, h + k * 2 * MB)));
        assert_eq!(vm::munmap(&mut p.lp.lock(), h, 100 << 30), 0);
        assert!(used() - u0 <= 4, "{} pages still held after munmap", used() - u0);
    }

    /// Finding 6: what a program makes the kernel hold in pipes is on its books, bounded, and refused when the kernel heap is out.
    f06_pipes_are_charged_and_may_be_refused {
        boot(1024);
        let p = new("p");
        let books = p.books.clone();
        let empty = books.size();
        let mut ends = vec![];
        while let Some(k) = books.keep(fd::PIPE_CAP) { ends.push(fd::new_pipe(0, k)) }
        assert_eq!(ends.len(), 512, "32 MiB of pipes");
        assert_eq!(books.size() - empty, 32 * MB);
        let to = |w: &fd::Desc, n: usize| match &*w.k.lock() { fd::Kind::PipeW(p) => { let v = vec![7; n]; DRY.store(true, Relaxed); let r = p.push(&v, false); DRY.store(false, Relaxed); r } _ => 0 };
        assert_eq!(to(&ends[0].1, 9), -12, "no heap and nothing to read");
        match &*ends[1].1.k.lock() { fd::Kind::PipeW(p) => assert_eq!(p.push(&[7; 100], false), 100), _ => panic!() }
        let room = to(&ends[1].1, 60_000);
        assert_eq!((room, to(&ends[1].1, 60_000)), (60_000, 5_436), "its room is there since the first byte");
        assert_eq!(to(&ends[1].1, 60_000), l::sys::RETRY, "it waits for its reader");
        ends.clear();
        assert_eq!(books.size(), empty);
    }

    /// Findings 4 and 7: a program's size is what its end gives back, whatever was shared, copied and unmapped before; the tables that go
    /// are those that lead to nothing.
    f07_the_size_is_what_the_end_gives_back {
        boot(1024);
        let p = holding("p", 40);
        let h = MMAP_BASE;
        let kids: Vec<_> = (0..3).map(|_| fork(&p, "c").unwrap()).collect();
        assert_eq!(p.books.share(), kids[2].books.share(), "shared alike");
        (0..5 * 256).for_each(|k| assert!(touch(&kids[0], h + k * PAGE)));
        assert_eq!(vm::munmap(&mut kids[1].lp.lock(), h, 20 * MB + 8 * PAGE), 0);
        assert_eq!(vm::madvise(&mut kids[2].lp.lock(), h + 21 * MB, 2 * MB, 4), 0);
        let all = std::iter::once(&p).chain(&kids);
        let sum: u64 = all.map(|i| { i.lp.lock().asp.measure(); i.books.share() }).sum();
        assert!(sum.abs_diff(used() * PAGE) <= 64 << 10, "the sizes make {sum}, the pool lent {}", used() * PAGE);
        assert!((0..40 * 256).all(|k| p.lp.lock().asp.is_mapped(h + k * PAGE)), "the parent lost a page");
        assert!((8..512).all(|k| kids[1].lp.lock().asp.is_mapped(h + 20 * MB + k * PAGE)), "a table in use went");
        kids.iter().for_each(exits);
        others();
        p.lp.lock().asp.measure();
        let (size, before) = (p.books.share(), used());
        exits(&p);
        others();
        assert_eq!(size / PAGE, before - used());
    }

    /// Finding 5: `munmap` keeps the limit of ranges that `mmap` keeps.
    f05_munmap_keeps_the_limit_of_ranges {
        boot(1024);
        let p = new("holes");
        let h = map(&p, 4 << 30, true) as u64;
        let mut lp = p.lp.lock();
        let mut said = 0;
        for k in 0..70_000 {
            said = vm::munmap(&mut lp, h + PAGE + k * 8192, PAGE);
            if said != 0 { break }
        }
        assert_eq!(said, -12, "ENOMEM at the limit");
        assert!(lp.asp.vm.vmas.len() <= 65_530, "{} ranges", lp.asp.vm.vmas.len());
        assert_eq!(vm::munmap(&mut lp, h, 4 << 30), 0, "all of it can still go");
    }

    /// Finding 5: a fork whose range list finds no kernel memory is refused.
    f05_a_fork_without_heap_is_refused {
        boot(1024);
        let p = new("p");
        let h = map(&p, 1 << 30, true) as u64;
        (0..20_000).for_each(|k| assert_eq!(vm::munmap(&mut p.lp.lock(), h + PAGE + k * 8192, PAGE), 0));
        let u = used();
        MOST.store(256 << 10, Relaxed);
        let c = p.lp.lock().asp.fork_cow().is_some();
        MOST.store(usize::MAX, Relaxed);
        assert!(!c);
        assert_eq!(used(), u, "pages of the child that was not made");
    }

    /// Finding 7: the pages a family shares are not counted once for each of it: the larger private holder ends.
    f07_shared_pages_are_counted_in_shares {
        boot(1024);
        let parent = holding("parent", 200);
        let kids: Vec<_> = (0..10).map(|_| fork(&parent, "child").unwrap()).collect();
        let private = holding("private", 190);
        let small = new("small");
        let at = fill(&small);
        assert!(touch(&small, at));
        assert!(asked(&private), "the holder of 190 MB of its own is who frees the most");
        assert!(!asked(&parent) && kids.iter().all(|k| !asked(k)), "the family lives");
    }

    /// Finding 8: a program that starts while memory is full gets its stack, and the largest is who ends.
    f08_exec_on_full_memory_makes_room {
        boot(1024);
        let _first = holding("sh", 2); // the end of the first program is the end of the run (SR11028)
        let big = holding("big", 300);
        let small = new("sh");
        fill(&big);
        assert_eq!(usermem::room_linux(), 0);
        let got = as_task(&small, || {
            let mut p = small.lp.lock();
            let base = l::STACK_TOP - l::STACK_PAGES * PAGE;
            (0..l::STACK_PAGES).take_while(|i| p.asp.map_new(base + i * PAGE, true, false)).count() as u64
        });
        assert_eq!(got, l::STACK_PAGES, "pages of the new program's stack");
        assert!(asked(&big) && !asked(&small));
    }

    /// Finding 8: when the one that asks is the largest it ends, and the terminal says why; one that is ending for another reason is not
    /// said to have wanted memory.
    f08_who_ends_is_told_the_true_reason {
        boot(1024);
        let base = l::STACK_TOP - l::STACK_PAGES * PAGE;
        let big = holding("big", 300);
        let stopped = new("stopped");
        fill(&big);
        stopped.kill.request();
        assert!(!as_task(&stopped, || stopped.lp.lock().asp.map_new(base, true, false)));
        assert!(!said().contains("stopped was stopped"));
        assert_eq!(stopped.oom.load(SeqCst), 0);
        assert!(!as_task(&big, || big.lp.lock().asp.map_new(base, true, false)));
        assert!(said().contains("big was stopped: the memory for programs is full."));
        assert_eq!(big.killsig.load(SeqCst), 9);
    }

    /// Finding 15: a fork that fills a shared mapping first is refused on full memory, and ends nobody.
    f15_a_fork_ends_nobody {
        boot(1024);
        let big = holding("big", 300);
        let p = new("p");
        assert!(as_task(&p, || vm::mmap(&mut p.lp.lock(), 0, 8 * MB, 3, 0x21, u64::MAX, 0)) > 0);
        fill(&big);
        assert!(as_task(&p, || p.lp.lock().asp.fork_cow()).is_none());
        assert!(!asked(&big) && !asked(&p), "a fork ended a program");
    }

    /// Finding 9: the card comes when little can be had, though much is kept of a file that a program maps; what nobody maps counts as
    /// free, and the count of it is right.
    f09_the_card_comes_when_kept_pages_are_mapped {
        boot(4096);
        let p = new("rustc");
        let f = map_file(&p, 512 * MB, 1);
        let read = |i: &Arc<ProcInfo>, n: u64| (0..n).for_each(|k| assert!(as_task(i, || vm::fault(f + k * PAGE, 4))));
        read(&p, 300 * 256);
        assert_eq!((pages::kept().1 >= 300 * 256, pages::idle_bytes() < MB), (true, true), "{:?} {}", pages::kept(), pages::idle_bytes());
        memcard::begin();
        let v = map(&p, 4096 * MB, true) as u64;
        let mut n = 0;
        while usermem::room_linux() > 64 * MB { assert!(touch(&p, v + n * PAGE)); n += 1 }
        NOW.fetch_add(1000, Relaxed);
        assert!(!memcard::look());
        assert!(said().contains("Memory is almost full: rustc is using "), "no card with 64 MB left");
        assert_eq!(vm::munmap(&mut p.lp.lock(), f, 512 * MB), 0);
        assert_eq!(pages::idle_bytes(), pages::kept().1 * PAGE, "nobody maps any");
        let room = usermem::room_linux();
        while pages::give_back() {}
        assert_eq!((pages::kept().1, pages::idle_bytes()), (0, 0));
        assert!(usermem::room_linux() >= room + 300 * MB);
    }

    /// Finding 10: while a program that was ended writes its changed file pages to a slow disk, no second one ends.
    f10_one_program_ends_while_the_disk_is_slow {
        boot(1024);
        let _first = holding("sh", 2);
        let big = holding("big", 300);
        let f = map_file(&big, 4 * MB, 3);
        big.lp.lock().asp.vm.who = "a".into(); // whose file it is
        assert!(as_task(&big, || big.lp.lock().asp.copy_out(f, &[1], false)));
        let (second, small) = (holding("second", 100), new("small"));
        let v = map(&small, 2 * MB, true) as u64;
        assert!(touch(&small, v));
        fill(&big);
        fs::BUSY.store(true, Relaxed);
        fs::BACK.store(NOW.load(Relaxed) + 25_000, Relaxed);
        assert!((1..40).all(|k| touch(&small, v + k * PAGE)));
        assert!(asked(&big) && NOW.load(Relaxed) > fs::BACK.load(Relaxed));
        assert!(!asked(&second) && !asked(&small), "a second program was ended");
        assert_eq!(ended(), 1);
    }

    /// Finding 11: a page costs the like in a full pool and in an empty one.
    f11_a_page_costs_the_same_in_a_full_pool {
        boot(4096);
        let (g, mut taken) = (2048u64, 0u64);
        let mut cost = |pct: u64| {
            while taken < g * 511 * pct / 100 { frames::alloc_page().unwrap(); taken += 1 }
            // The least of some goes: the host has other work.
            (0..8).map(|_| {
                let t = std::time::Instant::now();
                (0..500).for_each(|_| { frames::alloc_page().unwrap(); });
                taken += 500;
                t.elapsed().as_nanos() / 500
            }).min().unwrap()
        };
        let (low, high) = (cost(1).max(1), cost(90));
        println!("   a page: {low} ns at 1 %, {high} ns at 90 %");
        assert!(high <= low * 6, "{low} ns, then {high} ns");
    }

    /// Finding 14: a window's memory is found although kept pages of files lie in every 2 MiB piece.
    f14_kept_pages_do_not_spoil_every_piece {
        boot(2048);
        let p = new("rustc");
        let f = map_file(&p, 64 * MB, 1);
        assert!(f as i64 > 0);
        let v = map(&p, 1024 * MB, true) as u64;
        // A page of the file, then half of a 2 MiB piece of its own, over and over.
        let mut n = 0;
        while frames::free_bytes() > 1040 * MB { // below that nothing more is kept
            if n % 256 == 0 { assert!(as_task(&p, || vm::fault(f + (n / 256) * 16 * PAGE, 4))) }
            assert!(touch(&p, v + n * PAGE));
            n += 1;
        }
        assert!(pages::kept().1 > 100, "{} pages kept", pages::kept().1);
        exits(&p);
        others();
        let free = frames::free_bytes();
        let mut got = 0;
        while window_run(2 * MB) { got += 2 * MB }
        println!("   free {} MB, in whole pieces {} MB", free / MB, got / MB);
        assert!(got + 16 * MB >= free, "{} MB of {} MB", got / MB, free / MB);
    }

    /// Finding 15: what is only a hint ends nobody.
    f15_a_hint_ends_nobody {
        boot(1024);
        let big = holding("big", 300);
        let spare = AddrSpace::new().unwrap();
        fill(&big);
        let p = mk("p", 1, spare, None).unwrap();
        let r = as_task(&p, || vm::mmap(&mut p.lp.lock(), 0, 8 * MB, 3, 0x22 | 0x4000 | 0x8000, u64::MAX, 0));
        assert!(r > 0);
        assert!(!asked(&big) && !asked(&p), "MAP_POPULATE ended a program");
    }

    /// The reader's b03, its last step apart: there the room is eaten to nothing first, and then `big` ends for a page that is not there.
    /// Here the page is asked for while the 61 MB are there; after that the room is eaten, and nothing is left above the reserve.
    f34_two_native_growths_are_counted_once {
        boot(2048);
        let big = holding("big", 700);
        let small = new("small");
        let sv = map(&small, MB, true) as u64;
        let mut own = vec![];
        let mut take = |mb: u64| (0..mb * 256).for_each(|_| own.push(frames::alloc_page().unwrap()));
        while usermem::room_linux() > 122 * MB { take(2) }
        let grant = || usermem::ask(usermem::Ask { slot: 3, pool: usermem::Pool::Frames, bytes: 60 * MB, kernel_extra: 0, limit: u64::MAX, what: usermem::What::Heap }).ok().unwrap();
        let (a, b) = (grant(), grant());
        take(60);
        usermem::cancel(b);
        let room = usermem::room_linux() / MB;
        assert!((58..=62).contains(&room), "{room}");
        assert!(touch(&small, sv) && !asked(&big) && !asked(&small));
        while usermem::room_linux() > 0 { take(2) }
        let over = frames::free_bytes() as i64 / MB as i64 - usermem::reserve(2048 * MB) as i64 / MB as i64;
        println!("   room {room} MB; eaten to nothing, {over} MB are free above the reserve");
        assert!(over <= 0);
        usermem::settle(a, 60 * MB);
    }

    /// The harness writer's 2: a program that makes one thread and calls `execve`, over and over, uses up no places.
    f35_threads_that_exec_ends_give_their_places_back {
        boot(1024);
        let p = new("p");
        let k = Box::leak(Box::new([0u64; 32])).as_ptr() as u64 + 256;
        for n in 0..300 {
            let r = as_task(&p, || thread::clone_thread(&mut p.lp.lock(), &p, k, 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
            assert!(r > 0, "clone number {} answers {r}", n + 1);
            sched::SPAWNED.lock().unwrap().take();
            as_task(&p, || thread::exec_kill_others(&p));
            others();
        }
    }

    /// Its 4: a process of the last run ends after the next has begun, and has the number of one there.
    f36_a_late_end_takes_no_child_of_the_next_run {
        boot(1024);
        let _old = [new("old1"), new("old2")];
        let old = new("old3");
        proc::reset_session();
        let _new = [new("sh"), new("make")];
        let c = new("cargo");
        assert_eq!(c.pid, old.pid);
        let kid = fork(&c, "rustc").unwrap();
        old.finish(9);
        assert_eq!(kid.ppid.load(SeqCst), c.pid);
        c.finish(0);
        assert_eq!(kid.ppid.load(SeqCst), 1);
    }

    /// Its 3: the kernel takes memory while only a Linux page is being asked for; a native grant after it is still kept from Linux programs.
    f37_a_native_promise_is_kept_beside_a_linux_ask {
        boot(1024);
        let ask = |what: usermem::What<'static>, bytes: u64| usermem::ask(usermem::Ask { slot: usermem::SLOT_NONE, pool: usermem::Pool::Frames, bytes, kernel_extra: 0, limit: u64::MAX, what }).ok().unwrap();
        let linux = ask(usermem::What::Linux, PAGE);
        let run = frames::alloc_run(64 * MB).unwrap();
        let before = usermem::room_linux();
        let native = ask(usermem::What::Heap, 60 * MB);
        assert_eq!((before - usermem::room_linux()) / MB, 60);
        usermem::commit(linux); // no page was taken for it, so there is one more
        assert_eq!((before + PAGE - usermem::room_linux()) / MB, 60);
        usermem::cancel(native);
        frames::free_run(run);
    }

    /// Its 5: native programs have broken pieces of the row that Linux programs keep out of. What is loose there is not told as room.
    f38_the_room_that_is_told_is_there {
        boot(1024);
        let mut runs: Vec<_> = (0..384).map_while(|_| frames::alloc_run_top(2 * MB)).collect();
        let mut pages = vec![];
        while let Some(f) = frames::alloc_page() { pages.push(f) }
        let kept: Vec<u64> = pages.iter().copied().step_by(64).collect();
        pages.iter().filter(|f| !kept.contains(f)).for_each(|f| { frames::free_page(*f); });
        runs.drain(..150).for_each(|r| { frames::free_run(r); });
        while usermem::room_linux() >= PAGE { assert!(vm::pool_alloc().is_some(), "{} MB of room are told and no page is given", usermem::room_linux() / MB) }
        // All given back: the count of what is loose is 0 again, and the room as at the start.
        kept.iter().for_each(|f| { frames::free_page(*f); });
        runs.drain(..).for_each(|r| { frames::free_run(r); });
        assert_eq!(frames::loose(), 0);
    }

    /// Its change 3: in the rests of a fork the pages that parent and child have by then come back with the parent.
    f39_a_fork_under_way_is_its_makers {
        boot(2048);
        let h = holding("hog", 800);
        let n = h.books.number;
        let least = std::sync::Arc::new(AtomicU64::new(u64::MAX));
        static AT: AtomicU64 = AtomicU64::new(0);
        static LEAST: AtomicU64 = AtomicU64::new(u64::MAX);
        AT.store(n as u64, Relaxed);
        *fs::diskwait::HOOK.lock().unwrap() = Some(|| { LEAST.fetch_min(l::holders::comes_back(who(&[AT.load(Relaxed)])).0, Relaxed); });
        let c = fork(&h, "copy").unwrap();
        *fs::diskwait::HOOK.lock().unwrap() = None;
        least.store(LEAST.load(Relaxed), Relaxed);
        println!("   least in the rests: {} MB of 800; after it {} MB", least.load(Relaxed) / 256, l::holders::comes_back(who(&[n])).0 / 256);
        assert!((800 * 256..u64::MAX).contains(&least.load(Relaxed)));
        assert!(l::holders::comes_back(who(&[n])).0 < 256, "the child is a program of its own now");
        assert!(l::holders::comes_back(who(&[n as usize, c.books.number as usize])).0 >= 800 * 256);
    }

    /// a03, a05, a06 and a11 again, as the second reader ruled: a shell is the first program, as on the machine, and in a06 the twelve have one
    /// starter. What they ask is unchanged, and the originals stand in `advtests.rs`. They wait for the rule of VICTIM-RULE.md.
    /// In r03 the lock is held for less than the 31 s that memory is waited for. Past that both readers rule that one more is chosen, and a03 holds it
    /// longer (f42 is that case).
    r03_a_hog_whose_lock_is_held_still_ends {
        boot(1024);
        let _sh = holding("sh", 2);
        let hog = holding("hog", 300);
        for _ in 0..2 { let c = fork(&hog, "c").unwrap(); exits(&c); others(); proc::reap(c.pid); others() }
        let cargo = holding("cargo", 60);
        let small = new("small");
        full(0);
        let held = hog.lp.lock();
        for _ in 0..100 { assert!(as_task(&small, || oom::again(&mut fs::diskwait::Wait::alone(), None))) }
        assert!(asked(&hog) && !asked(&cargo) && !asked(&small));
        drop(held);
        others(); others();
        let v = map(&small, MB, true) as u64;
        assert!((0..256).all(|k| touch(&small, v + k * PAGE)) && !asked(&cargo) && ended() == 1);
    }
    r04_a_thread_being_made_ends_with_its_process {
        boot(1024);
        let _sh = holding("sh", 2);
        let hog = holding("hog", 300);
        let cargo = holding("cargo", 60);
        let small = new("small");
        let sv = map(&small, 4 * MB, true) as u64;
        assert!(touch(&small, sv));
        let ptid = map(&hog, PAGE * 512, true) as u64;
        fill(&hog);
        let tid = as_task(&hog, || thread::clone_thread(&mut hog.lp.lock(), &hog, Box::leak(Box::new([0u64; 32])).as_ptr() as u64 + 256, 0x10f00 | 0x100000, 0x1000, ptid, 0, 0, [0; 6]));
        let made = sched::SPAWNED.lock().unwrap().take();
        println!("   clone answered {tid}; a thread was made: {}", made.is_some());
        for _ in 0..600 { others() }
        assert!(touch(&small, sv + PAGE) && !hog.is_live() && !asked(&cargo));
    }
    r05_the_family_that_holds_the_memory_ends {
        boot(1024);
        let _sh = holding("sh", 2);
        let parent = holding("parent", 300);
        let _kids: Vec<_> = (0..12).map(|_| fork(&parent, "kid").unwrap()).collect();
        let cargo = holding("cargo", 40);
        let small = new("small");
        full(4);
        let at = fill(&small);
        (0..4).for_each(|k| { touch(&small, at + k * PAGE); });
        assert!(!asked(&cargo), "a program of 40 MB ended for a family of 300 MB");
    }
    r06_many_small_ones_do_not_end_the_one {
        boot(1024);
        let sh = holding("sh", 2);
        let cargo = holding("cargo", 40);
        let starter = holding("starter", 1);
        let bomb: Vec<_> = (0..12).map(|_| { let i = mk("bomb", starter.pid, AddrSpace::new().unwrap(), Some(&starter)).unwrap(); let v = map(&i, 34 * MB, true) as u64; (0..34 * 256).for_each(|k| assert!(touch(&i, v + k * PAGE))); i }).collect();
        full(2);
        let at = fill(&bomb[0]);
        (0..4).for_each(|k| { touch(&bomb[0], at + k * PAGE); });
        assert!(!asked(&cargo) && !asked(&sh));
    }
    r11_the_mapper_of_a_file_is_reckoned_at_what_its_end_gives {
        boot(4096);
        let _sh = holding("sh", 2);
        let m = new("mapper");
        let f = map_file(&m, 512 * MB, 1);
        (0..300 * 256).for_each(|k| assert!(as_task(&m, || vm::fault(f + k * PAGE, 4))));
        let cargo = holding("cargo", 200);
        let small = new("small");
        full(8);
        let at = fill(&small);
        (0..4).for_each(|k| { touch(&small, at + k * PAGE); });
        assert!(asked(&m) && !asked(&cargo));
    }
    /// A promise of its own: programs that a person typed one by one in one shell are nobody's swarm. The largest ends, whatever it is, and
    /// the shell and the others go on.
    r07_typed_in_one_shell_the_largest_ends_alone {
        boot(1024);
        let sh = holding("sh", 2);
        let cargo = holding("cargo", 40);
        let jobs: Vec<_> = (0..12).map(|_| holding("job", 34)).collect();
        full(2);
        let small = new("small");
        let at = map(&small, 64 * MB, true) as u64;
        let mut k = 0;
        while ended() == 0 { touch(&small, at + k * PAGE); k += 1 }
        assert!(asked(&cargo) && !asked(&sh) && jobs.iter().all(|j| !asked(j)));
    }

    /// Finding 16: a program is ended for want of memory while the kernel heap has nothing.
    f16_the_ending_needs_no_heap {
        boot(1024);
        let big = holding("big", 300);
        let at = fill(&big);
        DRY.store(true, Relaxed);
        let r = touch(&big, at);
        DRY.store(false, Relaxed);
        assert!(!r && asked(&big));
        let said = said();
        assert!(said.contains("big was stopped: the memory for programs is full."), "{said:?}");
    }

    /// No call keeps the core long, however large the program (SR10956): the longest piece of each, with 1 GiB held, on the host.
    f17_a_large_program_does_not_hold_the_core {
        use fs::diskwait::longest;
        boot(3072);
        let big = holding("big", 1024);
        let mut worst = vec![];
        let mut note = |what: &str, piece: u64, all: u64| {
            println!("   {what}: longest {piece} us, in all {all} us for 1 GiB");
            if piece > 10_000 { worst.push(format!("{what}: {piece} us")) }
        };
        let (c, a, b) = longest(|| as_task(&big, || fork(&big, "c").unwrap()));
        note("fork", a, b);
        let (_, a, b) = longest(|| as_task(&big, || big.lp.lock().asp.measure()));
        note("size", a, b);
        exits(&c);
        NOW.fetch_add(1000, Relaxed);
        let (_, a, b) = longest(|| proc::gc());
        note("sweep, shared pages", a, b);
        let (r, a, b) = longest(|| as_task(&big, || vm::mprotect(&mut big.lp.lock(), vm::MMAP2_BASE, 1024 * MB, 1)));
        assert_eq!(r, 0);
        note("mprotect", a, b);
        assert_eq!(as_task(&big, || vm::mprotect(&mut big.lp.lock(), vm::MMAP2_BASE, 1024 * MB, 3)), 0);
        let c = as_task(&big, || fork(&big, "c").unwrap());
        let (r, a, b) = longest(|| as_task(&c, || vm::munmap(&mut c.lp.lock(), vm::MMAP2_BASE, 1024 * MB)));
        assert_eq!(r, 0);
        note("munmap, shared pages", a, b);
        exits(&big);
        NOW.fetch_add(1000, Relaxed);
        let (_, a, b) = longest(|| proc::gc());
        note("sweep, own pages", a, b);
        assert!(big.freed.load(SeqCst));
        assert!(worst.is_empty(), "more than 10 ms: {worst:?}");
    }

    /// To find that no kept page can go is not a walk over all that are kept, and to find the one that can is short (SR10956).
    f17_a_full_cache_does_not_hold_the_core {
        boot(4096);
        let (p, q) = (new("rustc"), new("cc"));
        let f = map_file(&p, 2048 * MB, 1);
        let n = 1000 * 256;
        (0..n).for_each(|k| assert!(as_task(&p, || vm::fault(f + k * PAGE, 4))));
        assert!(pages::kept().1 >= n - 16);
        while pages::idle_bytes() != 0 { pages::give_back(); }
        let (r, none, _) = fs::diskwait::longest(|| pages::give_back());
        assert!(!r);
        let last = pages::kept().1 - 1;
        assert_eq!(vm::munmap(&mut p.lp.lock(), f + last * PAGE, PAGE), 0);
        let (r, one, _) = fs::diskwait::longest(|| pages::give_back());
        println!("   kept pages, {} MB: none to give {none} us, one {one} us", pages::kept().1 / 256);
        assert!(r && none < 1000 && one < 10_000, "{none} {one}");
        drop(q);
    }

    /// A kill lands between two pieces of a long call: what it had done is undone or left for the end, and all of it goes back (SR10956).
    f17_a_kill_lands_between_the_pieces {
        use fs::diskwait::{BREATHS, END_AT};
        boot(2048);
        drop(new("warm"));
        end_all();
        let u0 = used();
        let long = |f: &dyn Fn(&mut LinuxProc) -> bool| {
            let p = holding("p", 256);
            END_AT.store(BREATHS.load(Relaxed) + 2, Relaxed);
            let before = BREATHS.load(Relaxed);
            assert!(!as_task(&p, || f(&mut p.lp.lock())), "it went on to its end");
            assert_eq!(p.lp.lock().asp.pages() > 128 * 256, true, "much was still to do");
            assert!(p.kill.is_requested() && BREATHS.load(Relaxed) >= before + 2);
            END_AT.store(u64::MAX, Relaxed);
            p.reaped.store(true, SeqCst);
            drop(p);
            others();
            others();
            assert_eq!(used(), u0, "pages left");
        };
        long(&|p| p.asp.fork_cow().is_some());
        long(&|p| vm::munmap(p, MMAP_BASE, 256 * MB) == 0);
        long(&|p| vm::madvise(p, MMAP_BASE, 256 * MB, 4) == 0);
        assert_eq!(usermem::drift(), 0);
    }

    /// The surface of a large screen is found while Linux programs hold all they may, also when the lowest memory is in short ranges; and
    /// they hold no less for it (SR10959).
    f20_a_surface_is_found_when_programs_hold_all {
        boot_in(2048 + 16 * 34, 16, 32); // as much as the reserve, in ranges too short for the surface
        let total = frames::pool_total();
        let p = new("p");
        fill(&p);
        let free = frames::free_bytes();
        println!("   free {} MB of {} MB", free / MB, total / MB);
        assert!(free <= usermem::reserve(total) + 4 * MB, "programs could have had more");
        assert!((0..4).all(|_| window_run(64 * MB)), "no 64 MB in a row with {} MB free", frames::free_bytes() / MB);
    }

    /// While one gives a large program's memory back, with rests, another that wants a page ends nobody for it (SR10956).
    f17_memory_on_its_way_back_is_waited_for {
        boot(1024);
        let (big, second, small) = (holding("big", 300), holding("second", 100), new("small"));
        exits(&big);
        let mut lp = big.lp.lock();
        big.freed.store(true, SeqCst); // as `give_back` does; the frames follow piece by piece
        let again = || as_task(&small, || oom::again(&mut fs::diskwait::Wait::alone(), None));
        assert!(again());
        assert!(!asked(&second) && !asked(&small), "a program was ended for memory that is on its way");
        assert!(proc::snapshot().iter().any(|i| i.pid == big.pid), "its record went before its memory");
        lp.asp.free_frames();
        drop(lp);
        others();
        assert!(!proc::snapshot().iter().any(|i| i.pid == big.pid && !i.freed.load(SeqCst)));
        assert!(again() && asked(&second), "nobody gives any back, and the largest ends");
    }

    /// The table of who waits for the disk has a slot for each task that asks, also when the heap has nothing for a while (SR10957).
    f18_every_sleeper_has_a_slot {
        use drivers::parktab::{self, BLOCK};
        let take = |t: u64| { let s = parktab::take(t); if let Some(s) = s { s.keep.store(true, SeqCst) } s.is_some() };
        assert!((1..=1000).all(take), "a task without a slot");
        assert!((1..=1000).all(|t| parktab::of(t).is_some_and(|s| s.keep.load(SeqCst))));
        (1..=1000).for_each(|t| assert_eq!(parktab::dead(t), 1));
        let n = parktab::size();
        for round in 0..100u64 { (1..=900).for_each(|t| { let t = 2000 + round * 1000 + t; let s = parktab::take(t).unwrap(); assert!(!s.keep.load(SeqCst)); s.give(t) }) }
        assert_eq!(parktab::size(), n, "it grew with nobody waiting");
        // The heap refuses: those that are left are given out, and the next asks again.
        (1..=n as u64 - 40).for_each(|t| assert!(take(t)));
        DRY.store(true, Relaxed);
        let more = (10_000..10_100).take_while(|t| take(*t)).count();
        DRY.store(false, Relaxed);
        assert_eq!(more, 40);
        assert!(take(20_000), "the heap has room again");
        assert!(parktab::size() == n + BLOCK);
    }

    /// The image of a program is laid out as the page-by-page map did it, and the largest one keeps nothing of the kernel heap (SR10958).
    f19_an_image_needs_no_list_of_its_pages {
        use l::{elf::{Plan, Seg, PIE_BASE}, exec};
        boot(1024);
        let img = |segs: Vec<Seg>| exec::Image {
            full: "/x".into(), pin: Arc::new(fs::openobj::Pin { key: fs::openobj::ObjKey::Native(9), path: "/x".into() }),
            plan: Plan { entry: 0, segs, phdr_va: 0, phnum: 0, phent: 56, pie: true }, size: 4 << 30, read: 64,
        };
        let seg = |off, at, filesz, memsz, flags| Seg { off, vaddr: PIE_BASE + at, filesz, memsz, flags };
        // 1 GiB in one segment: the kernel heap gives no piece of more than 4 KB meanwhile.
        let mut a = AddrSpace::new().unwrap();
        MOST.store(4096, Relaxed);
        let before = heap_out();
        let i = img(vec![seg(0, 0, 0x1234, 1 << 30, 6)]);
        assert_eq!(exec::load(&mut a, &i), Ok(()));
        MOST.store(usize::MAX, Relaxed);
        assert!(heap_out() - before < 4096, "{} bytes", heap_out() - before);
        a.free_frames();
        // Images by chance, against the rule stated page by page.
        let mut s = 99u64;
        let mut rnd = move |n: u64| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s % n };
        for round in 0..400 {
            let mut at = 0;
            let segs: Vec<Seg> = (0..1 + rnd(5)).map(|k| {
                let start = at + rnd(3) * 4096 + [0, rnd(4096)][rnd(2) as usize];
                let filesz = [0, rnd(30_000), 4096 * rnd(6)][rnd(3) as usize];
                let memsz = filesz + [0, rnd(30_000)][rnd(2) as usize];
                at = start + memsz;
                seg(k * 100_000 + start % 4096, start, filesz, memsz, 4 | 2 * (rnd(2) as u32))
            }).collect();
            let mut a = AddrSpace::new().unwrap();
            let i = img(segs.clone());
            let r = exec::load(&mut a, &i);
            if segs.iter().all(|s| s.memsz == 0 && s.vaddr % 4096 == 0) { assert!(r.is_err()); a.free_frames(); continue }
            assert_eq!(r, Ok(()), "round {round}");
            for va in (PIE_BASE..PIE_BASE + at + 8192).step_by(4096) {
                let here: Vec<&Seg> = segs.iter().filter(|s| va >= s.vaddr & !4095 && va < (s.vaddr + s.memsz + 4095) & !4095).collect();
                let v = a.vm.find(va);
                if here.is_empty() { assert!(v.is_none() && !a.is_mapped(va)); continue }
                let w = here.iter().any(|s| s.flags & 2 != 0);
                assert_eq!(v.map_or_else(|| a.pte(va).unwrap() & 2 != 0, |v| v.w), w);
                let mut got = [0u8; 4096];
                if v.is_some_and(|v| v.file.is_some()) {
                    let v = v.unwrap();
                    got = std::array::from_fn(|k| ((v.foff + va - v.start + k as u64) % 251) as u8);
                } else {
                    assert!(a.copy_in(va, &mut got));
                }
                for (k, g) in got.iter().enumerate() {
                    let b = va + k as u64;
                    let from = segs.iter().rfind(|s| b >= s.vaddr && b < s.vaddr + s.filesz);
                    assert_eq!(*g, from.map_or(0, |s| ((s.off + b - s.vaddr) % 251) as u8), "round {round}, byte {:#x}", b - PIE_BASE);
                }
            }
            a.free_frames();
        }
    }

    /// What the reader tried and could not break: every page is charged once and given back, over random calls.
    books_every_page_is_counted_once {
        boot(1024);
        drop(new("warm"));
        end_all();
        let state = || (used(), usermem::held_total(usermem::Pool::Frames), frames::free_bytes());
        let u0 = state();
        let mut s = 12345u64;
        let mut rnd = move |n: u64| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s % n };
        for round in 0..12 {
            let mut ps = vec![new("r")];
            let mut maps: Vec<Vec<(u64, u64)>> = vec![vec![]];
            for _ in 0..4000 {
                let k = rnd(ps.len() as u64) as usize;
                let i = ps[k].clone();
                match rnd(12) {
                    0 => {
                        let len = (1 + rnd(600)) * PAGE;
                        let kind = if rnd(4) == 0 { 0x21 } else { 0x22 };
                        let m = vm::mmap(&mut i.lp.lock(), 0, len, 3, kind, u64::MAX, 0);
                        if m > 0 { maps[k].push((m as u64, len)) }
                    }
                    1 if ps.len() < 12 => if let Some(c) = fork(&i, "c") { ps.push(c); let m = maps[k].clone(); maps.push(m) },
                    2 | 3 if !maps[k].is_empty() => {
                        let (a, n) = maps[k][rnd(maps[k].len() as u64) as usize];
                        let o = rnd(n / PAGE) * PAGE;
                        let len = (1 + rnd((n - o) / PAGE)) * PAGE;
                        let mut p = i.lp.lock();
                        match rnd(4) {
                            0 => { vm::munmap(&mut p, a + o, len); }
                            1 => { vm::mprotect(&mut p, a + o, len, [0, 1, 3][rnd(3) as usize]); }
                            2 => { vm::madvise(&mut p, a + o, len, 4); }
                            _ => { vm::brk(&mut p, BRK_BASE + rnd(400) * PAGE + 7); }
                        }
                    }
                    4 if ps.len() > 1 && rnd(4) == 0 => { exits(&i); i.reaped.store(true, SeqCst); ps.remove(k); maps.remove(k); others() }
                    _ if !maps[k].is_empty() => {
                        let (a, n) = maps[k][rnd(maps[k].len() as u64) as usize];
                        let va = a + rnd(n / PAGE) * PAGE;
                        let p = i.lp.lock();
                        if rnd(2) == 0 { p.asp.copy_out(va + 8, b"hello", false); } else { p.asp.copy_in(va, &mut [0u8; 8]); }
                    }
                    _ => {}
                }
                if rnd(50) == 0 {
                    for q in &ps {
                        let p = q.lp.lock();
                        assert_eq!(p.asp.leaves(0, 1 << 47).filter(|e| e.1 & (1 << 52) != 0).count(), p.asp.pages(), "held against the leaves");
                    }
                }
            }
            drop(ps);
            end_all();
            assert_eq!(state(), u0, "round {round}");
        }
        assert_eq!(usermem::drift(), 0);
    }

    /// Advmem2 1: a child that is being made while the run ends is not made, and one that would join later is refused.
    f21_nobody_joins_a_run_that_is_over {
        boot(1024);
        let p = holding("forker", 40);
        let u = used();
        for shared in [false, true] {
            if shared { assert!(as_task(&p, || vm::mmap(&mut p.lp.lock(), 0, 2 * MB, 3, 0x21, u64::MAX, 0)) > 0) }
            *fs::diskwait::HOOK.lock().unwrap() = Some(proc::end_run);
            assert!(as_task(&p, || p.lp.lock().asp.fork_cow()).is_none(), "a child's space was made");
        }
        let late = AddrSpace::new().unwrap();
        assert!(mk("late", p.pid, late, Some(&p)).is_none(), "a child joined");
        assert_eq!(proc::snapshot().iter().count(), 1);
        others();
        others();
        assert_eq!(p.books.pages.load(Relaxed), 0);
        assert!(used() < u - 40 * 256);
    }

    /// Advmem2 1, 2: memory goes back when the last task has left, by whichever way each leaves; nobody joins a process that ends.
    f21_memory_waits_for_the_last_task {
        boot(1024);
        let ktop = Box::leak(Box::new([0u64; 32])).as_ptr() as u64 + 256;
        let clone = |p: &Arc<ProcInfo>| as_task(p, || thread::clone_thread(&mut p.lp.lock(), p, ktop, 0x10f00, 0x1000, 0, 0, 0, [0; 6]));
        for ended in [false, true] {
            let p = holding("p", 4);
            assert!(clone(&p) > 0);
            let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
            exits(&p); // the leader's own `exit`: the thread goes on
            for _ in 0..4 { others() }
            assert!(p.is_live() && !p.gone() && p.books.pages.load(Relaxed) >= 1024);
            if ended { p.end(None) }
            proc::gc();
            assert!(p.books.pages.load(Relaxed) >= 1024, "freed under a task");
            assert_eq!(clone(&p) > 0, !ended, "a thread of a process that ends");
            if let Some((id, cr3, kill)) = sched::SPAWNED.lock().unwrap().take() { on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, p.pid as u64) }
            if !ended { on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, p.pid as u64) }
            others();
            assert!(p.gone() && !p.is_live());
            assert_eq!((p.books.pages.load(Relaxed), p.books.tables.load(Relaxed)), (0, 0));
        }
    }

    /// Report 2, B: a program that writes as fast as the shell takes does not keep the call from returning; and nothing is lost or left.
    f22_a_turn_of_output_ends {
        assert!(fd::out_room());
        let (mut pend, mut n) = (String::new(), 0u64);
        for _ in 0..3 {
            let mut got = 0u64;
            fd::out_push(&b"y\n".repeat(2048));
            lines::drain_out(&mut pend, &mut |_| { got += 1; fd::out_push(b"y\n"); assert!(got < 100_000, "it does not return") }, false);
            n = n.max(got);
        }
        println!("   the longest turn gave {n} lines");
        assert!(n >= 512 && n <= 1024);
        let mut got = 0;
        lines::drain_out(&mut pend, &mut |_| { got += 1; fd::out_push(b"y\n") }, true);
        assert!(got <= 128 * 1024 && fd::out_len() == got * 2);
        fd::out_clear();
        fd::out_push(&b"line\n".repeat(20_000));
        let (mut turns, mut got) = (0, 0);
        while fd::out_len() > 0 { lines::drain_out(&mut pend, &mut |s| { assert_eq!(s, "line"); got += 1 }, false); turns += 1 }
        assert_eq!(got, 20_000);
        assert!(turns <= 40, "{turns} turns");
    }

    /// Report 2, F: a typed line is shown at Enter, behind the program's prompt, and the next line stands alone.
    f22_a_typed_line_is_shown_at_enter {
        assert!(fd::out_room());
        let (mut pend, got) = (String::new(), std::cell::RefCell::new(vec![]));
        let mut out = |s: &str| got.borrow_mut().push(s.to_string());
        fd::out_push(b"name? ");
        lines::drain_out(&mut pend, &mut out, false);
        lines::echo(&mut pend, "hello", &mut out);
        assert_eq!(*got.borrow(), ["name? hello"]);
        fd::out_push(b"answer\n");
        lines::drain_out(&mut pend, &mut out, false);
        assert_eq!(*got.borrow(), ["name? hello", "answer"]);
    }

    /// Report 2, E: a parent that never waits stops itself and nobody else; the children of a program that faults leave nothing, and the
    /// first program does not find them among its own.
    f23_who_does_not_wait_stops_only_itself {
        boot(1024);
        let (root, bad, good) = (new("root"), new("bad"), new("good"));
        for _ in 0..proc::DEAD_MOST { let c = fork(&bad, "c").unwrap(); exits(&c); others() }
        assert!(proc::waits_for_none(&bad) && !proc::waits_for_none(&good) && !proc::waits_for_none(&root));
        assert_eq!(proc::room_for_one(), Some(0));
        for how in 0..3 {
            let mid = fork(&good, "mid").unwrap();
            let (d, e) = (fork(&mid, "alive").unwrap(), fork(&mid, "ended").unwrap());
            exits(&e);
            match how { 0 => exits(&mid), 1 => { mid.finish(11); mid.end(None) } _ => mid.end(None) }
            others(); others();
            assert_eq!(d.ppid.load(SeqCst), 1, "way {how}: its child is under nobody");
            assert!(proc::find(d.pid).is_some(), "a signal finds it");
            assert!(proc::child(&root, d.pid as i64) == (false, None));
            exits(&d);
            others(); others();
            assert_eq!(proc::child(&good, -1).1.map(|c| c.0), Some(mid.pid));
            proc::reap(mid.pid);
        }
        others();
        let h = heap_out();
        exits(&bad);
        others(); others();
        assert_eq!(proc::snapshot().iter().count(), 2);
        let _ = h;
    }

    /// Report 2, D: what a person is shown is right whoever came and went, and also while the program is in a call.
    f24_the_shown_size_is_the_present_one {
        boot(1024);
        let p = holding("p", 100);
        let c = fork(&p, "c").unwrap();
        let lp = p.lp.lock();
        for i in [&p, &c] { assert!(i.books.size() / MB == 100, "{}", i.books.size() / MB) }
        drop(lp);
        assert!(touch(&c, MMAP_BASE));
        assert_eq!(vm::munmap(&mut c.lp.lock(), MMAP_BASE, 60 * MB), 0);
        assert_eq!((p.books.size() / MB, c.books.size() / MB), (100, 40));
        exits(&c); others(); others();
        assert_eq!(p.books.size() / MB, 100);
    }

    /// Advmem2 6: all programs together make the kernel keep no more than a bound, and who asks takes in the same step.
    f25_the_heap_has_a_limit_for_all {
        boot(1024);
        let mut kept = vec![];
        for k in 0..6 {
            let p = new("p");
            while let Some(c) = p.books.keep(fd::PIPE_CAP) { kept.push(c) }
            println!("   after program {k}: {} MB", kept.len() / 16);
        }
        // Two at 24 MB each and what the first did not leave; every other one its sure MB.
        assert_eq!(kept.len() * fd::PIPE_CAP, (48 + 4) << 20);
        kept.clear();
        let p = new("q");
        allocator::FREE.store((33 << 20) + 1, SeqCst);
        assert!(p.books.keep(2 << 20).is_none() && p.books.keep(1 << 20).is_some(), "the floor counts what is asked");
        for k in 0..40_000 { if vm::munmap(&mut p.lp.lock(), MMAP_BASE + k * 8192, PAGE) != 0 { break } }
        let h = map(&p, 1 << 30, true) as u64;
        (0..20_000).for_each(|k| assert_eq!(vm::munmap(&mut p.lp.lock(), h + PAGE + k * 8192, PAGE) & !0, 0));
        allocator::FREE.store((32 << 20) + 4096, SeqCst);
        assert!(fork(&p, "c").is_none(), "a copy of the list went under the floor");
        allocator::FREE.store(200 << 20, SeqCst);
        assert!(fork(&p, "c").is_some());
    }

    /// Report 2, G: one file mapped five times takes its frames once, and nobody ends for it.
    f26_a_file_mapped_many_times_is_one_file {
        boot(2048);
        let r = new("reader");
        for _ in 0..5 { let f = map_file(&r, 460 * MB, 1); (0..460 * 256).for_each(|k| assert!(as_task(&r, || vm::fault(f + k * PAGE, 4)))) }
        let v = map(&r, MB, true) as u64;
        assert!(r.books.size() > 2048 * MB);
        assert!(touch(&r, v) && ended() == 0, "{}", said());
    }

    /// SR10976: forks, ends, new images, writes to shared pages, and files mapped several times, at random: the books are those of a walk.
    f27_who_holds_what_is_always_known {
        boot(1024);
        let mut r = 0x9E3779B97F4A7C15u64;
        let mut rnd = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
        let mut ps = vec![(new("p"), vec![])];
        for step in 0..3000 {
            let k = rnd(ps.len() as u64) as usize;
            match rnd(10) {
                0 | 1 if ps.len() < 14 => { let (p, v) = (ps[k].0.clone(), ps[k].1.clone()); ps.push((fork(&p, "c").unwrap(), v)); }
                2 if ps.len() > 1 => { let (p, _) = ps.swap_remove(k); if rnd(2) == 0 { exits(&p) } else { p.end(None) } drop(p); others(); others(); }
                3 if step % 3 == 0 => { ps[k].0.lp.lock().asp.reset(); ps[k].1.clear(); }
                4 => { let v = map_file(&ps[k].0, 64 * PAGE, 1); ps[k].1.push((v, 64, false)); }
                5 => { let v = map_file(&ps[k].0, 16 * PAGE, 3); ps[k].1.push((v, 16, true)); }
                6 => { let v = map(&ps[k].0, 100 * PAGE, true) as u64; ps[k].1.push((v, 100, true)); }
                7 if !ps[k].1.is_empty() => { let n = rnd(ps[k].1.len() as u64) as usize; let (v, n, _) = ps[k].1.swap_remove(n); assert_eq!(vm::munmap(&mut ps[k].0.lp.lock(), v, n * PAGE), 0); }
                _ => for (v, n, w) in ps[k].1.clone() { for _ in 0..n / 2 {
                    let va = v + rnd(n) * PAGE;
                    if w && rnd(2) == 0 { assert!(touch(&ps[k].0, va)) } else if !ps[k].0.lp.lock().asp.is_mapped(va) { assert!(as_task(&ps[k].0, || vm::fault(va, 4))) }
                } },
            }
            if step % 20 == 0 { books_are_right(true) }
        }
        println!("   {} programs, {:?} sets and unknown frames", ps.len(), l::holders::fill());
        assert_eq!(l::holders::WRONG.load(Relaxed), 0);
    }

    /// SR10976: pages of a file that every program maps by its own choice are of more sets than there are: a program's own pages are known
    /// all the same, and with the programs the unknown goes.
    f28_when_the_sets_run_out {
        boot(4096);
        let ps: Vec<_> = (0..15).map(|k| holding(&format!("p{k}"), 1 + k)).collect();
        let mut r = 0x9E3779B97F4A7C15u64;
        for p in &ps { let v = map_file(p, 20_000 * PAGE, 1); for k in 0..20_000 { r ^= r << 13; r ^= r >> 7; r ^= r << 17; if r % 2 == 0 { assert!(as_task(p, || vm::fault(v + k * PAGE, 4))) } } }
        let (sets, unknown) = l::holders::fill();
        println!("   {sets} sets, {unknown} frames unknown");
        assert!(unknown > 0);
        let c = fork(&ps[14], "child").unwrap();
        let both = who(&[ps[14].books.number, c.books.number]);
        let own = l::holders::comes_back(both).0;
        assert!((15 * 256..15 * 256 + 100).contains(&own), "{own}");
        let t = std::time::Instant::now();
        let n: u64 = (0..200).map(|k| l::holders::comes_back(both | who(&[k * 5])).0).sum();
        println!("   200 sums over all sets: {:?} ({n})", t.elapsed());
        exits(&c); for p in &ps { exits(p) }
        drop((c, ps));
        others(); others();
        while pages::give_back() {}
        assert_eq!((l::holders::fill(), used()), ((0, 0), 0));
    }

    /// SR11020: one program with twelve copies has every set there is in use, for each page is held by another choice of the thirteen. What
    /// a program started after that holds by itself is known all the same.
    f41_a_family_cannot_blind_the_books {
        boot(4096);
        let p = new("p");
        let n = 8191u64;
        let v = map(&p, n * PAGE, true) as u64;
        (0..n).for_each(|k| assert!(touch(&p, v + k * PAGE)));
        let mut fam = vec![p.clone()];
        for _ in 0..12 { fam.push(fork(&p, "c").unwrap()) }
        for k in 0..n { for (b, i) in fam.iter().enumerate() { if (k + 1) >> b & 1 == 0 { assert_eq!(vm::munmap(&mut i.lp.lock(), v + k * PAGE, PAGE), 0) } } }
        println!("   sets and unknown frames: {:?}", l::holders::fill());
        books_are_right(true);
        let hog = holding("hog", 1000);
        let (back, more) = l::holders::comes_back(who(&[hog.books.number]));
        println!("   a program of 1,000 MB after it: {} MB come back, at most {} more pages", back / 256, more);
        assert!(back == 1000 * 256 && more == 0);
        let all = fam.iter().map(|i| i.books.number as usize).collect();
        let (back, more) = l::holders::comes_back(all);
        println!("   the family: {back} pages known, at most {more} more, of {n}");
        assert!(back < n && back + more == n);
        // One of the family takes pages of its own: known too. And with the family everything is known again.
        let v = map(&fam[5], 100 * MB, true) as u64;
        (0..100 * 256).for_each(|k| assert!(touch(&fam[5], v + k * PAGE)));
        assert!(l::holders::comes_back(who(&[fam[5].books.number])).0 >= 100 * 256);
        books_are_right(true);
        for i in &fam { exits(i) }
        drop((fam, p));
        others(); others();
        assert_eq!(l::holders::fill().1, 0);
        assert_eq!(l::holders::comes_back(everyone()), (1000 * 256, 0));
        assert_eq!(l::holders::WRONG.load(Relaxed), 0);
    }

    /// SR11025: while the memory of one that was chosen is on its way, a second program that lacks a page ends nobody. If it never comes,
    /// one more is chosen; if that comes to nothing too, whoever asks ends alone, and the terminal says why.
    f42_the_second_who_asks_waits {
        boot(1024);
        let _first = holding("sh", 2);
        let (big, second, third) = (holding("big", 300), holding("second", 100), holding("third", 50));
        let (a, b) = (new("a"), new("b"));
        let asks = |i: &Arc<ProcInfo>| as_task(i, || oom::again(&mut fs::diskwait::Wait::alone(), None));
        let (h1, h2) = (big.lp.lock(), second.lp.lock()); // nobody can sweep these
        assert!(asks(&a) && asked(&big));
        for _ in 0..50 { assert!(asks(&b) && asks(&a)) }
        assert!(!asked(&second) && !asked(&third) && ended() == 1, "one more was ended for memory that is on its way");
        NOW.fetch_add(31_000, Relaxed);
        assert!(asks(&b) && asked(&second) && !asked(&third), "it never came: one more");
        for _ in 0..50 { assert!(asks(&a)) }
        assert!(!asked(&third) && ended() == 2);
        said();
        NOW.fetch_add(31_000, Relaxed);
        assert!(!asks(&b) && asked(&b) && !asked(&third) && !asked(&a), "nobody else ends when two came to nothing");
        let t = said();
        println!("   {t}");
        assert!(t.contains("b was stopped") && t.contains("the disk"));
        drop((h1, h2));
        others(); others();
        assert!(asks(&a) && asked(&third), "the memory came after all: the rule again");
    }

    /// SR11025: a copy that shares all it has gives no page back: nobody waits for it.
    f43_nobody_waits_for_nothing {
        boot(1024);
        let _first = holding("sh", 2);
        let big = holding("big", 300);
        let c = fork(&big, "copy").unwrap();
        let a = new("a");
        c.end(None);
        let hold = c.lp.lock();
        assert_eq!(l::holders::comes_back(who(&[c.books.number])), (0, 0));
        assert!(as_task(&a, || oom::again(&mut fs::diskwait::Wait::alone(), None)));
        assert!(asked(&big), "it waited for a copy that has nothing of its own");
        drop(hold);
    }

    /// SR11025: programs end one after the other for ever, as in a build, and another takes each page that comes back: the wait for a page
    /// has an end all the same.
    f44_a_wait_for_a_page_has_a_limit {
        boot(1024);
        let a = new("a");
        let mut w = fs::diskwait::Wait::alone();
        let t0 = NOW.load(Relaxed);
        let mut n = 0;
        loop {
            let i = holding("cc", 2);
            i.end(None);
            let hold = i.lp.lock();
            NOW.fetch_add(5_000, Relaxed);
            if !as_task(&a, || oom::again(&mut w, None)) { break }
            n += 1;
            drop(hold);
            others(); others();
            assert!(n < 1000, "no end after {} s", (NOW.load(Relaxed) - t0) / 1000);
        }
        println!("   it waited {} s", (NOW.load(Relaxed) - t0) / 1000);
        assert!(asked(&a) && ended() == 1);
    }

    /// SR11026: who took the last of the memory is in the record: what each had when 128 MB were left, and what it has at the choice.
    f45_who_took_the_last_is_recorded {
        boot(1024);
        let idle = holding("idle", 100);
        (0..3).for_each(|_| l::holders_sample());
        let (hog, late) = (new("hog"), new("late"));
        fill(&hog);
        assert_eq!(ended(), 0);
        assert!(as_task(&late, || oom::again(&mut fs::diskwait::Wait::alone(), None)) && asked(&hog));
        let r = oom::record();
        println!("   {:?}", r.iter().filter(|x| x.0 != 0).map(|x| (x.0, x.1 / 256, x.2 / 256, x.3 / 256)).collect::<Vec<_>>());
        let of = |i: &Arc<ProcInfo>| *r.iter().find(|x| x.0 == i.pid).unwrap();
        assert_eq!(r[0].0, hog.pid);
        let (h, i) = (of(&hog), of(&idle));
        let least = 128 * MB / PAGE; // SR11040
        assert!((least - 512..least + 512).contains(&(h.3 - h.2)), "{h:?}, {least}");
        assert!(i.2 == i.3 && i.3 >= 100 * 256);
        assert!(i.1 == i.3 && h.1 == 0, "ten seconds ago");
    }

    /// SR11040: "when 128 MB were left" is 128 MB on a larger machine too, where a quarter of the reserve is 160.
    f62_the_record_is_of_128_mb {
        boot(5120); // the host's own limit does not allow 6 GB
        full(700);
        let _first = new("first");
        let (hog, late) = (new("hog"), new("late"));
        fill(&hog);
        assert!(as_task(&late, || oom::again(&mut fs::diskwait::Wait::alone(), None)) && asked(&hog));
        let h = oom::record()[0];
        println!("   the hog took {} MB after the record", (h.3 - h.2) / 256);
        assert!((126..130).contains(&((h.3 - h.2) / 256)));
    }

    /// The reader's b04 with the kernel's taking in another task than the one that asked: it is no part of the promise (SR11021).
    f46_a_promise_is_drawn_by_its_own_task {
        boot(2048);
        let (p, asker, other) = (new("p"), new("asker"), new("other"));
        while usermem::room_linux() > 200 * MB { std::mem::forget(frames::alloc_run(2 * MB).unwrap()) }
        let g = as_task(&asker, || usermem::ask(usermem::Ask { slot: 3, pool: usermem::Pool::Frames, bytes: 60 * MB, kernel_extra: 0, limit: u64::MAX, what: usermem::What::Heap }).ok().unwrap());
        as_task(&other, || std::mem::forget(frames::alloc_run(60 * MB).unwrap()));
        assert!((78..=82).contains(&(usermem::room_linux() / MB)), "{}", usermem::room_linux() / MB);
        let at = map(&p, 1024 * MB, true) as u64;
        let mut n = 0;
        while usermem::room_linux() > 0 { assert!(touch(&p, at + n * PAGE)); n += 1 }
        assert!(frames::free_bytes() / MB >= 512 + 58);
        as_task(&asker, || std::mem::forget(frames::alloc_run(60 * MB).unwrap()));
        assert!(frames::free_bytes() / MB >= 510);
        usermem::settle(g, 60 * MB);
        assert!(usermem::room_linux() < 2 * MB);
    }

    /// SR11022: folders of any names read in windows of any size give every name once; one that changes meanwhile is begun again or is right.
    f33_a_folder_in_windows {
        let mut r = 0x9E3779B97F4A7C15u64;
        let mut rnd = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
        let (mut again, mut asks) = (0, 0);
        for _ in 0..3000 {
            let mut names: Vec<String> = (0..rnd(60)).map(|k| format!("{k}{}", "n".repeat(rnd(50) as usize))).collect();
            let most = 64 + rnd(200) as usize;
            let drop_at = if rnd(2) == 0 { rnd(12) } else { u64::MAX };
            let mut had = names.clone();
            let mut got = vec![];
            let mut k = 0;
            let whole = l::folder::read::<()>(most, |at, n| {
                if k == drop_at && !names.is_empty() { let i = rnd(names.len() as u64) as usize; let gone = names.remove(i); had.retain(|x| *x != gone) }
                k += 1; asks += 1;
                let all: Vec<u8> = names.iter().enumerate().flat_map(|(i, x)| format!("{x}{}\n", if i % 3 == 0 { "/" } else { "" }).into_bytes()).collect();
                Ok(all.iter().copied().skip(at as usize).take(n).collect())
            }, |n, _| { got.push(n.to_string()); Ok(()) }).unwrap();
            if !whole { again += 1; continue }
            for n in &had { assert_eq!(got.iter().filter(|x| *x == n).count(), 1, "{n}: windows of {most}") }
        }
        println!("   {asks} windows, {again} folders begun again");
        assert!(again > 0);
    }

    /// SR11022: whoever waits for the turn to list a folder waits no longer than for a busy disk.
    f47_the_turn_to_list_has_a_bound {
        let first = l::folder::Turn::wait().ok().unwrap();
        fn later() { NOW.fetch_add(1000, Relaxed); *fs::diskwait::HOOK.lock().unwrap() = Some(later) }
        later();
        let t0 = NOW.load(Relaxed);
        assert_eq!(l::folder::Turn::wait().err(), Some(-11));
        assert!((30_000..33_000).contains(&(NOW.load(Relaxed) - t0)));
        drop(first);
        assert!(l::folder::Turn::wait().is_ok());
    }

    /// SR11022: a call waits for its process's lock, and meanwhile its thread is ended by another's `execve`: it does nothing, and holds nothing.
    f48_an_ended_thread_begins_no_call {
        boot(1024);
        let p = new("p");
        static HELD: AtomicU64 = AtomicU64::new(0);
        static WHO: AtomicU64 = AtomicU64::new(0);
        fn ends() {
            // SAFETY: the guard below, leaked there and dropped here once; the switch outlives the test's process.
            unsafe { drop(Box::from_raw(HELD.load(Relaxed) as *mut sync::MutexGuard<'static, LinuxProc>)); (*(WHO.load(Relaxed) as *const sched::KillSwitch)).request() }
        }
        let lp: &'static Arc<sync::Mutex<LinuxProc>> = Box::leak(Box::new(p.lp.clone()));
        HELD.store(Box::into_raw(Box::new(lp.lock())) as u64, Relaxed);
        WHO.store(Arc::as_ptr(&p.kill) as u64, Relaxed);
        *sched::YIELD.lock().unwrap() = Some(ends);
        assert!(as_task(&p, || thread::begin(&p.lp).is_none()));
        assert!(p.lp.try_lock().is_some(), "the lock is still held");
    }

    /// SR11042: `execve` may take the old program away when no other thread is left, not when they have been asked to end.
    f63_execve_waits_for_the_other_threads {
        boot(1024);
        let p = new("p");
        let alone = || as_task(&p, || thread::exec_kill_others(&p));
        assert!(alone(), "a program without threads waits for nobody");
        let ktop = Box::leak(vec![0u64; 64].into_boxed_slice()).as_ptr() as u64 + 512;
        assert!(as_task(&p, || thread::clone_thread(&mut p.lp.lock(), &p, ktop, 0x10f00, 0x1000, 0, 0, 0, [0; 6])) > 0);
        let (id, cr3, kill) = sched::SPAWNED.lock().unwrap().take().unwrap();
        assert!(!alone() && kill.is_requested() && !alone());
        on_stack(Task { id, cr3, kill: Arc::as_ptr(&kill), own: true }, exit_call, p.pid as u64);
        assert!(alone() && !p.is_ending() && !asked(&p));
    }

    /// SR11022: a write for a child that has ended and given its memory back goes nowhere.
    f49_nothing_is_written_for_one_that_is_gone {
        boot(1024);
        let p = new("p");
        let v = map(&p, MB, true) as u64;
        p.store(v, &[7; 8]);
        let mut b = [0u8; 8];
        assert!(p.lp.lock().asp.copy_in(v, &mut b) && b == [7; 8]);
        exits(&p);
        others(); others();
        assert!(p.freed.load(SeqCst) && used() == 0);
        // The next program has its top table, and a page at the same address.
        let q = new("q");
        assert_eq!(q.pml4, p.pml4);
        assert_eq!(map(&q, MB, true) as u64, v);
        q.store(v, &[5; 8]);
        p.store(v, &[9; 8]);
        assert!(q.lp.lock().asp.copy_in(v, &mut b) && b == [5; 8], "it was written into another program: {b:?}");
    }

    /// SR10976: what it costs: a page taken, forked, written after the fork and given back.
    f29_what_the_books_cost {
        boot(2048);
        let p = new("p");
        let v = map(&p, 256 * MB, true) as u64;
        let n = 256 * 256;
        let t = std::time::Instant::now();
        (0..n).for_each(|k| assert!(touch(&p, v + k * PAGE)));
        let a = t.elapsed(); let t = std::time::Instant::now();
        let c = fork(&p, "c").unwrap();
        let b = t.elapsed(); let t = std::time::Instant::now();
        (0..n).for_each(|k| assert!(touch(&c, v + k * PAGE)));
        let d = t.elapsed(); let t = std::time::Instant::now();
        assert_eq!(vm::munmap(&mut c.lp.lock(), v, 256 * MB), 0);
        let e = t.elapsed();
        let t = std::time::Instant::now();
        (0..n).for_each(|k| l::two_moves(0x10_1000_0000 + k * PAGE));
        println!("   ns a page: touched {}, forked {}, copied {}, unmapped {}; one move in the books {}", a.as_nanos() / n as u128, b.as_nanos() / n as u128, d.as_nanos() / n as u128, e.as_nanos() / n as u128, t.elapsed().as_nanos() / (2 * n) as u128);
    }

    /// Advmem2 11: a call that has used up its time on a busy disk needs a page while the memory of a program that ended by itself is on
    /// its way back: it waits for that, and does not end for it.
    f30_memory_that_comes_back_is_waited_for {
        boot(1024);
        let big = holding("big", 300);
        let small = new("small");
        let v = map(&small, MB, true) as u64;
        while usermem::room_linux() > 0 { std::mem::forget(frames::alloc_run(2 * MB).unwrap()) }
        exits(&big);
        assert!(!big.freed.load(SeqCst));
        NOW.fetch_add(40_000, Relaxed);
        big.exit_tick.store(arch::ticks(), SeqCst);
        fs::diskwait::CALL_T0.store(arch::ms() - 31_000, Relaxed);
        let got = as_task(&small, || small.lp.lock().asp.writable_range(v, 100));
        assert!(got && !asked(&small) && ended() == 0, "{}", said());
    }

    /// Advmem2 12: every walk over pages lets the core go in between. How often is counted. How long a piece takes is also up to what else the host
    /// does (the caches are everybody's): a piece is too long if it is so three times.
    f31_no_walk_holds_the_core {
        boot(4096);
        let mut long = walks();
        for _ in 0..2 {
            if long.is_empty() { break }
            println!("   too long: {long:?}. Once more");
            let again = walks();
            long.retain(|w| again.contains(w));
        }
        assert!(long.is_empty(), "too long each time: {long:?}");
    }

    /// SR10978: the search for pages in a row by whole words finds what the search page by page found: the highest that are free.
    f32_pages_in_a_row_are_the_highest_free {
        boot(64);
        let mut all: Vec<u64> = std::iter::from_fn(|| frames::alloc_page()).collect();
        all.sort();
        let piece = all[0] & !(2 * MB - 1);
        let mine: Vec<u64> = all.iter().copied().filter(|f| f & !(2 * MB - 1) == piece).collect();
        assert_eq!(mine.len(), 511);
        let mut r = 88172645463325252u64;
        let mut rnd = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
        let (mut found, mut none) = (0, 0);
        for _ in 0..4000 {
            let one_in = 1 + rnd(40);
            // One page stays taken, for a piece that is all free is whole again.
            let keep = rnd(511) as usize;
            let mut free = [false; 512];
            for k in 0..511 { if k != keep && rnd(one_in) != 0 { free[k + 1] = true; assert!(frames::free_page(mine[k])) } }
            let n = 2 + rnd(if one_in > 20 { 300 } else { 40 }) as usize;
            let want = (1..=512 - n).rev().find(|k| free[*k..*k + n].iter().all(|f| *f)).map(|k| piece + k as u64 * PAGE);
            let got = frames::alloc_run(n as u64 * PAGE);
            assert_eq!(got.as_ref().map(frames::run_pa), want, "{n} pages");
            if let Some(g) = got { found += 1; frames::free_run(g) } else { none += 1 }
            for _ in 0..free.iter().filter(|f| **f).count() { frames::alloc_page().unwrap(); }
        }
        println!("   found {found}, none {none}");
        assert!(found > 500 && none > 500);
    }
}

/// The memory of a window's surface, as `wm::runs` takes it.
fn window_run(bytes: u64) -> bool { usermem::run(bytes).is_some() }

fn end_all() {
    for i in proc::snapshot() { i.kill.request(); i.reaped.store(true, SeqCst) }
    others();
    others();
    assert!(proc::snapshot().iter().next().is_none());
}

/// What walks over many pages, and which of it held the core for over 2.5 ms of its time.
fn walks() -> Vec<String> {
    use fs::diskwait::longest;
    let mut worst = vec![];
    static FROM: AtomicU64 = AtomicU64::new(0);
    let mut note = |what: &str, piece: u64, all: u64| {
        let rests = fs::diskwait::BREATHS.load(Relaxed) - FROM.load(Relaxed);
        println!("   {what}: longest {piece} us, in all {all} us, {rests} rests");
        assert!(rests >= 50 || !what.contains("1 GiB"), "{what}: {rests} rests");
        if piece > 2_500 { worst.push(what.to_string()) }
    };
    let n = 1024 * 256;
    let p = new("p");
    p.lp.lock().asp.vm.who = "a".into();
    let f = map_file(&p, n * PAGE, 3);
    (0..n).for_each(|k| assert!(as_task(&p, || vm::fault(f + k * PAGE, 4))));
    let (r, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); as_task(&p, || vm::msync(&mut p.lp.lock(), f, n * PAGE, 0)) });
    assert_eq!(r, 0);
    note("msync, 1 GiB and nothing changed", a, b);
    let (r, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); as_task(&p, || vm::mprotect(&mut p.lp.lock(), f, n * PAGE, 1)) });
    assert_eq!(r, 0);
    note("mprotect, 1 GiB", a, b);
    assert_eq!(as_task(&p, || vm::mprotect(&mut p.lp.lock(), f, n * PAGE, 3)), 0);
    { let lp = p.lp.lock(); (0..n).for_each(|k| l::stored(&lp.asp, f + k * PAGE)); }
    exits(&p);
    NOW.fetch_add(1000, Relaxed);
    let (_, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); proc::gc() });
    assert!(p.freed.load(SeqCst));
    note("sweep, 1 GiB changed", a, b);
    drop(p);
    others();
    let p = new("p");
    let at = 0x100_0000_0000u64 + (2 << 30);
    (0..n).for_each(|k| assert!(p.lp.lock().asp.map_new(at + k * PAGE, true, false)));
    let (r, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); as_task(&p, || vm::mprotect(&mut p.lp.lock(), at, n * PAGE, 1)) });
    assert_eq!(r, 0);
    note("mprotect of 1 GiB of the image", a, b);
    exits(&p);
    drop(p);
    others(); others();
    let p = new("p");
    let f = map_file(&p, n * PAGE, 1);
    (0..n - 6000).for_each(|k| assert!(as_task(&p, || vm::fault(f + k * PAGE, 4))));
    assert!(pages::kept().1 > n - 10_000);
    assert_eq!(as_task(&p, || vm::munmap(&mut p.lp.lock(), f, n * PAGE)), 0);
    fs::CHANGE.fetch_add(1, Relaxed);
    let f = map_file(&p, n * PAGE, 1);
    let (r, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); as_task(&p, || vm::fault(f, 4)) });
    assert!(r);
    note("the first page of a changed file, 1 GiB kept", a, b);
    exits(&p);
    drop(p);
    others(); others();
    while pages::give_back() {}
    // Every other page of all but the last pieces.
    let got: Vec<u64> = (0..4000 * 256).map_while(|_| frames::alloc_page()).collect();
    got.iter().filter(|f| **f / PAGE % 2 == 0).for_each(|f| { frames::free_page(*f); });
    let (r, a, b) = longest(|| { FROM.store(fs::diskwait::BREATHS.load(Relaxed), Relaxed); frames::alloc_run(64 << 10) });
    assert!(r.is_some());
    note("16 pages in a row, of 4 GiB in single pages", a, b);
    got.iter().filter(|f| **f / PAGE % 2 == 1).for_each(|f| { frames::free_page(*f); });
    let _ = frames::free_run(r.unwrap());
    worst
}
