// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — driver (`tests diskslow`, witness builds)
//!
//! DISKSLOW (LEDGER SR10840): each SSD of this machine is slow, then silent, then gone, by `diskcmd::inject`. The real
//! commands are issued; only their completions are hidden from this task's poll. The commands are reads of block 0, flushes,
//! one write to the root volume when it is on the disk, and on QEMU's NVMe a write to its scratch blocks.
//!
//! `:: DISKSLOW: disk=<ahci|nvme> slow_read=ok(<ms>) slow_flush=ok(<ms>) other=busy(<ms>) one_miss=ok two_misses=ok write=ok file=ok gone=ok -> PASS ::`

use super::diskcmd::inject;
use crate::drivers::block::{self, BlockError, BlockHandle};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::*};

struct Disk {
    name: &'static str,
    handle: BlockHandle,
    read: fn(&mut [u8]) -> Result<(), BlockError>,
    flush: fn() -> Result<(), BlockError>,
    /// This image writes to the disk and flushes it. Without it what needs a flush or a write is NOT-RUN, by [`NO_FLUSH`].
    flushes: bool,
    misses: fn() -> (u32, u32),
    closed: fn() -> bool,
    reopen: fn() -> bool,
    write: fn() -> &'static str,
    /// The disk as a FAT volume's.
    fat: Option<crate::fs::fat::BlockSource>,
    /// The DMA buffer's first bytes, as one number.
    buffer: fn() -> u64,
    /// A sector the root's grant covers, read; its address.
    root_sector: fn(&mut [u8; 512]) -> Option<u64>,
    put: fn(u64, &[u8]) -> Result<(), BlockError>,
    health: &'static super::diskcmd::Health,
}

/// NOTRUN (SR10840): a part this image or this disk cannot exercise says so and why; it is neither ok nor FAIL.
const NO_FLUSH: &str = "NOT-RUN(no-flush-built)";
const NO_ROOT: &str = "NOT-RUN(not-the-root)";
const ONE_CORE: &str = "NOT-RUN(one-core)";
#[cfg(not(feature = "unafs"))]
const NO_UNAFS: &str = "NOT-RUN(no-unafs)";

/// The verdict. A part this image is not built for is counted beside PASS; one that it is built for and that did not run here (the
/// disk is not the root, one core, no device) leaves the whole NOT RUN, never green.
fn verdict(pass: bool, parts: &[&str]) -> alloc::string::String {
    let n = parts.iter().filter(|w| w.starts_with("NOT-RUN")).count();
    match (pass, n) {
        (false, _) => "FAIL".into(),
        (true, 0) => "PASS".into(),
        (true, _) if parts.iter().any(|w| missing(w)) => {
            let why = parts.iter().find(|w| missing(w)).map_or("", |w| w.trim_start_matches("NOT-RUN(").trim_end_matches(')'));
            alloc::format!("NOT RUN reason={}", why)
        }
        (true, n) => alloc::format!("PASS not_run={}", n),
    }
}

fn missing(w: &str) -> bool {
    w.starts_with("NOT-RUN") && w != NO_FLUSH && !w.contains("no-unafs")
}

/// Slower than the second that used to close the disk.
const SLOW_MS: u64 = 1_600;
/// Longer than another caller waits.
const HOG_MS: u64 = 3_000;

fn ms_of(f: impl FnOnce() -> bool) -> (bool, u64) {
    let t = crate::arch::now_cycles();
    let ok = f();
    (ok, crate::arch::now_cycles().wrapping_sub(t) / block::wait::cycles_ms(1).max(1))
}

/// The other program: one read while the disk is held. 0 = not yet, 1 = Ok, 2 = Busy, 3 = an error.
static OTHER: AtomicU8 = AtomicU8::new(0);
static OTHER_MS: AtomicU64 = AtomicU64::new(0);
static OTHER_READ: crate::sync::Mutex<Option<fn(&mut [u8]) -> Result<(), BlockError>>> = crate::sync::Mutex::new(None);

fn other(_: usize) {
    let read = crate::arch::without_interrupts(|| *OTHER_READ.lock());
    crate::arch::sched::sleep_ms(300); // the slow read is under way
    let mut b = [0u8; 4096];
    let mut r = Err(BlockError::NotReady);
    let (_, ms) = ms_of(|| {
        r = read.map_or(Err(BlockError::NotReady), |f| f(&mut b));
        true
    });
    OTHER_MS.store(ms, Relaxed);
    OTHER.store(match r { Ok(()) => 1, Err(BlockError::Busy) => 2, Err(_) => 3 }, Release);
}

/// The program that holds the disk for [`HOG_MS`] is done.
static HOG_DONE: AtomicBool = AtomicBool::new(false);

