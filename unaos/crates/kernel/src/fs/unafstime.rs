// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! UNAFSTIME (B308, kernel half of audit B292): the kernel is the clock the UnaFS crate stamps
//! inodes with, seconds and nanoseconds of one reading (SR10806; `unafs::clock::set_fine_clock_hook`);
//! without it a `no_std` build stamps 0. [`install_clock_hook`] runs at every mount attempt
//! (`fs/unafs.rs` `mount_on`, beside the warn hook) and is idempotent.
//!
//! The hook is called INSIDE `with_unafs`'s masked `MOUNT` hold, so it must never wait without a bound: it looks at the
//! clock's lock [`LOOKS`] times and, if it is held at each, says that it has no reading (`Now::UNREAD`): the volume goes on from its last
//! time by one nanosecond. Never a second it remembers: the clock may have been corrected since (SR10904). An unanchored clock answers 0: the volume's stamps go on from its last one, and on a volume that has
//! none from the day this kernel was made ([`BUILT`], SR10905), so an edit is still newer than what was made before it. Such a
//! date is a lower bound of the real one. Only a clock set by a person or a time server
//! may take a volume's time back.
//!
//! The VFS face: [`vfs_time`] turns an inode stamp into the listing's `VfsTime`; [`ctime_of`] reads a
//! native object's ctime through `UnaFS::stat` (`vfs::Stat` gains no field: keep-both fold).

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
use core::sync::atomic::{AtomicBool, Ordering};

#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
static INSTALLED: AtomicBool = AtomicBool::new(false);
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
const LOOKS: u32 = 200;

/// The hook body: one look at the clock, bounded. What a look means is the crate's (`of_look`), so that a host test runs it (SR10918).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn kernel_now() -> ::unafs::clock::Now {
    use crate::clock::ClockSource;
    #[cfg(feature = "witness")]
    if let secs @ 1.. = HOLD.load(Ordering::Relaxed) {
        return ::unafs::clock::of_look(Some(Some((secs, 0, false))));
    }
    let set = |s| matches!(s, ClockSource::Manual | ClockSource::Sntp { .. });
    ::unafs::clock::of_look(crate::clock::unix_fine_within(LOOKS).map(|r| r.map(|(secs, ns, source)| (secs, ns, set(source)))))
}

/// QUEUECHECK (SR10912): a mount that finds a deleted snapshot's blocks waiting looks through the volume before it frees them, for 1 s at
/// most (`unafs::clock`), under the join bound of the bind task (1.5 s). Only where nobody waits masked: the bind runs before the `MOUNT`
/// hold, on a task with interrupts open; or at boot, before there is a task. Anywhere else the answer is no.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
fn look_clock() -> Option<u64> {
    (crate::arch::sched::current_id().is_none() || !crate::arch::irqs_masked()).then(|| crate::hidstall::now_us() / 1000)
}

/// A test holds the volumes' clock at this second; 0 = it runs.
#[cfg(all(feature = "witness", any(target_arch = "aarch64", feature = "unafs")))]
pub static HOLD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// The day of this kernel's commit in unix seconds (`UNAOS_GIT_DATE`, from arroyo); 0 = built without it, and the crate's own floor stands.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
const BUILT: u64 = {
    let b = match option_env!("UNAOS_GIT_DATE") {
        Some(s) => s.as_bytes(),
        None => b"",
    };
    let (mut n, mut i) = (0u64, 0);
    while i < b.len() && i < 12 && b[i].is_ascii_digit() {
        n = n * 10 + (b[i] - b'0') as u64;
        i += 1;
    }
    if i == b.len() { n } else { 0 }
};

/// Install the kernel clock into the unafs crate (once; later calls are no-ops).
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn install_clock_hook() {
    if !INSTALLED.swap(true, Ordering::AcqRel) {
        ::unafs::clock::set_floor(BUILT);
        ::unafs::clock::set_fine_clock_hook(kernel_now);
        ::unafs::clock::set_look_hook(look_clock);
    }
}

/// Has the hook been installed this boot?
pub fn hook_installed() -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        INSTALLED.load(Ordering::Acquire)
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        false
    }
}

/// An inode stamp (unix seconds) as the listing's civil `VfsTime`; 0 (unknown) is `None`.
pub fn vfs_time(secs: u64) -> Option<crate::fs::vfs::VfsTime> {
    if secs == 0 {
        return None;
    }
    let (y, mo, d, h, mi, s) = crate::clock::civil_from_unix(secs);
    Some(crate::fs::vfs::VfsTime { year: y as u16, month: mo as u8, day: d as u8, hour: h as u8, min: mi as u8, sec: s as u8 })
}

