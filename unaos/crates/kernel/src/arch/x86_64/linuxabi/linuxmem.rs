// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! `tests linuxmem` (LEDGER SR10809): Linux programs that take all the memory they can get cost the machine nothing it needs.
//!
//! 1. `MEMHOG.LNX` fills memory until mmap refuses and makes 15 children; then again with half of that, so that there is room for 15.
//!    Each fork gives a child or -ENOMEM. The kernel heap must not have paid for it, every frame must be back, and a program must start.
//! 2. Two programs hold 200 MiB and all the rest; `STAT.ELF`, and `LUMEN.ELF`, whose image is asked of the frames, are started
//!    meanwhile and must run.
//! 3. A small program touches new memory beside a large one when all is taken: the large one is ended, the small one goes on.
//! While two hold, and while the large one ends, the books of who holds what (`holders.rs`) are reckoned again by a walk over all pages.
//! 4. Before that the person is told, by a card and in the terminal; the card's button ends the run; Activity lists all three programs.
//!
//! `:: LINUXMEM: held_mib= forked= half_mib= half_forked= heap_paid_kb= frames_back= after= desktop_program= largest_ends= card= books= -> PASS ::`

use alloc::string::String;
use core::sync::atomic::Ordering;

use super::{run_path, vm};

const HOG: &str = "/apps/MEMHOG.LNX";
/// What the kernel heap may be lower by, at the worst, while the program runs: its stacks, descriptors and ranges.
const HEAP_MOST: usize = 24 << 20;

fn word(cap: &str, k: &str) -> u64 {
    cap.split_whitespace().find_map(|w| w.strip_prefix(k)).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Start `path` as a launch does, its file charged to the heap and its image to the frames, and see it run for two seconds.
fn desktop_program(path: &str) -> &'static str {
    use crate::arch::{sched, syscall};
    let Ok(size) = super::sys::vfs(|mt| mt.stat(path)).map(|s| s.size) else { return "no-file" };
    let Ok(_copy) = crate::usermem::image_copy_charge(path, size) else { return "no-room-for-the-file" };
    let Ok(bytes) = super::sys::vfs(|mt| mt.read(path, 0, size as usize)) else { return "not-read" };
    let Ok((pid, slot, _)) = syscall::spawn_user_image_bg_argv(&bytes, &[path]) else { return "refused" };
    let s = slot as usize; // its own: the last one begun may be another's
    let end = crate::arch::ms() + 2_000;
    while crate::arch::ms() < end {
        sched::yield_now();
    }
    let runs = matches!(syscall::bg_poll(pid, false), syscall::BgPoll::Running);
    serial_println!("[linuxmem] {} pid={} runs={} held_kb={} refused={}", path, pid, runs, crate::usermem::held(s, crate::usermem::Pool::Frames) >> 10, crate::usermem::refusals(s));
    let none = crate::usermem::refusals(s) == 0;
    let _ = syscall::bg_kill(pid, slot);
    let _ = syscall::bg_poll(pid, true);
    match (runs, none) {
        (true, true) => "ok",
        (true, false) => "refused-memory",
        _ => "ended",
    }
}