fn hog(_: usize) {
    let read = crate::arch::without_interrupts(|| *OTHER_READ.lock());
    let mut b = [0u8; 4096];
    inject::slow(HOG_MS, || read.map(|f| f(&mut b)));
    HOG_DONE.store(true, Release);
}

/// Run `f` while another program holds the disk. `None`: one core only.
fn hogged(d: &Disk, f: impl FnOnce() -> bool) -> Option<bool> {
    let c = super::diskcmd::another_core(crate::arch::percpu::this_cpu().cpu_index as usize)?;
    HOG_DONE.store(false, Release);
    crate::arch::without_interrupts(|| *OTHER_READ.lock() = Some(d.read));
    crate::arch::sched::spawn("disksick-hog", hog, 0, c, crate::arch::sched::PRIO_NORMAL);
    let until = |ready: &dyn Fn() -> bool| {
        let t = crate::arch::ms();
        while !ready() && crate::arch::ms().saturating_sub(t) < 10_000 {
            crate::arch::sched::sleep_ms(20);
        }
    };
    until(&super::diskcmd::stuck); // it has the disk
    let r = f();
    until(&|| HOG_DONE.load(Acquire));
    Some(r)
}

fn root_sector(b: &mut [u8; 512]) -> Option<u64> {
    #[cfg(feature = "unafs")]
    return crate::fs::unafs::disksick_sector(b);
    #[cfg(not(feature = "unafs"))]
    {
        let _ = b;
        None
    }
}

fn file_leg(d: &Disk) -> &'static str {
    #[cfg(feature = "unafs")]
    if crate::fs::unafs::mount_bound_handle() == Some(d.handle) {
        return crate::fs::unafs::diskslow_file_leg();
    }
    let _ = d;
    NO_ROOT
}

fn legs(d: &Disk) {
    use alloc::format;
    let word = |ok: bool| if ok { "ok" } else { "FAIL" };
    let mut first = [0u8; 4096];
    let ready = (d.read)(&mut first).is_ok();
    let good = || {
        let mut b = [0u8; 4096];
        (d.read)(&mut b).is_ok() && b == first
    };

    let (r, r_ms) = inject::slow(SLOW_MS, || ms_of(good));
    let slow_read = r && r_ms >= SLOW_MS && good();
    let slow_flush = if d.flushes {
        let (f, f_ms) = inject::slow(SLOW_MS, || ms_of(|| (d.flush)().is_ok()));
        format!("{}({})", word(f && f_ms >= SLOW_MS && good()), f_ms)
    } else {
        NO_FLUSH.into()
    };

    OTHER.store(0, Release);
    crate::arch::without_interrupts(|| *OTHER_READ.lock() = Some(d.read));
    let cpu = crate::arch::percpu::this_cpu().cpu_index as usize;
    let away = super::diskcmd::another_core(cpu);
    let busy = match away {
        None => ONE_CORE.into(),
        Some(c) => {
            crate::arch::sched::spawn("diskslow-other", other, 0, c, crate::arch::sched::PRIO_NORMAL);
            let held = inject::slow(HOG_MS, good);
            let t0 = crate::arch::ms();
            while OTHER.load(Acquire) == 0 && crate::arch::ms().saturating_sub(t0) < 5_000 {
                crate::arch::sched::sleep_ms(20);
            }
            match (held, OTHER.load(Acquire), OTHER_MS.load(Relaxed)) {
                (true, 2, ms) if ms < HOG_MS => format!("busy({})", ms),
                (h, o, ms) => format!("FAIL(held={} answer={} ms={})", h as u8, o, ms),
            }
        }
    };

    let m0 = (d.misses)();
    let one = inject::miss(1, false, good);
    let m1 = (d.misses)();
    let one_miss = one && m1.0 > m0.0 && m1.1 > m0.1 && !(d.closed)() && good();
    let two = inject::miss(2, false, good);
    let two_misses = !two && !(d.closed)() && good(); // that one command is an error; the disk is not
    let write = (d.write)();
    let file = file_leg(d);

    let gone = inject::miss(1, true, || {
        let mut b = [0u8; 4096];
        matches!((d.read)(&mut b), Err(e) if !matches!(e, BlockError::Busy))
    }) && (d.closed)()
        && (d.flush)().is_err();
    let back = (d.reopen)() && good();

    // `write` and `file` say what was wrong, or nothing.
    let fine = |w: &str| w.is_empty() || w == "by-file" || w.starts_with("NOT-RUN");
    let pass = ready && slow_read && !slow_flush.starts_with("FAIL") && !busy.starts_with("FAIL") && one_miss && two_misses && fine(write) && fine(file) && gone && back;
    let said = |w: &'static str| if w.is_empty() { "ok" } else { w };
    serial_println!(
        ":: DISKSLOW: disk={} slow_read={}({}) slow_flush={} other={} one_miss={} two_misses={} write={} file={} gone={} -> {} ::",
        d.name, word(slow_read), r_ms, slow_flush, busy, word(one_miss), word(two_misses), said(write), said(file), word(gone && back),
        verdict(pass, &[&slow_flush, &busy, write, file])
    );
}

