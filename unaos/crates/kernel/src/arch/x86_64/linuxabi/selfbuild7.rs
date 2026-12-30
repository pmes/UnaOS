// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver (a `tests` probe: the personality's own self-test)
//! SELFBUILD7 (LEDGER SR10794, ROADMAP §1c SH-5) — `tests selfbuild7`: a compiler that can be depended on.
//!
//! 1. `fionbio` — `SYSKAT6.LNX`; `threads_max`, `sigmask`, `eintr`, `cloexec`, `mtime` — `SYSKAT7.LNX` (crates/user-linux-hello/c):
//!    both checked on the host kernel first.
//! 2. `rustc hello.rs`, linked and run: once with no page of a file kept (`pages.rs`), once filling the kept pages, once warm;
//!    each with its time table (`cost.rs`).
//! 3. `std_found` — the same compile again and again in one boot, every output run. A run that fails prints the failed file calls
//!    ([`super::calls`]) and what rustc said. (SR10792: a busy disk used to take a library's name out of its folder's listing.)
//! 4. `cargo_version`, `cargo_build`, `ran` — cargo offline, one job, on `/lib/rustc/ws` (a program with a build script, a path
//!    dependency and a proc-macro; its `.cargo/config.toml` names the static-PIE lld in place of `cc`), when it is
//!    staged; the calls it met that this kernel does not answer are listed by number.
//!
//! `lld_dyn=skip(window)`: the toolchain's own rust-lld needs more low memory than an image may have (QUEUE LOWIMAGE).

use super::{calls, run_path, Report};
use alloc::string::String;

const KAT: &str = "/apps/SYSKAT6.LNX";
const KAT7: &str = "/apps/SYSKAT7.LNX";
const CARGO: &str = "/lib/rustc/bin/cargo";
/// Compiles in one run of the fixture.
const RUNS: u32 = 3;

fn exists(path: &str) -> bool {
    super::sys::vfs(|mt| mt.stat(path)).is_ok()
}

fn run_cap(path: &str, argv: &[&str], ms: u64) -> (Result<Report, String>, String) {
    let mut cap = String::new();
    let r = run_path(path, argv, ms, false, &mut |l| {
        cap.push_str(l);
        cap.push('\n');
    });
    THREADS_MAX.fetch_max(super::thread::PEAK.load(core::sync::atomic::Ordering::Acquire), core::sync::atomic::Ordering::AcqRel);
    (r, cap)
}

fn done(r: &Result<Report, String>) -> bool {
    matches!(r, Ok(rep) if rep.pass && rep.exit == "0")
}

fn kat() -> &'static str {
    if !exists(KAT) {
        return "skip";
    }
    let tmp = alloc::format!("{}kat6.tmp", super::selfbuild::fx_prefix());
    let (r, cap) = run_cap(KAT, &[KAT, super::selfbuild::SRC, tmp.as_str()], 30_000);
    for l in cap.lines().take(4) {
        serial_println!("[selfbuild7] {}", l);
    }
    if done(&r) && cap.starts_with("syskat6 ok ") { "ok" } else { "fail" }
}

/// `SYSKAT7.LNX`: threads, one mask a thread, a read that a signal ends, what execve closes, a file's time.
/// `[sigmask, eintr, cloexec, mtime]`.
fn kat7() -> [&'static str; 4] {
    if !exists(KAT7) {
        return ["skip"; 4];
    }
    let tmp = alloc::format!("{}kat7.tmp", super::selfbuild::fx_prefix());
    let (r, cap) = run_cap(KAT7, &[KAT7, tmp.as_str()], 60_000);
    for l in cap.lines().take(4) {
        serial_println!("[selfbuild7] {}", l);
    }
    let whole = done(&r) && cap.starts_with("syskat7 ok ");
    ["sigmask", "eintr", "cloexec", "mtime"].map(|w| match cap.contains(alloc::format!(" {}=ok", w).as_str()) {
        true if whole && w == "sigmask" => "per-thread",
        true if whole => "ok",
        _ => "fail",
    })
}

/// The most threads that lived at once in a program run since the fixture started.
static THREADS_MAX: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// `rustc hello.rs`, linked by `LLD.LNX` into `<home>h<i>.lnx`, and the output run: did it all work, and the compile's ms.
fn hello(home: &str, i: u32, what: &str) -> (bool, u64) {
    use super::selfbuild6::{HELLO_RS, LLD, RUSTC, SH};
    let out = alloc::format!("{}h{}.lnx", home, i);
    let cmd = alloc::format!(
        "TMPDIR={} {} -C codegen-units=1 -O {} --target x86_64-unknown-linux-musl -C linker={} -C linker-flavor=ld.lld \
         -C link-self-contained=yes -C relocation-model=static -C target-feature=+crt-static -o {}",
        home.trim_end_matches('/'), RUSTC, HELLO_RS, LLD, out
    );
    if !what.is_empty() {
        super::cost::start();
    }
    let (r, cap) = run_cap(SH, &["sh", "-c", cmd.as_str()], 1_800_000);
    if !what.is_empty() {
        super::cost::stop(what);
    }
    let ms = r.as_ref().map_or(0, |rep| rep.ms);
    let ok = done(&r) && {
        let (r, cap) = run_cap(&out, &[out.as_str()], 30_000);
        done(&r) && cap.starts_with("hello from rustc on ldso_core")
    };
    if !ok {
        for l in cap.lines().take(12) {
            serial_println!("[selfbuild7] rustc: {}", l);
        }
        calls::say("rustc-failed");
    }
    let _ = super::sys::vfs(|mt| mt.unlink(&out, &super::sys::who()));
    (ok, ms)
}

