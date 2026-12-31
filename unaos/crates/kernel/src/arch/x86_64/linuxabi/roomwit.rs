// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests linuxroom` (LEDGER SR11057): who ends when Linux programs together want more memory than there is.
//!
//! `SYSKAT7.LNX` maps more than is left, and touches it only later, so no call can refuse it. Four legs, each a run of its own:
//! `hog=`   a BusyBox shell with a program that takes everything beside one that holds 200 MiB: the hog ends (137), the quiet one keeps every byte (7).
//! `forks=` a program whose four forks take a tenth, two, three and six tenths of a sum too large: only the largest ends.
//! `slow=`  as `hog=`, but it grows over about twenty seconds beside an idle program.
//! `crowd=` a program with four working helpers, and three more that want a quarter each at the same time: `<helpers>/<askers>/<ended>`. How many must end
//!          is not laid down here; nobody may be refused (12) or find a foreign word (13). That no second is chosen before the first "gave back"
//!          is read from the serial log's own lines.
//!
//! `:: LINUXROOM: left_mib=<n> hog=137/7 forks=7,7,7,137 slow=137/7 crowd=<…> ended=<n> -> PASS|FAIL ::`

use super::{oom::ENDED, run_path};
use alloc::{format, string::String};
use core::sync::atomic::Ordering::Acquire;

const SH: &str = "/apps/PROBE.LNX";
const KAT: &str = "/apps/SYSKAT7.LNX";

fn run(leg: &str, path: &str, argv: &[&str]) -> (String, u64) {
    let (mut cap, was, t0) = (String::new(), ENDED.load(Acquire), crate::arch::ms());
    let r = run_path(path, argv, 240_000, false, &mut |l| {
        serial_println!("[linuxroom] {}: {}", leg, l);
        cap.push_str(l);
        cap.push('\n');
    });
    let ended = ENDED.load(Acquire) - was;
    match &r {
        Ok(rep) => serial_println!("[linuxroom] {} exit={} ended={} ms={}", leg, rep.exit, ended, crate::arch::ms() - t0),
        Err(e) => serial_println!("[linuxroom] {} {}", leg, e),
    }
    (cap, ended)
}

/// What the line that begins with `k` says after it, its words joined by `,`; `?` when there is none.
fn said(cap: &str, k: &str) -> String {
    let w = cap.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.split_whitespace().collect::<alloc::vec::Vec<_>>().join(","));
    w.unwrap_or_else(|| String::from("?"))
}

pub fn selftest() {
    let mt = crate::fs::bootdisk::live_table();
    if mt.stat(SH).is_err() || mt.stat(KAT).is_err() {
        serial_println!(":: LINUXROOM: -> SKIP reason=programs-not-staged ::");
        return;
    }
    let left = crate::frames::free_bytes() >> 20;
    let beside = |leg: &str, rate: u64| {
        let cmd = format!(
            "{k} hold 200 0 0 75000 & q=$!; {k} hold {m} 500 {rate} 0; h=$?; wait $q; echo codes $h $?",
            k = KAT, m = left + 512, rate = rate
        );
        let (cap, n) = run(leg, SH, &["sh", "-c", cmd.as_str()]);
        (said(&cap, "codes ").replace(',', "/"), n)
    };
    let hog = beside("hog", 0);
    let forks = run("forks", KAT, &[KAT, "forks", format!("{}", left).as_str()]);
    let forks = (said(&forks.0, "room forks "), forks.1);
    let slow = beside("slow", left / 20 + 1);
    let cmd = format!(
        "{k} helpers {h} & p=$!; for i in 1 2 3; do {k} hold {q} 2000 0 3000 & eval a$i=$!; done; s=; for i in $a1 $a2 $a3; do wait $i; s=\"$s $?\"; done; wait $p; echo codes $? $s",
        k = KAT, h = left / 8, q = left / 4
    );
    let crowd = run("crowd", SH, &["sh", "-c", cmd.as_str()]);
    let (helpers, askers) = (said(&crowd.0, "room helpers "), said(&crowd.0, "codes "));
    let whole = |s: &str| s != "?" && !s.split(',').any(|c| c == "12" || c == "13");
    let pass = hog == (String::from("137/7"), 1)
        && forks == (String::from("7,7,7,137"), 1)
        && slow == (String::from("137/7"), 1)
        && crowd.1 > 0
        && (whole(&helpers) || askers.starts_with("137,")) // ended itself, it says nothing of its helpers
        && whole(&askers);
    serial_println!(
        ":: LINUXROOM: left_mib={} hog={} forks={} slow={} crowd={}/{}/{} ended={} -> {} ::",
        left, hog.0, forks.0, slow.0, helpers, askers, crowd.1, hog.1 + forks.1 + slow.1 + crowd.1, if pass { "PASS" } else { "FAIL" }
    );
}