#[cfg(feature = "ahci")]
fn ahci() -> Option<Disk> {
    use crate::drivers::ahci::{self, dongle, PortErr};
    fn at<R>(none: R, f: impl FnOnce(usize, u8) -> R) -> R {
        dongle::first().map_or(none, |(ix, port)| f(ix, port))
    }
    fn err(e: PortErr) -> BlockError {
        if e == PortErr::Busy { BlockError::Busy } else { BlockError::Io }
    }
    let (_, port) = dongle::first()?;
    Some(Disk {
        name: "ahci",
        handle: BlockHandle::Ahci { port },
        read: |b| at(Err(BlockError::NotReady), |ix, _| ahci::read_block_at(ix, 0, b).map_err(err)),
        #[cfg(feature = "ahciroot")]
        flush: || at(Err(BlockError::NotReady), |ix, _| ahci::flush_at(ix).map_err(err)),
        #[cfg(not(feature = "ahciroot"))]
        flush: || Err(BlockError::Denied), // none is built
        flushes: cfg!(feature = "ahciroot"),
        misses: dongle::misses,
        closed: || at(true, |_, p| dongle::closed(p)),
        reopen: || at(false, dongle::reopen),
        write: || "by-file", // a SATA write needs the root's grant: the file leg makes it
        fat: Some(crate::fs::fat::BlockSource::Ahci(port)),
        buffer: dongle::buffer_word,
        root_sector: |b| root_sector(b),
        #[cfg(feature = "ahciroot")]
        put: |lba, b| at(Err(BlockError::NotReady), |_, p| block::write_block_ahci_port(p, lba, b)),
        #[cfg(not(feature = "ahciroot"))]
        put: |_, _| Err(BlockError::Denied),
        health: super::diskcmd::health(port as usize),
    })
}

#[cfg(feature = "nvme")]
fn nvme() -> Option<Disk> {
    use crate::drivers::nvme;
    block::nvme_info()?;
    Some(Disk {
        name: "nvme",
        handle: BlockHandle::Nvme,
        read: |b| block::read_blocks_nvme(0, b).map(|_| ()),
        flush: block::flush_nvme,
        flushes: true,
        misses: nvme::misses,
        closed: nvme::closed,
        reopen: nvme::reopen,
        write: nvme::retry_write_leg,
        fat: Some(crate::fs::fat::BlockSource::Nvme),
        buffer: nvme::buffer_word,
        root_sector: |b| root_sector(b),
        put: |lba, b| block::write_sector_nvme(lba, b),
        health: super::diskcmd::health(super::diskcmd::NVME),
    })
}