/// `RUNS` compiles of hello.rs: how many found std, linked and ran.
fn std_found(home: &str) -> u32 {
    let mut good = 0;
    for i in 1..=RUNS {
        let (ok, ms) = hello(home, i, "");
        good += ok as u32;
        serial_println!("[selfbuild7] rustc run={}/{} ok={} ms={}", i, RUNS, ok as u8, ms);
    }
    good
}

/// The three cargo legs: `cargo --version`, `cargo build --offline` of a copy of the workspace, the program it made.
fn cargo(home: &str) -> [&'static str; 3] {
    use super::selfbuild6::{RUSTC, SH};
    if !exists(CARGO) {
        return ["skip(not-staged)"; 3];
    }
    let word = |ok: bool| if ok { "ok" } else { "fail" };
    let mut leg = |what: &str, cmd: String, ms: u64, want: &str| {
        super::cost::start();
        let (r, cap) = run_cap(SH, &["sh", "-c", cmd.as_str()], ms);
        super::cost::stop(what);
        for l in cap.lines().take(30) {
            serial_println!("[selfbuild7] {}: {}", what, l);
        }
        match &r {
            Ok(rep) => serial_println!("[selfbuild7] {}", rep.witness(what)),
            Err(e) => serial_println!("[selfbuild7] {}: {}", what, e),
        }
        let ok = done(&r) && cap.contains(want);
        if !ok {
            calls::say(what);
        }
        word(ok)
    };
    let version = leg("cargo-version", alloc::format!("HOME={h} CARGO_HOME={h}ch {c} --version", h = home, c = CARGO), 120_000, "cargo 1.");
    let build = leg("cargo-build", alloc::format!(
        "cd {h} && cp -r /lib/rustc/ws ws && cd ws && HOME={h} TMPDIR={h} CARGO_HOME={h}ch RUSTC={r} CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 {c} build --offline 2>&1",
        h = home, r = RUSTC, c = CARGO
    ), 3_000_000, "Finished");
    let ran = leg("cargo-ran", alloc::format!("{}ws/target/debug/app", home), 60_000, "cargo built this: sum=55 macro=55 script=55");
    let _ = run_cap(SH, &["sh", "-c", alloc::format!("rm -rf {h}ws {h}ch", h = home).as_str()], 120_000);
    [version, build, ran]
}

/// `tests selfbuild7`.
pub fn selftest() {
    if let Err(why) = super::selfbuild::fx_begin("SELFBLD7") {
        serial_println!(":: SELFBUILD7: -> SKIP reason={} ::", why);
        return;
    }
    THREADS_MAX.store(0, core::sync::atomic::Ordering::Release);
    let (kat, k7) = (kat(), kat7());
    let staged = [super::selfbuild6::RUSTC, super::selfbuild6::HELLO_RS, super::selfbuild6::SH, super::selfbuild6::LLD].iter().all(|p| exists(p));
    let (mut good, mut warm) = (0, 0);
    let mut c = ["skip(not-staged)"; 3];
    if staged {
        let home = super::selfbuild::fx_prefix();
        calls::arm(true);
        super::pages::keep(false);
        let none = hello(&home, 1001, "hello-none-kept");
        super::pages::keep(true);
        let cold = hello(&home, 1002, "hello-cold");
        let hot = hello(&home, 1003, "hello-warm");
        warm = hot.1;
        serial_println!("[selfbuild7] hello: none_kept={}:{}ms cold={}:{}ms warm={}:{}ms", none.0 as u8, none.1, cold.0 as u8, cold.1, hot.0 as u8, hot.1);
        good = std_found(&home);
        c = cargo(&home);
        calls::arm(false);
    }
    super::selfbuild::fx_end();
    let verdict = if kat == "fail" || (staged && good < RUNS) || c.contains(&"fail") || k7.contains(&"fail") {
        "FAIL"
    } else if kat == "ok" && k7[1] == "ok" && staged && c == ["ok"; 3] {
        "PASS"
    } else {
        "SKIP"
    };
    serial_println!(":: SELFBUILD7: fionbio={} std_found={}/{} lld_dyn=skip(window) hello_warm_ms={} cargo_version={} cargo_build={} ran={} threads_max={} sigmask={} eintr={} cloexec={} mtime={} -> {} ::", kat, good, RUNS, warm, c[0], c[1], c[2], THREADS_MAX.load(core::sync::atomic::Ordering::Acquire), k7[0], k7[1], k7[2], k7[3], verdict);
}