/// `(ctime, mtime)` of the native object at `path` (namespace path), through `UnaFS::stat`.
/// `None` on a volume with no object id (FAT) or when the stamp is 0 (unknown).
pub fn times_of(mt: &crate::fs::vfs::MountTable, path: &str) -> Option<(u64, u64)> {
    let id = mt.stat(path).ok()?.id?;
    times_of_id(id)
}

/// `(ctime, mtime)` of a native inode id.
pub fn times_of_id(id: u64) -> Option<(u64, u64)> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let st = crate::fs::unafs::with_unafs_read(|fs| fs.stat(id).ok()).ok()??;
        Some((st.ctime, st.mtime))
    }
    #[cfg(not(any(target_arch = "aarch64", feature = "unafs")))]
    {
        let _ = id;
        None
    }
}

/// The native ctime of `path`, `None` when unknown.
pub fn ctime_of(mt: &crate::fs::vfs::MountTable, path: &str) -> Option<u64> {
    times_of(mt, path).map(|t| t.0).filter(|c| *c != 0)
}

/// `stat`'s extra line on native: `  ctime:  <civil> (<unix>)`. Silent on FAT.
pub fn stat_ctime_line(console: &mut crate::console::Console, mt: &crate::fs::vfs::MountTable, path: &str) {
    if let Some(c) = ctime_of(mt, path) {
        if let Some(t) = vfs_time(c) {
            console.println(&alloc::format!(
                "  ctime:  {:04}-{:02}-{:02} {:02}:{:02}:{:02} ({} unix seconds)",
                t.year, t.month, t.day, t.hour, t.min, t.sec, c
            ));
        }
    }
}

/// `:: UNAFSTIME: hook=1 mtime=<ok> ctime=<ok> -> PASS|SKIP ::` — under the user's home on the
/// native volume: create a scratch file, its mtime and ctime lie within 5 s of the kernel clock;
/// write it a second later, its mtime advances. SKIP (reason=no-unafs-volume) on FAT, SKIP
/// (reason=clock-unset) while the kernel clock has no anchor.
pub fn selftest(base: &str) {
    use crate::fs::vfs::KERNEL_PRINCIPAL as P;
    let t = crate::shell::vfs_mount_table();
    let hook = hook_installed() as u8;
    let native = matches!(t.stat(base), Ok(st) if st.id.is_some());
    if !native {
        serial_println!(":: UNAFSTIME: hook={} mtime=- ctime=- reason=no-unafs-volume -> SKIP ::", hook);
        return;
    }
    let Some(now) = crate::clock::unix_now() else {
        serial_println!(":: UNAFSTIME: hook={} mtime=- ctime=- reason=clock-unset -> SKIP ::", hook);
        return;
    };
    // FIXTURESAFE (SR10275): inside the fixture's own fresh folder `<base>/TIMEFX`; a taken name SKIPs.
    let mut fx = match crate::fs::fixture::Fx::open(&t, base, "TIMEFX") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: UNAFSTIME: hook={} mtime=- ctime=- -> SKIP reason={} ::", hook, why);
            return;
        }
    };
    let path = fx.at("TIMEFX.TXT");
    let created = fx.file_at(&t, &path, b"");
    let st0 = t.stat(&path).ok();
    let m0 = st0.as_ref().and_then(|s| s.mtime).unwrap_or(0);
    let c0 = ctime_of(&t, &path).unwrap_or(0);
    let near = |x: u64| x != 0 && x.abs_diff(now) <= 5;
    // A second must pass for a whole-second stamp to advance.
    let t0 = crate::arch::ms();
    while crate::arch::ms().saturating_sub(t0) < 1_100 {
        core::hint::spin_loop();
    }
    let wrote = t.write(&path, 0, b"time", P).is_ok();
    let m1 = t.stat(&path).ok().and_then(|s| s.mtime).unwrap_or(0);
    let listed = t
        .read_dir(fx.dir())
        .ok()
        .and_then(|v| v.into_iter().find(|e| e.name == "TIMEFX.TXT"))
        .and_then(|e| e.mtime)
        .is_some();
    let _ = fx.close(&t);
    let mtime_ok = created && near(m0) && wrote && m1 > m0 && listed;
    let ctime_ok = near(c0);
    let pass = hook == 1 && mtime_ok && ctime_ok;
    serial_println!(
        ":: UNAFSTIME: hook={} mtime={} ctime={} m0={} m1={} c0={} now={} -> {} ::",
        hook,
        if mtime_ok { "ok" } else { "bad" },
        if ctime_ok { "ok" } else { "bad" },
        m0, m1, c0, now,
        if pass { "PASS" } else { "FAIL" }
    );
}