/// `tests disksick` (DISKBOUND SR10860, FLUSHDOUBT SR10861, BUFFEROWNED SR10862): what a call costs on a disk that has stopped
/// answering, by the real bounds; what a flush says after a reset; and whose the DMA buffer is when the disk is closed.
/// `:: DISKSICK: disk=ahci read=ok(<ms>) flush=ok(<ms>) draw=busy(<ms>) after=ok flush_missed=err write_missed=<told|NOT-RUN(why)> window=disk fat=busy-then-waits buffer=kept slow_reset=ok(ms=<ms> calls=<n> resets=1) save=ok(ms=<ms> draw_ms=<ms> beat_ms=<ms>) over=ok(ms=<ms>) reset_save=ok(ms=<ms> resets=1) -> PASS ::`
fn sick_legs(d: &Disk) {
    use alloc::format;
    const SLACK_MS: u64 = 700;
    let read = || (d.read)(&mut [0u8; 4096]);
    let _ = (d.reopen)();

    // 1. Everything the call sends is lost, the resets work.
    let (r, r_ms) = inject::miss_long(9, || ms_of(|| read().is_err()));
    let read_ok = r && r_ms <= 15_000 + SLACK_MS;
    let _ = (d.reopen)();
    let flush = if d.flushes {
        let (f, f_ms) = inject::miss_long(9, || ms_of(|| (d.flush)().is_err()));
        format!("{}({})", if f && f_ms <= 15_000 + SLACK_MS { "ok" } else { "FAIL" }, f_ms)
    } else {
        NO_FLUSH.into()
    };
    let _ = (d.reopen)();

    // 2. The task that draws meets a disk that takes two seconds, and the next caller finds it well.
    let mut said = Ok(());
    let (_, draw_ms) = inject::slow(2_000, || ms_of(|| { said = super::diskcmd::as_render(read); true }));
    let draw_ok = said == Err(BlockError::Busy) && draw_ms <= 150;
    // INSTALLWAIT: the same task and the same two seconds, inside an install.
    let (patient, _) = inject::slow(2_000, || super::diskcmd::as_render(|| {
        let _install = super::diskcmd::patient();
        ms_of(|| read().is_ok())
    }));
    let draw_ok = draw_ok && patient;
    let after = read().is_ok() && (!d.flushes || (d.flush)().is_ok());

    // 3. A flush that needed a reset is an error, and the one after it is not.
    let flush_missed = if !d.flushes {
        NO_FLUSH
    } else if inject::miss(1, false, || (d.flush)()).is_err() && (d.flush)().is_ok() {
        "err"
    } else {
        "FAIL"
    };

    // 4. A write that needed one lands, and the writes before it are not said to be on the medium.
    let (write, window) = match () {
        #[cfg(feature = "unafs")]
        _ if crate::fs::unafs::mount_bound_handle() == Some(d.handle) => crate::fs::unafs::disksick_leg(),
        #[cfg(feature = "unafs")]
        _ => (NO_ROOT, NO_ROOT),
        #[cfg(not(feature = "unafs"))]
        _ => (NO_UNAFS, NO_UNAFS),
    };

    // 5. The FAT replace's barrier on a disk that another program has.
    let fat = match d.fat {
        None => "NOT-RUN(no-fat)",
        Some(_) if !d.flushes => NO_FLUSH, // its barrier sends the disk nothing, so no disk is busy for it
        Some(src) => {
            use crate::fs::fat::replace::barrier_leg;
            // Longer than one try of the driver's. This task may get its core late, when the other program is nearly done: such a
            // round says nothing and is run again.
            let waits = || {
                let (ok, ms) = ms_of(|| barrier_leg(src, true));
                (ok, ms > 1_500)
            };
            let mut long = None;
            for _ in 0..4 {
                let mut said = (false, true);
                long = hogged(d, || {
                    said = waits();
                    said.0 && said.1
                });
                if said != (true, false) {
                    break;
                }
            }
            // The same here: "not busy" says nothing when the other program was done before the answer came.
            let mut busy = None;
            for _ in 0..4 {
                let mut void = false;
                busy = hogged(d, || {
                    let ok = barrier_leg(src, false);
                    void = !ok && HOG_DONE.load(Acquire);
                    ok
                });
                if !void {
                    break;
                }
            }
            match (busy, long) {
                (Some(true), Some(true)) => "busy-then-waits",
                (None, _) | (_, None) => ONE_CORE,
                (Some(false), _) => "FAIL(not-busy)",
                _ => "FAIL(did-not-wait)",
            }
        }
    };

    // 6. The disk is closed with a command in it: a later write's bytes do not reach the buffer.
    let mut sec = [0u8; 512];
    let buffer = match (d.root_sector)(&mut sec) {
        None => "NOT-RUN(no-root-volume)",
        Some(_) if !d.flushes => "NOT-RUN(no-write-built)",
        Some(lba) => {
            let _ = read(); // the buffer holds block 0
            let shut = inject::miss(1, true, || read()).is_err() && (d.closed)();
            let before = (d.buffer)();
            let refused = (d.put)(lba, &sec).is_err(); // the bytes the sector has
            let kept = (d.buffer)() == before;
            match (shut && refused, kept) {
                (false, _) => "FAIL(not-closed)",
                (_, false) => "FAIL(overwritten)",
                _ => "kept",
            }
        }
    };
    let back = (d.reopen)() && read().is_ok();

    // 7. A reset that takes seven seconds: callers get errors meanwhile, it is one reset, and the disk is open at its end.
    let resets = d.health.resets();
    let mut calls = 0;
    let (came, reset_ms) = inject::slow_reset(7_000, || ms_of(|| loop {
        calls += 1;
        match read() {
            Ok(()) => break true,
            _ if (d.closed)() || calls >= 12 => break false,
            _ => {}
        }
    }));
    let resets = d.health.resets() - resets;
    let slow_reset = if came && reset_ms >= 7_000 && resets == 1 && !(d.closed)() { "ok" } else { "FAIL" };
    let back = (!(d.closed)() || (d.reopen)()) && read().is_ok() && back;
    let (save, save_ms, ask_ms, beat_ms) = save_leg(d, false);
    let (cold, cold_ms, _, _) = save_leg(d, true);
    let (reset_save, rs_ms, rs_resets) = reset_save_leg(d); // before `over_leg`: an overwrite that lost its file leaves saving shut
    let (over, over_ms) = over_leg(d);
    let fine = |w: &str| !w.starts_with("FAIL");
    let word = |ok: bool| if ok { "ok" } else { "FAIL" };
    let pass = read_ok && fine(over) && fine(reset_save) && fine(&flush) && draw_ok && after && fine(flush_missed) && fine(write) && fine(window) && fine(fat) && fine(buffer) && fine(slow_reset) && fine(save) && fine(cold) && back;
    serial_println!(
        ":: DISKSICK: disk={} read={}({}) flush={} draw={} after={} flush_missed={} write_missed={} window={} fat={} buffer={} slow_reset={}(ms={} calls={} resets={}) save={}(ms={} draw_ms={} beat_ms={}) save_cold={}(ms={}) over={}(ms={}) reset_save={}(ms={} resets={}) -> {} ::",
        d.name, word(read_ok), r_ms, flush,
        if draw_ok { format!("busy({})", draw_ms) } else { format!("FAIL({:?},{})", said, draw_ms) },
        word(after), flush_missed, write, window, fat, buffer, slow_reset, reset_ms, calls, resets, save, save_ms, ask_ms, beat_ms, cold, cold_ms, over, over_ms, reset_save, rs_ms, rs_resets, verdict(pass && back, &[&flush, flush_missed, write, window, fat, buffer, save, over, reset_save])
    );
}

