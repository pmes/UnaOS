// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//! SELFBUILD3 (B353, ROADMAP §1c SH-5) — `tests selfbuild3`: lazy memory and a libc on the volume.
//!
//! 1. `SYSKAT3.LNX /apps/HELLO.C <size> <home>kat3.tmp` (crates/user-linux-hello/c/syskat3.c, freestanding): mmaps HELLO.C
//!    MAP_PRIVATE and reads its LAST byte through the mapping (== pread), writes a private RW file mapping without touching the
//!    file, writes two MAP_SHARED pages of a scratch file and reads them back with pread after msync and after munmap, mmaps
//!    256 MiB anonymous, touches one page per MiB and counts the resident pages with mincore (256, not 65536), PROT_NONE
//!    reservations made RW in part, mprotect round trips keeping contents, MADV_DONTNEED re-zeroing, brk past the old 64 MiB,
//!    and 160 MiB with EVERY page touched (40960 resident: past the 96 MiB heap share, into the user frame pool).
//! 2. `TCC.LNX -static -o <home>hellop.lnx /apps/PRINTF.C` against musl staged under `/lib` (crt1.o crti.o crtn.o libc.a,
//!    headers in /lib/include, tcc's own headers + libtcc1.a in /lib/tcc — the paths TCC.LNX is configured with), and
//!    the output prints `hello printf from tcc+musl on unaos 42`.
//!
//! Witness: `:: SELFBUILD3: mmap=ok shared=ok anon_mib=256 resident_pages=<n> libc=musl tcc_libc=ok -> PASS ::`, plus
//! `:: LINUXABI-KAT3: … ::` and a `[selfbuild3] kernel: …` line (peak resident pages, faults by kind, write-back pages, the pool).
//! Absent fixtures = SKIP (staging is arroyo's `build_selfbuild_x86` + the builder; musl needs egress at build time).

use super::{run_path, vm, Report};
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

pub const KAT3: &str = "/apps/SYSKAT3.LNX";
pub const PRINTF_C: &str = "/apps/PRINTF.C";
pub const LIBC_A: &str = "/lib/libc.a";
pub const PRINTF_LINE: &str = "hello printf from tcc+musl on unaos 42";

fn exists(path: &str) -> Option<u64> {
    crate::shell::vfs_mount_table().stat(&crate::shell::vfs_path(path)).ok().map(|s| s.size)
}

fn run_cap(path: &str, argv: &[&str], ms: u64) -> (Result<Report, String>, String) {
    let mut cap = String::new();
    let r = run_path(path, argv, ms, false, &mut |l| {
        cap.push_str(l);
        cap.push('\n');
    });
    (r, cap)
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
}

fn kernel_line() {
    serial_println!(
        "[selfbuild3] kernel: peak_resident={} faults_anon={} faults_file={} writeback_pages={} pool_peak={} pool_pages_used={} limit_pages={} refusals={}",
        vm::PEAK_RESIDENT.load(Ordering::Relaxed),
        vm::FAULTS_ANON.load(Ordering::Relaxed),
        vm::FAULTS_FILE.load(Ordering::Relaxed),
        vm::WRITEBACK_PAGES.load(Ordering::Relaxed),
        vm::POOL_PEAK.load(Ordering::Relaxed),
        vm::POOL_PAGES_USED.load(Ordering::Relaxed),
        vm::limit_pages(),
        vm::REFUSALS.load(Ordering::Relaxed)
    );
}