pub fn selftest() {
    if super::sys::vfs(|mt| mt.stat(HOG)).is_err() {
        serial_println!(":: LINUXMEM: no {} -> SKIP ::", HOG);
        return;
    }
    super::pages::say("linuxmem");
    let run = |mib: &str| {
        let mut cap = String::new();
        let r = run_path(HOG, &[HOG, mib], 300_000, false, &mut |l| {
            cap.push_str(l);
            cap.push('\n');
        });
        (matches!(r, Ok(rep) if rep.pass && rep.exit == "0") && cap.lines().any(|l| l.starts_with("memhog ok ")), cap)
    };
    let (used, heap) = (vm::POOL_PAGES_USED.load(Ordering::Acquire), crate::allocator::heap_free());
    vm::HEAP_LEAST.store(usize::MAX, Ordering::Release);
    let (ok, cap) = run("1000000");
    let held = word(&cap, "held_mib=");
    let (ok2, cap2) = run(alloc::format!("{}", held / 2).as_str());
    let paid = heap.saturating_sub(vm::HEAP_LEAST.load(Ordering::Acquire));
    for l in cap.lines().take(6).chain(cap2.lines().take(6)) {
        serial_println!("[linuxmem] {}", l);
    }
    // The kept pages of files went to make room and may have come back: fewer frames in use than before is no loss.
    let back = vm::POOL_PAGES_USED.load(Ordering::Acquire) <= used + 4096;
    let (after, _) = run("64");
    // 2: the program of the desktop is started from the run's own loop, while both hold.
    let mut stat = "not-asked";
    let mut books = (0, 0);
    let mut look = || {
        let (n, bad) = super::holders::check_all();
        books = (books.0 + n, books.1 + bad);
    };
    let two = run_path(HOG, &[HOG, "two"], 300_000, false, &mut |l| {
        serial_println!("[linuxmem] {}", l);
        look();
        if l == "memhog holding" {
            stat = match desktop_program("/apps/STAT.ELF") {
                "ok" => desktop_program("/apps/LUMEN.ELF"),
                r => r,
            };
        }
    });
    let two = matches!(two, Ok(rep) if rep.pass && rep.exit == "0");
    // 3
    let ends = super::oom::ENDED.load(Ordering::Acquire);
    let mut told = false;
    let small = run_path(HOG, &[HOG, "small"], 300_000, false, &mut |l| {
        serial_println!("[linuxmem] {}", l);
        look();
        told |= l.contains(" was stopped: the memory for programs is full.");
    });
    let small = matches!(small, Ok(rep) if rep.pass && rep.exit == "0") && told && super::oom::ENDED.load(Ordering::Acquire) == ends + 1;
    // 4: the button is pressed when the terminal says so.
    let (cards, mut said, mut stopped, mut listed) = (super::memcard::CARDS.load(Ordering::Acquire), 0, false, 0);
    let t0 = crate::arch::ms();
    let card = run_path(HOG, &[HOG, "two"], 300_000, false, &mut |l| {
        serial_println!("[linuxmem] {}", l);
        stopped |= l.ends_with(" was stopped from the memory card.");
        if l.starts_with("Memory is almost full: ") {
            said += 1;
            listed = crate::video::activity::linux_listed();
            serial_println!("[linuxmem] the card's button after {} ms: {}", crate::arch::ms() - t0, super::memcard::press());
        }
    });
    let gone = super::proc::snapshot().iter().all(|i| !i.is_live());
    let cards = super::memcard::CARDS.load(Ordering::Acquire) - cards;
    serial_println!("[linuxmem] card: posted={} said={} stopped={} listed={} gone={} ms={}", cards, said, stopped, listed, gone, crate::arch::ms() - t0);
    let card = !matches!(card, Ok(rep) if rep.pass) && cards == 1 && said == 1 && stopped && listed == 3 && gone;
    let (sets, unknown) = super::holders::fill();
    serial_println!("[linuxmem] books: spaces_checked={} wrong={} sets={} unknown={}", books.0, books.1, sets, unknown);
    let pass = books.0 > 0 && books.1 == 0 && card && ok && ok2 && word(&cap2, "forked=") == 15 && two && stat == "ok" && small && after && back && held > 256 && paid < HEAP_MOST;
    serial_println!(
        ":: LINUXMEM: held_mib={} forked={} half_mib={} half_forked={} heap_paid_kb={} frames_back={} after={} desktop_program={} largest_ends={} card={} books={} -> {} ::",
        held, word(&cap, "forked="), word(&cap2, "held_mib="), word(&cap2, "forked="), paid >> 10, if back { "yes" } else { "no" }, if after { "ok" } else { "fail" }, stat, if small { "ok" } else { "fail" }, if card { "ok" } else { "fail" }, if books.0 > 0 && books.1 == 0 { "ok" } else { "fail" }, if pass { "PASS" } else { "FAIL" }
    );
}