/// What the helpers of [`save_leg`] do until it is over, and the longest a round of theirs took (ms).
static SAVE_ENDS: AtomicBool = AtomicBool::new(false);
static DRAW_MAX: AtomicU64 = AtomicU64::new(0);
static ASKS: AtomicU64 = AtomicU64::new(0);
static BEAT_MAX: AtomicU64 = AtomicU64::new(0);
static HELPERS: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "unafs")]
fn draws(_: usize) {
    super::diskcmd::as_render(|| {
        while !SAVE_ENDS.load(Acquire) {
            let (_, ms) = ms_of(|| crate::fs::unafs::with_unafs(|fs| fs.resolve_path("/var").is_ok()).is_ok());
            DRAW_MAX.fetch_max(ms, Relaxed);
            ASKS.fetch_add(1, Relaxed);
            crate::arch::sched::sleep_ms(16);
        }
    });
    HELPERS.fetch_sub(1, Release);
}

/// Another program that wants the root, and one on the same core that wants nothing but its turn.
#[cfg(feature = "unafs")]
fn wants(_: usize) {
    while !SAVE_ENDS.load(Acquire) {
        let _ = crate::fs::unafs::with_unafs(|fs| fs.resolve_path("/var").is_ok());
        crate::arch::sched::sleep_ms(5);
    }
    HELPERS.fetch_sub(1, Release);
}

#[cfg(feature = "unafs")]
fn beats(_: usize) {
    while !SAVE_ENDS.load(Acquire) {
        let (_, ms) = ms_of(|| {
            crate::arch::sched::sleep_ms(10);
            true
        });
        BEAT_MAX.fetch_max(ms, Relaxed);
    }
    HELPERS.fetch_sub(1, Release);
}