/// The KAT leg: `(mmap, shared, anon_mib, resident_pages, all_ok)`; `mmap == "skip"` when the fixture is absent.
fn kat3() -> (String, String, String, String, bool) {
    let skip = || (String::from("skip"), String::from("skip"), String::from("0"), String::from("0"), false);
    let Some(src_size) = exists(super::selfbuild::SRC) else {
        serial_println!(":: LINUXABI-KAT3: -> SKIP (HELLO.C not staged) ::");
        return skip();
    };
    let size = alloc::format!("{}", src_size);
    let scratch = alloc::format!("{}kat3.tmp", super::selfbuild::fx_prefix());
    let argv = [KAT3, super::selfbuild::SRC, size.as_str(), scratch.as_str()];
    for c in [&vm::PEAK_RESIDENT, &vm::FAULTS_ANON, &vm::FAULTS_FILE, &vm::WRITEBACK_PAGES, &vm::REFUSALS, &vm::POOL_PEAK] {
        c.store(0, Ordering::Relaxed);
    }
    let (r, cap) = run_cap(KAT3, &argv, 30_000);
    let rep = match r {
        Err(e) if e.contains("-ENOENT") => {
            serial_println!(":: LINUXABI-KAT3: -> SKIP (fixture not staged) ::");
            return skip();
        }
        Err(e) => {
            serial_println!(":: LINUXABI-KAT3: -> FAIL (load: {}) ::", e);
            let f = String::from("fail(load)");
            return (f.clone(), f, String::from("0"), String::from("0"), false);
        }
        Ok(rep) => rep,
    };
    serial_println!("{}", rep.witness(KAT3));
    kernel_line();
    for l in cap.lines().filter(|l| l.starts_with("syskat3")).take(4) {
        serial_println!("[selfbuild3] kat3: {}", l);
    }
    let Some(line) = cap.lines().find(|l| l.starts_with("syskat3 ")) else {
        serial_println!(":: LINUXABI-KAT3: exit={} blocked={} -> FAIL (no verdict line) ::", rep.exit, rep.blocked);
        let f = alloc::format!("fail(exit={})", rep.exit);
        return (f.clone(), f, String::from("0"), String::from("0"), false);
    };
    let g = |k| String::from(field(line, k).unwrap_or("?"));
    let clean = rep.pass && rep.exit == "0" && line.starts_with("syskat3 ok ");
    serial_println!(
        ":: LINUXABI-KAT3: mmap={} shared={} anon_mib={} resident_pages={} prot={} brk={} madv={} big_mib={} fail={} exit={} -> {} ::",
        g("mmap"), g("shared"), g("anon_mib"), g("resident_pages"), g("prot"), g("brk"), g("madv"), g("big_mib"), g("fail"), rep.exit,
        if clean { "PASS" } else { "FAIL" }
    );
    (g("mmap"), g("shared"), g("anon_mib"), g("resident_pages"), clean)
}

/// The libc leg: `(libc, tcc_libc)`.
fn tcc_libc() -> (String, String) {
    if exists(LIBC_A).is_none() {
        return (String::from("none"), String::from("skip"));
    }
    let libc = String::from("musl");
    if exists(super::selfbuild::TCC).is_none() || exists(PRINTF_C).is_none() {
        return (libc, String::from("skip"));
    }
    let out = alloc::format!("{}hellop.lnx", super::selfbuild::fx_prefix());
    let argv: Vec<&str> = alloc::vec!["tcc", "-static", "-o", out.as_str(), "-x", "c", PRINTF_C]; // SELFBUILD4: `-x c` — tcc types a file by its extension and the volume's name ends in upper-case `.C` (host-proven: `unrecognized file type` without it)
    serial_println!("[selfbuild3] linux {} -static -o {} -x c {}", super::selfbuild::TCC, out, PRINTF_C);
    let (r, cap) = run_cap(super::selfbuild::TCC, &argv, 60_000);
    for l in cap.lines().take(8) {
        serial_println!("[selfbuild3] tcc: {}", l);
    }
    match &r {
        Ok(rep) => {
            serial_println!("{}", rep.witness(super::selfbuild::TCC));
            let made = exists(&out).unwrap_or(0);
            if !(rep.pass && rep.exit == "0" && made > 0) {
                return (libc, alloc::format!("fail(tcc exit={} out_bytes={})", rep.exit, made));
            }
            serial_println!("[selfbuild3] output {} bytes={}", out, made);
        }
        Err(e) => {
            serial_println!("[selfbuild3] TCC.LNX: {}", e);
            return (libc, String::from("fail(tcc load)"));
        }
    }
    let (h, hcap) = run_cap(&out, &[out.as_str()], 5_000);
    let v = match h {
        Ok(rep) => {
            serial_println!("{}", rep.witness(&out));
            for l in hcap.lines().take(2) {
                serial_println!("[selfbuild3] hellop: {}", l);
            }
            if rep.pass && rep.exit == "0" && hcap.lines().any(|l| l == PRINTF_LINE) {
                String::from("ok")
            } else {
                alloc::format!("fail(run exit={})", rep.exit)
            }
        }
        Err(e) => {
            serial_println!("[selfbuild3] {}: {}", out, e);
            String::from("fail(run load)")
        }
    };
    (libc, v)
}

