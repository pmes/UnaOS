// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver (a `tests` probe: the personality's own self-test)
//! SELFBUILD8 to SELFBUILD11 (LEDGER SR10884, ROADMAP §1c SH-5) — UnaOS builds parts of itself from `/lib/src`, in four steps:
//! `tests selfbuild8` one crate (elf_core) with `core` under it, `selfbuild9` the bootloader, `selfbuild10` the kernel without
//! features, `selfbuild11` the kernel with the image line's. Each step starts from an empty target folder in the person's home;
//! the sources are read where they lie. `./arroyo` lays `/lib/src` when `UNAOS_SELFBUILD_KERNEL=1`.
//!
//! `tests selfbuildhog` (LEDGER SR11057): the first step again, and a minute into it, under the same shell, a program that wants more memory than
//! there is: `:: BUILDHOG: ended=1 built=ok -> PASS ::`, the step's own line and `hog ends with 137` before it.
//!
//! `same=yes`: the output's sha256 is the one in `/lib/src/EXPECT`, made on the build host by the same cargo, rustc and linker from the
//! same commit (`./arroyo selfbuild-expect`). `same=unknown`: no such line on this card. A different sum fails the step.

use super::selfbuild6::{RUSTC, SH};
use super::{calls, cost, run_path, vm};
use alloc::string::String;
use core::sync::atomic::Ordering::Relaxed;

/// Jobs cargo runs at once. One is the base that every later figure is compared with.
const JOBS: u32 = 1;
const SRC: &str = "/lib/src";
/// Longest wait for one step.
const LIMIT_MS: u64 = 4 * 3_600_000;

struct Step {
    n: u32,
    what: &'static str,
    dir: &'static str,
    args: &'static str,
    out: &'static str,
}

const STEPS: [Step; 4] = [
    Step { n: 8, what: "elf_core", dir: "crates/kernel", args: "-p elf_core --target ../../x86_64-unaos.json", out: "x86_64-unaos/release/build/elf_core/*/out/libelf_core-*.rlib" },
    Step { n: 9, what: "bootloader", dir: "crates/bootloader", args: "--target x86_64-unknown-uefi --features unaos_ivb", out: "x86_64-unknown-uefi/release/bootloader.efi" },
    Step { n: 10, what: "kernel", dir: "crates/kernel", args: "--target ../../x86_64-unaos.json", out: "x86_64-unaos/release/unaos-kernel" },
    Step { n: 11, what: "kernel-image", dir: "crates/kernel", args: "--target ../../x86_64-unaos.json --features $(cat /lib/src/features)", out: "x86_64-unaos/release/unaos-kernel" },
];

/// `cmd` in the card's shell; every line goes to the wire as it comes. The last line, and whether the program ended well.
fn sh(tag: &str, cmd: &str, ms: u64) -> (bool, String, alloc::vec::Vec<u32>) {
    let mut last = String::new();
    let r = run_path(SH, &["sh", "-c", cmd], ms, false, &mut |l| {
        serial_println!("[selfbuild8] {}: {}", tag, l);
        last.clear();
        last.push_str(l.trim_end());
    });
    match r {
        Ok(rep) => {
            serial_println!("[selfbuild8] {}", rep.witness(tag));
            (rep.pass && rep.exit == "0", last, rep.enosys)
        }
        Err(e) => {
            serial_println!("[selfbuild8] {}: {}", tag, e);
            (false, last, alloc::vec::Vec::new())
        }
    }
}

fn step(s: &Step) {
    let _ = step_with(s, "", JOBS);
}

