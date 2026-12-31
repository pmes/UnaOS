// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests linuxjobs` (LEDGER SR11056): a shell's jobs have groups of their own, and Ctrl-C ends the one in front.
//!
//! BusyBox `sh` is typed in the shell window, from a copy named `sh`: BusyBox is the program its own name says. In it three `sleep 100 &` and then `sleep 101`; the groups are read from the kernel's own table. Ctrl-C must
//! end `sleep 101` and nothing else, and the shell must take another line: `exit 7`. Then the run is over and the shell window has its prompt.
//!
//! `:: LINUXJOBS: groups=3 front=1 ctrl_c=1 kept=3 shell=7 -> PASS|FAIL ::`

use super::{echowit::{typed, wait}, keys, proc};
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Acquire;

const FROM: &str = "/apps/PROBE.LNX";
const SH: &str = "/home/una/sh";

fn lay() -> bool {
    let (mt, who) = (crate::fs::bootdisk::live_table(), super::sys::who());
    if mt.stat(SH).is_ok() {
        return false; // somebody's
    }
    mt.read_whole(FROM, 8 << 20).is_ok_and(|b| mt.put_file(SH, &b, &who).is_ok())
}

/// The groups of the living programs but the first, each once.
fn groups() -> Vec<u32> {
    let root = proc::ROOT_PID.load(Acquire);
    let mut g: Vec<u32> = proc::snapshot().iter().filter(|i| i.is_live() && i.pid != root).map(|i| i.pgid.load(Acquire)).collect();
    g.sort_unstable();
    g.dedup();
    let own = proc::find(root).map_or(0, |r| r.pgid.load(Acquire));
    g.retain(|&x| x != own);
    g
}

pub fn selftest() {
    if !lay() {
        serial_println!(":: LINUXJOBS: -> SKIP reason=no-shell ::");
        return;
    }
    crate::video::dock::post_launch(crate::video::dock::PinnedApp::Shell);
    crate::arch::sched::sleep_ms(2000);
    let mut con = crate::console::Console::new();
    con.mark_in_window();
    let up = crate::shelltask::submit("linux /home/una/sh", &mut con) && wait(20_000, keys::looked);
    crate::arch::sched::sleep_ms(1500); // its prompt; it waits in `poll`, which BLOCKED does not count
    if up {
        for n in 1..=3 {
            typed(b"sleep 100 &\n");
            wait(5000, || groups().len() >= n);
        }
    }
    let back = groups();
    typed(b"sleep 101\n");
    let front = wait(5000, || groups().len() == back.len() + 1);
    typed(b"\x03");
    let ctrl_c = front && wait(5000, || groups() == back) && keys::open();
    crate::arch::sched::sleep_ms(500);
    let kept = groups().iter().filter(|g| back.contains(g)).count();
    typed(b"exit 7\n");
    let mut ended = wait(10_000, || !keys::open());
    let shell = super::EXIT_CODE.load(Acquire);
    if !ended {
        keys::stop();
        ended = wait(10_000, || !keys::open());
        serial_println!("[linuxjobs] the shell did not take its last line; stopped={}", ended as u8);
    }
    let _ = crate::fs::bootdisk::live_table().unlink(SH, &super::sys::who());
    let pass = back.len() == 3 && front && ctrl_c && kept == 3 && shell == 7;
    serial_println!(
        ":: LINUXJOBS: groups={} front={} ctrl_c={} kept={} shell={} -> {} ::",
        back.len(), front as u8, ctrl_c as u8, kept, shell, if pass { "PASS" } else { "FAIL" }
    );
}