/// `tests selfbuild3`.
pub fn selftest() {
    if let Err(why) = super::selfbuild::fx_begin("SELFBLD3") {
        serial_println!(":: SELFBUILD3: mmap=skip shared=skip anon_mib=0 resident_pages=0 libc=none tcc_libc=skip -> SKIP reason={} ::", why);
        return;
    }
    let (mmap, shared, anon, resident, kat_ok) = kat3();
    let (libc, tcc) = tcc_libc();
    let verdict = if (mmap != "skip" && !kat_ok) || tcc.starts_with("fail") {
        "FAIL"
    } else if kat_ok && tcc == "ok" {
        "PASS"
    } else {
        "SKIP"
    };
    super::selfbuild::fx_end();
    serial_println!(
        ":: SELFBUILD3: mmap={} shared={} anon_mib={} resident_pages={} libc={} tcc_libc={} -> {} ::",
        mmap, shared, anon, resident, libc, tcc, verdict
    );
}

/// `tests maphome` (LNXZEROPAGE SR10336): changed pages of a mapped file (MAP_SHARED) while the disk refuses them: `munmap` and `madvise(DONTNEED)` answer
/// -EIO and keep the pages; a refusal no try can change lets `munmap` drop them, never `madvise`; a busy disk is waited for; a process's end asks for one page a pass and keeps them all meanwhile.
/// `:: MAPHOME: refused munmap=-5 madvise=-5 kept=3 | end_busy=true asked=1 kept=3 | busy=25 munmap=0 left=0 saved=true | denied madvise=-5 kept=3 munmap=0 left=0 | files=3 named=true other_person_told=false -> PASS ::`
#[cfg(feature = "witness")]
pub fn maphome() {
    use super::{filewait::refuse_homes, selfbuild, AddrSpace, LinuxProc, BRK_BASE, CANON_MAX, MMAP_BASE, PAGE};
    const N: usize = 3;
    if let Err(why) = selfbuild::fx_begin("MAPHOME") {
        serial_println!(":: MAPHOME: SKIP reason={} ::", why);
        return;
    }
    // The kernel's own name: this asks about pages, not permission, and an earlier test can leave everyone else refused.
    let who = alloc::string::String::from(crate::fs::vfs::KERNEL_PRINCIPAL);
    let path = crate::shell::vfs_path(&alloc::format!("{}maphome.tmp", selfbuild::fx_prefix()));
    let t = crate::shell::vfs_mount_table();
    let len = N * PAGE as usize;
    let made = t.put_file(&path, &alloc::vec![b'a'; len], &who).and_then(|_| crate::fs::openobj::open_obj(&path, true, true, &who));
    let pin = match made {
        Ok(p) => p,
        Err(e) => {
            serial_println!(":: MAPHOME: open={:?} -> FAIL ::", e);
            selfbuild::fx_end();
            return;
        }
    };
    let Some(mut asp) = AddrSpace::new() else {
        serial_println!(":: MAPHOME: no memory -> FAIL ::");
        selfbuild::fx_end();
        return;
    };
    asp.vm.who = who.clone();
    let end = MMAP_BASE + len as u64;
    let fill = |asp: &mut AddrSpace, c: u8| {
        asp.vm.insert(vm::Vma { start: MMAP_BASE, end, r: true, w: true, x: false, shared: true, file: Some(pin.clone()), foff: 0 });
        let mut backed = 0;
        for i in 0..N as u64 {
            if let Ok((f, _)) = asp.populate_wait(MMAP_BASE + i * PAGE, true) {
                unsafe { core::ptr::write_bytes((f & super::ADDR) as *mut u8, c, PAGE as usize) };
                asp.mark_dirty(MMAP_BASE + i * PAGE);
                backed += 1;
            }
        }
        backed
    };
    let backed = fill(&mut asp, b'b');
    let mut p = LinuxProc {
        asp,
        brk: BRK_BASE,
        brk_mapped: BRK_BASE,
        mmap_next: MMAP_BASE,
        fds: alloc::vec::Vec::new(),
        fs_base: 0,
        cwd: alloc::string::String::from("/"),
        umask: 0o022,
        sleep_until: None,
        exe: alloc::string::String::new(),
        principal: who.clone(),
        exe_obj: None,
    };
    let kept = |p: &LinuxProc| p.asp.leaves(MMAP_BASE, end).count();
    refuse_homes(0, true);
    let m1 = vm::munmap(&mut p, MMAP_BASE, len as u64);
    let a1 = vm::madvise(&mut p, MMAP_BASE, len as u64, 4);
    let k1 = kept(&p);
    refuse_homes(N as u64, false);
    let end_busy = p.asp.writeback(0, CANON_MAX, None).is_busy();
    let k2 = kept(&p);
    let asked = N as u64 - refuse_homes(25, false);
    let m2 = vm::munmap(&mut p, MMAP_BASE, len as u64);
    let left_busy = refuse_homes(0, false);
    let left = kept(&p);
    let saved = crate::fs::diskwait::run(|| crate::fs::openobj::read_obj(&pin, 0, len)).is_ok_and(|b| b.len() == len && b.iter().all(|c| *c == b'b'));
    // The right to change the file is gone: no try can land, so the pages go with their mapping.
    let again = fill(&mut p.asp, b'c');
    super::filewait::deny_homes(true);
    let a3 = vm::madvise(&mut p, MMAP_BASE, len as u64, 4); // the program would go on with the old bytes: they stay
    let k3 = kept(&p);
    let m3 = vm::munmap(&mut p, MMAP_BASE, len as u64);
    super::filewait::deny_homes(false);
    let left3 = kept(&p);
    // Two programs, three files, one of them twice: one notice, and none for a person who is not at the screen.
    let mut h = vm::Home::of_files(&["/home/a/one", "/home/a/two"]);
    h.join(vm::Home::of_files(&["/home/a/two", "/home/a/three"]));
    let text = h.text();
    let named = text.contains(" 3 files ") && text.ends_with("/home/a/one");
    let other = h.tell("user:nobody#0");
    p.asp.free_frames();
    drop(p);
    drop(pin);
    selfbuild::fx_end();
    let ok = named && !other && again == N && a3 == -5 && k3 == N && m3 == 0 && left3 == 0 && backed == N && m1 == -5 && a1 == -5 && k1 == N && end_busy && asked == 1 && k2 == N && left_busy == 0 && m2 == 0 && left == 0 && saved;
    serial_println!(
        ":: MAPHOME: refused munmap={} madvise={} kept={} | end_busy={} asked={} kept={} | busy={} munmap={} left={} saved={} | denied madvise={} kept={} munmap={} left={} | files=3 named={} other_person_told={} -> {} ::",
        m1, a1, k1, end_busy, asked, k2, 25 - left_busy, m2, left, saved, a3, k3, m3, left3, named, other, if ok { "PASS" } else { "FAIL" }
    );
}