/// SAVEBOUND (SR10860): one save of a new file on a disk that answers every command after three seconds. `(what was wrong, ms of the save, the
/// longest ask of a task that draws, the longest gap of a program beside one that waits for the root)`.
#[cfg(feature = "unafs")]
fn save_leg(d: &Disk, cold: bool) -> (&'static str, u64, u64, u64) {
    use crate::arch::sched::{spawn, PRIO_NORMAL};
    const P: &str = "/var/savebound.tmp";
    let who = crate::fs::vfs::KERNEL_PRINCIPAL;
    if crate::fs::unafs::mount_bound_handle() != Some(d.handle) {
        return (NO_ROOT, 0, 0, 0);
    }
    let Some(away) = super::diskcmd::another_core(crate::arch::percpu::this_cpu().cpu_index as usize) else { return (ONE_CORE, 0, 0, 0) };
    let mt = crate::fs::bootdisk::live_table();
    let put = |b: u8| mt.put_file(P, &alloc::vec![b; 20_000], who).is_ok();
    // The legs before this one lost writes: the first save hears of it.
    if !put(1) && !put(1) {
        return ("FAIL(no-file)", 0, 0, 0);
    }
    let helpers: [(&'static str, fn(usize)); 3] = [("savebound-draw", draws), ("savebound-want", wants), ("savebound-beat", beats)];
    (DRAW_MAX.store(0, Relaxed), BEAT_MAX.store(0, Relaxed), ASKS.store(0, Relaxed));
    SAVE_ENDS.store(false, Release);
    HELPERS.store(helpers.len() as u64, Release);
    for (name, f) in helpers {
        spawn(name, f, 0, away, PRIO_NORMAL);
    }
    let _ = mt.unlink(P, who); // an overwrite does not give up: `over_leg`
    if cold {
        // Nothing of the volume is in memory but what a mount reads: the save's first look at its folder has to ask the disk.
        crate::fs::unafs::force_remount();
        let _ = crate::fs::unafs::with_unafs(|_| ());
    }
    inject::told(false);
    let (saved, ms) = inject::slow(3_000, || ms_of(|| put(2)));
    SAVE_ENDS.store(true, Release);
    while HELPERS.load(Acquire) != 0 {
        crate::arch::sched::sleep_ms(20);
    }
    // The undo of a refused save reads the disk too: saving may be paused until the root's own next look at it (from 1 s on).
    let t0 = crate::arch::ms();
    let mut after = false;
    while !after && crate::arch::ms().saturating_sub(t0) < 15_000 {
        after = put(3);
        if !after {
            crate::arch::sched::sleep_ms(500);
        }
    }
    let same = matches!(mt.read(P, 0, 20_000), Ok(b) if b.len() == 20_000 && b.iter().all(|&x| x == 3));
    let _ = mt.unlink(P, who);
    let (draw, beat) = (DRAW_MAX.load(Relaxed), BEAT_MAX.load(Relaxed));
    let why = match () {
        _ if ms > super::diskcmd::SAVE_MS + 3_000 => "FAIL(too-long)",
        _ if saved => "FAIL(saved)",
        _ if ASKS.load(Relaxed) < 3 || draw > 150 => "FAIL(draw)",
        _ if beat > 400 => "FAIL(core-kept)",
        _ if !after || !same => "FAIL(no-save-after)",
        _ => "ok",
    };
    inject::told(true);
    (why, ms, draw, beat)
}

/// SAVEBOUND (SR10860): an overwrite whose time runs out after the old file was removed: it runs to its end, and the file is the new one.
/// Every command waits half a second. `(what was wrong, ms of the save)`.
#[cfg(feature = "unafs")]
fn over_leg(d: &Disk) -> (&'static str, u64) {
    const P: &str = "/var/savebound.tmp";
    let who = crate::fs::vfs::KERNEL_PRINCIPAL;
    if crate::fs::unafs::mount_bound_handle() != Some(d.handle) {
        return (NO_ROOT, 0);
    }
    let mt = crate::fs::bootdisk::live_table();
    let put = |b: u8| mt.put_file(P, &alloc::vec![b; 20_000], who).is_ok();
    if !put(1) && !put(1) {
        return ("FAIL(no-file)", 0);
    }
    let (saved, ms) = inject::slow(500, || ms_of(|| put(2)));
    let now = left_of(&mt, P, 2, 1);
    // The task that draws gives a command up after 100 ms: its overwrite may be refused, and says so, and the old file is whole.
    let drawn = if now == "new" {
        let (said, _) = inject::slow(500, || ms_of(|| super::diskcmd::as_render(|| put(3))));
        let l = left_of(&mt, P, 3, 2);
        serial_println!("[disksick] an overwrite by the task that draws: said={} file={}", if said { "saved" } else { "refused" }, l);
        l == if said { "new" } else { "old-whole" }
    } else {
        true
    };
    let _ = mt.unlink(P, who);
    let why = match () {
        _ if now == "old-whole" => "FAIL(old-whole)",
        _ if now == "unread" => "FAIL(unread)",
        _ if now != "new" => "FAIL(file-lost)",
        _ if !drawn => "FAIL(drawn)",
        _ if !saved => "FAIL(said-failed)",
        _ if ms <= super::diskcmd::SAVE_MS => "FAIL(too-short-to-say)",
        _ => "ok",
    };
    (why, ms)
}

/// What is at `p`, once saving is open again: all `new`, all `old`, neither (`lost`), or it could not be read.
#[cfg(feature = "unafs")]
fn left_of(mt: &crate::fs::vfs::MountTable, p: &str, new: u8, old: u8) -> &'static str {
    let _ = crate::fs::unafs::writeheal::wait_open(20_000);
    for _ in 0..20 {
        match mt.read(p, 0, 20_001) {
            Ok(b) if b.len() == 20_000 && b.iter().all(|&x| x == new) => return "new",
            Ok(b) if b.len() == 20_000 && b.iter().all(|&x| x == old) => return "old-whole",
            Ok(_) | Err(crate::fs::vfs::VfsError::NoSuchPath) => return "lost",
            Err(_) => crate::arch::sched::sleep_ms(250),
        }
    }
    "unread"
}

/// Typed at the desktop these run on the task that draws, where a command is given up after 100 ms by design, and they ask for
/// waits of seconds: they get a task of their own, and the caller waits for the verdict.
fn off_drawing(which: usize) {
    static DONE: AtomicBool = AtomicBool::new(true);
    fn work(which: usize) {
        [selftest_here, sick_here][which & 1]();
        DONE.store(true, Release);
    }
    if !super::diskcmd::on_render() {
        return [selftest_here, sick_here][which & 1]();
    }
    if !DONE.swap(false, AcqRel) {
        return serial_println!(":: {}: -> SKIP reason=running ::", ["DISKSLOW", "DISKSICK"][which & 1]);
    }
    let me = crate::arch::percpu::this_cpu().cpu_index as usize;
    crate::arch::sched::spawn_stack("diskslow", work, which, crate::arch::sched::sibling_online_cpu(me), crate::arch::sched::PRIO_NORMAL, 64 * 1024);
    while !DONE.load(Acquire) {
        crate::arch::sched::sleep_ms(20);
    }
}

#[cfg(not(feature = "unafs"))]
fn over_leg(_: &Disk) -> (&'static str, u64) {
    (NO_UNAFS, 0)
}

/// SAVEBOUND (SR10860): a disk whose reset takes twenty seconds (NVMe: seven), and a save that comes while it is under way, in the shape of a system
/// call (masked, a park scope open), beside a program that asks the root all the time: the save waits and lands, and the root
/// stays writable. `(what was wrong, ms of the save, resets)`.
#[cfg(feature = "unafs")]
fn reset_save_leg(d: &Disk) -> (&'static str, u64, u32) {
    use crate::arch::sched::{sleep_ms, spawn, PRIO_NORMAL};
    const P: &str = "/var/savebound.tmp";
    // Inside the reset's own time: SATA's is 31 s, and QEMU's NVMe controller names 7.5 s; past it the reset HAS failed.
    let reset_ms = if d.name == "nvme" { 7_000 } else { 20_000 };
    let who = crate::fs::vfs::KERNEL_PRINCIPAL;
    if crate::fs::unafs::mount_bound_handle() != Some(d.handle) {
        return (NO_ROOT, 0, 0);
    }
    let Some(away) = super::diskcmd::another_core(crate::arch::percpu::this_cpu().cpu_index as usize) else { return (ONE_CORE, 0, 0) };
    let mt = crate::fs::bootdisk::live_table();
    let put = |b: u8| mt.put_file(P, &alloc::vec![b; 20_000], who).is_ok();
    if !(put(1) || put(1)) || (d.flush)().is_err() {
        return ("FAIL(no-file)", 0, 0);
    }
    let n = d.health.resets();
    SAVE_ENDS.store(false, Release);
    HELPERS.store(1, Release);
    let (saved, ms, open) = inject::slow_reset(reset_ms, || {
        let t0 = crate::arch::ms();
        let _ = (d.read)(&mut [0u8; 4096]); // its command is lost, and the reset begins
        spawn("resetsave-want", wants, 0, away, PRIO_NORMAL);
        let (saved, ms) = ms_of(|| {
            let _scope = block::ParkScope::open();
            crate::arch::without_interrupts(|| put(2))
        });
        while crate::arch::ms().saturating_sub(t0) < reset_ms + 1_000 {
            sleep_ms(100);
        }
        (saved, ms, !crate::fs::unafs::writeheal::shut())
    });
    SAVE_ENDS.store(true, Release);
    while HELPERS.load(Acquire) != 0 {
        sleep_ms(20);
    }
    let resets = d.health.resets() - n;
    let same = matches!(mt.read(P, 0, 20_000), Ok(b) if b.len() == 20_000 && b.iter().all(|&x| x == 2));
    let next = put(3);
    let _ = mt.unlink(P, who);
    let why = match () {
        _ if !saved => "FAIL(not-saved)",
        _ if !open || !next => "FAIL(root-shut)",
        _ if !same => "FAIL(bytes)",
        _ if resets != 1 || ms < reset_ms / 2 => "FAIL(not-one-reset)",
        _ => "ok",
    };
    (why, ms, resets)
}

#[cfg(not(feature = "unafs"))]
fn reset_save_leg(_: &Disk) -> (&'static str, u64, u32) {
    (NO_UNAFS, 0, 0)
}

#[cfg(not(feature = "unafs"))]
fn save_leg(_: &Disk, _: bool) -> (&'static str, u64, u64, u64) {
    (NO_UNAFS, 0, 0, 0)
}

pub fn sick_selftest() {
    off_drawing(1);
}

pub fn selftest() {
    off_drawing(0);
}

fn sick_here() {
    let quiet = crate::fs::bootlog::Quiet::new();
    if quiet.is_none() {
        serial_println!("[diskslow] the log is still being written: a leg below may meet its save");
    }
    let mut any = false;
    #[cfg(feature = "ahci")]
    if let Some(d) = ahci() {
        any = true;
        sick_legs(&d);
    }
    #[cfg(feature = "nvme")]
    if let Some(d) = nvme() {
        any = true;
        sick_legs(&d);
    }
    if !any {
        serial_println!(":: DISKSICK: disk=none -> SKIP reason=no-ssd ::");
    }
}

fn selftest_here() {
    let quiet = crate::fs::bootlog::Quiet::new();
    if quiet.is_none() {
        serial_println!("[diskslow] the log is still being written: a leg below may meet its save");
    }
    let mut any = false;
    #[cfg(feature = "ahci")]
    if let Some(d) = ahci() {
        any = true;
        legs(&d);
    }
    #[cfg(feature = "nvme")]
    if let Some(d) = nvme() {
        any = true;
        legs(&d);
    }
    if !any {
        serial_println!(":: DISKSLOW: disk=none -> SKIP reason=no-ssd ::");
    }
}

/// DISKRUN (LEDGER SR10848), `tests diskrun`: how many commands a read of many sectors costs. `reads`: the driver's own count.
/// Another program's commands are counted too, so each figure is the least of five tries.
/// `:: DISKRUN: disk=ahci s64=1/1 s1500=2/2 block=1/1 bytes=same save64k=<n> -> PASS ::` (commands / the most allowed)
fn run_legs(name: &str, handle: BlockHandle, cmds: fn() -> u32, per: usize, read: &dyn Fn(u64, &mut [u8]) -> bool, long: bool) {
    let least = |f: &mut dyn FnMut() -> bool| {
        (0..5).map(|_| { let c0 = cmds(); if f() { cmds().wrapping_sub(c0) } else { u32::MAX } }).min().unwrap_or(u32::MAX)
    };
    let mut run = alloc::vec![0u8; 1500 * 512];
    let mut one = alloc::vec![0u8; 64 * 512];
    let single = one.chunks_mut(512).enumerate().all(|(i, c)| read(i as u64, c));
    let c64 = least(&mut || read(0, &mut run[..64 * 512]));
    let same = single && run[..64 * 512] == one[..];
    let w64 = (64 * 512usize).div_ceil(per) as u32;
    let (c1500, w1500) = if long { (least(&mut || read(0, &mut run)), (1500 * 512usize).div_ceil(per) as u32) } else { (0, 0) };
    let same = same && (!long || run[..64 * 512] == one[..]);
    #[cfg(feature = "unafs")]
    let block = least(&mut || crate::fs::unafs::diskrun_block_leg(handle));
    #[cfg(not(feature = "unafs"))]
    let block = 1;
    #[cfg(feature = "unafs")]
    let save = if crate::fs::unafs::mount_bound_handle() == Some(handle) {
        const P: &str = "/var/diskrun.tmp";
        let mt = crate::fs::bootdisk::live_table();
        let c0 = cmds();
        let ok = mt.put_file(P, &run[..65536], crate::fs::vfs::KERNEL_PRINCIPAL).is_ok();
        let n = cmds().wrapping_sub(c0);
        let _ = mt.unlink(P, crate::fs::vfs::KERNEL_PRINCIPAL);
        alloc::format!("{}{}", if ok { "" } else { "failed:" }, n)
    } else {
        alloc::string::String::from("skip")
    };
    #[cfg(not(feature = "unafs"))]
    let save = "skip";
    let _ = handle;
    let saved = !save.starts_with("failed");
    let pass = same && saved && c64 > 0 && c64 <= w64 && (!long || c1500 > 0) && c1500 <= w1500 && block <= 1;
    serial_println!(
        ":: DISKRUN: disk={} s64={}/{} s1500={}/{} block={}/1 bytes={} save64k={} -> {} ::",
        name, c64, w64, c1500, w1500, block, if same { "same" } else { "DIFFER" }, save, if pass { "PASS" } else { "FAIL" }
    );
}

pub fn run_selftest() {
    let mut any = false;
    #[cfg(feature = "ahci")]
    if let Some((_, port)) = crate::drivers::ahci::dongle::first() {
        any = true;
        run_legs("ahci", BlockHandle::Ahci { port }, crate::drivers::ahci::data_cmds, 512 * 1024, &|l, b| block::read_blocks_ahci_port(port, l, b).is_ok(), true);
    }
    #[cfg(feature = "nvme")]
    if block::nvme_info().is_some_and(|d| d.block_size == 512) {
        any = true;
        let per = crate::drivers::nvme::xfer_sectors().max(1) as usize * 512;
        run_legs("nvme", BlockHandle::Nvme, crate::drivers::nvme::data_cmds, per, &|l, b| block::read_sectors_nvme(l, b).is_ok(), true);
    }
    if !any {
        serial_println!(":: DISKRUN: disk=none -> SKIP reason=no-ssd ::");
    }
}
