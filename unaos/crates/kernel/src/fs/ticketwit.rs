// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). The wait for a commit's ticket (`fs/unafs.rs` `splitwrite`): `tests ticketwait` and `tests ticketrace`.

/// `tests ticketwait` (LEDGER SR10885): a read beside a commit of 3 s, by the old rule (it must be refused, or the fault is not shown) and
/// by the rule as it is.
/// `:: TICKETWAIT: held_ms=3000 old=<busy|answered>/<ms> now=<busy|answered>/<ms> -> PASS|FAIL ::`
pub fn ticketwait() {
    let word = |ok: bool| if ok { "answered" } else { "busy" };
    let (old, old_ms) = crate::fs::unafs::splitwrite::slow_commit_leg(true);
    let (ok, ms) = crate::fs::unafs::splitwrite::slow_commit_leg(false);
    let pass = !old && ok && ms >= 2000;
    serial_println!(":: TICKETWAIT: held_ms=3000 old={}/{} now={}/{} -> {} ::", word(old), old_ms, word(ok), ms, if pass { "PASS" } else { "FAIL" });
}

/// `tests ticketrace` (LEDGER SR11071; the five steps of the other seat's road1/REPORT-5): a call that finds the commit ticket free and then loses it
/// to another save, which is let in between by a hook. (1) Twelve losses of 5 ms: a read is answered. (2) Losses without end, the bound at 1.5 s: Busy
/// then, not later. (3) The same for the task that draws: Busy at its own 100 ms. (4) A save of the task that draws, the ticket held for 3 s: Busy at
/// 100 ms. (5) A caller with interrupts masked: Busy at once.
/// `:: TICKETRACE: lost=<answered|busy>/<ms>/<n> endless=<..>/<ms> drawing=<..>/<ms> drawing_save=<..>/<ms> masked=<..>/<ms> failed=[<steps>] -> PASS|FAIL ::`
pub fn ticketrace() {
    use crate::drivers::diskcmd::as_render;
    use crate::fs::unafs::splitwrite as sw;
    let word = |ok: bool| if ok { "answered" } else { "busy" };
    let a = sw::race_leg(12, false, false);
    let b = sw::race_leg(u32::MAX, true, false);
    let c = as_render(|| sw::race_leg(u32::MAX, false, false));
    // The ticket is held for 3 s from before the call.
    let held = |f: &dyn Fn() -> bool| {
        while sw::held_as_a_commit() {
            crate::arch::sched::sleep_ms(10);
        }
        let took = sw::hold_as_a_commit(3000);
        let t0 = crate::arch::ms();
        let ok = f();
        (took, ok, crate::arch::ms().saturating_sub(t0))
    };
    let d = held(&|| as_render(|| sw::timed_leg(true)));
    let e = held(&|| crate::arch::without_interrupts(|| sw::timed_leg(false)));
    let steps = [
        a.0 && a.2 == 12,
        !b.0 && b.2 > 12 && (1500..1700).contains(&b.1),
        !c.0 && c.2 > 0 && (80..150).contains(&c.1),
        d.0 && !d.1 && d.2 < 150,
        e.0 && !e.1 && e.2 < 20,
    ];
    let mut failed = alloc::string::String::new();
    for (i, ok) in steps.iter().enumerate() {
        if !ok {
            failed.push((b'1' + i as u8) as char);
        }
    }
    serial_println!(
        ":: TICKETRACE: lost={}/{}/{} endless={}/{} drawing={}/{} drawing_save={}/{} masked={}/{} failed=[{}] -> {} ::",
        word(a.0), a.1, a.2, word(b.0), b.1, word(c.0), c.1, word(d.1), d.2, word(e.1), e.2, failed, if failed.is_empty() { "PASS" } else { "FAIL" }
    );
}