/// One step; `beside` is started before it in the same shell. Whether it was built well.
fn step_with(s: &Step, beside: &str, jobs: u32) -> bool {
    let (n, what) = (s.n, s.what);
    let two = if jobs == JOBS { "" } else { "J2" }; // a line of its own: it never stands for the base
    if ["/lib/src/tree", "/lib/rustc/bin/cargo", SH].iter().any(|p| super::sys::vfs(|mt| mt.stat(p)).is_err()) {
        serial_println!(":: SELFBUILD{}{}: what={} -> SKIP reason=not-staged ::", n, two, what);
        return false;
    }
    if let Err(why) = super::selfbuild::fx_begin("SELFBLD8") {
        serial_println!(":: SELFBUILD{}{}: what={} -> SKIP reason={} ::", n, two, what, why);
        return false;
    }
    let h = super::selfbuild::fx_prefix();
    for c in [&vm::PEAK_RESIDENT, &vm::POOL_PEAK] {
        c.store(0, Relaxed);
    }
    super::thread::PEAK.store(0, Relaxed);
    calls::arm(true);
    // Every figure of this step belongs to these two: how many jobs cargo runs at once, and how many processors a program is told there are.
    let (_, told, _) = sh("nproc", "nproc", 60_000);
    let told = told.trim().parse::<u32>().unwrap_or(0);
    let stolen = crate::steal::mark();
    cost::start();
    let t0 = crate::arch::ms();
    // As the builder does it: the kernel has its flags from here, the bootloader its own from the configuration.
    let flags = if n == 9 { "" } else { "RUSTFLAGS='-C panic=abort -C force-frame-pointers=yes'" };
    let cmd = alloc::format!(
        "{beside}mkdir {h}tmp && cd {SRC}/unaos/{dir} && HOME={h} TMPDIR={h}tmp CARGO_HOME={h}ch CARGO_TARGET_DIR={h}target RUSTC={RUSTC} CARGO_BUILD_JOBS={jobs} \
         {flags} /lib/rustc/bin/cargo build --offline --locked --release \
         -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem {args} 2>&1",
        dir = s.dir, args = s.args
    );
    let (built, _, missing) = sh(what, &cmd, LIMIT_MS);
    let secs = (crate::arch::ms() - t0) / 1000;
    let commands = cost::stop(what);
    let (again, stolen) = (cost::again(), stolen.lost());
    if !built {
        calls::say(what);
    }
    calls::arm(false);
    let mib = |c: &core::sync::atomic::AtomicU64| (c.load(Relaxed) * 4096) >> 20;
    let (one, all, threads) = (mib(&vm::PEAK_RESIDENT), mib(&vm::POOL_PEAK), super::thread::PEAK.load(Relaxed));
    let (summed, line, _) = if built { sh("sha256", &alloc::format!("cd {h}target && wc -c {o} && sha256sum {o}", o = s.out), 600_000) } else { (false, String::new(), alloc::vec::Vec::new()) };
    let sum = line.split(' ').next().filter(|w| summed && w.len() == 64).unwrap_or("none");
    // A line of EXPECT is `<what> <sha256>`.
    let (_, want, _) = sh("expect", &alloc::format!("grep '^{what} ' {SRC}/EXPECT 2>/dev/null; true"), 60_000);
    let same = match want.strip_prefix(what).map(str::trim) {
        Some(w) if w.len() == 64 => if w == sum { "yes" } else { "no" },
        _ => "unknown",
    };
    let _ = sh("tidy", &alloc::format!("rm -rf {h}target {h}ch {h}tmp"), 600_000);
    super::selfbuild::fx_end();
    serial_println!(
        ":: SELFBUILD{}{}: what={} built={} same={} sha256={} wall_s={} largest_mib={} all_mib={} threads_max={} jobs={} nproc={} eagain={} steal_ms={} disk_commands={} enosys={:?} -> {} ::",
        n, two, what, if built { "ok" } else { "fail" }, same, sum, secs, one, all, threads, jobs, told, again, stolen, commands, missing,
        if built && sum != "none" && same != "no" { "PASS" } else { "FAIL" }
    );
    built && sum != "none" && same != "no"
}

/// The last step with two jobs, still on one core: a second figure beside the base, never in its place (`jobs=2` in its line).
pub fn kernel_image_two() {
    let _ = step_with(&STEPS[3], "", 2);
}

pub fn beside_a_hog() {
    use core::sync::atomic::Ordering::Acquire;
    let was = super::oom::ENDED.load(Acquire);
    // Read when the build is a minute old: what is left by then, and half a GiB more.
    let hog = alloc::format!(
        "( sleep 60; /apps/SYSKAT7.LNX hold {m} 500 0 0; echo hog ends with $? ) & ",
        m = (crate::frames::free_bytes() >> 20) + 512
    );
    let ok = step_with(&STEPS[0], &hog, JOBS);
    let ended = super::oom::ENDED.load(Acquire) - was;
    serial_println!(":: BUILDHOG: ended={} built={} -> {} ::", ended, if ok { "ok" } else { "fail" }, if ok && ended == 1 { "PASS" } else { "FAIL" });
}

pub fn elf_core() { step(&STEPS[0]) }
pub fn bootloader() { step(&STEPS[1]) }
pub fn kernel() { step(&STEPS[2]) }
pub fn kernel_image() { step(&STEPS[3]) }
