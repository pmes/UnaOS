// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! TEST-FETCH-ONE-KNOB (LEDGER SR10575): no test asks another machine for anything unless a person sets `UNAOS_TEST_FETCH=1`.
//! One file, taken by `#[path]` into the helpers of every crate whose tests can fetch (`AETHER_TEST_FETCH=1`, the switch of
//! SR1885 and SR1898, still works). A crate's own OFFLINE knob is asked before this one and wins.
//!
//! libtest has no word for a test that finds at run time that it cannot run: it says `ok` and counts it as passed, and hides what
//! the test printed. So [`skipped`] writes past that capture, naming the test, and when the binary ends, below libtest's own
//! count, every such test is named again and counted as NOT RUN.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Mutex;

pub const KNOB: &str = "UNAOS_TEST_FETCH";
const ALIAS: &str = "AETHER_TEST_FETCH";

/// Test name -> (how many things it did not have, the first reason).
static SKIPPED: Mutex<BTreeMap<String, (usize, String)>> = Mutex::new(BTreeMap::new());

/// Whether a person said that tests may fetch.
pub fn allowed() -> bool {
    [KNOB, ALIAS].iter().any(|k| std::env::var_os(k).is_some_and(|v| v == "1"))
}

/// Whether the running test may fetch `what`. If not, the test is noted as skipped, by name, with the reason.
pub fn may_fetch(what: &str) -> bool {
    let may = allowed();
    if !may {
        skipped(&format!("{what} is not here, and is fetched only with {KNOB}=1"));
    }
    may
}

/// Note that the running test goes without something it needs. Its first reason is printed at once, the rest are counted.
pub fn skipped(why: &str) {
    let test = std::thread::current().name().unwrap_or("a thread without a name").to_string();
    let mut all = SKIPPED.lock().unwrap_or_else(|e| e.into_inner());
    let n = all.entry(test.clone()).or_insert_with(|| (0, why.to_string()));
    n.0 += 1;
    if n.0 == 1 {
        // Not eprintln!: libtest keeps that of a test that passes.
        let _ = writeln!(std::io::stderr(), "SKIP {test}: {why}");
    }
}

extern "C" fn at_the_end() {
    let all = SKIPPED.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_empty() {
        return;
    }
    let mut e = std::io::stderr();
    let _ = writeln!(e, "NOT RUN, whole or in part: {} test(s) that the count above calls passed:", all.len());
    for (test, (n, why)) in all.iter() {
        let _ = writeln!(e, "NOT RUN {test}: {n} thing(s) missing; {why}");
    }
}

#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".fini_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_term_func"))]
static AT_THE_END: extern "C" fn() = at_the_end;
