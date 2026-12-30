// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! `tests linuxmem` (LEDGER SR10809): a Linux program that takes all the memory it can get and then forks costs the machine nothing it
//! needs. `MEMHOG.LNX` fills memory until it is refused and makes 15 children; then again with half of that memory, so that there is
//! room for 15 children that share it. Each fork gives a child or -ENOMEM. The
//! kernel heap must not have paid for it, every frame must be back afterwards, and a program must start.
//!
//! `:: LINUXMEM: held_mib= forked= half_mib= half_forked= heap_paid_kb= frames_back= after= -> PASS ::`

use alloc::string::String;
use core::sync::atomic::Ordering;

use super::{run_path, vm};

const HOG: &str = "/apps/MEMHOG.LNX";
/// What the kernel heap may be lower by, at the worst, while the program runs: its stacks, descriptors and ranges.
const HEAP_MOST: usize = 24 << 20;

fn word(cap: &str, k: &str) -> u64 {
    cap.split_whitespace().find_map(|w| w.strip_prefix(k)).and_then(|v| v.parse().ok()).unwrap_or(0)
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
        (matches!(r, Ok(rep) if rep.pass && rep.exit == "0") && cap.starts_with("memhog ok "), cap)
    };
    let (used, heap) = (vm::POOL_PAGES_USED.load(Ordering::Acquire), crate::allocator::heap_free());
    vm::HEAP_LEAST.store(usize::MAX, Ordering::Release);
    let (ok, cap) = run("1000000");
    let held = word(&cap, "held_mib=");
    let (ok2, cap2) = run(alloc::format!("{}", held / 2).as_str());
    let paid = heap.saturating_sub(vm::HEAP_LEAST.load(Ordering::Acquire));
    for l in cap.lines().take(4).chain(cap2.lines().take(4)) {
        serial_println!("[linuxmem] {}", l);
    }
    // The kept pages of files went to make room and may have come back: fewer frames in use than before is no loss.
    let back = vm::POOL_PAGES_USED.load(Ordering::Acquire) <= used + 4096;
    let (after, _) = run("64");
    let pass = ok && ok2 && word(&cap2, "forked=") == 15 && after && back && held > 256 && paid < HEAP_MOST;
    serial_println!(
        ":: LINUXMEM: held_mib={} forked={} half_mib={} half_forked={} heap_paid_kb={} frames_back={} after={} -> {} ::",
        held, word(&cap, "forked="), word(&cap2, "held_mib="), word(&cap2, "forked="), paid >> 10, if back { "yes" } else { "no" }, if after { "ok" } else { "fail" }, if pass { "PASS" } else { "FAIL" }
    );
}
