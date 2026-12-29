// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! TEST-FETCH-ONE-KNOB (LEDGER SR10575): no test asks another machine for anything unless a person sets `UNAOS_TEST_FETCH=1`.
//! (Every road and its gate: docs/dev/evidence/benchowed/test-network.txt.)
//! One file, taken by `#[path]` into the helpers of every crate whose tests can fetch (`AETHER_TEST_FETCH=1`, the switch of
//! SR1885 and SR1898, still works). A crate's own OFFLINE knob is asked before this one and wins.
//!
//! libtest has no word for a test that finds at run time that it cannot run: it says `ok` and counts it as passed, and hides what
//! the test printed. So [`skipped`] keeps the test's name, and when the binary ends, below libtest's own count, one line is printed
//! past that capture for every such test, always of this form (TEST-COUNT-NOT-RUN, SR10581):
//!
//!     NOT RUN <crate>::<test>: <the first thing it went without>
//!
//! A test that went without only some of what it reads is one of them: it is not a whole pass. `unaos/scripts/test-count.py` runs a
//! crate's tests and counts them apart from the passed ones; a count of passed tests that a person reads is taken from there.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;
use std::string::{String, ToString};
use std::sync::Mutex;
use std::{format, vec::Vec}; // by name: a no_std crate's own tests take this file too

pub const KNOB: &str = "UNAOS_TEST_FETCH";
const ALIAS: &str = "AETHER_TEST_FETCH";

/// Test name -> the first reason.
static SKIPPED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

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

/// Note that the running test goes without something it needs. The first reason is the one that is printed.
pub fn skipped(why: &str) {
    let test = std::thread::current().name().unwrap_or("?").to_string();
    let why = why.split_whitespace().collect::<Vec<_>>().join(" "); // one line
    SKIPPED.lock().unwrap_or_else(|e| e.into_inner()).entry(test).or_insert(why);
}

/// Whether the host has the font family `family` ("" = any font at all): fontconfig's `fc-list` says so, or, where there is none, the
/// names of the files in the folders a host keeps its fonts in. A test asks this, not the font code under test: a resolver that has
/// lost a face which is here must fail its test, not have it noted as NOT RUN (SR10581).
pub fn font_here(family: &str) -> bool {
    let list = std::process::Command::new("fc-list").args(["--format", "%{family}\n"]).output();
    if let Some(o) = list.ok().filter(|o| o.status.success()) { // no let chain: crates of edition 2021 take this file too
        let all = String::from_utf8_lossy(&o.stdout).to_string();
        let mut names = all.split(['\n', ',']).map(str::trim).filter(|n| !n.is_empty());
        return if family.is_empty() { names.next().is_some() } else { names.any(|n| n.eq_ignore_ascii_case(family)) };
    }
    let want = family.replace(' ', "").to_lowercase();
    let mut dirs: Vec<std::path::PathBuf> = ["/usr/share/fonts", "/usr/local/share/fonts", "/System/Library/Fonts", "/Library/Fonts"].iter().map(Into::into).collect();
    if let Some(h) = std::env::var_os("HOME") {
        dirs.extend([".fonts", ".local/share/fonts", "Library/Fonts"].iter().map(|d| std::path::Path::new(&h).join(d)));
    }
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                dirs.push(e.path());
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Some((stem, ext)) = name.rsplit_once('.') else { continue };
            if ["ttf", "otf", "ttc", "otc"].contains(&ext) && (want.is_empty() || stem.split('-').next() == Some(&want)) {
                return true;
            }
        }
    }
    false
}

/// [`font_here`], the test noted as NOT RUN if it is not.
pub fn has_font(family: &str) -> bool {
    let here = font_here(family);
    if !here {
        skipped(&if family.is_empty() { "no font is installed here".to_string() } else { format!("{family} is not installed here") });
    }
    here
}

/// Whether a font here has the character, by `fc-list`; if none does, or there is no such tool to ask, the test is noted as NOT RUN.
pub fn has_font_with(c: char) -> bool {
    let list = std::process::Command::new("fc-list").args([format!(":charset={:x}", c as u32), "family".to_string()]).output();
    let here = list.is_ok_and(|o| o.status.success() && !o.stdout.is_empty());
    if !here {
        skipped(&format!("fc-list knows no font here with U+{:04X}", c as u32));
    }
    here
}

/// The family fontconfig's `fc-match` gives for `name`; None without the tool.
pub fn fc_match(name: &str) -> Option<String> {
    let o = std::process::Command::new("fc-match").args(["--format", "%{family}", name]).output().ok()?;
    (o.status.success() && !o.stdout.is_empty()).then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

extern "C" fn at_the_end() {
    if !cfg!(test) {
        return; // tools/crypto-check takes a helper with this file in it: it is no test, and says itself what it skipped
    }
    let mut e = std::io::stderr(); // not eprintln!: libtest keeps that of a test that passes
    for (test, why) in SKIPPED.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let _ = writeln!(e, "NOT RUN {}::{test}: {why}", env!("CARGO_PKG_NAME"));
    }
}

#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".fini_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_term_func"))]
static AT_THE_END: extern "C" fn() = at_the_end;
