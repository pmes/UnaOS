// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2060): the one runner of the `sizes_*` tests, used by every reader crate through `#[path]`. A hostile file
//! is read in a CHILD process (this same test binary, one test, `--exact`) under a capped allocator and a clock, so an abort,
//! a hang or a panic is a red test with its cause in one line and never takes the suite or the machine down.
//! PIXELSIZE (SR10620): pixel_core's copy, with [`peak_of`]; the two become one where the cloud's trunk joins this one.

#![allow(dead_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

const CHILD: &str = "UNAOS_SIZES_CHILD";
static LIVE: AtomicUsize = AtomicUsize::new(0);
static CAP: AtomicUsize = AtomicUsize::new(usize::MAX);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static TAKEN: AtomicUsize = AtomicUsize::new(0);

/// The system allocator with a ceiling on the live bytes: past it an allocation fails, as a full heap's does.
pub struct Capped;

fn grow(n: usize) -> bool {
    let live = LIVE.fetch_add(n, Relaxed).saturating_add(n);
    if live > CAP.load(Relaxed) {
        LIVE.fetch_sub(n, Relaxed);
        return false;
    }
    PEAK.fetch_max(live, Relaxed);
    TAKEN.fetch_add(n, Relaxed);
    true
}

unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !grow(l.size()) {
            return core::ptr::null_mut();
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if !grow(l.size()) {
            return core::ptr::null_mut();
        }
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n > l.size() && !grow(n - l.size()) {
            return core::ptr::null_mut();
        }
        if n < l.size() {
            LIVE.fetch_sub(l.size() - n, Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}

/// What `f` held at most beyond what was live before it (for a process that runs this one test: [`within`]'s child).
pub fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let t = f();
    (t, PEAK.load(Relaxed) - before)
}

/// The bytes live now: what a heap of a test's own size has given ([`within`]'s child).
pub fn live() -> usize {
    LIVE.load(Relaxed)
}

/// The bytes `f` asked the allocator for in all, given back or not: a count of work that no clock reads (as [`peak_of`], for a
/// process that runs this one test).
pub fn taken_by<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = TAKEN.load(Relaxed);
    let t = f();
    (t, TAKEN.load(Relaxed) - before)
}

/// Runs `make` (the file's bytes, outside the ceiling) then `read` over them in a child holding at most `mb` MiB more, for at
/// most `secs` seconds. `read` returning is the pass: what it must answer it asserts itself.
pub fn within(test: &str, secs: u64, mb: usize, make: impl FnOnce() -> Vec<u8>, read: impl FnOnce(&[u8])) {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        let bytes = make();
        CAP.store(LIVE.load(Relaxed) + (mb << 20), Relaxed);
        eprintln!("SIZES file={} B", bytes.len());
        let t = Instant::now();
        read(&bytes);
        CAP.store(usize::MAX, Relaxed);
        eprintln!("SIZES read in {} ms", t.elapsed().as_millis());
        return;
    }
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--include-ignored", "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .env("RUST_BACKTRACE", "0")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The clock starts at the child's first word, so building the file is not counted.
    let mut err = c.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let said = std::thread::spawn(move || {
        let (mut all, mut b) = (Vec::new(), [0u8; 4096]);
        while let Ok(n @ 1..) = err.read(&mut b) {
            all.extend_from_slice(&b[..n]);
            let _ = tx.send(());
        }
        String::from_utf8_lossy(&all).into_owned()
    });
    let _ = rx.recv_timeout(Duration::from_secs(120));
    let t = Instant::now();
    let end = loop {
        if let Some(s) = c.try_wait().unwrap() {
            break Some(s);
        }
        if t.elapsed() > Duration::from_secs(secs) {
            let _ = c.kill();
            let _ = c.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let said = said.join().unwrap();
    let said: Vec<&str> = said.lines().filter(|l| !l.is_empty() && !l.starts_with("note:")).collect();
    match end {
        Some(s) if s.success() && said.iter().any(|l| l.starts_with("SIZES read")) => eprintln!("{test}: {}", said.join(" | ")),
        Some(s) => panic!("RED {test}: {s}: {}", said.join(" | ")),
        None => panic!("RED {test}: HANG, stopped after {secs} s: {}", said.join(" | ")),
    }
}
