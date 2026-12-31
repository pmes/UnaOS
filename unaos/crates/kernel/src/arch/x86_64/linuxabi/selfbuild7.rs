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
//!    staged; then `unchanged`, `edit_3s`, `edit_same_second` ([`cargo`]); the calls it met that this kernel does not answer are listed by number.
//!
//! `lld_dyn=skip(window)`: the toolchain's own rust-lld needs more low memory than an image may have (QUEUE LOWIMAGE).

use super::{calls, run_path, Report};
use alloc::string::String;

const KAT: &str = "/apps/SYSKAT6.LNX";
const KAT7: &str = "/apps/SYSKAT7.LNX";
const CARGO: &str = "/lib/rustc/bin/cargo";
/// Compiles in one run of the fixture: 3, or what `UNAOS_SELFBUILD_RUNS` said when the kernel was built (100 for the owed long run).
const RUNS: u32 = match option_env!("UNAOS_SELFBUILD_RUNS") {
    Some(n) => match u32::from_str_radix(n, 10) {
        Ok(n) => n,
        Err(_) => 3,
    },
    None => 3,
};

fn exists(path: &str) -> bool {
    super::sys::vfs(|mt| mt.stat(path)).is_ok()
}

fn run_cap(path: &str, argv: &[&str], ms: u64) -> (Result<Report, String>, String) {
    let mut cap = String::new();
    let r = run_path(path, argv, ms, false, &mut |l| {
        cap.push_str(l);
        cap.push('\n');
    });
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

/// `tests linuxexec` (SR11042): a program with eight threads, that wait for a word, run, read an empty pipe and sleep, calls `execve`: from its
/// first thread, then from another. The new program answers 7. A run that does not end in 20 s is a thread that `execve` waits for.
/// Then `spawn`: eight threads live, and others are started as a compiler is (`clone(VM|VFORK)`, `clone3` of the same, `fork`), from the first
/// thread and from another: no start may wait for the parent's threads, which go on, and each status arrives by `wait4`.
/// `:: LINUXEXEC: first=1/<ms> other=1/<ms> spawn=1/<ms> -> PASS|FAIL|SKIP ::`
/// What a `vfork` also promises has its own line: the parent is held until the `execve`, and the memory is one until then (4 starts of each).
/// `:: LINUXVFORK: held=<n>/4 shared=<n>/4 -> PASS|FAIL|NOT RUN ::`
pub fn exec_selftest() {
    if !exists(KAT7) {
        serial_println!(":: LINUXEXEC: -> SKIP reason=no-SYSKAT7.LNX ::");
        return;
    }
    let mut said = String::new();
    let [a, b, c] = ["texec", "uexec", "spawn"].map(|how| {
        let (r, cap) = run_cap(KAT7, &[KAT7, how], 20_000);
        if let Some(l) = cap.lines().find(|l| l.starts_with("spawn ")) {
            serial_println!("[linuxexec] {}", l);
            said = String::from(l);
        }
        match &r {
            Ok(rep) => {
                serial_println!("[linuxexec] {} exit={} ms={} blocked={}", how, rep.exit, rep.ms, rep.blocked);
                (rep.exit == "7", rep.ms)
            }
            Err(e) => {
                serial_println!("[linuxexec] {} {}", how, e);
                (false, 0)
            }
        }
    });
    let pass = a.0 && b.0 && c.0;
    serial_println!(":: LINUXEXEC: first={}/{} other={}/{} spawn={}/{} -> {} ::", a.0 as u8, a.1, b.0 as u8, b.1, c.0 as u8, c.1, if pass { "PASS" } else { "FAIL" });
    let n = |k: &str| said.split(' ').find_map(|w| w.strip_prefix(k)?.parse::<u32>().ok());
    match (n("held="), n("shared=")) {
        (Some(h), Some(s)) => serial_println!(":: LINUXVFORK: held={}/4 shared={}/4 -> {} ::", h, s, if h == 4 && s == 4 { "PASS" } else { "FAIL" }),
        _ => serial_println!(":: LINUXVFORK: -> NOT RUN reason=no-line ::"),
    }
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

/// Files and folders under the UnaFS folder `dir`, and how many of their records have no room for nanoseconds.
fn room(dir: &str) -> (u32, u32) {
    let abs = match crate::fs::vfs::native_volume_abs(&crate::fs::bootdisk::live_table(), dir) {
        Ok(a) => a,
        Err(_) => return (0, 0),
    };
    let ask = |id: Option<u64>| {
        let look = || {
            crate::fs::unafs::with_unafs_read(|fs| {
                let id = id.or_else(|| fs.resolve_path(&abs).ok())?;
                let i = fs.read_inode(id).ok()?;
                let full = !i.ns_fits(i.meta_bytes().len(), true).unwrap_or(false);
                let inner = if i.kind == ::unafs::FileKind::Directory { fs.ls(id).ok()? } else { Default::default() };
                Some((full, inner.into_iter().map(|e| e.inode_id).collect::<alloc::vec::Vec<_>>()))
            })
            .map_err(|_| crate::fs::vfs::VfsError::Backend(crate::fs::vfs::BUSY))
        };
        super::sys::pin(look).ok().flatten()
    };
    let (mut n, mut full, mut todo) = (0, 0, alloc::vec![None]);
    while let Some(id) = todo.pop() {
        if let Some((f, inner)) = ask(id) {
            n += 1;
            full += f as u32;
            todo.extend(inner.into_iter().map(Some));
        }
    }
    (n, full)
}

/// The cargo legs: `cargo --version`; `cargo build --offline` of a copy of the workspace; the program it made; a second build with
/// nothing changed, which must compile nothing; an edit 3 s later, built, and the program must print the new text (SR10807); an edit in the
/// very second of that build's last write, the same (SR10806).
fn cargo(home: &str) -> [&'static str; 6] {
    use super::selfbuild6::{RUSTC, SH};
    if !exists(CARGO) {
        return ["skip(not-staged)"; 6];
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
    let make = |first: &str| alloc::format!(
        "cd {h} && {first} cd ws && HOME={h} TMPDIR={h} CARGO_HOME={h}ch RUSTC={r} CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 {c} build --offline 2>&1",
        h = home, r = RUSTC, c = CARGO
    );
    let build = leg("cargo-build", make("cp -r /lib/rustc/ws ws &&"), 3_000_000, "Finished");
    let ran = leg("cargo-ran", alloc::format!("{}ws/target/debug/app", home), 60_000, "cargo built this: sum=55 macro=55 script=55");
    let (mut unchanged, mut later, mut edited) = ("fail", "fail", "fail");
    if ran == "ok" {
        let (n, full) = room(&alloc::format!("{}ws/target", home));
        serial_println!("[selfbuild7] times: inodes={} without_room={}", n, full);
        unchanged = leg("cargo-unchanged", alloc::format!("{} | tee {}out; grep -q Compiling {}out && echo built-again || echo nothing-built", make(""), home, home), 3_000_000, "nothing-built");
        let last = || crate::fs::unafs::with_unafs_read(|fs| fs.last_stamp()).unwrap_or_default();
        // The program's text changed to `built <to>` after `wait` seconds, built, run; and the last time before and the source's after.
        let mut edit = |to: &str, wait: u32| {
            let before = last();
            let sed = alloc::format!("sleep {wait}; cd {h}ws/app/src && sed 's/cargo built [a-z]*/cargo built {to}/' main.rs > {h}new.rs && cat {h}new.rs > main.rs", h = home);
            if wait == 0 {
                crate::fs::unafstime::HOLD.store(before.secs, core::sync::atomic::Ordering::Relaxed);
            }
            let _ = run_cap(SH, &["sh", "-c", sed.as_str()], 60_000);
            let source = super::sys::stat_meta(&alloc::format!("{}ws/app/src/main.rs", home), &super::sys::who()).map_or(Default::default(), |m| m.2[1]);
            crate::fs::unafstime::HOLD.store(0, core::sync::atomic::Ordering::Relaxed);
            serial_println!("[selfbuild7] edit {}: last_write={}.{:09} source={}.{:09}", to, before.secs, before.ns, source.secs, source.ns);
            let again = leg("cargo-again", make(""), 3_000_000, "Finished");
            let new = leg("cargo-edited", alloc::format!("{}ws/target/debug/app", home), 60_000, alloc::format!("cargo built {}: sum=55 macro=55 script=55", to).as_str());
            word(again == "ok" && new == "ok" && (source.secs == before.secs) == (wait == 0))
        };
        later = edit("later", 3);
        edited = edit("anew", 0);
    }
    let _ = run_cap(SH, &["sh", "-c", alloc::format!("rm -rf {h}ws {h}ch {h}out {h}new.rs", h = home).as_str()], 120_000);
    [version, build, ran, unchanged, later, edited]
}

/// `tests selfbuild7`.
pub fn selftest() {
    if let Err(why) = super::selfbuild::fx_begin("SELFBLD7") {
        serial_println!(":: SELFBUILD7: -> SKIP reason={} ::", why);
        return;
    }
    super::thread::PEAK.store(0, core::sync::atomic::Ordering::Release);
    let (kat, k7) = (kat(), kat7());
    let staged = [super::selfbuild6::RUSTC, super::selfbuild6::HELLO_RS, super::selfbuild6::SH, super::selfbuild6::LLD].iter().all(|p| exists(p));
    let (mut good, mut warm) = (0, 0);
    let mut c = ["skip(not-staged)"; 6];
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
    } else if kat == "ok" && k7[1] == "ok" && staged && c == ["ok"; 6] {
        "PASS"
    } else {
        "SKIP"
    };
    serial_println!(":: SELFBUILD7: fionbio={} std_found={}/{} lld_dyn=skip(window) hello_warm_ms={} cargo_version={} cargo_build={} ran={} unchanged={} edit_3s={} edit_same_second={} threads_max={} sigmask={} eintr={} cloexec={} mtime={} -> {} ::", kat, good, RUNS, warm, c[0], c[1], c[2], c[3], c[4], c[5], super::thread::PEAK.load(core::sync::atomic::Ordering::Acquire), k7[0], k7[1], k7[2], k7[3], verdict);
}
